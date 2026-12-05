use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn setup_sandbox(name: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("pixel-buds-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("plugin/src")).unwrap();
    fs::create_dir_all(tmp.join("plugin/systemd")).unwrap();
    fs::create_dir_all(tmp.join("home/.config/systemd/user")).unwrap();
    fs::create_dir_all(tmp.join("state/pixel-buds")).unwrap();
    fs::create_dir_all(tmp.join("mockbin")).unwrap();

    let root = repo_root();
    fs::copy(root.join("setup"), tmp.join("plugin/setup")).unwrap();
    fs::set_permissions(tmp.join("plugin/setup"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::copy(root.join("Cargo.toml"), tmp.join("plugin/Cargo.toml")).unwrap();
    fs::copy(root.join("Cargo.lock"), tmp.join("plugin/Cargo.lock")).unwrap();
    fs::copy(root.join("manifest.json"), tmp.join("plugin/manifest.json")).unwrap();
    fs::copy(
        root.join("systemd/pixel-buds.service"),
        tmp.join("plugin/systemd/pixel-buds.service"),
    )
    .unwrap();
    fs::write(tmp.join("plugin/src/main.rs"), "fn main() {}\n").unwrap();
    tmp
}

fn install_mock_cargo_writing_binary(tmp: &Path) {
    let mock_cargo = tmp.join("mockbin/cargo");
    fs::write(
        &mock_cargo,
        format!(
            "#!/usr/bin/env bash\nmkdir -p '{}/plugin/target/release'\nprintf '#!/bin/sh\\n' > '{}/plugin/target/release/pixel-buds'\nchmod +x '{}/plugin/target/release/pixel-buds'\nexit 0\n",
            tmp.display(),
            tmp.display(),
            tmp.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_cargo, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn setup_enforces_locked_cargo_build_and_flock() {
    let setup = fs::read_to_string(repo_root().join("setup")).expect("read setup");
    assert!(
        setup.contains("cargo build --release --locked --target-dir \"$build_target_dir\""),
        "setup must pass --locked and an explicit --target-dir to cargo build"
    );
    assert!(
        setup.contains("rm -f \"$built_bin\""),
        "setup must remove any stale target binary before building"
    );
    assert!(
        setup.contains("flock -w 60 9")
            && setup.contains("exec 9>>\"$lock_file\"")
            && !setup.contains("exec 9>\"$lock_file\"")
            && !setup.contains("chmod 600 \"$lock_file\"")
            && !setup.contains("mkdir \"$lock_dir\""),
        "setup must refuse linked lock files, open lock without truncation (>>), and use kernel flock"
    );
}

#[test]
fn setup_orders_unit_verify_binary_provenance_activation_completion() {
    let setup = fs::read_to_string(repo_root().join("setup")).expect("read setup");
    let unit_mv_pos = setup
        .find("mv -f \"$tmp_unit\" \"$service_dst\"")
        .expect("setup must atomically install systemd unit");
    let reload_pos = setup
        .find("systemctl --user daemon-reload")
        .expect("setup must reload systemd user daemon");
    let verify_eff_pos = setup
        .find("verify_effective_unit")
        .and_then(|_| setup.rfind("verify_effective_unit"))
        .expect("setup must verify effective unit fragment and drop-ins");
    let bin_mv_pos = setup
        .find("mv -f \"$tmp_bin\" \"$bin_path\"")
        .expect("setup must atomically install binary");
    let prov_pos = setup
        .find("write_stamp_file \"$provenance_stamp\"")
        .expect("setup must write provenance stamp");
    let activate_pos = setup
        .find("systemctl --user enable --now pixel-buds.service")
        .expect("setup must activate service on first install");
    let complete_pos = setup
        .find("write_stamp_file \"$complete_stamp\"")
        .expect("setup must write completion stamp");

    assert!(
        unit_mv_pos < reload_pos
            && reload_pos < verify_eff_pos
            && verify_eff_pos < bin_mv_pos
            && bin_mv_pos < prov_pos
            && prov_pos < activate_pos
            && activate_pos < complete_pos,
        "strict order required: unit install -> daemon-reload -> verify_effective_unit -> binary install -> provenance stamp -> activation -> completion stamp"
    );
}

#[test]
fn systemd_service_verifies_provenance_before_exec_start() {
    let unit = fs::read_to_string(repo_root().join("systemd/pixel-buds.service"))
        .expect("read systemd unit");
    assert!(
        unit.contains("# Managed-By: omarchy-plugin-pixel-buds"),
        "systemd unit must carry ownership marker"
    );
    let pre_pos = unit
        .find("ExecStartPre=%h/.config/omarchy/plugins/pixel-buds/setup --verify")
        .expect("systemd unit must run setup --verify in ExecStartPre");
    let start_pos = unit
        .find("ExecStart=%h/.config/omarchy/plugins/pixel-buds/bin/pixel-buds daemon")
        .expect("systemd unit must define ExecStart");
    assert!(
        pre_pos < start_pos,
        "ExecStartPre must appear before ExecStart"
    );
}

#[test]
fn setup_verifies_provenance_without_executing_binary() {
    let setup = fs::read_to_string(repo_root().join("setup")).expect("read setup");
    assert!(
        !setup.contains("\"$bin_path\" --version"),
        "setup must never execute bin/pixel-buds to check its version"
    );
    assert!(
        setup.contains("sha256sum")
            && setup.contains("build-provenance.sha256")
            && setup.contains("setup-complete.sha256"),
        "setup must use SHA-256 provenance and completion stamps"
    );
}

#[test]
fn find_rs_retains_child_ownership_without_pid_kill_or_pkill() {
    let find_rs = fs::read_to_string(repo_root().join("src/find.rs")).expect("read src/find.rs");
    assert!(
        !find_rs.contains("libc::kill"),
        "src/find.rs must not signal arbitrary PIDs via libc::kill"
    );
    assert!(
        !find_rs.contains("pkill"),
        "src/find.rs must not invoke pkill"
    );
    assert!(
        !find_rs.contains("pid_file"),
        "src/find.rs must not track child processes via PID files"
    );
    assert!(
        find_rs.contains("child.kill()"),
        "src/find.rs must terminate its owned Child handle directly"
    );
    let bind_pos = find_rs
        .find("let listener = self.bind_control_socket()?;")
        .and_then(|_| find_rs.rfind("let listener = self.bind_control_socket()?;"))
        .expect("start() must bind control socket");
    let pause_pos = find_rs
        .find("guard.pause_media();")
        .expect("start() must pause media via guard");
    let spawn_pos = find_rs
        .find("Command::new(\"paplay\")")
        .expect("start() must spawn paplay");
    assert!(
        bind_pos < pause_pos && pause_pos < spawn_pos,
        "start() must bind control socket and install guard before pausing media or spawning paplay"
    );
}

#[test]
fn setup_ensure_does_not_execute_untrusted_binary_or_touch_stopped_service() {
    let tmp = setup_sandbox("setup-test");
    fs::create_dir_all(tmp.join("plugin/bin")).unwrap();
    fs::copy(
        repo_root().join("systemd/pixel-buds.service"),
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
    )
    .unwrap();

    // Canary binary: if executed, it creates a marker file
    let canary_marker = tmp.join("binary-was-executed");
    let fake_bin = tmp.join("plugin/bin/pixel-buds");
    fs::write(
        &fake_bin,
        format!("#!/usr/bin/env bash\ntouch '{}'\n", canary_marker.display()),
    )
    .unwrap();
    fs::set_permissions(&fake_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let systemctl_log = tmp.join("systemctl.log");
    let mock_systemctl = tmp.join("mockbin/systemctl");
    fs::write(
        &mock_systemctl,
        format!(
            "#!/usr/bin/env bash\necho \"$*\" >> '{}'\nexit 1\n",
            systemctl_log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    // 1. Without valid stamps, --ensure must NOT execute the canary binary.
    let _out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure");
    assert!(!canary_marker.exists());

    // 2. With BOTH matching provenance + completion stamps + matching unit file, --ensure exits 0
    //    without touching systemctl (respecting a stopped/disabled service) and without executing binary.
    let src_hash = compute_sandbox_source_hash(&tmp.join("plugin"));
    let bin_hash = compute_file_sha256(&fake_bin);
    let unit_hash = compute_file_sha256(&tmp.join("home/.config/systemd/user/pixel-buds.service"));
    let stamp_line = format!("locked-v2 {} {} {}\n", src_hash, bin_hash, unit_hash);
    fs::write(tmp.join("state/pixel-buds/build-provenance.sha256"), &stamp_line).unwrap();
    fs::write(tmp.join("state/pixel-buds/setup-complete.sha256"), &stamp_line).unwrap();

    let out2 = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with valid stamps");
    assert!(
        out2.status.success(),
        "setup --ensure failed with valid stamps: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(!canary_marker.exists());
    assert!(
        !systemctl_log.exists(),
        "setup --ensure must not touch systemctl when setup already completed and is current"
    );

    // 3. --verify succeeds directly and via symlink without executing binary.
    let verify_ok = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify");
    assert!(verify_ok.status.success());
    assert!(!canary_marker.exists());

    let symlink_dir = tmp.join("plugin-link");
    std::os::unix::fs::symlink(tmp.join("plugin"), &symlink_dir).unwrap();
    let verify_symlink = Command::new(symlink_dir.join("setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify via symlink");
    assert!(verify_symlink.status.success());
    assert!(!canary_marker.exists());

    // 4. Stale installed unit must fail --verify closed.
    fs::write(
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
        "[Unit]\n[Service]\nExecStart=old\n",
    )
    .unwrap();
    let verify_stale_unit = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify with stale unit");
    assert!(!verify_stale_unit.status.success());

    // 5. Mutated source file must fail --verify closed.
    fs::copy(
        repo_root().join("systemd/pixel-buds.service"),
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
    )
    .unwrap();
    fs::write(tmp.join("plugin/src/main.rs"), "fn main() { /* updated */ }\n").unwrap();
    let verify_stale = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify with stale binary");
    assert!(!verify_stale.status.success());
    assert!(!canary_marker.exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_refuses_to_overwrite_foreign_unit_file() {
    let tmp = setup_sandbox("foreign-unit");
    install_mock_cargo_writing_binary(&tmp);

    let foreign_unit = tmp.join("home/.config/systemd/user/pixel-buds.service");
    let foreign_content = "[Unit]\nDescription=Unrelated User Service\n[Service]\nExecStart=/usr/bin/true\n";
    fs::write(&foreign_unit, foreign_content).unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with foreign unit");

    assert!(
        !out.status.success(),
        "setup must refuse to overwrite an unrelated user unit"
    );
    assert_eq!(
        fs::read_to_string(&foreign_unit).unwrap(),
        foreign_content,
        "foreign unit must remain untouched"
    );
    assert!(!tmp.join("state/pixel-buds/setup-complete.sha256").exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_refuses_when_effective_unit_has_dropins_or_foreign_fragment() {
    let tmp = setup_sandbox("dropin-override");
    install_mock_cargo_writing_binary(&tmp);

    // Mock systemctl that succeeds on daemon-reload, returns our FragmentPath,
    // but reports a drop-in override in DropInPaths.
    let unit_path = tmp.join("home/.config/systemd/user/pixel-buds.service");
    let mock_systemctl = tmp.join("mockbin/systemctl");
    fs::write(
        &mock_systemctl,
        format!(
            "#!/usr/bin/env bash\nif [[ \"$*\" == *\"FragmentPath\"* ]]; then echo '{}'; exit 0; fi\nif [[ \"$*\" == *\"DropInPaths\"* ]]; then echo '/etc/systemd/user/pixel-buds.service.d/override.conf'; exit 0; fi\nexit 0\n",
            unit_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with drop-ins");

    assert!(
        !out.status.success(),
        "setup must refuse to proceed when DropInPaths is non-empty"
    );
    assert!(!tmp.join("plugin/bin/pixel-buds").exists());
    assert!(!tmp.join("state/pixel-buds/setup-complete.sha256").exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_fails_closed_when_dropin_query_fails() {
    let tmp = setup_sandbox("dropin-query-fail");
    install_mock_cargo_writing_binary(&tmp);

    let unit_path = tmp.join("home/.config/systemd/user/pixel-buds.service");
    let mock_systemctl = tmp.join("mockbin/systemctl");
    // FragmentPath succeeds, but DropInPaths query fails with exit 1 and empty stdout.
    fs::write(
        &mock_systemctl,
        format!(
            "#!/usr/bin/env bash\nif [[ \"$*\" == *\"FragmentPath\"* ]]; then echo '{}'; exit 0; fi\nif [[ \"$*\" == *\"DropInPaths\"* ]]; then exit 1; fi\nexit 0\n",
            unit_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let out = Command::new("bash")
        .arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure when DropInPaths query fails");

    assert!(
        !out.status.success(),
        "setup must fail closed when systemctl show DropInPaths exits non-zero"
    );
    assert!(!tmp.join("plugin/bin/pixel-buds").exists());
    assert!(!tmp.join("state/pixel-buds/build-provenance.sha256").exists());
    assert!(!tmp.join("state/pixel-buds/setup-complete.sha256").exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_does_not_mark_complete_if_first_activation_fails() {
    let tmp = setup_sandbox("activation-fail");
    install_mock_cargo_writing_binary(&tmp);

    let unit_path = tmp.join("home/.config/systemd/user/pixel-buds.service");
    let mock_systemctl = tmp.join("mockbin/systemctl");
    // daemon-reload and show succeed with clean FragmentPath & empty DropInPaths,
    // but `enable --now pixel-buds.service` fails!
    fs::write(
        &mock_systemctl,
        format!(
            "#!/usr/bin/env bash\nif [[ \"$*\" == *\"FragmentPath\"* ]]; then echo '{}'; exit 0; fi\nif [[ \"$*\" == *\"DropInPaths\"* ]]; then echo ''; exit 0; fi\nif [[ \"$*\" == *\"daemon-reload\"* ]]; then exit 0; fi\nif [[ \"$*\" == *\"enable --now pixel-buds.service\"* ]]; then exit 1; fi\nexit 1\n",
            unit_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    // Pre-create leftover setup.flock to verify flock never deadlocks on pre-existing file
    fs::write(tmp.join("state/pixel-buds/setup.flock"), b"").unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure when activation fails");

    assert!(
        !out.status.success(),
        "setup --ensure must fail when first activation fails"
    );
    assert!(
        !tmp.join("state/pixel-buds/setup-complete.sha256").exists(),
        "setup must NOT write setup-complete.sha256 when first activation fails"
    );

    // A subsequent setup --ensure must NOT falsely report success!
    let out2 = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("re-run setup --ensure after failed activation");
    assert!(
        !out2.status.success(),
        "subsequent setup --ensure must retry and not falsely succeed after failed first activation"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn failed_upgrade_does_not_reenable_user_disabled_service_on_retry() {
    let tmp = setup_sandbox("failed-upgrade-disabled");
    install_mock_cargo_writing_binary(&tmp);

    // Simulate a plugin that previously completed initial activation and whose
    // service the user then intentionally stopped/disabled (is-active -> inactive).
    let unit_path = tmp.join("home/.config/systemd/user/pixel-buds.service");
    fs::copy(repo_root().join("systemd/pixel-buds.service"), &unit_path).unwrap();
    fs::write(tmp.join("state/pixel-buds/activated-once"), "activated-v1\n").unwrap();
    fs::write(tmp.join("state/pixel-buds/setup-complete.sha256"), "locked-v2 old old old\n").unwrap();

    // First upgrade attempt fails at daemon-reload (mid-upgrade failure).
    let mock_systemctl = tmp.join("mockbin/systemctl");
    fs::write(&mock_systemctl, "#!/usr/bin/env bash\nexit 1\n").unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let fail_out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run failing upgrade");
    assert!(!fail_out.status.success());
    assert!(
        tmp.join("state/pixel-buds/activated-once").exists(),
        "failed upgrade must NOT erase activated-once history"
    );

    // Second attempt succeeds, while the service remains intentionally stopped/disabled.
    let enable_log = tmp.join("systemctl-calls.log");
    fs::write(
        &mock_systemctl,
        format!(
            "#!/usr/bin/env bash\necho \"$*\" >> '{}'\nif [[ \"$*\" == *\"FragmentPath\"* ]]; then echo '{}'; exit 0; fi\nif [[ \"$*\" == *\"DropInPaths\"* ]]; then echo ''; exit 0; fi\nif [[ \"$*\" == *\"daemon-reload\"* ]]; then exit 0; fi\nif [[ \"$*\" == *\"is-active\"* ]]; then echo 'inactive'; exit 3; fi\nexit 0\n",
            enable_log.display(),
            unit_path.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let retry_out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run retry upgrade");
    assert!(
        retry_out.status.success(),
        "retry upgrade should succeed: {}",
        String::from_utf8_lossy(&retry_out.stderr)
    );
    let calls = fs::read_to_string(&enable_log).unwrap_or_default();
    assert!(
        !calls.contains("enable") && !calls.contains("restart"),
        "retry after failed upgrade must NOT enable or restart a user-disabled service; calls:\n{}",
        calls
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_refuses_symlinked_lock_file_and_does_not_truncate_lock() {
    let tmp = setup_sandbox("symlink-lock");
    let target = tmp.join("victim.txt");
    fs::write(&target, "precious-content").unwrap();
    std::os::unix::fs::symlink(&target, tmp.join("state/pixel-buds/setup.flock")).unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --ensure with symlinked lock");
    assert!(
        !out.status.success(),
        "setup must refuse a symlinked lock file"
    );
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "precious-content",
        "symlink target must not be truncated or modified"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_does_not_stamp_if_daemon_reload_fails() {
    let tmp = setup_sandbox("reloadfail");
    install_mock_cargo_writing_binary(&tmp);

    let mock_systemctl = tmp.join("mockbin/systemctl");
    fs::write(&mock_systemctl, "#!/usr/bin/env bash\nexit 1\n").unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure when daemon-reload fails");

    assert!(!out.status.success());
    assert!(!tmp.join("state/pixel-buds/build-provenance.sha256").exists());
    assert!(!tmp.join("state/pixel-buds/setup-complete.sha256").exists());
    assert!(!tmp.join("plugin/bin/pixel-buds").exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_does_not_stamp_stale_target_binary_when_cargo_writes_elsewhere() {
    let tmp = setup_sandbox("targetdir");
    fs::create_dir_all(tmp.join("plugin/target/release")).unwrap();

    let stale_target_bin = tmp.join("plugin/target/release/pixel-buds");
    fs::write(&stale_target_bin, b"stale-old-binary").unwrap();
    fs::set_permissions(&stale_target_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let cargo_args_log = tmp.join("cargo-args.log");
    let mock_cargo = tmp.join("mockbin/cargo");
    fs::write(
        &mock_cargo,
        format!(
            "#!/usr/bin/env bash\necho \"$*\" > '{}'\nexit 0\n",
            cargo_args_log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&mock_cargo, fs::Permissions::from_mode(0o755)).unwrap();

    let out = Command::new("bash").arg(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("CARGO_TARGET_DIR", tmp.join("elsewhere"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with mock cargo");

    assert!(!out.status.success());
    let args = fs::read_to_string(&cargo_args_log).expect("cargo should have been invoked");
    assert!(args.contains("--locked") && args.contains("--target-dir"));
    assert!(!tmp.join("state/pixel-buds/build-provenance.sha256").exists());
    assert!(!tmp.join("state/pixel-buds/setup-complete.sha256").exists());

    let _ = fs::remove_dir_all(&tmp);
}

fn compute_file_sha256(path: &Path) -> String {
    let out = Command::new("sha256sum")
        .arg(path)
        .output()
        .expect("sha256sum");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn compute_sandbox_source_hash(plugin_dir: &Path) -> String {
    let out = Command::new("bash")
        .args([
            "-c",
            "cd \"$1\" && sha256sum Cargo.toml Cargo.lock manifest.json setup systemd/pixel-buds.service src/main.rs | sha256sum | awk '{print $1}'",
            "--",
            plugin_dir.to_str().unwrap(),
        ])
        .output()
        .expect("compute source hash");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn service_qml_gates_bridge_launches_on_provenance_check() {
    let service = fs::read_to_string(repo_root().join("Service.qml")).expect("read Service.qml");
    assert!(service.contains("property bool bridgeReady: false"));
    assert!(service.contains("if (bridgeReady && connected && !commandProcess.running && !pollProcess.running)"));
    assert!(service.contains("function _sendCmd(args) {\n    if (!bridgeReady) return"));
    assert!(service.contains("function find(side) {\n    if (!bridgeReady) return"));
}

#[test]
fn qml_uses_qualified_commons_color_and_plaintext_sinks() {
    for file in ["Panel.qml", "PixelBudsIcon.qml", "Service.qml"] {
        let content = fs::read_to_string(repo_root().join(file)).expect("read qml");
        for (idx, line) in content.lines().enumerate() {
            if let Some(pos) = line.find("Color.") {
                let prefix = &line[..pos];
                assert!(
                    prefix.ends_with("Commons."),
                    "{}:{} has unqualified Color. reference: {}",
                    file,
                    idx + 1,
                    line.trim()
                );
            }
        }
    }

    let panel = fs::read_to_string(repo_root().join("Panel.qml")).expect("read Panel.qml");
    assert!(panel.contains("textFormat: Text.PlainText"));
}
