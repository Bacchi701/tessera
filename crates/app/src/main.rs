#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(tessera_app::app::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Tessera solo funciona en Windows 11.");
    std::process::exit(1);
}
