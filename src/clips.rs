//! The videos the app has made: what the My clips page lists.
//!
//! Each recording run writes its views, its finished videos and a
//! `recorded.json` (see [`crate::finish::Recorded`]) to one folder under the
//! videos folder. This module finds those folders, ties each finished video to
//! its moment, makes small preview frames and deletes clips.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};

use crate::finish::{Format, RECORDED_FILE, Recorded, RecordedClip};

/// One finished video file.
#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub path: PathBuf,
    /// What it is: "Full", "Side by side", "Vertical", "Montage"...
    pub kind: &'static str,
    pub bytes: u64,
}

/// One recorded moment and the videos made from it.
#[derive(Debug, Clone)]
pub struct Clip {
    pub id: String,
    pub title: String,
    pub attacker: String,
    pub score: f32,
    pub videos: Vec<Video>,
    /// The raw screen recordings of each view.
    pub views: Vec<PathBuf>,
}

/// One recording run's folder.
#[derive(Debug, Clone)]
pub struct Folder {
    pub dir: PathBuf,
    pub name: String,
    pub modified: SystemTime,
    pub clips: Vec<Clip>,
    /// Montages and any other video in the folder that belongs to no clip.
    pub other: Vec<Video>,
}

impl Folder {
    pub fn video_count(&self) -> usize {
        self.clips.iter().map(|c| c.videos.len()).sum::<usize>() + self.other.len()
    }
}

const KINDS: [(Format, &str); 3] = [
    (Format::Sequence, "Full"),
    (Format::SideBySide, "Side by side"),
    (Format::Vertical, "Vertical"),
];

fn is_video(p: &Path) -> bool {
    matches!(
        p.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref(),
        Some("mp4" | "mkv" | "mov" | "webm")
    )
}

fn video(path: PathBuf, kind: &'static str) -> Option<Video> {
    let bytes = std::fs::metadata(&path).ok()?.len();
    Some(Video { path, kind, bytes })
}

/// What the editor saved under `name`, if it did: `<name>_trim.mp4` (and
/// `_trim2`...) is a cut, `<name>_edit.mp4` a copy with text.
pub fn edit_kind(name: &str) -> Option<&'static str> {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let numbered = |tag: &str| {
        stem.rsplit_once(tag)
            .is_some_and(|(_, n)| n.chars().all(|c| c.is_ascii_digit()))
    };
    if numbered("_trim") {
        Some("Cut")
    } else if numbered("_edit") {
        Some("Edited")
    } else {
        None
    }
}

pub fn is_cut(name: &str) -> bool {
    edit_kind(name).is_some()
}

fn clip_of(dir: &Path, c: &RecordedClip) -> Clip {
    let mut videos: Vec<Video> = KINDS
        .iter()
        .filter_map(|(f, kind)| video(dir.join(c.output(*f)), kind))
        .collect();
    let mut cuts: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            is_video(p) && name.starts_with(&format!("{}_", c.id)) && is_cut(&name)
        })
        .collect();
    cuts.sort();
    videos.extend(cuts.into_iter().filter_map(|p| {
        let kind = edit_kind(&p.file_name()?.to_string_lossy())?;
        video(p, kind)
    }));
    Clip {
        id: c.id.clone(),
        title: c.title.clone(),
        attacker: c.attacker.clone(),
        score: c.score,
        videos,
        views: c
            .povs
            .iter()
            .map(|p| dir.join(&p.file))
            .filter(|p| p.is_file())
            .collect(),
    }
}

/// Read one folder. `None` when it holds no video at all.
pub fn read_folder(dir: &Path) -> Option<Folder> {
    let rec = Recorded::load(dir).unwrap_or_default();
    let mut clips: Vec<Clip> = rec.clips.iter().map(|c| clip_of(dir, c)).collect();
    clips.retain(|c| !c.videos.is_empty() || !c.views.is_empty());
    clips.sort_by(|a, b| b.score.total_cmp(&a.score));
    let known: Vec<&PathBuf> = clips
        .iter()
        .flat_map(|c| c.videos.iter().map(|v| &v.path).chain(c.views.iter()))
        .collect();
    let mut other: Vec<Video> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_video(p) && !known.contains(&p))
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().to_ascii_lowercase();
            let kind = if let Some(k) = edit_kind(&name) {
                k
            } else if name.starts_with("montage_vertical") {
                "Montage, vertical"
            } else if name.starts_with("montage") {
                "Montage"
            } else {
                "Video"
            };
            video(p, kind)
        })
        .collect();
    other.sort_by(|a, b| a.path.cmp(&b.path));
    if clips.is_empty() && other.is_empty() {
        return None;
    }
    let modified = std::fs::metadata(dir.join(RECORDED_FILE))
        .or_else(|_| std::fs::metadata(dir))
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    Some(Folder {
        dir: dir.to_path_buf(),
        name: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        modified,
        clips,
        other,
    })
}

/// Every folder with videos in `root` and the folders right under it,
/// newest first.
pub fn scan(root: &Path) -> Vec<Folder> {
    let mut dirs = vec![root.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(root) {
        dirs.extend(
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir() && !is_hidden(p)),
        );
    }
    let mut out: Vec<Folder> = dirs.iter().filter_map(|d| read_folder(d)).collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.modified));
    out
}

fn is_hidden(p: &Path) -> bool {
    p.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Delete a clip's videos and views and take it out of `recorded.json`.
pub fn delete_clip(dir: &Path, id: &str) -> Result<()> {
    let mut rec = Recorded::load(dir)?;
    if let Some(c) = rec.clips.iter().find(|c| c.id == id) {
        let clip = clip_of(dir, c);
        for p in clip.videos.iter().map(|v| &v.path).chain(clip.views.iter()) {
            std::fs::remove_file(p).with_context(|| format!("deleting {}", p.display()))?;
            let _ = std::fs::remove_file(thumb_path(p));
        }
    }
    rec.clips.retain(|c| c.id != id);
    rec.save(dir)
}

/// Delete one video file that belongs to no clip, such as a montage.
pub fn delete_video(path: &Path) -> Result<()> {
    std::fs::remove_file(path).with_context(|| format!("deleting {}", path.display()))?;
    let _ = std::fs::remove_file(thumb_path(path));
    Ok(())
}

/// Preview frame size.
pub const THUMB_W: usize = 320;
pub const THUMB_H: usize = 180;

/// Where the preview frame of `video` is kept: raw RGBA, `THUMB_W` by
/// `THUMB_H`, in a `.thumbs` folder beside it.
pub fn thumb_path(video: &Path) -> PathBuf {
    let dir = video.parent().unwrap_or(Path::new("."));
    let name = video
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.join(".thumbs").join(format!("{name}.rgba"))
}

/// The preview frame of `video`, made with ffmpeg the first time.
pub fn thumbnail(ffmpeg: &Path, video: &Path) -> Result<Vec<u8>> {
    let out = thumb_path(video);
    let want = THUMB_W * THUMB_H * 4;
    if let Ok(b) = std::fs::read(&out)
        && b.len() == want
    {
        return Ok(b);
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let filter = format!(
        "scale={THUMB_W}:{THUMB_H}:force_original_aspect_ratio=decrease,\
         pad={THUMB_W}:{THUMB_H}:(ow-iw)/2:(oh-ih)/2:color=0x17120e"
    );
    let status = crate::tools::command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-ss", "1", "-i"])
        .arg(video)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &filter,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
        ])
        .arg(&out)
        .stderr(std::process::Stdio::null())
        .status()
        .context("starting ffmpeg")?;
    let b = std::fs::read(&out).unwrap_or_default();
    if !status.success() || b.len() != want {
        let _ = std::fs::remove_file(&out);
        anyhow::bail!("ffmpeg could not read a frame of {}", video.display());
    }
    Ok(b)
}

/// A folder name for a recording run of `demo`, unique to the minute:
/// `<demo name>_<YYYY-MM-DD_HH-MM>` in UTC.
pub fn run_folder(clips: &Path, demo: &str, now: SystemTime) -> PathBuf {
    let stem = Path::new(&demo.replace('\\', "/"))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem.split('.').next().unwrap_or("").trim().to_string();
    let stem = if stem.is_empty() {
        "clips".into()
    } else {
        stem
    };
    clips.join(format!("{stem}_{}", stamp(now)))
}

/// `YYYY-MM-DD_HH-MM` in UTC.
pub fn stamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}_{:02}-{:02}",
        rem / 3600,
        (rem % 3600) / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::PovRole;
    use crate::finish::RecordedPov;
    use std::time::Duration;

    fn rec_clip(id: &str, score: f32) -> RecordedClip {
        RecordedClip {
            id: id.into(),
            score,
            attacker: "ann".into(),
            title: "3K".into(),
            tick_rate: 64.0,
            povs: vec![RecordedPov {
                role: PovRole::Killer,
                name: "ann".into(),
                file: format!("{id}_ann.mkv"),
                goto_tick: 1,
                has_audio: false,
            }],
            beats: vec![],
        }
    }

    fn folder_with_two_clips() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        Recorded {
            clips: vec![rec_clip("01_a", 80.0), rec_clip("02_b", 95.0)],
            montage: true,
        }
        .save(d)
        .unwrap();
        for f in [
            "01_a.mp4",
            "01_a_vertical.mp4",
            "01_a_ann.mkv",
            "02_b.mp4",
            "02_b_ann.mkv",
            "montage.mp4",
            "notes.txt",
        ] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn ties_videos_to_their_moments() {
        let dir = folder_with_two_clips();
        let f = read_folder(dir.path()).unwrap();
        assert_eq!(f.clips.len(), 2);
        assert_eq!(f.clips[0].id, "02_b", "best first");
        let a = &f.clips[1];
        let kinds: Vec<&str> = a.videos.iter().map(|v| v.kind).collect();
        assert_eq!(kinds, ["Full", "Vertical"]);
        assert_eq!(a.views.len(), 1);
        assert_eq!(f.other.len(), 1);
        assert_eq!(f.other[0].kind, "Montage");
        assert_eq!(f.video_count(), 4);
    }

    #[test]
    fn cuts_belong_to_their_clip() {
        assert!(is_cut("01_a_trim.mp4") && is_cut("01_a_vertical_trim3.mp4"));
        assert!(!is_cut("01_a.mp4") && !is_cut("trimmer.mp4") && !is_cut("x_trimmed.mp4"));
        assert_eq!(edit_kind("01_a_edit2.mp4"), Some("Edited"));
        assert_eq!(edit_kind("01_a_editor.mp4"), None);
        let dir = folder_with_two_clips();
        std::fs::write(dir.path().join("01_a_trim.mp4"), b"x").unwrap();
        std::fs::write(dir.path().join("montage_trim.mp4"), b"x").unwrap();
        let f = read_folder(dir.path()).unwrap();
        let a = f.clips.iter().find(|c| c.id == "01_a").unwrap();
        assert_eq!(a.videos.last().unwrap().kind, "Cut");
        assert!(f.other.iter().any(|v| v.kind == "Cut"));
        delete_clip(dir.path(), "01_a").unwrap();
        assert!(!dir.path().join("01_a_trim.mp4").exists());
    }

    #[test]
    fn deleting_a_clip_removes_its_files_and_entry() {
        let dir = folder_with_two_clips();
        delete_clip(dir.path(), "01_a").unwrap();
        for f in ["01_a.mp4", "01_a_vertical.mp4", "01_a_ann.mkv"] {
            assert!(!dir.path().join(f).exists(), "{f}");
        }
        assert!(dir.path().join("02_b.mp4").exists());
        let rec = Recorded::load(dir.path()).unwrap();
        assert_eq!(rec.clips.len(), 1);
        delete_video(&dir.path().join("montage.mp4")).unwrap();
        assert!(read_folder(dir.path()).unwrap().other.is_empty());
    }

    #[test]
    fn scans_the_folders_under_the_videos_folder() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("match_a");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(a.join("x.mp4"), b"x").unwrap();
        std::fs::create_dir_all(root.path().join("empty")).unwrap();
        std::fs::create_dir_all(root.path().join(".thumbs")).unwrap();
        std::fs::write(root.path().join(".thumbs").join("y.mp4"), b"x").unwrap();
        let found = scan(root.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "match_a");
        assert_eq!(found[0].other[0].kind, "Video");
    }

    #[test]
    fn run_folders_are_named_after_the_demo_and_time() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_066_440);
        assert_eq!(stamp(t), "2026-12-23_22-54");
        assert_eq!(stamp(SystemTime::UNIX_EPOCH), "1970-01-01_00-00");
        let p = run_folder(Path::new("/c"), r"C:\demos\match730_003.dem", t);
        assert_eq!(p, Path::new("/c/match730_003_2026-12-23_22-54"));
    }

    #[test]
    fn makes_a_thumbnail_with_ffmpeg() {
        let Ok(ffmpeg) = which("ffmpeg") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("clip.mp4");
        let ok = crate::tools::command(&ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc2=s=1080x1920:d=2:r=30")
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&v)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let b = thumbnail(&ffmpeg, &v).unwrap();
        assert_eq!(b.len(), THUMB_W * THUMB_H * 4);
        assert!(thumb_path(&v).is_file());
        // Cached the second time.
        assert_eq!(thumbnail(Path::new("no-such-ffmpeg"), &v).unwrap(), b);
    }

    fn which(name: &str) -> Result<PathBuf> {
        std::env::var_os("PATH")
            .and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(name))
                    .find(|p| p.is_file())
            })
            .context("not found")
    }
}
