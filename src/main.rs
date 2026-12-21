//! cs2clip: one program for the desktop app and the command line.
//!
//! With no arguments, or with only a demo file (and `--config`), it opens
//! the app. With a command (`cs2clip analyze ...`, `cs2clip --help`) it runs
//! on the command line.

// No console window next to the app on Windows release builds. The command
// line attaches to the terminal it was started from instead.
#![cfg_attr(
    all(windows, not(debug_assertions), feature = "gui"),
    windows_subsystem = "windows"
)]

mod cli;
#[cfg(feature = "gui")]
mod gui;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    #[cfg(feature = "gui")]
    if let Some(start) = gui::Start::from_args(&args, &cli::command_names()) {
        return gui::run(start);
    }
    attach_console();
    match cli::run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// A Windows GUI program has no console. When started from a terminal,
/// write to that terminal.
#[cfg(all(windows, feature = "gui"))]
fn attach_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: plain Win32 calls with no pointers.
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        // Pipes and files given by a parent process are kept.
        if h.is_null() || h as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(all(windows, feature = "gui")))]
fn attach_console() {}
