//! Watching a folder (usually Downloads) for new demos. We poll instead of
//! using file system events: it is one `read_dir` every few seconds and
//! works the same on every OS and on network drives.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};

use crate::download::is_demo_file;

/// File size and modified time.
type Stamp = (u64, Option<SystemTime>);

#[derive(Debug)]
pub struct FolderWatcher {
    dir: PathBuf,
    /// Size and modified time seen on the last poll.
    last: HashMap<PathBuf, Stamp>,
    /// Files already handed out (or present when watching started).
    done: HashSet<PathBuf>,
}

impl FolderWatcher {
    /// Start watching `dir`. With `include_existing` false, demos already in
    /// the folder are left alone and only new ones are reported.
    pub fn new(dir: impl Into<PathBuf>, include_existing: bool) -> Result<Self> {
        let dir = dir.into();
        let mut w = FolderWatcher {
            dir,
            last: HashMap::new(),
            done: HashSet::new(),
        };
        if !include_existing {
            for (p, _) in w.scan()? {
                w.done.insert(p);
            }
        }
        Ok(w)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn scan(&self) -> Result<Vec<(PathBuf, Stamp)>> {
        let rd = std::fs::read_dir(&self.dir)
            .with_context(|| format!("reading {}", self.dir.display()))?;
        let mut out = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            if !is_demo_file(&p) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            out.push((p, (meta.len(), meta.modified().ok())));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// Demos that are new and have stopped changing since the last poll
    /// (so a browser is done writing them). Each file is reported once.
    pub fn poll(&mut self) -> Result<Vec<PathBuf>> {
        let now = self.scan()?;
        let mut ready = Vec::new();
        let mut next = HashMap::new();
        for (p, stamp) in now {
            if self.done.contains(&p) {
                continue;
            }
            if stamp.0 > 0 && self.last.get(&p) == Some(&stamp) {
                self.done.insert(p.clone());
                ready.push(p);
            } else {
                next.insert(p, stamp);
            }
        }
        self.last = next;
        Ok(ready)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_new_files_once_they_stop_growing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.dem.gz"), b"old").unwrap();
        let mut w = FolderWatcher::new(dir.path(), false).unwrap();
        assert!(w.poll().unwrap().is_empty());

        let new = dir.path().join("1-abc.dem.zst");
        std::fs::write(&new, b"part").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        assert!(w.poll().unwrap().is_empty(), "first sighting waits");
        std::fs::write(&new, b"partly more").unwrap();
        assert!(w.poll().unwrap().is_empty(), "still growing");
        assert_eq!(w.poll().unwrap(), vec![new.clone()]);
        assert!(w.poll().unwrap().is_empty(), "reported once");
    }

    #[test]
    fn include_existing_picks_up_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.dem");
        std::fs::write(&old, b"old").unwrap();
        let mut w = FolderWatcher::new(dir.path(), true).unwrap();
        assert!(w.poll().unwrap().is_empty());
        assert_eq!(w.poll().unwrap(), vec![old]);
    }

    #[test]
    fn empty_files_wait() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = FolderWatcher::new(dir.path(), false).unwrap();
        std::fs::write(dir.path().join("x.dem"), b"").unwrap();
        assert!(w.poll().unwrap().is_empty());
        assert!(w.poll().unwrap().is_empty());
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(FolderWatcher::new("/no/such/folder/anywhere", false).is_err());
    }
}
