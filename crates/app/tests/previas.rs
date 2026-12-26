//! Las ventanas de un programa al dejar el ratón sobre su botón de la barra.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Instant;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn ventanas_de_un_programa() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let shown = || state()["preview"]["windows"].as_array().cloned();
    let mouse = |(x, y): (i32, i32)| drop(unsafe { SetCursorPos(x, y) });
    let full = win::screens()[0].full;
    let away = (full.w / 2, full.h / 3);
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    let b = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("mosaico", || settled(&t, a) && settled(&t, b) && front() == b);
    let mine = |s: &serde_json::Value| s["windows"].as_array().is_some_and(|w| w.contains(&a.into()));
    let spot = || {
        let i = state()["apps"].as_array().unwrap().iter().position(mine).unwrap();
        t.button(&format!("App({i})")).unwrap().center()
    };
    wait(600);

    // Pasar de largo no enseña nada; quedarse, sí.
    mouse(away);
    wait(200);
    mouse(spot());
    wait(150);
    mouse(away);
    wait(700);
    assert!(shown().is_none());
    let began = Instant::now();
    mouse(spot());
    until("las dos ventanas", || shown().is_some_and(|w| w.len() == 2));
    println!("a los {:?}", began.elapsed());
    wait(400);
    capture("p-dos");
    assert_eq!(state()["preview"]["live"], 2);
    assert_eq!(front(), b, "no se lleva el teclado");

    // Un programa sin ventanas enseña su nombre, sin esperar.
    let other = t.button("App(0)").unwrap().center();
    mouse(other);
    until("el nombre", || shown().is_some_and(|w| w.is_empty()));
    wait(300);
    capture("p-nombre");
    mouse(spot());
    until("otra vez las dos", || shown().is_some_and(|w| w.len() == 2));

    // Se puede ir hasta la vista sin que se vaya, y elegir una.
    let to = t.button("Pick(0)").unwrap().center();
    mouse(to);
    wait(900);
    assert!(shown().is_some(), "con el ratón encima no se va");
    capture("p-encima");
    let first = shown().unwrap()[0].as_i64().unwrap() as isize;
    let second = if first == a { b } else { a };
    let one = t.button("Pick(1)").unwrap().center();
    click(one.0, one.1);
    until("la elegida", || front() == second && shown().is_none());

    // Cerrar una desde su botón deja la otra en la vista.
    mouse(away);
    wait(400);
    mouse(spot());
    until("de vuelta", || shown().is_some_and(|w| w.len() == 2));
    let place = t.button("Pick(0)").unwrap().center();
    mouse(place);
    until("botón de cerrar", || t.button("Pick(2)").is_some());
    let gone = shown().unwrap()[0].as_i64().unwrap() as isize;
    let cross = t.button("Pick(2)").unwrap().center();
    click(cross.0, cross.1);
    until("cerrada", || !win::top_level().contains(&win::hwnd(gone)));
    until("queda la otra", || shown().is_some_and(|w| w.len() == 1));
    mouse(away);
    until("se va con el ratón", || shown().is_none() && state()["moving"] == false);
    println!("final {}", t.ask("query stats"));
    close(if gone == a { b } else { a });
}
