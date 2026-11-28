mod daemon;
mod find;
mod lock;
mod media;
mod pbp;
mod types;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use daemon::{Daemon, DaemonRequest};
use find::Finder;
use types::{AncLoopInfo, EqInfo, GestureControlInfo};

#[derive(Parser)]
#[command(name = "pixel-buds")]
#[command(author = "techmandan")]
#[command(version = env!("CARGO_PKG_VERSION"))]
#[command(about = "Native Rust status bridge and controller for Google Pixel Buds Pro 2 on Omarchy")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the background status synchronization daemon
    Daemon,
    /// Run the background status synchronization daemon (alias)
    Run,
    /// Poll device status once and output JSON
    Poll,
    /// Set ANC mode or boolean feature settings
    Set {
        /// "anc" or a setting name (speech_detection, ohd, multipoint, gestures, volume_eq, volume_exposure_notifications, mono, auto_ota)
        target: String,
        /// value to set (active/aware/adaptive/off or true/false)
        value: String,
    },
    /// Cycle ANC mode across the enabled Noise Control cycle
    CycleAnc,
    /// Set 5-band Equalizer values (-6.0 to +6.0 dB)
    SetEq {
        #[arg(allow_hyphen_values = true)]
        low_bass: f32,
        #[arg(allow_hyphen_values = true)]
        bass: f32,
        #[arg(allow_hyphen_values = true)]
        mid: f32,
        #[arg(allow_hyphen_values = true)]
        treble: f32,
        #[arg(allow_hyphen_values = true)]
        upper_treble: f32,
    },
    /// Set Left/Right audio balance (-100 left to +100 right)
    SetBalance {
        #[arg(allow_hyphen_values = true)]
        value: i32,
    },
    /// Set Touch & Hold action for left and right earbuds (anc or assistant)
    SetGestureControl {
        left: String,
        right: String,
    },
    /// Set which Noise Control modes are included in the touch & hold cycle (at least 2 true)
    SetAncLoop {
        active: String,
        aware: String,
        adaptive: String,
        off: String,
    },
    /// Play locating chime on earbuds (left, right, both, or stop)
    Find {
        #[arg(default_value = "both")]
        side: String,
    },
    /// Stop locating chime and restore audio playback
    StopFind,
}

fn parse_bool(s: &str) -> bool {
    matches!(s.trim().to_lowercase().as_str(), "true" | "1" | "yes" | "on")
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let daemon = Daemon::new();

    match cli.command {
        None | Some(Commands::Daemon) | Some(Commands::Run) => {
            daemon.run_loop()?;
        }
        Some(Commands::Poll) => {
            let status = daemon.poll_once()?;
            println!("{}", serde_json::to_string_pretty(&status)?);
        }
        Some(Commands::Set { target, value }) => {
            let target_lower = target.to_lowercase();
            if target_lower == "anc" {
                match daemon.send_request(&DaemonRequest::SetAnc { value: value.clone() }) {
                    Ok(resp) if resp.ok => {
                        println!("ANC set to {}", value);
                    }
                    Ok(resp) => {
                        bail!(
                            "{}",
                            resp.error
                                .unwrap_or_else(|| "Failed to set ANC".to_string())
                        );
                    }
                    Err(_) => {
                        daemon.client().set_anc(&value)?;
                        if let Some(mut curr) = daemon.read_status_file() {
                            curr.noise_mode = value.to_lowercase();
                            let _ = daemon.write_status(&curr);
                        }
                        println!("ANC set to {}", value);
                    }
                }
            } else {
                let val_bool = parse_bool(&value);
                match daemon.send_request(&DaemonRequest::SetSetting {
                    key: target.clone(),
                    value: val_bool,
                }) {
                    Ok(resp) if resp.ok => {
                        println!("Set {} to {}", target, val_bool);
                    }
                    Ok(resp) => {
                        bail!(
                            "{}",
                            resp.error
                                .unwrap_or_else(|| format!("Failed to set {}", target))
                        );
                    }
                    Err(_) => {
                        daemon.client().set_setting(&target, val_bool)?;
                        if let Some(mut curr) = daemon.read_status_file() {
                            match target.replace('-', "_").as_str() {
                                "speech_detection" => curr.settings.speech_detection = val_bool,
                                "ohd" => curr.settings.ohd = val_bool,
                                "multipoint" => curr.settings.multipoint = val_bool,
                                "gestures" => curr.settings.gestures = val_bool,
                                "volume_eq" => curr.settings.volume_eq = val_bool,
                                "volume_exposure_notifications" => {
                                    curr.settings.volume_exposure_notifications = val_bool
                                }
                                "mono" | "sum_to_mono" => curr.settings.mono = val_bool,
                                "auto_ota" => curr.settings.auto_ota = val_bool,
                                _ => {}
                            }
                            let _ = daemon.write_status(&curr);
                        }
                        println!("Set {} to {}", target, val_bool);
                    }
                }
            }
        }
        Some(Commands::CycleAnc) => match daemon.send_request(&DaemonRequest::CycleAnc) {
            Ok(resp) if resp.ok => {
                let new_mode = resp.mode.unwrap_or_else(|| "active".to_string());
                println!("ANC cycled to {}", new_mode);
            }
            Ok(resp) => {
                bail!(
                    "{}",
                    resp.error
                        .unwrap_or_else(|| "Failed to cycle ANC".to_string())
                );
            }
            Err(_) => {
                let new_mode = daemon.client().cycle_anc()?;
                if let Some(mut curr) = daemon.read_status_file() {
                    curr.noise_mode = new_mode.clone();
                    let _ = daemon.write_status(&curr);
                }
                println!("ANC cycled to {}", new_mode);
            }
        },
        Some(Commands::SetEq {
            low_bass,
            bass,
            mid,
            treble,
            upper_treble,
        }) => {
            match daemon.send_request(&DaemonRequest::SetEq {
                low_bass,
                bass,
                mid,
                treble,
                upper_treble,
            }) {
                Ok(resp) if resp.ok => {
                    println!(
                        "EQ set to [{:.1}, {:.1}, {:.1}, {:.1}, {:.1}]",
                        low_bass, bass, mid, treble, upper_treble
                    );
                }
                Ok(resp) => {
                    bail!(
                        "{}",
                        resp.error
                            .unwrap_or_else(|| "Failed to set EQ".to_string())
                    );
                }
                Err(_) => {
                    daemon
                        .client()
                        .set_eq(low_bass, bass, mid, treble, upper_treble)?;
                    if let Some(mut curr) = daemon.read_status_file() {
                        curr.settings.eq = EqInfo {
                            low_bass: low_bass.clamp(-6.0, 6.0),
                            bass: bass.clamp(-6.0, 6.0),
                            mid: mid.clamp(-6.0, 6.0),
                            treble: treble.clamp(-6.0, 6.0),
                            upper_treble: upper_treble.clamp(-6.0, 6.0),
                        };
                        let _ = daemon.write_status(&curr);
                    }
                    println!(
                        "EQ set to [{:.1}, {:.1}, {:.1}, {:.1}, {:.1}]",
                        low_bass, bass, mid, treble, upper_treble
                    );
                }
            }
        }
        Some(Commands::SetBalance { value }) => {
            match daemon.send_request(&DaemonRequest::SetBalance { value }) {
                Ok(resp) if resp.ok => {
                    println!("Balance set to {}", value.clamp(-100, 100));
                }
                Ok(resp) => {
                    bail!(
                        "{}",
                        resp.error
                            .unwrap_or_else(|| "Failed to set balance".to_string())
                    );
                }
                Err(_) => {
                    daemon.client().set_balance(value)?;
                    if let Some(mut curr) = daemon.read_status_file() {
                        curr.settings.balance = value.clamp(-100, 100);
                        let _ = daemon.write_status(&curr);
                    }
                    println!("Balance set to {}", value.clamp(-100, 100));
                }
            }
        }
        Some(Commands::SetGestureControl { left, right }) => {
            match daemon.send_request(&DaemonRequest::SetGestureControl {
                left: left.clone(),
                right: right.clone(),
            }) {
                Ok(resp) if resp.ok => {
                    println!("Gesture control set to left={}, right={}", left, right);
                }
                Ok(resp) => {
                    bail!(
                        "{}",
                        resp.error
                            .unwrap_or_else(|| "Failed to set gesture control".to_string())
                    );
                }
                Err(_) => {
                    daemon.client().set_gesture_control(&left, &right)?;
                    if let Some(mut curr) = daemon.read_status_file() {
                        curr.settings.gesture_control = GestureControlInfo {
                            left: left.to_lowercase(),
                            right: right.to_lowercase(),
                        };
                        let _ = daemon.write_status(&curr);
                    }
                    println!("Gesture control set to left={}, right={}", left, right);
                }
            }
        }
        Some(Commands::SetAncLoop {
            active,
            aware,
            adaptive,
            off,
        }) => {
            let active_b = parse_bool(&active);
            let aware_b = parse_bool(&aware);
            let adaptive_b = parse_bool(&adaptive);
            let off_b = parse_bool(&off);
            match daemon.send_request(&DaemonRequest::SetAncLoop {
                active: active_b,
                aware: aware_b,
                adaptive: adaptive_b,
                off: off_b,
            }) {
                Ok(resp) if resp.ok => {
                    println!(
                        "ANC cycle set to active={}, aware={}, adaptive={}, off={}",
                        active_b, aware_b, adaptive_b, off_b
                    );
                }
                Ok(resp) => {
                    bail!(
                        "{}",
                        resp.error
                            .unwrap_or_else(|| "Failed to set ANC cycle".to_string())
                    );
                }
                Err(_) => {
                    daemon
                        .client()
                        .set_anc_loop(active_b, aware_b, adaptive_b, off_b)?;
                    if let Some(mut curr) = daemon.read_status_file() {
                        curr.settings.anc_loop = AncLoopInfo {
                            active: active_b,
                            aware: aware_b,
                            adaptive: adaptive_b,
                            off: off_b,
                        };
                        let _ = daemon.write_status(&curr);
                    }
                    println!(
                        "ANC cycle set to active={}, aware={}, adaptive={}, off={}",
                        active_b, aware_b, adaptive_b, off_b
                    );
                }
            }
        }
        Some(Commands::Find { side }) => {
            let finder = Finder::new();
            if side.to_lowercase() == "stop" {
                finder.stop();
                println!("Finder tone stopped");
            } else {
                finder.start(&side)?;
            }
        }
        Some(Commands::StopFind) => {
            let finder = Finder::new();
            finder.stop();
            println!("Finder tone stopped");
        }
    }

    Ok(())
}
