#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(windows, test))]
mod brain;
#[cfg(any(windows, test))]
mod commands;
#[cfg(windows)]
mod discovery;
#[cfg(any(windows, test))]
mod frame;
#[cfg(windows)]
mod go;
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

#[cfg(windows)]
fn main() {
    desktop::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Karu requiere Windows 10 u 11.");
}
