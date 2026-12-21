//! Putting CS Clipper in a fixed place on Windows, with a desktop shortcut
//! and a Start menu entry, so it is not left in Downloads.
//!
//! The program is copied to `%LOCALAPPDATA%\Programs\CS Clipper`, the usual
//! place for apps installed for one user, which needs no administrator
//! rights. The in-app updater replaces whichever copy is running, so it
//! keeps working there, and cleans up the `.old.exe` an install leaves.
//! Shortcuts are made through Windows' own `WScript.Shell` object from
//! Windows PowerShell 5.1.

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
///
/// Written for Windows PowerShell 5.1, which every Windows 10 and 11 PC has:
/// paths are joined with `[IO.Path]::Combine` in expression mode (5.1's
/// `Join-Path` takes only two paths and reads a method call as loose words),
/// and the first error stops the script so a failed step is not followed by
/// a pile of others.
pub fn shortcut_script(place: Place, target: &Path, remove: bool) -> String {
    let mut lines = vec![
        "$ErrorActionPreference = 'Stop'".to_string(),
        format!(
            "$dir = [Environment]::GetFolderPath('{}')",
            place.special_folder()
        ),
        format!(
            "if (-not $dir) {{ throw 'Windows has no {} folder for this user' }}",
            place.special_folder()
        ),
        format!(
            "$lnk = [System.IO.Path]::Combine($dir, {})",
            ps_quote(&format!("{APP_NAME}.lnk"))
        ),
    ];
    if remove {
        lines.push(
            "if (Test-Path -LiteralPath $lnk) { Remove-Item -LiteralPath $lnk -Force }".into(),
        );
        return lines.join("\n");
    }
    let target = target.to_string_lossy();
    let dir = Path::new(target.as_ref())
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    lines.extend([
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)".to_string(),
        format!("$s.TargetPath = {}", ps_quote(&target)),
        format!("$s.WorkingDirectory = {}", ps_quote(&dir)),
        format!("$s.IconLocation = {}", ps_quote(&format!("{target},0"))),
        format!(
            "$s.Description = {}",
            ps_quote("Find and record your best CS2 moments")
        ),
        "$s.Save()".to_string(),
    ]);
    lines.join("\n")
}

/// The PowerShell to run: Windows PowerShell on Windows, `pwsh` elsewhere
/// (only the tests use that).
fn powershell_exe() -> &'static str {
    if cfg!(windows) { "powershell" } else { "pwsh" }
}

fn run_powershell(exe: &str, script: &str, envs: &[(&str, &str)]) -> Result<String> {
    let out = crate::tools::command(exe)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .envs(envs.iter().copied())
        .output()
        .with_context(|| format!("starting {exe}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let err = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        return Err(anyhow::anyhow!(err).context(format!("{exe} stopped with {}", out.status)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn powershell(script: &str) -> Result<String> {
    if !cfg!(windows) {
        bail!("shortcuts are made on Windows only");
    }
    run_powershell(powershell_exe(), script, &[])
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

/// What a shortcut is called in messages.
pub fn place_name(place: Place) -> &'static str {
    match place {
        Place::Desktop => "desktop shortcut",
        Place::StartMenu => "Start menu entry",
    }
}

/// Make or remove a shortcut. The error's first line is short enough to
/// show; the rest (`{:#}`) carries what PowerShell said.
pub fn set_shortcut(place: Place, target: &Path, on: bool) -> Result<()> {
    powershell(&shortcut_script(place, target, !on))
        .map(|_| ())
        .with_context(|| {
            format!(
                "Windows could not {} the {}",
                if on { "make" } else { "remove" },
                place_name(place)
            )
        })
}

/// The result of [`install`]: where the program went, and any shortcut that
/// could not be made. The copy itself worked either way.
#[derive(Debug)]
pub struct Installed {
    pub exe: PathBuf,
    pub failed: Vec<(Place, anyhow::Error)>,
}

/// Copy the running program to [`install_dir`] and make the shortcuts asked
/// for. Safe to run again: the copy replaces an earlier one and a shortcut is
/// rewritten in place.
pub fn install(current: &Path, desktop: bool, start_menu: bool) -> Result<Installed> {
    let Some(target) = installed_exe() else {
        bail!("LOCALAPPDATA is not set, so there is no place to install to");
    };
    copy_to(current, &target).context("Could not copy CS Clipper to its folder")?;
    let mut failed = Vec::new();
    for (place, wanted) in [(Place::Desktop, desktop), (Place::StartMenu, start_menu)] {
        if wanted && let Err(e) = set_shortcut(place, &target, true) {
            failed.push((place, e));
        }
    }
    Ok(Installed {
        exe: target,
        failed,
    })
}

/// Copy `from` to `to` through a temp file, so a half copy never replaces a
/// working program.
pub fn copy_to(from: &Path, to: &Path) -> Result<()> {
    if from == to || is_same_file(from, to) {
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

fn is_same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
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
        assert!(s.contains("[System.IO.Path]::Combine($dir, 'CS Clipper.lnk')"));
        assert!(!s.contains("Join-Path"));
        assert!(s.starts_with("$ErrorActionPreference = 'Stop'"));
        assert!(s.contains(
            r"$s.TargetPath = 'C:\Users\me\AppData\Local\Programs\CS Clipper\cs2clip.exe'"
        ));
        assert!(s.contains(r"cs2clip.exe,0'"));
        let r = shortcut_script(Place::StartMenu, t, true);
        assert!(r.contains("Remove-Item") && r.contains("GetFolderPath('Programs')"));
    }

    /// A stand-in for `New-Object -ComObject WScript.Shell` whose shortcut
    /// writes what it was given to `$env:CS2CLIP_FAKE_LNK` as JSON.
    const FAKE_SHELL: &str = r#"
function New-Object {
    param([switch]$ComObject, [string]$TypeName)
    $shell = [pscustomobject]@{ Name = $TypeName }
    $shell | Add-Member -MemberType ScriptMethod -Name CreateShortcut -Value {
        param($path)
        $s = [pscustomobject]@{ Path = $path; TargetPath = $null; WorkingDirectory = $null; IconLocation = $null; Description = $null }
        $s | Add-Member -MemberType ScriptMethod -Name Save -Value {
            [System.IO.File]::WriteAllText($env:CS2CLIP_FAKE_LNK, ($this | ConvertTo-Json), [System.Text.Encoding]::UTF8)
        }
        $s
    }
    $shell
}
"#;

    fn test_powershell() -> Option<&'static str> {
        let exe = powershell_exe();
        crate::tools::command(exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", "exit 0"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|_| exe)
    }

    /// Runs the real script (on Windows, in Windows PowerShell 5.1) with a
    /// fake shell object, from a user folder with a space and Turkish letters.
    #[test]
    fn shortcut_script_runs_in_powershell() {
        let Some(exe) = test_powershell() else {
            eprintln!("no PowerShell here, skipping");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("lnk.json");
        let target = PathBuf::from(r"C:\Users\Özcan Şerifoğlu\AppData\Local\Programs")
            .join(APP_NAME)
            .join(EXE_NAME);
        let mut script = shortcut_script(Place::Desktop, &target, false);
        if !cfg!(windows) {
            // Linux has no Desktop folder unless one was made.
            script = script.replace(
                "[Environment]::GetFolderPath('Desktop')",
                &ps_quote(&dir.path().to_string_lossy()),
            );
        }
        let script = format!("{FAKE_SHELL}\n{script}");
        run_powershell(exe, &script, &[("CS2CLIP_FAKE_LNK", out.to_str().unwrap())]).unwrap();
        let json = std::fs::read_to_string(&out).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(json.trim_start_matches('\u{feff}')).unwrap();
        let target = target.to_string_lossy();
        assert_eq!(v["TargetPath"], target.as_ref());
        assert_eq!(v["IconLocation"], format!("{target},0"));
        assert!(
            v["Path"].as_str().unwrap().ends_with("CS Clipper.lnk"),
            "{v}"
        );
        assert!(v["WorkingDirectory"].as_str().unwrap().ends_with(APP_NAME));
    }

    #[test]
    fn a_failing_script_stops_at_the_first_error() {
        let Some(exe) = test_powershell() else {
            return;
        };
        let err = run_powershell(
            exe,
            "$ErrorActionPreference = 'Stop'\nthrow 'first'\nthrow 'second'",
            &[],
        )
        .unwrap_err();
        let all = format!("{err:#}");
        assert!(all.contains("first") && !all.contains("second"), "{all}");
    }

    #[test]
    fn removing_a_missing_shortcut_is_fine() {
        let Some(exe) = test_powershell() else {
            return;
        };
        let script = shortcut_script(Place::Desktop, Path::new("x.exe"), true)
            .replace(
                "[Environment]::GetFolderPath('Desktop')",
                &ps_quote(&std::env::temp_dir().to_string_lossy()),
            )
            .replace("'CS Clipper.lnk'", "'cs-clipper-test-missing.lnk'");
        run_powershell(exe, &script, &[]).unwrap();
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
