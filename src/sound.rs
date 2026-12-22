//! Records the sound CS2 makes while a clip is filmed.
//!
//! ffmpeg has no input for the sound of one program on Windows, so the app
//! asks Windows itself: WASAPI process loopback (Windows 10 2004 and later)
//! hands over what one process plays. Discord, music and everything else on
//! the PC stay out of the clip. Nothing is added to CS2 for this.
//!
//! Every packet of sound comes with the time it was played. [`Track`] puts it
//! at that place on a timeline of real time, and [`crate::capture`] cuts the
//! timeline where the picture starts.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;

/// Samples per second.
pub const RATE: u32 = 48_000;
/// Left and right.
pub const CHANNELS: usize = 2;

/// Records sound between `start` and `stop`.
pub trait Sound {
    fn start(&mut self) -> Result<()>;
    fn stop(&mut self) -> Result<Track>;
}

/// Sound on a timeline that starts at a known moment.
#[derive(Debug, Clone, Default)]
pub struct Track {
    /// When the first sample was played, since the Unix epoch.
    zero: Duration,
    /// Left, right, left, right.
    samples: Vec<i16>,
    /// Why it ended before it was stopped, if it did.
    pub broke: Option<String>,
}

pub(crate) fn unix_now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

impl Track {
    pub fn new(zero: Duration) -> Track {
        Track {
            zero,
            ..Track::default()
        }
    }

    fn frames(&self) -> usize {
        self.samples.len() / CHANNELS
    }

    /// Add sound that was played `at` seconds after the start. Times jitter,
    /// so sound within `slack` seconds of the end so far just goes on from
    /// there. A longer hole is a time CS2 played nothing and becomes silence;
    /// sound that would land on top of earlier sound loses the overlap.
    pub fn put(&mut self, at: f64, slack: f64, data: &[i16]) {
        let end = self.frames() as f64 / f64::from(RATE);
        let mut data = &data[..data.len() - data.len() % CHANNELS];
        let off = ((at - end).abs() * f64::from(RATE)).round() as usize * CHANNELS;
        if at > end + slack {
            self.samples.resize(self.samples.len() + off, 0);
        } else if at < end - slack {
            data = &data[off.min(data.len())..];
        }
        self.samples.extend_from_slice(data);
    }

    /// Its length and its loudest moment, for the log.
    pub fn describe(&self) -> String {
        let loudest = self.samples.iter().map(|s| s.unsigned_abs()).max();
        format!(
            "sound: {:.1} s, loudest {:.0}%",
            self.frames() as f32 / RATE as f32,
            f32::from(loudest.unwrap_or(0)) / 327.68
        )
    }

    /// Whether there is nothing to hear in it.
    pub fn is_silent(&self) -> bool {
        self.samples.iter().all(|s| s.unsigned_abs() < 4)
    }

    /// A WAV file of the sound from `start` (since the Unix epoch) on, with
    /// silence first when the track starts later than that.
    pub fn wav_from(&self, start: Duration) -> Vec<u8> {
        let skip = start.as_secs_f64() - self.zero.as_secs_f64();
        let frames = (skip.abs() * f64::from(RATE)).round() as usize;
        let (pad, from) = if skip < 0.0 {
            (frames * CHANNELS, 0)
        } else {
            (0, (frames * CHANNELS).min(self.samples.len()))
        };
        let sound = &self.samples[from..];
        let bytes = ((pad + sound.len()) * 2) as u32;
        let align = (CHANNELS * 2) as u16;
        let mut w = Vec::with_capacity(44 + bytes as usize);
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + bytes).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&(CHANNELS as u16).to_le_bytes());
        w.extend_from_slice(&RATE.to_le_bytes());
        w.extend_from_slice(&(RATE * u32::from(align)).to_le_bytes());
        w.extend_from_slice(&align.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&bytes.to_le_bytes());
        w.resize(w.len() + pad * 2, 0);
        for s in sound {
            w.extend_from_slice(&s.to_le_bytes());
        }
        w
    }
}

#[cfg(windows)]
pub use windows::ProcessSound;

#[cfg(windows)]
mod windows {
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use anyhow::{Result, anyhow, bail};
    use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };

    use super::{CHANNELS, RATE, Sound, Track, unix_now};

    /// How long Windows gets to open the sound of a process, or to close it.
    const OPEN_WAIT: Duration = Duration::from_secs(3);

    /// What one process and the processes it started play.
    pub struct ProcessSound {
        pid: u32,
        running: Option<(Arc<AtomicBool>, JoinHandle<Result<Track>>)>,
    }

    impl ProcessSound {
        pub fn new(pid: u32) -> ProcessSound {
            ProcessSound { pid, running: None }
        }
    }

    impl Sound for ProcessSound {
        fn start(&mut self) -> Result<()> {
            let _ = self.stop();
            let (pid, done) = (self.pid, Arc::new(AtomicBool::new(false)));
            let (ready, opened) = channel();
            let seen = done.clone();
            let thread = std::thread::spawn(move || listen(pid, &seen, &ready));
            match opened.recv_timeout(OPEN_WAIT) {
                Ok(()) => {
                    self.running = Some((done, thread));
                    Ok(())
                }
                Err(_) => {
                    done.store(true, Ordering::Relaxed);
                    if thread.is_finished() {
                        return finish(thread).map(|_| ());
                    }
                    bail!("Windows did not open the sound of CS2 in time")
                }
            }
        }

        fn stop(&mut self) -> Result<Track> {
            let Some((done, thread)) = self.running.take() else {
                return Ok(Track::default());
            };
            done.store(true, Ordering::Relaxed);
            // The thread looks every 50 ms. When Windows keeps it, go on
            // without its sound instead of waiting for good.
            let end = Instant::now() + OPEN_WAIT;
            while !thread.is_finished() {
                if Instant::now() >= end {
                    bail!("Windows did not close the sound of CS2 in time");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            finish(thread)
        }
    }

    impl Drop for ProcessSound {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }

    fn finish(thread: JoinHandle<Result<Track>>) -> Result<Track> {
        thread
            .join()
            .unwrap_or_else(|_| Err(anyhow!("the sound recorder crashed")))
    }

    /// The clock Windows stamps sound with, in seconds.
    fn sound_clock() -> f64 {
        let (mut now, mut rate) = (0i64, 1i64);
        // SAFETY: both calls only write to the integer they are given.
        unsafe {
            QueryPerformanceCounter(&mut now);
            QueryPerformanceFrequency(&mut rate);
        }
        now as f64 / rate.max(1) as f64
    }

    /// Collect sound until `done`. Says `ready` once Windows has opened it.
    fn listen(pid: u32, done: &AtomicBool, ready: &Sender<()>) -> Result<Track> {
        wasapi::initialize_mta().ok()?;
        let format = WaveFormat::new(16, 16, SampleType::Int, RATE as usize, CHANNELS, None);
        let mut client = AudioClient::new_application_loopback_client(pid, true)?;
        client.initialize_client(
            &format,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            },
            None,
        )?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        client.start_stream()?;
        let (clock, mut track) = (sound_clock(), Track::new(unix_now()));
        let _ = ready.send(());
        let mut bytes = VecDeque::new();
        let mut collect = |track: &mut Track| -> Result<()> {
            while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
                let info = capture.read_from_device_to_deque(&mut bytes)?;
                let sound: Vec<i16> = bytes
                    .make_contiguous()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b))
                    .collect();
                bytes.clear();
                let now = sound_clock();
                let len = (sound.len() / CHANNELS) as f64 / f64::from(RATE);
                // Some Windows versions leave the stamp of a process at zero.
                // Then the sound ended about now, give or take a late thread.
                let stamp = info.timestamp as f64 / 1e7;
                let (at, slack) = if (now - 2.0..now + 0.1).contains(&stamp) {
                    (stamp, 0.02)
                } else {
                    (now - len, 0.1)
                };
                track.put(at - clock, slack, &sound);
            }
            Ok(())
        };
        while !done.load(Ordering::Relaxed) {
            // No event comes while CS2 plays nothing, so do not wait long.
            let _ = event.wait_for_event(50);
            if let Err(e) = collect(&mut track) {
                // CS2 is gone, or Windows took the sound away. What came
                // before that still belongs to the clip.
                track.broke = Some(format!("{e:#}"));
                break;
            }
        }
        let _ = client.stop_stream();
        Ok(track)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: usize = RATE as usize / 1000 * CHANNELS;

    #[test]
    fn packets_join_up_and_holes_become_silence() {
        let mut t = Track::new(Duration::from_secs(100));
        t.put(0.0, 0.02, &vec![5; 10 * MS]);
        // 3 ms late is jitter, not a hole.
        t.put(0.013, 0.02, &vec![6; 10 * MS]);
        assert_eq!(t.samples.len(), 20 * MS);
        t.put(0.1, 0.02, &vec![7; 10 * MS]);
        assert_eq!(t.samples.len(), 110 * MS);
        assert_eq!(t.samples[50 * MS], 0);
        assert_eq!(t.samples[100 * MS], 7);
        // Half of this one is on top of the last.
        t.put(0.08, 0.02, &vec![8; 60 * MS]);
        assert_eq!(t.samples.len(), 140 * MS);
        assert_eq!(t.samples[109 * MS], 7);
        assert_eq!(t.samples[110 * MS], 8);
    }

    #[test]
    fn sound_from_before_the_start_is_dropped() {
        let mut t = Track::new(Duration::from_secs(100));
        t.put(-0.05, 0.02, &vec![9; 60 * MS]);
        assert_eq!(t.samples.len(), 10 * MS);
    }

    #[test]
    fn the_wav_starts_with_the_picture() {
        let mut t = Track::new(Duration::from_secs(100));
        t.put(0.0, 0.02, &vec![1; 100 * MS]);
        t.put(0.1, 0.02, &vec![200; 100 * MS]);
        let samples = |w: Vec<u8>| -> Vec<i16> {
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(
                u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize,
                w.len() - 44
            );
            w[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect()
        };
        let late = samples(t.wav_from(Duration::from_millis(100_100)));
        assert_eq!((late.len(), late[0]), (100 * MS, 200));
        let early = samples(t.wav_from(Duration::from_millis(99_950)));
        assert_eq!(early.len(), 250 * MS);
        assert_eq!((early[0], early[50 * MS]), (0, 1));
        assert!(samples(t.wav_from(Duration::from_secs(200))).is_empty());
        assert!(!t.is_silent());
        assert!(Track::default().is_silent());
    }
}
