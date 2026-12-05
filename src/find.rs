use std::fs::{File, OpenOptions, Permissions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use hound::{SampleFormat, WavSpec, WavWriter};

pub struct Finder {
    sock_file: PathBuf,
    sink_file: PathBuf,
    wav_file: PathBuf,
    players_file: PathBuf,
}

struct ActiveChimeGuard<'a> {
    finder: &'a Finder,
    child: Option<Child>,
    paused_media: bool,
}

impl<'a> ActiveChimeGuard<'a> {
    fn new(finder: &'a Finder) -> Self {
        Self {
            finder,
            child: None,
            paused_media: false,
        }
    }

    fn pause_media(&mut self) {
        self.finder.pause_playback();
        self.paused_media = true;
    }

    fn set_child(&mut self, child: Child) {
        self.child = Some(child);
    }

    fn wait_or_stop(&mut self, listener: &UnixListener) {
        loop {
            let Some(ref mut child) = self.child else {
                break;
            };
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => {}
            }

            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut buf = [0u8; 32];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let msg = String::from_utf8_lossy(&buf[..n]);
                    if msg.trim().eq_ignore_ascii_case("stop") {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = stream.write_all(b"stopped\n");
                        let _ = stream.flush();
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

impl Drop for ActiveChimeGuard<'_> {
    fn drop(&mut self) {
        if let Some(ref mut child) = self.child {
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.finder.sock_file);
        let _ = std::fs::remove_file(&self.finder.sink_file);
        let _ = std::fs::remove_file(&self.finder.wav_file);
        if self.paused_media {
            self.finder.resume_playback();
        }
    }
}

fn is_safe_sink_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.starts_with("bluez_output.")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
}

impl Finder {
    pub fn new() -> Self {
        let base_dir = std::env::var("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                std::env::var("XDG_STATE_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| crate::pbp::user_home_dir().join(".local/state"))
            });
        let runtime_dir = base_dir.join("pixel-buds");
        Self::with_dir(runtime_dir)
    }

    pub fn with_dir(runtime_dir: PathBuf) -> Self {
        crate::pbp::ensure_private_state_dir(&runtime_dir);

        Self {
            sock_file: runtime_dir.join("pixel-buds-find.sock"),
            sink_file: runtime_dir.join("pixel-buds-find.sink"),
            wav_file: runtime_dir.join("pixel-buds-find.wav"),
            players_file: runtime_dir.join("pixel-buds-find.players"),
        }
    }

    /// Ask any currently running locator instance to terminate its owned child
    /// process and clean up via the private control socket. Never signals
    /// arbitrary PIDs.
    pub fn stop(&self) {
        if let Ok(mut stream) = UnixStream::connect(&self.sock_file) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.write_all(b"stop\n");
            let _ = stream.flush();
            let mut ack = [0u8; 32];
            let _ = stream.read(&mut ack);
            return;
        }

        // No active owner listening on the socket; clean up any leftover files.
        let _ = std::fs::remove_file(&self.sock_file);
        let _ = std::fs::remove_file(&self.sink_file);
        let _ = std::fs::remove_file(&self.wav_file);
        self.resume_playback();
    }

    fn pause_playback(&self) {
        let Ok(output) = Command::new("busctl")
            .args(["--user", "list", "--no-legend"])
            .output()
        else {
            return;
        };

        let text = String::from_utf8_lossy(&output.stdout);
        let mut paused_players = Vec::new();

        for line in text.lines() {
            let dest = line.split_whitespace().next().unwrap_or("");
            if !dest.starts_with("org.mpris.MediaPlayer2.") {
                continue;
            }

            let status_out = Command::new("busctl")
                .args([
                    "--user",
                    "get-property",
                    dest,
                    "/org/mpris/MediaPlayer2",
                    "org.mpris.MediaPlayer2.Player",
                    "PlaybackStatus",
                ])
                .output();

            if let Ok(out) = status_out {
                let status_str = String::from_utf8_lossy(&out.stdout);
                if status_str.contains("Playing") {
                    paused_players.push(dest.to_string());
                    let _ = Command::new("busctl")
                        .args([
                            "--user",
                            "call",
                            dest,
                            "/org/mpris/MediaPlayer2",
                            "org.mpris.MediaPlayer2.Player",
                            "Pause",
                        ])
                        .output();
                }
            }
        }

        if !paused_players.is_empty() {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(&self.players_file)
                .ok();

            if let Some(f) = file.as_mut() {
                let _ = f.set_permissions(Permissions::from_mode(0o600));
                for p in paused_players {
                    let _ = writeln!(f, "{}", p);
                }
            }
        }
    }

    fn resume_playback(&self) {
        if !self.players_file.exists() {
            return;
        }

        if let Ok(file) = File::open(&self.players_file) {
            let reader = BufReader::new(file);
            for line in reader.lines().flatten() {
                let dest = line.trim();
                if !dest.is_empty() {
                    let _ = Command::new("busctl")
                        .args([
                            "--user",
                            "call",
                            dest,
                            "/org/mpris/MediaPlayer2",
                            "org.mpris.MediaPlayer2.Player",
                            "Play",
                        ])
                        .output();
                }
            }
        }

        let _ = std::fs::remove_file(&self.players_file);
    }

    fn find_sink(&self) -> Result<String> {
        let output = Command::new("pactl")
            .args(["list", "sinks"])
            .output()
            .context("Failed to run pactl list sinks")?;

        let text = String::from_utf8_lossy(&output.stdout);
        let mut current_name = String::new();
        let mut fallback_sink: Option<String> = None;

        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("Name:") {
                current_name = line.trim_start_matches("Name:").trim().to_string();
                if is_safe_sink_name(&current_name) && fallback_sink.is_none() {
                    fallback_sink = Some(current_name.clone());
                }
            } else if line.starts_with("Description:") {
                let desc = line.to_lowercase();
                if is_safe_sink_name(&current_name)
                    && (desc.contains("pixel buds") || desc.contains("buds"))
                {
                    return Ok(current_name);
                }
            }
        }

        if let Some(fb) = fallback_sink {
            return Ok(fb);
        }

        bail!("Pixel Buds audio sink not found");
    }

    fn generate_wav(&self, side: &str) -> Result<()> {
        let spec = WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };

        let mut writer = WavWriter::create(&self.wav_file, spec)
            .context("Failed to create find tone wav file")?;

        let sr = 48000;
        let dur = 15;
        let n = sr * dur;
        let period = sr / 6;
        let on = (sr as f32 * 0.08) as usize;

        for i in 0..n {
            let s = if (i % period) >= on {
                0i16
            } else {
                let t = i as f32 / sr as f32;
                let freq = 3000.0 + 400.0 * (2.0 * std::f32::consts::PI * 12.0 * t).sin();
                (0.85 * (2.0 * std::f32::consts::PI * freq * t).sin() * 32767.0) as i16
            };

            match side {
                "left" => {
                    writer.write_sample(s)?;
                    writer.write_sample(0i16)?;
                }
                "right" => {
                    writer.write_sample(0i16)?;
                    writer.write_sample(s)?;
                }
                _ => {
                    writer.write_sample(s)?;
                    writer.write_sample(s)?;
                }
            }
        }

        writer.finalize().context("Failed to finalize wav writer")?;
        let _ = std::fs::set_permissions(&self.wav_file, Permissions::from_mode(0o600));
        Ok(())
    }

    fn bind_control_socket(&self) -> Result<UnixListener> {
        let _ = std::fs::remove_file(&self.sock_file);
        let listener = UnixListener::bind(&self.sock_file)
            .with_context(|| format!("Failed to bind {:?}", self.sock_file))?;
        let _ = std::fs::set_permissions(&self.sock_file, Permissions::from_mode(0o600));
        listener
            .set_nonblocking(true)
            .context("Failed to set find control socket nonblocking")?;
        Ok(listener)
    }

    #[cfg(test)]
    fn run_owned_child(&self, spawn_fn: impl FnOnce() -> Result<Child>) -> Result<()> {
        let listener = self.bind_control_socket()?;
        let mut guard = ActiveChimeGuard::new(self);
        let child = spawn_fn()?;
        guard.set_child(child);
        guard.wait_or_stop(&listener);
        Ok(())
    }

    pub fn start(&self, side: &str) -> Result<()> {
        let side = side.to_lowercase();
        if side != "left" && side != "right" && side != "both" {
            bail!("Usage: find left|right|both|stop");
        }

        let sink = self.find_sink()?;
        if !is_safe_sink_name(&sink) {
            bail!("Invalid audio sink name");
        }

        self.stop();

        // Bind control socket and install Drop guard BEFORE pausing media or spawning paplay
        // so any failure cleans up socket, temp files, owned child, and media playback.
        let listener = self.bind_control_socket()?;
        let mut guard = ActiveChimeGuard::new(self);

        guard.pause_media();
        let _ = crate::pbp::write_private_atomic(&self.sink_file, sink.as_bytes());
        self.generate_wav(&side)?;

        let child = Command::new("paplay")
            .arg(format!("--device={}", sink))
            .arg("--stream-name=pixel-buds-find-tone")
            .arg(&self.wav_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Failed to run paplay")?;

        guard.set_child(child);
        guard.wait_or_stop(&listener);
        Ok(())
    }

    #[cfg(test)]
    fn sock_path(&self) -> &Path {
        &self.sock_file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn safe_sink_name_validation() {
        assert!(is_safe_sink_name("bluez_output.B8_7B_D4_1D_FE_71.1"));
        assert!(!is_safe_sink_name("alsa_output.pci-0000"));
        assert!(!is_safe_sink_name("bluez_output.foo;rm -rf /"));
        assert!(!is_safe_sink_name(""));
    }

    #[test]
    fn stop_terminates_owned_child_via_socket_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("pixel-buds-find-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let finder = Arc::new(Finder::with_dir(dir.clone()));

        let f_bg = Arc::clone(&finder);
        let handle = thread::spawn(move || {
            f_bg.run_owned_child(|| {
                Command::new("sleep")
                    .arg("30")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .context("spawn sleep child")
            })
        });

        // Wait until control socket is bound
        for _ in 0..40 {
            if finder.sock_path().exists() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(finder.sock_path().exists(), "control socket should be bound");

        // Request stop via Finder::stop() -> owned child must terminate promptly
        finder.stop();
        handle.join().expect("thread join").expect("run_owned_child ok");

        assert!(!finder.sock_path().exists(), "socket should be cleaned up");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn socket_bind_failure_aborts_before_spawning_child() {
        // Point sock_file inside a non-existent directory so bind_control_socket() fails
        let bad_dir = std::env::temp_dir().join(format!(
            "pixel-buds-find-bad-{}/nested/missing",
            std::process::id()
        ));
        let finder = Finder {
            sock_file: bad_dir.join("pixel-buds-find.sock"),
            sink_file: bad_dir.join("pixel-buds-find.sink"),
            wav_file: bad_dir.join("pixel-buds-find.wav"),
            players_file: bad_dir.join("pixel-buds-find.players"),
        };

        let mut spawned = false;
        let res = finder.run_owned_child(|| {
            spawned = true;
            bail!("should not be called")
        });
        assert!(res.is_err(), "bind failure must return error");
        assert!(
            !spawned,
            "child spawn closure must not run when control socket bind fails"
        );
    }
}
