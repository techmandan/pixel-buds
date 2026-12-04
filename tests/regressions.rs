use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn setup_enforces_locked_cargo_build() {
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
        setup.contains("flock -w 60 9") && !setup.contains("mkdir \"$lock_dir\""),
        "setup must use kernel-managed flock instead of a persistent mkdir lock directory"
    );
}

#[test]
fn setup_records_provenance_strictly_after_unit_install_and_daemon_reload() {
    let setup = fs::read_to_string(repo_root().join("setup")).expect("read setup");
    let unit_mv_pos = setup
        .find("mv -f \"$tmp_unit\" \"$service_dst\"")
        .expect("setup must atomically install systemd unit");
    let reload_pos = setup
        .find("systemctl --user daemon-reload")
        .expect("setup must reload systemd user daemon");
    let bin_mv_pos = setup
        .find("mv -f \"$tmp_bin\" \"$bin_path\"")
        .expect("setup must atomically install binary");
    let stamp_pos = setup
        .find("write_provenance_stamp \"$src_hash\" \"$bin_hash\" \"$unit_hash\"")
        .expect("setup must write provenance stamp");
    assert!(
        unit_mv_pos < reload_pos && reload_pos < bin_mv_pos && bin_mv_pos < stamp_pos,
        "must install unit -> daemon-reload -> install binary -> write provenance stamp"
    );
}

#[test]
fn systemd_service_verifies_provenance_before_exec_start() {
    let unit = fs::read_to_string(repo_root().join("systemd/pixel-buds.service"))
        .expect("read systemd unit");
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
        setup.contains("sha256sum") && setup.contains("build-provenance.sha256"),
        "setup must verify build provenance via SHA-256 stamp"
    );
}

#[test]
fn setup_ensure_does_not_execute_untrusted_binary_or_touch_stopped_service() {
    let tmp = std::env::temp_dir().join(format!("pixel-buds-setup-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("plugin/src")).unwrap();
    fs::create_dir_all(tmp.join("plugin/systemd")).unwrap();
    fs::create_dir_all(tmp.join("plugin/bin")).unwrap();
    fs::create_dir_all(tmp.join("home/.config/systemd/user")).unwrap();
    fs::create_dir_all(tmp.join("state/pixel-buds")).unwrap();
    fs::create_dir_all(tmp.join("mockbin")).unwrap();

    // Copy real setup script and minimal source files into sandbox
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
    fs::copy(
        root.join("systemd/pixel-buds.service"),
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
    )
    .unwrap();
    fs::write(tmp.join("plugin/src/main.rs"), "fn main() {}\n").unwrap();

    // Canary binary: if executed, it creates a marker file
    let canary_marker = tmp.join("binary-was-executed");
    let fake_bin = tmp.join("plugin/bin/pixel-buds");
    fs::write(
        &fake_bin,
        format!("#!/usr/bin/env bash\ntouch '{}'\n", canary_marker.display()),
    )
    .unwrap();
    fs::set_permissions(&fake_bin, fs::Permissions::from_mode(0o755)).unwrap();

    // Mock systemctl that records any invocation (service is stopped/disabled)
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

    // 1. Without a valid provenance stamp, --ensure must NOT execute the canary binary.
    let _out = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure");
    assert!(
        !canary_marker.exists(),
        "setup --ensure executed bin/pixel-buds before provenance was established!"
    );

    // 2. With a valid matching provenance stamp + matching unit file, --ensure must exit 0
    //    without touching systemctl (respecting a stopped/disabled service) and without executing the binary.
    let src_hash = compute_sandbox_source_hash(&tmp.join("plugin"));
    let bin_hash = compute_file_sha256(&fake_bin);
    let unit_hash = compute_file_sha256(&tmp.join("home/.config/systemd/user/pixel-buds.service"));
    fs::write(
        tmp.join("state/pixel-buds/build-provenance.sha256"),
        format!("locked-v2 {} {} {}\n", src_hash, bin_hash, unit_hash),
    )
    .unwrap();

    let out2 = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with valid stamp");
    assert!(
        out2.status.success(),
        "setup --ensure failed with valid stamp: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(
        !canary_marker.exists(),
        "setup --ensure must not execute bin/pixel-buds during provenance check"
    );
    assert!(
        !systemctl_log.exists(),
        "setup --ensure must not touch systemctl when unit and binary are current"
    );

    // 3. --verify must succeed directly and via a symlinked plugin path without executing binary.
    let verify_ok = Command::new(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify with valid stamp");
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
    assert!(
        verify_symlink.status.success(),
        "setup --verify via symlinked plugin dir must produce the same source hash"
    );
    assert!(!canary_marker.exists());

    // 4. If the installed systemd unit is stale/different (e.g. missing ExecStartPre),
    //    --verify MUST fail closed even when the binary hash matches.
    fs::write(
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
        "[Unit]\n[Service]\nExecStart=old\n",
    )
    .unwrap();
    let verify_stale_unit = Command::new(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify with stale unit");
    assert!(
        !verify_stale_unit.status.success(),
        "setup --verify must fail closed when installed systemd unit differs from current unit"
    );

    // Restore unit and mutate source file -> --verify must fail closed.
    fs::copy(
        root.join("systemd/pixel-buds.service"),
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
    )
    .unwrap();
    fs::write(tmp.join("plugin/src/main.rs"), "fn main() { /* updated */ }\n").unwrap();
    let verify_stale = Command::new(tmp.join("plugin/setup"))
        .arg("--verify")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .output()
        .expect("run setup --verify with stale binary");
    assert!(
        !verify_stale.status.success(),
        "setup --verify must fail closed when sources changed after binary was built"
    );
    assert!(!canary_marker.exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_does_not_stamp_if_daemon_reload_fails() {
    let tmp = std::env::temp_dir().join(format!("pixel-buds-reloadfail-test-{}", std::process::id()));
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

    // Mock cargo that writes a binary into the pinned --target-dir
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

    // Mock systemctl that fails on daemon-reload
    let mock_systemctl = tmp.join("mockbin/systemctl");
    fs::write(&mock_systemctl, "#!/usr/bin/env bash\nexit 1\n").unwrap();
    fs::set_permissions(&mock_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    // Pre-create a leftover setup.flock file (simulating a hard crash / reboot)
    // to verify flock never blocks on a pre-existing lock file.
    fs::write(tmp.join("state/pixel-buds/setup.flock"), b"").unwrap();

    let out = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure when daemon-reload fails");

    assert!(
        !out.status.success(),
        "setup --ensure must fail when systemctl --user daemon-reload fails"
    );
    assert!(
        !tmp.join("state/pixel-buds/build-provenance.sha256").exists(),
        "setup must NOT write build-provenance.sha256 if unit install or daemon-reload failed"
    );
    assert!(
        !tmp.join("plugin/bin/pixel-buds").exists(),
        "setup must NOT install bin/pixel-buds before daemon-reload succeeds"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn setup_does_not_stamp_stale_target_binary_when_cargo_writes_elsewhere() {
    let tmp = std::env::temp_dir().join(format!("pixel-buds-targetdir-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("plugin/src")).unwrap();
    fs::create_dir_all(tmp.join("plugin/systemd")).unwrap();
    fs::create_dir_all(tmp.join("plugin/target/release")).unwrap();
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

    // Plant a stale leftover binary in target/release/pixel-buds
    let stale_target_bin = tmp.join("plugin/target/release/pixel-buds");
    fs::write(&stale_target_bin, b"stale-old-binary").unwrap();
    fs::set_permissions(&stale_target_bin, fs::Permissions::from_mode(0o755)).unwrap();

    // Mock cargo that succeeds WITHOUT writing to target/release/pixel-buds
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

    let out = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("CARGO_TARGET_DIR", tmp.join("elsewhere"))
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure with mock cargo");

    assert!(
        !out.status.success(),
        "setup must fail if cargo did not produce a fresh binary at the pinned target path"
    );
    let args = fs::read_to_string(&cargo_args_log).expect("cargo should have been invoked");
    assert!(
        args.contains("--locked") && args.contains("--target-dir"),
        "cargo must be invoked with --locked and --target-dir, got: {}",
        args
    );
    assert!(
        !tmp.join("state/pixel-buds/build-provenance.sha256").exists(),
        "setup must not write a provenance stamp when the fresh binary was not produced"
    );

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
    assert!(
        service.contains("property bool bridgeReady: false"),
        "Service.qml must start with bridgeReady: false"
    );
    assert!(
        service.contains("if (bridgeReady && connected && !commandProcess.running && !pollProcess.running)"),
        "Service.qml refresh() must gate pollProcess on bridgeReady"
    );
    assert!(
        service.contains("function _sendCmd(args) {\n    if (!bridgeReady) return"),
        "Service.qml _sendCmd() must gate execution on bridgeReady"
    );
    assert!(
        service.contains("function find(side) {\n    if (!bridgeReady) return"),
        "Service.qml find() must gate execution on bridgeReady"
    );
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
    assert!(
        panel.contains("textFormat: Text.PlainText"),
        "Panel.qml must set textFormat: Text.PlainText on dynamic text sinks"
    );
}
