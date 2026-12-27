//! Visor de fotos de Tessera. Un programa aparte que solo gasta mientras está abierto. Nunca
//! escribe en una foto.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod album;
#[cfg(windows)]
mod copy;
#[cfg(windows)]
mod decode;
#[cfg(all(windows, test))]
#[path = "../tests/muestras/mod.rs"]
mod muestras;
#[cfg(windows)]
mod reader;

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
