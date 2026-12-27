//! El visor de fotos de principio a fin, con el programa de verdad.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod muestras;

use comun::*;
use muestras::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDOWN, WM_LBUTTONUP};

const MIDDLES: [(f64, f64); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];

/// En qué punto de la pantalla cae uno de la foto, dicho en partes de su ancho y de su alto.
fn spot(v: &Value, (x, y): (f64, f64)) -> (i32, i32) {
    let (p, n) = (&v["photo"], |v: &Value| v.as_f64().unwrap());
    let at = |from: &str, long: &str, k: f64, origin: &Value| n(&p[from]) + n(&p[long]) * k + n(origin);
    (at("x", "w", x, &v["origin"][0]) as i32, at("y", "h", y, &v["origin"][1]) as i32)
}

/// Sus cuatro cuartos se ven en su sitio, los que caigan dentro de la ventana.
fn is_drawn(v: &Value, colors: [[u8; 3]; 4]) -> bool {
    let room = |i: usize| v["origin"][i].as_i64().unwrap() as i32..;
    let inside = |(x, y): (i32, i32)| {
        let long = |i: usize| v["room"][i].as_i64().unwrap() as i32;
        room(0).contains(&x) && room(1).contains(&y) && x < room(0).start + long(0) && y < room(1).start + long(1)
    };
    let spots: Vec<_> = MIDDLES.iter().map(|m| spot(v, *m)).zip(colors).filter(|(at, _)| inside(*at)).collect();
    let seen = pixels(&spots.iter().map(|s| s.0).collect::<Vec<_>>());
    let near = |seen: u32, want: [u8; 3]| {
        let part = |i: usize| (seen >> (16 - 8 * i)) as u8;
        (0..3).all(|i| part(i).abs_diff(want[i]) <= 8)
    };
    let good = spots.iter().zip(&seen).all(|((_, want), seen)| near(*seen, *want));
    if !good {
        println!("se ve {seen:06x?} en {spots:?}");
    }
    good && !spots.is_empty()
}

struct Visor(Aparte);

impl Visor {
    fn view(&self) -> Value {
        self.0.view()
    }
    /// Espera a que esté esa foto, quieta y del todo leída.
    fn at(&self, name: &str) -> Value {
        let ready = |v: &Value| {
            let p = &v["photo"];
            v["name"] == name
                && v["waiting"] == false
                && v["leaving"] == 0
                && v["held"] == false
                && p["moves"] == false
                && p["asked"] == false
        };
        self.when(name, ready)
    }
    fn when(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        until(what, || {
            last = self.view();
            f(&last)
        });
        last
    }
    fn button(&self, act: &str) -> Option<(i32, i32)> {
        let v = self.view();
        let b = v["buttons"].as_array()?.iter().find(|b| b["act"] == act)?.clone();
        Some(rect(&b["rect"]).center())
    }
    /// Lleva el ratón a la foto y pulsa un botón de los de abajo.
    fn press(&self, act: &str) {
        let v = self.view();
        let middle = |i: usize| (v["origin"][i].as_i64().unwrap() + v["room"][i].as_i64().unwrap() / 2) as i32;
        glide((middle(0), middle(1)));
        until(act, || self.button(act).is_some());
        let (x, y) = self.button(act).unwrap();
        glide((x, y));
        click(x, y);
    }
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Una carpeta con un poco de todo.
fn fill(dir: &Place) {
    jpeg(&dir.at("1.jpg"), (2400, 1600), &quarters(2400, 1600));
    dir.put("2.png", &png(400, 300, 8, 2, &quarters(400, 300), &[]));
    let turned = jpeg(&dir.at("3 girada.jpg"), (640, 400), &quarters(640, 400));
    dir.put("3 girada.jpg", &with_orientation(&turned, 6));
    let cell = |color| gif_cell((0, 0, 200, 120), 40, 0, color);
    dir.put("4.gif", &gif((200, 120), &[cell(1), cell(2), cell(3)]));
    dir.put("5 rota.jpg", b"esto no es una foto");
    // Medio transparente: se ve lo que tiene detrás.
    let clear = |x, y| [&quarter(x, y, 300, 200)[..], &[128]].concat();
    dir.put("10.png", &png(300, 200, 8, 6, &points(300, 200, clear), &[]));
    dir.put("notas.txt", b"nada que ver");
}

#[test]
fn visor() {
    let dir = Place::new("visor");
    fill(&dir);
    let start = Instant::now();
    let mut t = Visor(Aparte::fotos(DEFAULT, Some(&dir.at("2.png"))));
    println!("la ventana sale en {:?}", start.elapsed());

    // Lo primero que se ve ya es la foto, y enseguida se sabe cuál es de todas.
    let v = t.view();
    println!("{v}");
    assert!(!v["photo"].is_null(), "la ventana sale vacía");
    let v = t.when("la carpeta", |v| v["place"] == json!([2, 6]));
    assert_eq!((&v["photo"]["zoom"], &v["photo"]["fits"]), (&json!(1.0), &json!(true)), "pequeña, no se agranda");
    until("la foto en la pantalla", || is_drawn(&t.view(), COLORS));
    let title = win::title(hwnd(t.0.hwnd));
    assert!(title.starts_with("2.png · 2 ") && title.ends_with(" 6"), "{title}");
    capture("v-pequena");

    pasar(&t);
    mirar_de_cerca(&t);
    a_pantalla_completa(&t);
    copiar(&t);
    lo_que_cambia_fuera(&t, &dir);
    borrar(&t, &dir);

    // Otra a la vez, y sin foto.
    let empty = Visor(Aparte::fotos(DEFAULT, None));
    let v = empty.when("vacía", |v| v["trouble"] == "Empty");
    assert!(v["buttons"].as_array().unwrap().iter().any(|b| b["act"] == "Choose"), "{v}");
    wait(400);
    capture("v-vacia");
    drop(empty);

    // Escape la cierra y no queda nada.
    win::to_front(hwnd(t.0.hwnd));
    until("delante", || front() == t.0.hwnd);
    tap(VK_ESCAPE);
    until_ms(1500, "proceso fuera", || t.0.child.try_wait().unwrap().is_some());
}

/// Con los botones, con las teclas y hasta las puntas.
fn pasar(t: &Visor) {
    t.press("Go(Next)");
    let v = t.at("3 girada.jpg");
    assert_eq!((&v["place"], &v["photo"]["turns"]), (&json!([3, 6]), &json!(1)));
    until("derecha, como se hizo", || is_drawn(&t.view(), [BLUE, RED, SAND, GREEN]));
    assert!(number(&v["bar"]) > 0.0, "los botones siguen mientras el ratón esté encima");
    capture("v-girada");
    // Al dejar quieto el ratón sobre la foto, se van.
    glide(spot(&v, (0.5, 0.2)));
    t.when("sin botones", |v| v["bar"] == 0.0 && v["buttons"].as_array().unwrap().is_empty());

    tap(VK_RIGHT);
    t.when("se mueve", |v| v["name"] == "4.gif" && v["photo"]["film"] == true);
    let middle = || pixels(&[spot(&t.view(), (0.5, 0.5))])[0];
    for color in [GREEN, BLUE, RED] {
        let color = color.iter().fold(0, |all, c| all << 8 | *c as u32);
        until(&format!("le toca {color:06x}"), || middle() == color);
    }
    // La que no se puede ver dice por qué, y se puede seguir.
    tap(VK_RIGHT);
    let v = t.when("no se puede", |v| v["name"] == "5 rota.jpg" && !v["trouble"].is_null());
    println!("la rota: {}", v["trouble"]);
    assert!(number(&v["bar"]) >= 0.0 && v["photo"].is_null());
    wait(500);
    capture("v-rota");
    tap(VK_SPACE);
    let v = t.at("10.png");
    let half = |c: u8| (c as f32 * 0.5 + 0x76 as f32 * 0.5).round() as u8;
    until("transparente", || is_drawn(&t.view(), COLORS.map(|c| c.map(half))));
    assert_eq!(v["place"], json!([6, 6]));
    capture("v-transparente");
    tap(VK_RIGHT);
    wait(300);
    assert_eq!(t.view()["name"], "10.png", "no hay más");
    tap(VK_HOME);
    let v = t.at("1.jpg");
    assert_eq!(v["place"], json!([1, 6]));
    // Entera, y leída al tamaño al que se ve.
    let (zoom, level) = (number(&v["photo"]["zoom"]), number(&v["photo"]["level"][0]));
    assert!(v["photo"]["fits"] == true && zoom < 1.0 && (level - 2400.0 * zoom).abs() <= 1.0, "{v}");
    until("grande", || is_drawn(&t.view(), COLORS));
    capture("v-grande");
}

/// La rueda, el arrastre, el doble clic y girar.
fn mirar_de_cerca(t: &Visor) {
    let before = t.view();
    let point = spot(&before, (0.3, 0.4));
    glide(point);
    let zoom = |v: &Value| number(&v["photo"]["zoom"]);
    (0..3).for_each(|_| wheel(-1.0));
    let v = t.when("más cerca", |v| (zoom(v) / zoom(&before) - 1.25f64.powi(3)).abs() < 0.01);
    let now = spot(&v, (0.3, 0.4));
    assert!(
        (now.0 - point.0).abs() <= 1 && (now.1 - point.1).abs() <= 1,
        "se va de debajo del ratón: {point:?} {now:?}"
    );
    // Y enseguida se lee con el detalle que toca.
    let v = t.at("1.jpg");
    let level = number(&v["photo"]["part"][0][0]);
    assert!((level - 2400.0 * zoom(&v)).abs() <= 1.0, "{v}");
    until("la foto ampliada", || is_drawn(&t.view(), COLORS));
    capture("v-cerca");

    // Se arrastra con el ratón, y al soltarla en marcha sigue un poco.
    let across = |v: &Value| number(&v["photo"]["x"]);
    let from = across(&v);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(30);
    glide((point.0 - 60, point.1));
    t.when("va con el ratón", |v| (across(v) - from + 60.0).abs() <= 1.0);
    glide((point.0 - 120, point.1));
    press(MOUSEEVENTF_LEFTUP);
    let after = across(&t.at("1.jpg"));
    println!("arrastrada 120 desde {from}, se para en {after}");
    assert!(after < from - 125.0, "no sigue");
    // Windows puede avisar de que se suelta sin haber avisado del último movimiento: cuenta igual.
    let from = across(&t.view());
    tell(t.0.hwnd, WM_LBUTTONDOWN, point);
    wait(150);
    tell(t.0.hwnd, WM_LBUTTONUP, (point.0 + 40, point.1));
    wait(100);
    let after = across(&t.at("1.jpg"));
    assert!((after - from - 40.0).abs() <= 1.0, "iba a 40 de {from} y está en {after}");

    // Doble clic: entera, y otra vez, punto por punto.
    let twice = || {
        let at = spot(&t.view(), (0.5, 0.5));
        click(at.0, at.1);
        click(at.0, at.1);
        wait(700);
    };
    twice();
    assert_eq!(t.at("1.jpg")["photo"]["fits"], true);
    twice();
    let v = t.at("1.jpg");
    assert_eq!((zoom(&v), &v["photo"]["part"][0]), (1.0, &json!([2400, 1600])));
    tap(VK_0);
    t.when("entera", |v| v["photo"]["fits"] == true && v["photo"]["moves"] == false);

    tap(VK_R);
    let v = t.when("girada", |v| v["photo"]["turns"] == 1 && v["photo"]["moves"] == false);
    assert!(v["photo"]["fits"] == true && number(&v["photo"]["h"]) > number(&v["photo"]["w"]), "{v}");
    until("girada en la pantalla", || is_drawn(&t.view(), [BLUE, RED, SAND, GREEN]));
    chord(&[VK_SHIFT, VK_R]);
    t.when("como estaba", |v| v["photo"]["turns"] == 0 && v["photo"]["moves"] == false);
    until("derecha en la pantalla", || is_drawn(&t.view(), COLORS));
}

fn a_pantalla_completa(t: &Visor) {
    let before = win::window_rect(hwnd(t.0.hwnd));
    tap(VK_F11);
    let v = t.when("completa", |v| v["full"] == true && v["photo"]["moves"] == false && v["photo"]["asked"] == false);
    let screen = win::screens()[0].full;
    assert_eq!((&v["origin"], &v["room"]), (&json!([0, 0]), &json!([screen.w, screen.h])));
    until("ocupa la pantalla", || is_drawn(&t.view(), COLORS));
    // Lo que sobra, negro.
    let (x, y) = (number(&v["photo"]["x"]), number(&v["photo"]["y"]));
    let corner = if y > 4.0 { (screen.w / 2, y as i32 / 2) } else { (x as i32 / 2, screen.h / 2) };
    until("negro", || pixels(&[corner]) == [0]);
    glide((screen.w / 2, screen.h / 2));
    glide((screen.w / 2 + 5, screen.h / 2));
    t.when("con botones", |v| v["bar"] == 1.0);
    capture("v-completa");
    tap(VK_ESCAPE);
    t.when("como antes", |v| v["full"] == false && v["photo"]["moves"] == false);
    assert_eq!(win::window_rect(hwnd(t.0.hwnd)), before);
}

/// Desde el menú de clic derecho.
fn copiar(t: &Visor) {
    let (x, y) = spot(&t.view(), (0.6, 0.3));
    right_click(x, y);
    t.when("el menú", |v| !v["menu"].is_null());
    wait(300);
    capture("v-menu");
    t.0.choose("Cop");
    let v = t.when("lo dice", |v| v["note"].as_str().is_some_and(|n| !n.is_empty()));
    println!("aviso: {}", v["note"]);
    until("en el portapapeles", || unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok());
    capture("v-aviso");
    t.when("el aviso se va", |v| v["note"] == "");
}

/// Otro programa guarda la foto, o añade otra a la carpeta.
fn lo_que_cambia_fuera(t: &Visor, dir: &Place) {
    let other = open("otra ventana", NORMAL);
    until("la otra delante", || front() == other);
    wait(1100);
    jpeg(&dir.at("1.jpg"), (900, 600), &quarters(900, 600));
    dir.put("0.png", &png(64, 64, 8, 2, &quarters(64, 64), &[]));
    close(other);
    win::to_front(hwnd(t.0.hwnd));
    until("vuelve delante", || front() == t.0.hwnd);
    let v = t.when("la nueva", |v| v["photo"]["raw"] == json!([900, 600]) && v["place"] == json!([2, 7]));
    assert_eq!(v["name"], "1.jpg");
    // Y si la quita, sigue en la que ocupa su lugar.
    let other = open("otra ventana", NORMAL);
    until("la otra delante", || front() == other);
    std::fs::remove_file(dir.at("1.jpg")).unwrap();
    // Si vuelve en unos milisegundos, Windows no le llega a decir al visor que se había ido.
    wait(300);
    close(other);
    win::to_front(hwnd(t.0.hwnd));
    let v = t.at("2.png");
    assert_eq!(v["place"], json!([2, 6]));
}

/// A la Papelera.
fn borrar(t: &Visor, dir: &Place) {
    let is_there = |name: &str| Path::exists(&dir.at(name));
    assert!(is_there("2.png") && is_there("3 girada.jpg"));
    until("delante", || front() == t.0.hwnd);
    let start = Instant::now();
    tap(VK_DELETE);
    let v = t.at("3 girada.jpg");
    println!("borrada en {:?}: {}", start.elapsed(), v["note"]);
    assert!(!is_there("2.png") && is_there("3 girada.jpg"));
    assert_eq!(v["place"], json!([2, 5]));
}
