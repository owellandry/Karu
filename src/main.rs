#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg_attr(not(windows), allow(dead_code))]
mod asr;
mod brain;
#[cfg(any(windows, test))]
mod commands;
#[cfg(windows)]
mod discovery;
mod frame;
#[cfg(windows)]
mod go;
mod replay;
#[cfg(windows)]
mod vision;

#[cfg(windows)]
mod agent;
#[cfg(any(windows, test))]
mod bar;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod voice;
#[cfg(any(windows, test))]
mod voice_state;

#[cfg(windows)]
fn main() {
    if let Some(code) = replay::command_line() {
        std::process::exit(code);
    }
    desktop::run();
}

#[cfg(not(windows))]
fn main() {
    if let Some(code) = replay::command_line() {
        std::process::exit(code);
    }
    eprintln!("Karu requiere Windows 10 u 11.");
}
