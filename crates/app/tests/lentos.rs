//! Programas que tardan en atender: los que están cargando, los que no responden y los
//! que se enseñan antes de tener título.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const SLOW: Shape = Shape { color: 0x40C040, busy: 2500, ..NORMAL };

#[test]
fn los_lentos_no_quedan_encima() {
    let t = Tessera::start(DEFAULT);
    let a = window("una ventana", false);
    until("mosaico", || settled(&t, a));
    let alone = t.tile(a);
    let shut = |h: isize| {
        close(h);
        until("hueco ocupado", || t.tile(a) == alone && settled(&t, a));
        let _ = unsafe { SetForegroundWindow(hwnd(a)) };
        wait(500);
    };

    // Lo que le toca a una ventana que atiende enseguida.
    let b = window("rápida", false);
    until("rápida en su sitio", || settled(&t, b) && settled(&t, a));
    let (first, second) = (t.tile(a).unwrap(), t.tile(b).unwrap());
    let (x, y) = second.center();
    shut(b);

    // Mientras un programa carga, su ventana ya se ve en su hueco aunque siga donde se abrió.
    let start = Instant::now();
    let c = open("lenta", SLOW);
    until("hueco para la lenta", || t.tile(c) == Some(second));
    wait(Duration::from_millis(900).saturating_sub(start.elapsed()).as_millis() as u64);
    let (seen, real) = (pixel(x, y), win::visible_rect(hwnd(c)));
    println!("a los {:?} se ve {seen:06x} en su hueco y está en {real:?}", start.elapsed());
    capture("lenta");
    assert_ne!(real, Some(second), "aún no se ha movido");
    assert_eq!(seen, SLOW.color, "pero se ve en su hueco");
    // La tardanza no se toma por un tamaño mínimo.
    until("lenta en su sitio", || settled(&t, c));
    wait(1000);
    assert_eq!((t.tile(a), t.tile(c)), (Some(first), Some(second)));
    assert!(settled(&t, a) && settled(&t, c));
    shut(c);

    // El mínimo que declara cuando por fin atiende sí se tiene en cuenta.
    let c = open("lenta y ancha", Shape { min: (620, 300), busy: 800, ..SLOW });
    until("hueco a su medida", || t.tile(c).is_some_and(|r| r.w >= 600) && settled(&t, c) && settled(&t, a));
    shut(c);

    // Si no responde, Windows enseña en su lugar una ventana que no se puede mover. La
    // de verdad conserva su hueco y su botón.
    let c = open("colgada", Shape { busy: 8000, ..SLOW });
    until("hueco para la colgada", || t.tile(c) == Some(second));
    let ghost = || win::top_level().into_iter().find(|h| win::class(*h) == "Ghost").map(id);
    let buttons = || t.ask("query state")["apps"].as_array().unwrap().len();
    let before = buttons();
    until("no responde", || unsafe { IsHungAppWindow(hwnd(c)) }.as_bool());
    let r = win::visible_rect(hwnd(c)).unwrap();
    click(r.x + r.w / 2, r.y + 12);
    until("la de Windows", || ghost().is_some());
    wait(700);
    capture("colgada");
    println!("sustituta {:?} de {c}, botones {before} y {}", ghost(), buttons());
    assert!(ghost().is_none_or(|g| t.tile(g).is_none()));
    assert_eq!((t.tile(c), buttons()), (Some(second), before));
    until("colgada en su sitio", || ghost().is_none() && settled(&t, c));
    shut(c);

    // Un título que llega tarde.
    let c = open("", NORMAL);
    wait(1200);
    println!("sin título: hueco {:?}", t.tile(c));
    unsafe { SetWindowTextW(hwnd(c), w!("ya tiene título")).unwrap() };
    until("en el mosaico al tener título", || settled(&t, c) && t.tile(c) == Some(second));
    shut(c);
    close(a);
}
