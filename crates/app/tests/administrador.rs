//! Ventanas de un programa con más permisos que Tessera, como el Administrador de
//! tareas. La prueba se ejecuta como administrador y Tessera, no.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_core::config::DEFAULT;

#[test]
fn ventanas_de_administrador() {
    let t = Tessera::start_limited(DEFAULT);
    // Sin ayudante se queda fuera del mosaico y no estorba al resto.
    let a = open("sola", Shape { color: 0xC08040, ..NORMAL });
    let start = std::time::Instant::now();
    let mut seen = false;
    while start.elapsed() < Duration::from_secs(3) {
        seen |= t.tile(a).is_some();
        std::thread::sleep(Duration::from_millis(30));
    }
    println!("vista {seen}, sigue en el mosaico: {}", t.tile(a).is_some());
    close(a);

    // Con el ayudante se colocan, se ocultan y vuelven como las demás.
    let mut helper = std::process::Command::new(env!("CARGO_BIN_EXE_tessera")).arg("--ayudante").spawn().unwrap();
    until("ayudante", || tessera_app::helper::alive().is_some());
    let b = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("una colocada", || settled(&t, b));
    let c = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("dos colocadas", || settled(&t, b) && settled(&t, c));
    t.ask("workspace 2");
    until("ocultas", || !visible(b) && !visible(c));
    t.ask("workspace 1");
    until("de vuelta", || visible(b) && visible(c) && settled(&t, b));
    t.ask("workspace 2");
    until("ocultas otra vez", || !visible(b) && !visible(c));
    std::thread::sleep(Duration::from_millis(800));
    // Si Tessera desaparece, el ayudante lo devuelve todo y se va.
    let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &t.pid.to_string()]).status();
    until("recuperadas", || visible(b) && visible(c));
    until("ayudante cerrado", || helper.try_wait().unwrap().is_some());
    drop(t);

    // Instalado, arranca solo en cuanto hace falta.
    let run = |arg: &str| std::process::Command::new(env!("CARGO_BIN_EXE_tessera")).arg(arg).status().unwrap();
    assert!(run(tessera_app::helper::INSTALL).success());
    assert!(tessera_app::helper::installed());
    let t = Tessera::start_limited(DEFAULT);
    until("arranca solo", || tessera_app::helper::alive().is_some());
    until("colocadas con la tarea", || settled(&t, b) && settled(&t, c));
    t.ask("quit");
    until("se cierra con Tessera", || tessera_app::helper::alive().is_none());
    assert!(run(tessera_app::helper::REMOVE).success());
    assert!(!tessera_app::helper::installed());
}
