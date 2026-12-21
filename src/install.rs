//! Putting CS Clipper in a fixed place on Windows, with a desktop shortcut
//! and a Start menu entry, so it is not left in Downloads.
//!
//! The program is copied to `%LOCALAPPDATA%\Programs\CS Clipper`, the usual
//! place for apps installed for one user, which needs no administrator
//! rights. The in-app updater replaces whichever copy is running, so it
//! keeps working there, and cleans up the `.old.exe` an install leaves. Shortcuts are made through Windows' own
//! `WScript.Shell` object from PowerShell.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub const APP_NAME: &str = "CS Clipper";
pub const EXE_NAME: &str = "cs2clip.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Desktop,
    StartMenu,
}

impl Place {
    /// The name `[Environment]::GetFolderPath` knows the folder by.
    fn special_folder(self) -> &'static str {
        match self {
            Place::Desktop => "Desktop",
            Place::StartMenu => "Programs",
        }
    }
}

/// Where the installed copy lives.
pub fn install_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join(APP_NAME))
}

pub fn installed_exe() -> Option<PathBuf> {
    install_dir().map(|d| d.join(EXE_NAME))
}

/// Whether `exe` is the installed copy.
pub fn is_installed(exe: &Path) -> bool {
    let same = |a: &Path, b: &Path| {
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        canon(a)
            .to_string_lossy()
            .eq_ignore_ascii_case(&canon(b).to_string_lossy())
    };
    installed_exe().is_some_and(|i| same(&i, exe))
}

/// A PowerShell string literal.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The PowerShell that makes (or with `remove`, deletes) the shortcut.
pub fn shortcut_script(place: Place, target: &Path, remove: bool) -> String {
    let folder = format!("[Environment]::GetFolderPath('{}')", place.special_folder());
    let lnk = format!(
        "(Join-Path {folder} {})",
        ps_quote(&format!("{APP_NAME}.lnk"))
    );
    if remove {
        return format!("Remove-Item -LiteralPath {lnk} -ErrorAction SilentlyContinue");
    }
    let target = target.to_string_lossy();
    let dir = Path::new(target.as_ref())
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({lnk}); \
         $s.TargetPath = {t}; $s.WorkingDirectory = {d}; $s.IconLocation = {i}; \
         $s.Description = {desc}; $s.Save()",
        t = ps_quote(&target),
        d = ps_quote(&dir),
        i = ps_quote(&format!("{target},0")),
        desc = ps_quote("Find and record your best CS2 moments"),
    )
}

fn powershell(script: &str) -> Result<String> {
    if !cfg!(windows) {
        bail!("shortcuts are made on Windows only");
    }
    let out = crate::tools::command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .context("starting PowerShell")?;
    if !out.status.success() {
        bail!(
            "PowerShell could not do it: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Where the shortcut file for `place` is, asking Windows for the folder
/// (the desktop can live in OneDrive).
pub fn shortcut_path(place: Place) -> Option<PathBuf> {
    let dir = powershell(&format!(
        "[Environment]::GetFolderPath('{}')",
        place.special_folder()
    ))
    .ok()?;
    (!dir.is_empty()).then(|| PathBuf::from(dir).join(format!("{APP_NAME}.lnk")))
}

pub fn has_shortcut(place: Place) -> bool {
    shortcut_path(place).is_some_and(|p| p.is_file())
}

pub fn set_shortcut(place: Place, target: &Path, on: bool) -> Result<()> {
    powershell(&shortcut_script(place, target, !on)).map(|_| ())
}

/// Copy the running program to [`install_dir`] and make the shortcuts asked
/// for. Returns the installed program, ready to start.
pub fn install(current: &Path, desktop: bool, start_menu: bool) -> Result<PathBuf> {
    let Some(target) = installed_exe() else {
        bail!("LOCALAPPDATA is not set, so there is no place to install to");
    };
    copy_to(current, &target)?;
    if desktop {
        set_shortcut(Place::Desktop, &target, true)?;
    }
    if start_menu {
        set_shortcut(Place::StartMenu, &target, true)?;
    }
    Ok(target)
}

/// Copy `from` to `to` through a temp file, so a half copy never replaces a
/// working program.
pub fn copy_to(from: &Path, to: &Path) -> Result<()> {
    if from == to {
        return Ok(());
    }
    let dir = to.parent().context("install path has no folder")?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let tmp = to.with_extension("new");
    std::fs::copy(from, &tmp).with_context(|| format!("copying to {}", tmp.display()))?;
    if to.exists() {
        // A running program cannot be overwritten on Windows, but it can be
        // renamed out of the way; the updater cleans `.old` files up.
        let old = crate::update::old_path(to);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(to, &old).with_context(|| format!("moving {} aside", to.display()))?;
    }
    std::fs::rename(&tmp, to).with_context(|| format!("putting {} in place", to.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_for_powershell() {
        assert_eq!(
            ps_quote(r"C:\Users\O'Neil\x.exe"),
            r"'C:\Users\O''Neil\x.exe'"
        );
    }

    #[test]
    fn shortcut_scripts() {
        let t = Path::new(r"C:\Users\me\AppData\Local\Programs\CS Clipper\cs2clip.exe");
        let s = shortcut_script(Place::Desktop, t, false);
        assert!(s.contains("GetFolderPath('Desktop')"));
        assert!(s.contains("'CS Clipper.lnk'"));
        assert!(s.contains(
            r"$s.TargetPath = 'C:\Users\me\AppData\Local\Programs\CS Clipper\cs2clip.exe'"
        ));
        assert!(s.contains(r"cs2clip.exe,0'"));
        let r = shortcut_script(Place::StartMenu, t, true);
        assert!(r.starts_with("Remove-Item") && r.contains("GetFolderPath('Programs')"));
    }

    #[test]
    fn copies_over_a_running_copy() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("Downloads").join("cs2clip-v1.exe");
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::fs::write(&from, b"new").unwrap();
        let to = dir
            .path()
            .join("Programs")
            .join("CS Clipper")
            .join(EXE_NAME);
        copy_to(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        std::fs::write(&from, b"newer").unwrap();
        copy_to(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"newer");
        assert_eq!(std::fs::read(crate::update::old_path(&to)).unwrap(), b"new");
        assert!(!to.with_extension("new").exists());
    }
}
