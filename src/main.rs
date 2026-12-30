#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg_attr(not(windows), allow(dead_code))]
mod asr;
mod brain;
#[cfg(any(windows, test))]
mod commands;
#[cfg(windows)]
mod discovery;
mod frame;
#[cfg(any(windows, test))]
mod go;
mod memory;
mod replay;
#[cfg(any(windows, test))]
mod scope;
#[cfg(any(windows, test))]
mod session;
#[cfg(windows)]
mod settings;
#[cfg(any(windows, test))]
mod task;
mod tasks;
#[cfg(windows)]
mod tts;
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
    match std::env::args_os().nth(1).as_deref() {
        Some(arg) if arg == "--agent-verify-smoke" => {
            std::process::exit(if discovery::agent_smoke() { 0 } else { 1 })
        }
        Some(arg) if arg == "--agent-probe-window" => {
            std::process::exit(if discovery::probe_window() { 0 } else { 1 })
        }
        _ => {}
    }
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
