//! Driving CS2 to record clips. Draft: sends console commands over CS2's
//! network console. Start CS2 with the launch option `-netconport 2121`
//! (TODO: confirm CS2 still honours this) and run `cs2clip record`.
//!
//! OBS control (obs-websocket) is not written yet; for now the tool tells
//! you when to start and stop recording, or you bind OBS hotkeys.

use std::io::Write;
use std::net::TcpStream;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};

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
        let stream = TcpStream::connect(addr)
            .with_context(|| format!("connecting to CS2 console at {addr}"))?;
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

pub struct RecordOptions {
    /// Seconds to wait after `playdemo` for the map to load.
    pub load_wait_s: f32,
    /// Seconds to wait after jumping to a tick before playing.
    pub seek_wait_s: f32,
    /// Only record these clip ranks (empty = all).
    pub ranks: Vec<usize>,
    /// Whether to actually sleep between steps (false for dry runs).
    pub real_time: bool,
}

/// Walk the plan and send console commands for each POV.
pub fn run(plan: &RecordingPlan, console: &mut dyn Console, opts: &RecordOptions) -> Result<()> {
    let wait = |s: f32| {
        if opts.real_time && s > 0.0 {
            sleep(Duration::from_secs_f32(s));
        }
    };
    for line in &plan.load_console {
        console.send(line)?;
    }
    wait(opts.load_wait_s);
    for clip in plan
        .clips
        .iter()
        .filter(|c| opts.ranks.is_empty() || opts.ranks.contains(&c.rank))
    {
        println!(
            "# clip {} ({}), score {}",
            clip.id, clip.summary, clip.score
        );
        for pov in &clip.povs {
            let (play_at, after) = split_console(&pov.console);
            for line in play_at {
                console.send(line)?;
            }
            wait(opts.seek_wait_s);
            println!("# START recording -> {}", pov.file);
            for line in after.iter().take(1) {
                console.send(line)?;
            }
            wait(pov.seconds);
            for line in after.iter().skip(1) {
                console.send(line)?;
            }
            println!("# STOP recording ({:.1} s)", pov.seconds);
        }
    }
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
}
