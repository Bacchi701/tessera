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
mod viewer;

#[cfg(windows)]
fn main() {
    use std::path::Path;
    use tessera_app::{frame, log, programs, win};
    use windows::core::w;

    win::system_libraries_only();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Para lo que hace Windows se llama a sí mismo: ese trabajo carga mucho y así termina enseguida.
    if let [order, target] = args.as_slice() {
        let order = order.to_string_lossy();
        if let Some(job) = act::Job::parse(&order) {
            std::process::exit(act::run(job, Path::new(target)));
        }
        if let Some(how) = programs::How::parse(&order) {
            if let Err(e) = programs::open_here(how, &target.to_string_lossy()) {
                log::line(&format!("no se pudo abrir la carpeta: {}", e.message()));
            }
            return;
        }
    }
    nothing_of_others();
    // Se empieza a leer antes de que haya ventana.
    let mut reader = reader::Reader::new();
    let first = args.first().and_then(|p| std::path::absolute(p).ok()).map(|p| (reader.open(p.clone()), p));
    // Mientras fuera la carpeta de trabajo, Windows no dejaría borrarla ni sacar el USB en el que está.
    let _ = std::env::set_current_dir(win::windows_dir());
    let options = frame::Options {
        class: w!("TesseraFotos"),
        title: ("Fotos", "Photos"),
        size: (1100.0, 760.0),
        min: (380.0, 300.0),
        memory: "fotos.json",
        ask: 0,
        board: true,
        many: true,
    };
    std::process::exit(frame::run(options, |waker, _| Box::new(viewer::Viewer::new(reader, first, waker))));
}

/// Una foto puede venir de cualquiera. En el programa que las lee no entran las bibliotecas que
/// otros meten en todos, ni las que no están en el equipo o las dejó algo sin permisos.
#[cfg(windows)]
fn nothing_of_others() {
    use windows::Win32::System::Threading::*;
    // Los valores son los de `PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY` y
    // `PROCESS_MITIGATION_IMAGE_LOAD_POLICY`: nada de otros programas; ni remotas ni de poca
    // confianza, y antes las de Windows.
    for (policy, value) in [(ProcessExtensionPointDisablePolicy, 1u32), (ProcessImageLoadPolicy, 0b111)] {
        let _ = unsafe { SetProcessMitigationPolicy(policy, (&raw const value).cast(), 4) };
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
