//! Driving CS2 and OBS to record clips. Console commands go over CS2's
//! network console: start CS2 with the launch option `-netconport 2121` and
//! run `cs2clip record`. OBS starts and stops through obs-websocket; without
//! it the tool prints when to press your own record hotkey.

use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::config::Settings;
use crate::finish::{Recorded, RecordedClip, RecordedPov, finish_all};
use crate::obs::Obs;
use crate::plan::RecordingPlan;

pub trait Console {
    fn send(&mut self, line: &str) -> Result<()>;
}

/// Prints commands instead of sending them.
pub struct DryRun;

impl Console for DryRun {
    fn send(&mut self, line: &str) -> Result<()> {
        println!("> {line}");
        Ok(())
    }
}

/// CS2 network console (`-netconport`), plain text lines over TCP.
pub struct Netcon {
    stream: TcpStream,
}

impl Netcon {
    pub fn connect(addr: &str) -> Result<Netcon> {
        let stream = TcpStream::connect(addr).map_err(|_| {
            anyhow::anyhow!(
                "CS2 is not answering at {addr}. In Steam, open Counter-Strike 2 > \
                 Properties and add -netconport 2121 to the launch options, then start CS2."
            )
        })?;
        Ok(Netcon { stream })
    }
}

impl Console for Netcon {
    fn send(&mut self, line: &str) -> Result<()> {
        self.stream.write_all(line.as_bytes())?;
        self.stream.write_all(b"\n")?;
        self.stream.flush()?;
        Ok(())
    }
}

/// Starts and stops the video recording around each POV.
pub trait Recorder {
    fn start(&mut self, file: &str) -> Result<()>;
    /// Stop, and say where the recording went when the recorder knows.
    fn stop(&mut self) -> Result<Option<PathBuf>>;
}

/// No recorder: tells you when to press your own record hotkey.
pub struct Manual;

impl Recorder for Manual {
    fn start(&mut self, file: &str) -> Result<()> {
        println!("# START recording -> {file}");
        Ok(())
    }
    fn stop(&mut self) -> Result<Option<PathBuf>> {
        println!("# STOP recording");
        Ok(None)
    }
}

/// OBS through obs-websocket.
pub struct ObsRecorder(pub Obs);

impl Recorder for ObsRecorder {
    fn start(&mut self, file: &str) -> Result<()> {
        let _ = file;
        self.0.start_record()
    }
    fn stop(&mut self) -> Result<Option<PathBuf>> {
        self.0.stop_record().map(Some)
    }
}

pub struct RecordOptions {
    /// Seconds to wait after `playdemo` for the map to load.
    pub load_wait_s: f32,
    /// Seconds to wait after jumping to a tick before playing.
    pub seek_wait_s: f32,
    /// Only record these clip ranks (empty = all).
    pub ranks: Vec<usize>,
    /// Whether to actually sleep between steps (false for dry runs).
    pub real_time: bool,
    /// Move each recording here under the plan's file name.
    pub out_dir: Option<PathBuf>,
}

/// Walk the plan: send console commands for each POV and record it. Returns
/// what was recorded, ready for [`crate::finish`].
pub fn run(
    plan: &RecordingPlan,
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<RecordedClip>> {
    let wait = |s: f32| {
        if opts.real_time && s > 0.0 {
            sleep(Duration::from_secs_f32(s));
        }
    };
    for line in &plan.load_console {
        console.send(line)?;
    }
    wait(opts.load_wait_s);
    let mut done = Vec::new();
    for clip in plan
        .clips
        .iter()
        .filter(|c| opts.ranks.is_empty() || opts.ranks.contains(&c.rank))
    {
        log(&format!(
            "# clip {} ({}), score {}",
            clip.id, clip.summary, clip.score
        ));
        let mut povs = Vec::new();
        for pov in &clip.povs {
            let (play_at, after) = split_console(&pov.console);
            for line in play_at {
                console.send(line)?;
            }
            wait(opts.seek_wait_s);
            log(&format!("recording {} ({:.1} s)", pov.file, pov.seconds));
            recorder.start(&pov.file)?;
            for line in after.iter().take(1) {
                console.send(line)?;
            }
            wait(pov.seconds);
            for line in after.iter().skip(1) {
                console.send(line)?;
            }
            let raw = recorder.stop()?;
            let file = match (raw, &opts.out_dir) {
                (Some(raw), Some(dir)) => {
                    if opts.real_time {
                        wait_until_written(&raw);
                    }
                    let name = named_like(&pov.file, &raw);
                    move_file(&raw, &dir.join(&name))?;
                    name
                }
                (Some(raw), None) => raw.to_string_lossy().into_owned(),
                (None, _) => pov.file.clone(),
            };
            povs.push(RecordedPov {
                role: pov.role,
                name: pov.name.clone(),
                file,
                goto_tick: pov.goto_tick,
                has_audio: false,
            });
        }
        done.push(RecordedClip {
            id: clip.id.clone(),
            score: clip.score,
            attacker: clip.attacker.clone(),
            title: if clip.title.is_empty() {
                clip.summary.clone()
            } else {
                clip.title.clone()
            },
            tick_rate: plan.tick_rate,
            povs,
        });
    }
    Ok(done)
}

/// Record with OBS and make the finished videos: what the app's Record
/// buttons run. `plans` share one output folder; `montage` joins them.
#[allow(clippy::too_many_arguments)]
pub fn record_and_finish(
    plans: &[RecordingPlan],
    montage: bool,
    out: &Path,
    cs2_console: &str,
    obs_address: &str,
    obs_password: &str,
    settings: &Settings,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<PathBuf>> {
    let mut obs = Obs::connect(obs_address, Some(obs_password))?;
    log(&format!("connected to OBS {}", obs.version()?));
    let mut con = Netcon::connect(cs2_console)?;
    let opts = RecordOptions {
        load_wait_s: 20.0,
        seek_wait_s: 2.0,
        ranks: Vec::new(),
        real_time: true,
        out_dir: Some(out.to_path_buf()),
    };
    let mut rec = ObsRecorder(obs);
    let mut clips = Vec::new();
    for p in plans {
        clips.extend(run(p, &mut con, &mut rec, &opts, log)?);
    }
    Recorded { clips, montage }.save(out)?;
    finish_all(out, &settings.finish, log)
}

/// The plan's file name with the extension OBS used (mkv, mp4, mov...).
fn named_like(planned: &str, raw: &Path) -> String {
    let stem = Path::new(planned)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| planned.to_string());
    match raw.extension() {
        Some(ext) => format!("{stem}.{}", ext.to_string_lossy()),
        None => stem,
    }
}

/// OBS can answer before the file is closed. Wait until its size stops
/// changing, for up to ten seconds.
fn wait_until_written(path: &Path) {
    let size = || std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut last = size();
    for _ in 0..20 {
        sleep(Duration::from_millis(500));
        let now = size();
        if now > 0 && now == last {
            return;
        }
        last = now;
    }
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Another drive: copy, then remove.
    std::fs::copy(from, to)
        .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// Split a POV's command list at the play command (`demo_resume`).
fn split_console(lines: &[String]) -> (&[String], &[String]) {
    let idx = lines
        .iter()
        .position(|l| l.trim_start().starts_with("demo_resume"))
        .unwrap_or(lines.len());
    lines.split_at(idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_at_resume() {
        let l: Vec<String> = ["demo_pause", "demo_gototick 5", "demo_resume", "demo_pause"]
            .map(String::from)
            .to_vec();
        let (a, b) = split_console(&l);
        assert_eq!(a.len(), 2);
        assert_eq!(b[0], "demo_resume");
    }

    #[test]
    fn keeps_obs_extension() {
        assert_eq!(
            named_like(
                "01_r3_a_killer_a.mp4",
                Path::new("/v/2026-12-21 20-01-02.mkv")
            ),
            "01_r3_a_killer_a.mkv"
        );
    }

    struct Log(Vec<String>);
    impl Console for Log {
        fn send(&mut self, line: &str) -> Result<()> {
            self.0.push(line.to_string());
            Ok(())
        }
    }

    #[test]
    fn records_each_pov_with_obs_and_names_the_files() {
        use crate::detect::PovRole;
        use crate::plan::{ClipPlan, PovRecording};
        let raw = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let fake = crate::obs::fake::start(None, raw.path().to_path_buf());
        let pov = |role, name: &str, tick| PovRecording {
            file: format!("01_r2_ann_500_{name}.mp4"),
            role,
            name: name.into(),
            steamid: 1,
            goto_tick: tick,
            start_tick: tick + 64,
            end_tick: tick + 320,
            seconds: 0.1,
            console: vec![
                "demo_pause".into(),
                format!("demo_gototick {tick}"),
                "demo_resume".into(),
                "demo_pause".into(),
            ],
        };
        let plan = RecordingPlan {
            demo: "C:/demos/a.dem".into(),
            map: "de_mirage".into(),
            tick_rate: 64.0,
            load_console: vec!["playdemo a".into()],
            clips: vec![ClipPlan {
                id: "01_r2_ann_500".into(),
                rank: 1,
                score: 91.0,
                round: Some(2),
                attacker: "ann".into(),
                kinds: vec![],
                title: "3K · peek".into(),
                summary: "ann: 3K · peek".into(),
                povs: vec![
                    pov(PovRole::Killer, "ann", 400),
                    pov(PovRole::Victim, "ben", 460),
                ],
                ffmpeg_side_by_side: None,
                ffmpeg_sequence: String::new(),
            }],
        };
        let mut con = Log(Vec::new());
        let mut rec = ObsRecorder(Obs::connect(&fake.addr, None).unwrap());
        let opts = RecordOptions {
            load_wait_s: 0.0,
            seek_wait_s: 0.0,
            ranks: vec![],
            real_time: false,
            out_dir: Some(out.path().to_path_buf()),
        };
        let clips = run(&plan, &mut con, &mut rec, &opts, &mut |_| {}).unwrap();
        assert_eq!(clips.len(), 1);
        let files: Vec<&str> = clips[0].povs.iter().map(|p| p.file.as_str()).collect();
        assert_eq!(files, ["01_r2_ann_500_ann.mkv", "01_r2_ann_500_ben.mkv"]);
        for f in files {
            assert!(out.path().join(f).exists());
        }
        assert_eq!(clips[0].title, "3K · peek");
        assert_eq!(clips[0].povs[1].goto_tick, 460);
        assert_eq!(
            *fake.log.lock().unwrap(),
            ["StartRecord", "StopRecord", "StartRecord", "StopRecord"]
        );
        assert_eq!(con.0[0], "playdemo a");
        assert_eq!(con.0.iter().filter(|l| *l == "demo_resume").count(), 2);
    }
}
