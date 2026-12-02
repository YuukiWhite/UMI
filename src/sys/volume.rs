use crate::state::AppEvent;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

/// Event-driven PipeWire/PulseAudio volume monitor (`pactl subscribe` + `wpctl get-volume`).
/// Consumes 0% idle CPU and emits `AppEvent::VolumeChanged` only when sink volume/mute changes.
pub async fn run_volume_watcher(tx: async_channel::Sender<AppEvent>) {
    let mut last_state = read_default_sink_volume().await;

    loop {
        let mut child = match Command::new("pactl")
            .arg("subscribe")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                tracing::warn!("Volume HUD watcher disabled (pactl unavailable: {err})");
                return;
            }
        };

        let Some(stdout) = child.stdout.take() else {
            return;
        };
        let mut lines = BufReader::new(stdout).lines();
        tracing::info!("Event-driven PipeWire/PulseAudio volume watcher active");

        while let Ok(Some(line)) = lines.next_line().await {
            // React only to sink/server changes (ignore sink-input stream churn)
            if !(line.contains("on sink #") || line.contains("on server #")) {
                continue;
            }
            if let Some(next) = read_default_sink_volume().await {
                if last_state != Some(next) {
                    last_state = Some(next);
                    let _ = tx
                        .send(AppEvent::VolumeChanged {
                            pct: next.0,
                            muted: next.1,
                        })
                        .await;
                }
            }
        }

        let _ = child.wait().await;
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
}

async fn read_default_sink_volume() -> Option<(u8, bool)> {
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_wpctl_volume(&text)
}

pub fn parse_wpctl_volume(output: &str) -> Option<(u8, bool)> {
    // Format: "Volume: 0.72" or "Volume: 0.72 [MUTED]" or "Volume: 1.00"
    let muted = output.contains("[MUTED]");
    let num_str = output
        .split_whitespace()
        .find(|tok| tok.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let val: f64 = num_str.parse().ok()?;
    let pct = (val * 100.0).round().clamp(0.0, 150.0) as u8;
    Some((pct, muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_volume_outputs() {
        assert_eq!(parse_wpctl_volume("Volume: 0.35\n"), Some((35, false)));
        assert_eq!(parse_wpctl_volume("Volume: 0.72 [MUTED]\n"), Some((72, true)));
        assert_eq!(parse_wpctl_volume("Volume: 1.00\n"), Some((100, false)));
        assert_eq!(parse_wpctl_volume("Volume: 0.00\n"), Some((0, false)));
    }
}
