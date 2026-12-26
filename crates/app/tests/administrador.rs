//! Ventanas de un programa con más permisos que Tessera, como el Administrador de
//! tareas. La prueba se ejecuta como administrador y Tessera, no.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_app::{helper, replace, win};
use tessera_core::bridge::State;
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
    drop(t);

    // Con el ayudante instalado se colocan como las demás. Arranca solo cuando hace falta y
    // se va en cuanto termina.
    let run = |arg: &str| std::process::Command::new(env!("CARGO_BIN_EXE_tessera")).arg(arg).status().unwrap();
    assert!(run(helper::INSTALL).success());
    assert!(helper::installed());
    let t = Tessera::start_limited(DEFAULT);
    let working = || helper::alive().is_some();
    let b = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("una colocada", || settled(&t, b));
    let c = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("dos colocadas", || settled(&t, b) && settled(&t, c));
    until("el ayudante se va", || !working());
    // Mientras tenga alguna oculta se queda: nadie más podría volver a enseñarla.
    t.ask("workspace 2");
    until("ocultas", || !visible(b) && !visible(c));
    wait(3000);
    assert!(working());
    t.ask("workspace 1");
    until("de vuelta", || visible(b) && visible(c) && settled(&t, b) && settled(&t, c));
    until("se va otra vez", || !working());
    // La que no es la principal pasa a serlo.
    let main = |h: isize| t.tile(h).is_some_and(|r| (r.x, r.y) == (8, 8));
    let other = if main(b) { c } else { b };
    until("la otra delante", || {
        win::to_front(win::hwnd(other));
        front() == other
    });
    wait(300);
    t.ask("swap main");
    until("cambian de sitio", || main(other) && settled(&t, b) && settled(&t, c));
    // Si Tessera desaparece, lo devuelve todo y se va.
    t.ask("workspace 2");
    until("ocultas otra vez", || !visible(b) && !visible(c));
    wait(800);
    let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &t.pid.to_string()]).status();
    until("recuperadas", || visible(b) && visible(c));
    until("ayudante cerrado", || !working());
    drop(t);
    close(b);
    close(c);
    // Uno de la 0.3 se cambia por el nuevo sin dejar restos.
    let dir = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap()).join("Tessera");
    std::fs::rename(dir.join("ayudante-2.exe"), dir.join("ayudante.exe")).unwrap();
    assert!(helper::installed() && helper::outdated());
    assert!(run(helper::INSTALL).success());
    assert!(helper::installed() && !helper::outdated() && !dir.join("ayudante.exe").exists());
    // Con el reemplazo de las herramientas de Windows puesto, cada uno se quita sin tocar al
    // otro, y hay una orden que se lleva los dos.
    assert!(run(replace::PUT).success() && run(helper::REMOVE).success());
    assert!(!helper::installed() && replace::state() == State::On);
    assert!(run(helper::INSTALL).success() && run(replace::LEAVE).success());
    assert!(!helper::installed() && replace::state() == State::Off && !dir.exists());
    // Sin nada que quitar tampoco falla.
    assert!(run(replace::LEAVE).success());
}
