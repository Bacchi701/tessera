//! Ventanas que se enciman, y capturas de lo que se ve mientras se usa Tessera.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::WindowsAndMessaging::*;

fn apart(a: isize, b: isize) -> bool {
    let (a, b) = (win::visible_rect(hwnd(a)).unwrap(), win::visible_rect(hwnd(b)).unwrap());
    a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y
}

#[test]
fn nada_se_encima() {
    let slow = DEFAULT.replace("duration_ms = 320", "duration_ms = 1000");
    assert_ne!(slow, DEFAULT);
    let t = Tessera::start(&slow);
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));

    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("una ventana", || settled(&t, a));
    wait(1200);
    // Como Steam: declara un mínimo mayor que su mitad de la pantalla (1024 px).
    let b = open("exigente", Shape { color: 0x4060D0, min: (620, 300), ..NORMAL });
    wait(180);
    capture("abrir");
    until("la exigente recibe su mínimo", || settled(&t, a) && settled(&t, b) && apart(a, b));
    assert!(t.tile(b).unwrap().w >= 600, "{:?}", t.tile(b));
    // Impone un mínimo que no declara: hay que aprenderlo.
    let c = open("terca", Shape { color: 0x40A060, min: (420, 420), secret: true, ..NORMAL });
    until("la terca también cabe", || {
        [a, b, c].iter().all(|h| settled(&t, *h))
            && (apart(a, b) || t.tile(a) == t.tile(b))
            && t.tile(c).unwrap().w >= 400
    });
    wait(1200);
    capture("terca");
    // De tamaño invariable: centrada en su hueco y sin redimensionar.
    let fixed = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let d = open("fija", Shape { color: 0x20C0C0, style: fixed, ..NORMAL });
    until("la fija ocupa un hueco", || t.tile(d).is_some_and(|r| r.w < 500) && settled(&t, d));
    wait(1300);
    capture("fija");
    close(b);
    close(c);
    close(d);
    until("de nuevo sola", || settled(&t, a) && !win::top_level().contains(&hwnd(d)));
    let e = open("otra", Shape { color: 0xA040A0, ..NORMAL });
    until("dos", || settled(&t, a) && settled(&t, e) && apart(a, e));
    wait(1200);

    // Cambio de escritorio.
    t.ask("send 2");
    wait(1300);
    t.ask("workspace 2");
    wait(150);
    capture("escritorios");
    until("la otra se va", || visible(e) && !visible(a) && settled(&t, e));
    wait(200);
    capture("reposo");
    println!("{}", t.ask("query stats"));
    close(a);
    close(e);
}
