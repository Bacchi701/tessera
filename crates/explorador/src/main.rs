//! Explorador de archivos de Tessera. Un programa aparte que solo gasta mientras está abierto. Los nombres de los
//! archivos no salen del equipo ni quedan en el registro, y mirar una carpeta no hace nada con lo que hay en ella.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod apart;
#[cfg(windows)]
mod apps;
#[cfg(all(windows, test))]
mod bag;
#[cfg(all(windows, test))]
#[path = "../tests/documentos/mod.rs"]
mod documentos;
#[cfg(windows)]
mod doer;
#[cfg(windows)]
mod drives;
#[cfg(windows)]
mod errands;
#[cfg(windows)]
mod facts;
#[cfg(windows)]
mod fresh;
#[cfg(windows)]
mod here;
#[cfg(windows)]
mod items;
#[cfg(windows)]
mod links;
#[cfg(windows)]
mod loose;
#[cfg(windows)]
mod names;
#[cfg(windows)]
mod pdf;
#[cfg(windows)]
mod peek;
#[cfg(windows)]
mod pictures;
#[cfg(all(windows, test))]
mod place;
#[cfg(windows)]
mod portraits;
#[cfg(windows)]
mod quick;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
mod recents;
#[cfg(windows)]
mod search;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod zips;

#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    use tessera_app::{copies, frame, log, programs, win};
    use tessera_core::browse_view::{MIN, SIZE};
    use tessera_core::visit;

    win::system_libraries_only();
    let args: Vec<_> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // Para lo que hace Windows se llama a sí mismo: ese trabajo carga mucho y así termina enseguida.
    match args.first().map(String::as_str) {
        Some(portraits::ORDER) => return portraits::serve(),
        Some(doer::ORDER) => return doer::serve(),
        Some(shell::ORDER) => return shell::serve(),
        _ => {}
    }
    if let Some((order, files)) = args.split_first()
        && order == programs::FILES
    {
        if let Err(e) = programs::open_files(files) {
            log::line(&format!("explorador: no se pudo abrir nada: {}", e.message()));
        }
        return;
    }
    win::nothing_of_others();
    let here = std::env::current_dir().unwrap_or_default();
    // Mientras fuera la carpeta de trabajo, Windows no dejaría borrarla ni sacar el USB en el que está.
    let _ = std::env::set_current_dir(win::windows_dir());
    let (desk, spot) = if args.first().is_some_and(|a| a == apart::ORDER) {
        let apart::Order { all, spot } = apart::order();
        (window::Desk::carried(all), spot)
    } else {
        let fresh = args.first().is_some_and(|a| a == copies::NEW);
        let long = |path: String| copies::long(PathBuf::from(path)).to_string_lossy().into_owned();
        let (paths, windows) = visit::asked(&args[usize::from(fresh)..], &here.to_string_lossy(), long);
        for what in &windows {
            if let Err(e) = errands::spawn(programs::explorer(what)) {
                log::line(&format!("explorador: no se pudo abrir el de Windows: {e}"));
            }
        }
        if paths.is_empty() && !windows.is_empty() {
            return;
        }
        let Some(desk) = window::Desk::new(paths, fresh) else { return };
        (desk, None)
    };
    let options = frame::Options {
        class: window::CLASS,
        title: ("Explorador de archivos", "File Explorer"),
        size: SIZE,
        min: MIN,
        memory: "explorador.json",
        ask: 0,
        board: false,
        live: true,
        many: true,
        drops: false,
    };
    std::process::exit(frame::run_at(options, spot, |waker, _| Box::new(desk.begin(waker))));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
