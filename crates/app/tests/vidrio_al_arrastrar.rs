//! Las ventanas propias siguen al ratón como cualquier otra, con su vidrio y con otros programas debajo. Y también
//! las demás, aunque pasen por encima de un vidrio.
#![cfg(windows)]

mod comun;

use comun::*;
use std::f64::consts::TAU;
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const SECONDS: f64 = 2.0;

fn point(x: i32, y: i32) {
    unsafe { SetCursorPos(x, y) }.unwrap();
}

/// La agarra por el título y no la suelta.
fn grab(h: isize) {
    touch();
    win::to_front(win::hwnd(h));
    until("delante", || win::id(unsafe { GetForegroundWindow() }) == h);
    wait(300);
    let r = win::window_rect(win::hwnd(h)).unwrap();
    point(r.x + r.w / 3, r.y + 16);
    wait(60);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(60);
}

/// Sacude una ventana. Cuántas veces por segundo cambia de sitio.
fn shake(what: &str, h: isize) -> f64 {
    grab(h);
    let place = || win::window_rect(win::hwnd(h)).unwrap();
    let (mut last, mut moves, start) = (place(), 0, Instant::now());
    while start.elapsed().as_secs_f64() < SECONDS {
        let t = start.elapsed();
        let go = |wide: f64, turns: f64| (wide * (t.as_secs_f64() * turns * TAU).sin()) as i32;
        // Lejos de los bordes, donde Windows la ajustaría a media pantalla.
        point(480 + go(200.0, 2.0), 330 + go(90.0, 1.5));
        let now = place();
        moves += i32::from(now != last);
        last = now;
        // Cada 8 ms, como un ratón corriente.
        while start.elapsed() < t + Duration::from_millis(8) {
            std::hint::spin_loop();
        }
    }
    press(MOUSEEVENTF_LEFTUP);
    wait(500);
    let pace = f64::from(moves) / SECONDS;
    println!("{what}: {pace:.0} veces por segundo");
    pace
}

fn put(h: isize, x: i32, y: i32) {
    let _ = unsafe { SetWindowPos(win::hwnd(h), None, x, y, 520, 420, SWP_NOACTIVATE) };
}

/// Los programas de Windows que abre la prueba y cómo se arrastraba antes: al acabar, el escritorio
/// queda como estaba, que detrás vienen otras.
struct Behind {
    windows: Vec<isize>,
    was_whole: bool,
}

impl Behind {
    fn open() -> Self {
        // En Windows Server viene apagado: al arrastrar solo se mueve el contorno.
        let mut was = BOOL::default();
        let _ = unsafe {
            SystemParametersInfoW(
                SPI_GETDRAGFULLWINDOWS,
                0,
                Some((&raw mut was).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        whole(true);
        let mut out = Self { windows: vec![], was_whole: was.as_bool() };
        for what in ["C:\\Windows", "C:\\Windows\\System32", "ms-settings:display"] {
            let was = win::top_level();
            // Se lo pasa al que ya está abierto y se va.
            Command::new("explorer.exe").arg(what).status().unwrap();
            let is_new = |h: &HWND| !was.contains(h) && visible(win::id(*h)) && !win::is_cloaked(*h);
            until_ms(30_000, "un programa de Windows", || {
                let new = win::top_level().into_iter().find(is_new);
                out.windows.extend(new.map(win::id));
                new.is_some()
            });
        }
        wait(4000);
        out
    }
}

impl Drop for Behind {
    fn drop(&mut self) {
        whole(self.was_whole);
        self.windows.iter().for_each(|h| close(*h));
        let start = Instant::now();
        while self.windows.iter().any(|h| visible(*h)) && start.elapsed() < Duration::from_secs(10) {
            wait(50);
        }
    }
}

/// Que se vea entera mientras se arrastra.
fn whole(on: bool) {
    let _ = unsafe { SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, on.into(), None, SPIF_SENDCHANGE) };
}

#[test]
fn siguen_al_raton_aunque_tengan_vidrio() {
    force_effects();
    let _behind = Behind::open();
    let plain = open("otra", NORMAL);
    put(plain, 220, 160);
    wait(1000);
    let usual = shake("una ventana cualquiera", plain);

    // Mientras algo se mueve por ahí, el desenfoque de Windows; al soltarlo, el vidrio claro de siempre.
    let (notes, calc) = (Aparte::notas(DEFAULT, None), Aparte::calculadora(DEFAULT));
    put(calc.hwnd, 400, 200);
    put(notes.hwnd, 100, 120);
    wait(1000);
    let is_calm = |p: &Aparte| p.view()["calm"] == true;
    assert!(!is_calm(&notes) && !is_calm(&calc));
    grab(notes.hwnd);
    for i in 1..=20 {
        point(273 + 5 * i, 136 + i);
        wait(10);
    }
    until("esmerilado", || is_calm(&notes) && is_calm(&calc));
    capture("arrastrando");
    press(MOUSEEVENTF_LEFTUP);
    until("claro otra vez", || !is_calm(&notes) && !is_calm(&calc));
    wait(300);
    capture("soltado");
    drop((notes, calc));

    // Con el mosaico, que además cambia de sitio las otras, y cada programa con su vidrio.
    let _tessera = Tessera::start(DEFAULT);
    let notes = Aparte::notas(DEFAULT, None);
    let calc = Aparte::calculadora(DEFAULT);
    let disk = Aparte::disco(DEFAULT, Some(std::path::Path::new("C:\\Windows\\Fonts")));
    for (p, x) in [(&notes, 220), (&calc, 300), (&disk, 380)] {
        put(p.hwnd, x, 160);
    }
    wait(1500);
    let asked = || notes.view()["asked"].as_u64().unwrap_or(0);
    let before = asked();
    let own = shake("el bloc de notas, con tres programas abiertos", notes.hwnd);
    let looks = asked() - before;
    let over = shake("la cualquiera, encima de los tres", plain);
    close(plain);
    // Cuando el vidrio seguía siendo el claro, 10 y 20 de unas 55, y 21 preguntas.
    assert!(usual > 30.0, "la cualquiera: {usual}");
    assert!(own >= 0.5 * usual, "el bloc de notas: {own} de {usual}");
    assert!(over >= 0.5 * usual, "la que pasa por encima: {over} de {usual}");
    assert!(looks <= 10, "al sacudirla preguntó a Windows {looks} veces");
}
