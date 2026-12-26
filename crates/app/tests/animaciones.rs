//! La barra se mueve cuando algo cambia y no gasta nada cuando no.
#![cfg(windows)]

mod comun;

use comun::*;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use tessera_app::win;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Claridad de un punto de la pantalla.
fn light(x: i32, y: i32) -> u32 {
    let c = unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        c
    };
    (c & 0xFF) + (c >> 8 & 0xFF) + (c >> 16 & 0xFF)
}

/// Los valores por los que pasa algo durante un rato, sin repetir los seguidos.
fn follow<T: PartialEq>(ms: u64, read: impl Fn() -> T) -> Vec<T> {
    let (mut all, start) = (vec![], Instant::now());
    while start.elapsed() < Duration::from_millis(ms) {
        let v = read();
        if all.last() != Some(&v) {
            all.push(v);
        }
        wait(4);
    }
    all
}

#[test]
fn la_barra_se_anima_y_descansa() {
    let away = || drop(unsafe { SetCursorPos(400, 300) });
    away();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let count = |what: &str| t.ask("query stats")[what].as_u64().unwrap();
    let still = || until("quieto", || state()["moving"] == false);
    let button = |does: &str| -> Option<Rect> {
        let s = state();
        s["buttons"].as_array().unwrap().iter().find(|b| b["does"] == does).map(|b| rect(&b["rect"]))
    };
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = window("primera", false);
    until("mosaico", || settled(&t, a));
    until("con su botón", || button("App(0)").is_some());
    wait(800);
    still();

    // Al pasar el ratón se enciende poco a poco, y al salir se apaga igual. Para leer un punto
    // de la pantalla hay que esperar al compositor, y mientras pasan uno o dos cuadros: los
    // pasos que se escapan una vez se ven en otra.
    let r = button("App(0)").unwrap();
    let (x, y) = (r.x + r.w / 2, r.y + 3);
    let base = light(x, y);
    let (mut up, mut down) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..6 {
        let before = count("paints");
        let _ = unsafe { SetCursorPos(x, y + 10) };
        let on = follow(300, || light(x, y));
        println!("encender {on:?} con {} dibujos", count("paints") - before);
        assert!(on.is_sorted() && on[on.len() - 1] > base, "{base} {on:?}");
        up.extend(on);
        away();
        let off = follow(600, || light(x, y));
        println!("apagar {off:?}");
        assert!(off.iter().rev().is_sorted() && off[off.len() - 1] == base, "{base} {off:?}");
        down.extend(off);
        still();
    }
    assert!(up.len() >= 4 && down.len() >= 4, "{up:?} {down:?}");
    let _ = unsafe { SetCursorPos(x, y + 10) };
    wait(300);
    capture("ratón");
    away();
    wait(700);
    still();

    // Las dos ventanas son del mismo programa: su botón no se mueve, pero se marca.
    let place = || button("App(0)").map(|r| r.x);
    let home = place();
    let before = count("paints");
    let class = Shape { color: 0x2080E0, ..NORMAL };
    let b = open("segunda", class);
    let moves = follow(1500, place);
    println!("abrir: {moves:?} con {} dibujos", count("paints") - before);
    assert!(count("paints") > before);
    still();

    // Un programa nuevo se hace sitio entre los demás en vez de aparecer de golpe, y al irse
    // vuelven igual. La barra sigue atendiendo mientras las ventanas se preparan para moverse.
    let map = || win::top_level().into_iter().find(|h| win::title(*h) == "Character Map").map(win::id);
    let (mut apart, mut back, mut waits) = (BTreeSet::new(), BTreeSet::new(), vec![]);
    for i in 0..5 {
        let slowest = Cell::new(Duration::ZERO);
        let place = || {
            let asked = Instant::now();
            let x = place();
            slowest.set(slowest.get().max(asked.elapsed()));
            x
        };
        let _ = std::process::Command::new("charmap.exe").spawn();
        let there = follow(2500, place);
        println!("abrir otro programa: {there:?}, y contesta en {:?}", slowest.get());
        waits.push(slowest.take());
        until("otro programa", || map().is_some());
        still();
        if i == 0 {
            capture("abierto");
        }
        close(map().unwrap());
        let here = follow(1500, place);
        println!("cerrarlo: {here:?}, y contesta en {:?}", slowest.get());
        waits.push(slowest.take());
        assert!(there.first() == Some(&home) && here.last() == Some(&home), "{home:?} {there:?} {here:?}");
        apart.extend(there);
        back.extend(here);
        still();
    }
    assert!(apart.len() >= 5 && back.len() >= 5, "{apart:?} {back:?}");
    // Entre un cuadro y el siguiente pasan aquí hasta 30 ms. Con la máquina ocupada alguna
    // respuesta tarda más; si la barra esperase al compositor, tardarían todas.
    assert!(waits.iter().min().unwrap() < &Duration::from_millis(50), "{waits:?}");

    // La marca del escritorio va de uno a otro.
    t.ask("send 2");
    until("dos escritorios", || button("Workspace(2)").is_some());
    wait(600);
    still();
    let before = count("paints");
    t.ask("workspace 2");
    wait(40);
    capture("escritorio");
    wait(700);
    still();
    let frames = count("paints") - before;
    println!("cambiar de escritorio: {frames} dibujos");
    assert!(frames >= 5, "{frames}");

    // Quieta, ni dibuja ni despierta más que por el reloj.
    wait(1500);
    let (paints, wakes) = (count("paints"), count("wakeups"));
    wait(4000);
    let (paints, wakes) = (count("paints") - paints, count("wakeups") - wakes);
    println!("en reposo: {paints} dibujos y {wakes} despertares en 4 s");
    // Cada pregunta de la prueba también lo despierta.
    assert!(paints <= 1 && wakes <= 10, "{paints} {wakes}");

    // Con las animaciones apagadas, todo cambia de una vez.
    let still_config = DEFAULT.replacen("[animations]\nenabled = true", "[animations]\nenabled = false", 1);
    assert_ne!(still_config, DEFAULT);
    std::fs::write(t.dir.join("tessera.toml"), still_config).unwrap();
    wait(1500);
    still();
    let r = button("App(0)").unwrap();
    let (x, y) = (r.x + r.w / 2, r.y + 3);
    let before = count("paints");
    let _ = unsafe { SetCursorPos(x, y + 10) };
    let on = follow(400, || light(x, y));
    println!("sin animaciones: {on:?} con {} dibujos", count("paints") - before);
    assert!(on.len() <= 2 && count("paints") - before <= 2, "{on:?}");
    away();
    close(a);
    close(b);
}
