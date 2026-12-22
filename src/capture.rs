//! Records the screen while CS2 plays a moment, with ffmpeg and nothing else.
//!
//! On Windows the default input is ffmpeg's `ddagrab`, which reads the
//! monitor through Desktop Duplication, the same way Windows' own screen
//! recorders do. CS2 should run in fullscreen windowed or windowed mode on
//! that monitor. Each view is written to its own `.mkv` file, which stays
//! playable even if the recording is cut short.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::record::Recorder;
use crate::tools::command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureSettings {
    /// Which monitor to record, 0 for the main one.
    pub monitor: u32,
    pub framerate: u32,
    /// ffmpeg input arguments that replace the screen grab, e.g.
    /// `["-f", "gdigrab", "-framerate", "60", "-i", "desktop"]` for older
    /// ffmpeg builds. Empty: `ddagrab` on the monitor above.
    pub input: Vec<String>,
    /// Video encoder arguments. The default is quick on the CPU so the game
    /// keeps its frame rate; the finished videos are encoded again anyway.
    pub encoder: Vec<String>,
    /// Seconds to let the recorder start before the demo plays.
    pub start_wait_s: f32,
    /// Seconds CS2 gets to load the demo after `playdemo` when it does not say
    /// over the console that the demo has loaded.
    pub load_wait_s: f32,
    /// Seconds CS2 gets after jumping to a tick, before recording.
    pub seek_wait_s: f32,
    /// What CS2 draws over the game while recording.
    pub hud: Hud,
}

/// What CS2 draws over the game in the clips.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hud {
    /// Only the crosshair and the kill feed, the usual look for clips.
    #[default]
    KillFeed,
    /// No HUD at all: no kill feed, no crosshair.
    Hidden,
    /// Everything, as when watching a demo.
    Full,
}

impl Hud {
    pub const ALL: [Hud; 3] = [Hud::KillFeed, Hud::Hidden, Hud::Full];

    pub fn label(self) -> &'static str {
        match self {
            Hud::KillFeed => "Kill feed only",
            Hud::Hidden => "Nothing",
            Hud::Full => "Full HUD",
        }
    }

    /// Console commands that set it up once the demo has loaded. Both
    /// hiding modes also turn off the spectator X-ray outlines.
    pub fn setup(self) -> Vec<String> {
        let lines: &[&str] = match self {
            Hud::KillFeed => &[
                "cl_drawhud 1",
                "cl_draw_only_deathnotices 1",
                "spec_show_xray 0",
            ],
            Hud::Hidden => &[
                "sv_cheats 1",
                "cl_draw_only_deathnotices 0",
                "cl_drawhud 0",
                "spec_show_xray 0",
            ],
            Hud::Full => &["cl_drawhud 1", "cl_draw_only_deathnotices 0"],
        };
        lines.iter().map(|l| l.to_string()).collect()
    }

    /// Put the HUD back, for a CS2 the player keeps using.
    pub fn restore() -> Vec<String> {
        [
            "cl_drawhud 1",
            "cl_draw_only_deathnotices 0",
            "spec_show_xray 1",
        ]
        .map(String::from)
        .to_vec()
    }

    /// The name used in settings files and `account.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Hud::KillFeed => "kill_feed",
            Hud::Hidden => "hidden",
            Hud::Full => "full",
        }
    }

    pub fn from_key(key: &str) -> Option<Hud> {
        Hud::ALL.into_iter().find(|h| h.key() == key.trim())
    }
}

impl Default for CaptureSettings {
    fn default() -> Self {
        CaptureSettings {
            monitor: 0,
            framerate: 60,
            input: Vec::new(),
            encoder: ["-c:v", "libx264", "-preset", "ultrafast", "-crf", "16"]
                .map(String::from)
                .to_vec(),
            start_wait_s: 0.7,
            load_wait_s: 60.0,
            seek_wait_s: 2.0,
            hud: Hud::default(),
        }
    }
}

impl CaptureSettings {
    /// Filter the default input needs, to check the ffmpeg build has it.
    pub fn needs_filter(&self) -> Option<&'static str> {
        self.input.is_empty().then_some("ddagrab")
    }

    /// The ffmpeg arguments that record to `out`.
    pub fn args(&self, out: &Path) -> Vec<String> {
        let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-nostats"]
            .map(String::from)
            .to_vec();
        if self.input.is_empty() {
            a.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!(
                    "ddagrab=output_idx={}:framerate={}:draw_mouse=0",
                    self.monitor, self.framerate
                ),
                "-vf".into(),
                "hwdownload,format=bgra".into(),
            ]);
        } else {
            a.extend(self.input.iter().cloned());
        }
        a.extend(self.encoder.iter().cloned());
        a.extend(["-pix_fmt".into(), "yuv420p".into()]);
        a.push(out.to_string_lossy().into_owned());
        a
    }
}

/// Records each view with an ffmpeg process of its own.
pub struct FfmpegRecorder {
    ffmpeg: PathBuf,
    settings: CaptureSettings,
    dir: PathBuf,
    real_time: bool,
    running: Option<(Child, PathBuf)>,
}

impl FfmpegRecorder {
    /// Recordings go to `dir`. `real_time` false skips the start wait (tests).
    pub fn new(ffmpeg: PathBuf, settings: CaptureSettings, dir: PathBuf, real_time: bool) -> Self {
        FfmpegRecorder {
            ffmpeg,
            settings,
            dir,
            real_time,
            running: None,
        }
    }
}

fn stderr_of(child: &mut Child) -> String {
    let mut s = String::new();
    if let Some(e) = child.stderr.as_mut() {
        let _ = e.take(4096).read_to_string(&mut s);
    }
    s.trim().to_string()
}

impl Recorder for FfmpegRecorder {
    fn start(&mut self, file: &str) -> Result<()> {
        if self.running.is_some() {
            self.stop()?;
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let stem = Path::new(file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_string());
        let out = self.dir.join(format!("{stem}.mkv"));
        let mut child = command(&self.ffmpeg)
            .args(self.settings.args(&out))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", self.ffmpeg.display()))?;
        if self.real_time {
            sleep(Duration::from_secs_f32(self.settings.start_wait_s));
        }
        if let Some(status) = child.try_wait()? {
            let err = stderr_of(&mut child);
            bail!("the screen recorder stopped at once ({status}): {err}");
        }
        self.running = Some((child, out));
        Ok(())
    }

    fn stop(&mut self) -> Result<Option<PathBuf>> {
        let Some((mut child, out)) = self.running.take() else {
            return Ok(None);
        };
        // `q` asks ffmpeg to finish the file properly.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = child.try_wait()? {
                if !out.is_file() {
                    let err = stderr_of(&mut child);
                    bail!("the screen recorder wrote nothing ({status}): {err}");
                }
                return Ok(Some(out));
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!(
                    "the screen recorder did not stop; {} may be cut short",
                    out.display()
                );
            }
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for FfmpegRecorder {
    fn drop(&mut self) {
        if let Some((mut child, _)) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_grabs_the_monitor_with_ddagrab() {
        let s = CaptureSettings {
            monitor: 1,
            ..Default::default()
        };
        let a = s.args(Path::new("x.mkv"));
        assert!(
            a.iter()
                .any(|x| x == "ddagrab=output_idx=1:framerate=60:draw_mouse=0")
        );
        assert_eq!(a.last().unwrap(), "x.mkv");
        assert_eq!(s.needs_filter(), Some("ddagrab"));
    }

    /// Records a test pattern instead of the screen, with the real ffmpeg.
    #[test]
    fn records_and_stops_with_ffmpeg() {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("ffmpeg not found, skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = CaptureSettings {
            input: ["-re", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        assert_eq!(s.needs_filter(), None);
        let mut r = FfmpegRecorder::new("ffmpeg".into(), s, dir.path().to_path_buf(), true);
        r.start("01_r1_a_killer_a.mp4").unwrap();
        sleep(Duration::from_millis(1200));
        let out = r.stop().unwrap().unwrap();
        assert!(out.ends_with("01_r1_a_killer_a.mkv"));
        let probe = crate::tools::command("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(&out)
            .output()
            .unwrap();
        let secs: f32 = String::from_utf8_lossy(&probe.stdout)
            .trim()
            .parse()
            .unwrap();
        assert!(secs > 0.5, "{secs}");
        assert_eq!(r.stop().unwrap(), None);
    }

    #[test]
    fn says_why_when_ffmpeg_fails_at_once() {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = CaptureSettings {
            input: ["-f", "lavfi", "-i", "nosuchfilter"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        let mut r = FfmpegRecorder::new("ffmpeg".into(), s, dir.path().to_path_buf(), true);
        let err = r.start("a.mp4").unwrap_err().to_string();
        assert!(err.contains("stopped at once"), "{err}");
    }
}
