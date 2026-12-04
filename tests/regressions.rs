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
        setup.contains("cargo build --release --locked"),
        "setup must pass --locked to cargo build so the reviewed Cargo.lock is enforced"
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
    fs::write(tmp.join("plugin/src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(
        tmp.join("home/.config/systemd/user/pixel-buds.service"),
        "[Unit]\n",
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

    // 1. Without a valid provenance stamp, --ensure must NOT execute the canary binary
    //    (it will fail on missing cargo in PATH before running anything).
    let out = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("XDG_RUNTIME_DIR", &tmp)
        .env("PATH", format!("{}:/usr/bin:/bin", tmp.join("mockbin").display()))
        .output()
        .expect("run setup --ensure");
    assert!(
        !canary_marker.exists(),
        "setup --ensure executed bin/pixel-buds before provenance was established!"
    );
    let _ = out;

    // 2. With a valid matching provenance stamp + existing unit file, --ensure must exit 0
    //    without touching systemctl (respecting a stopped/disabled service) and without executing the binary.
    let src_hash = compute_sandbox_source_hash(&tmp.join("plugin"));
    let bin_hash = compute_file_sha256(&fake_bin);
    fs::write(
        tmp.join("state/pixel-buds/build-provenance.sha256"),
        format!("locked-v1 {} {}\n", src_hash, bin_hash),
    )
    .unwrap();

    let out2 = Command::new(tmp.join("plugin/setup"))
        .arg("--ensure")
        .env("HOME", tmp.join("home"))
        .env("XDG_STATE_HOME", tmp.join("state"))
        .env("XDG_RUNTIME_DIR", &tmp)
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
        "setup --ensure must not touch systemctl when service unit is already installed and current"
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
            "sha256sum \"$1/Cargo.toml\" \"$1/Cargo.lock\" \"$1/manifest.json\" \"$1/systemd/pixel-buds.service\" \"$1/src/main.rs\" | sha256sum | awk '{print $1}'",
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
