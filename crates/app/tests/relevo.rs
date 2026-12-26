//! Actualizar Tessera: abrir otra copia cierra la que estaba y sigue la nueva.
#![cfg(windows)]

mod comun;

use comun::*;
use std::path::Path;
use std::process::Command;
use tessera_core::config::DEFAULT;

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// `reg.exe` con el valor de Tessera en el inicio con Windows.
fn registry(what: &str, more: &[&str]) -> String {
    let out = Command::new("reg").args([what, RUN, "/v", "Tessera"]).args(more).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into()
}

#[test]
fn la_copia_recien_abierta_ocupa_el_lugar_de_la_otra() {
    let mut t = Tessera::start(DEFAULT);
    let (a, b) = (window("una ventana", false), window("en otro escritorio", false));
    until("mosaico", || settled(&t, a) && settled(&t, b));
    t.ask("send 2");
    until("oculta", || t.tile(b).is_none());
    registry("add", &["/d", r"C:\otra\tessera.exe", "/f"]);

    // La misma copia no molesta a la que ya está.
    let exe = env!("CARGO_BIN_EXE_tessera");
    assert!(Command::new(exe).status().unwrap().success());
    assert!(t.child.as_mut().unwrap().try_wait().unwrap().is_none());

    // Fuera de la carpeta temporal: desde ella no se pone en el inicio con Windows.
    let copy = Path::new(exe).with_file_name("nueva").join("tessera.exe");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(exe, &copy).unwrap();
    let new = Command::new(&copy).spawn().unwrap();
    until("se cierra la anterior", || t.child.as_mut().unwrap().try_wait().unwrap().is_some());
    (t.pid, t.child) = (new.id(), Some(new));
    until("sigue la nueva", || t.try_ask("query state").is_ok());
    until("nada se pierde", || settled(&t, a) && settled(&t, b));
    let run = registry("query", &[]);
    registry("delete", &["/f"]);
    assert!(run.contains(copy.to_str().unwrap()), "{run}");
}
