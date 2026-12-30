//! La vista rápida, con la barra espaciadora: qué se ve de cada archivo, pasar de uno a otro y cerrarla.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;
#[path = "../../fotos/tests/muestras/mod.rs"]
mod muestras;

use ayudas::*;
use comun::*;
use muestras::{BLUE, GREEN, RED, SAND, png, points, quarters};
use serde_json::Value;
use std::time::Instant;
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn se_ve_lo_que_hay_dentro() {
    let dir = Place::new("explorador-vista");
    let own = Place(dir.folder("cosas"));
    own.file("a.txt", "¿Qué tal, Ñandú? 😀\nhasta luego");
    let line = |i: usize| format!("línea {i} {}\n", "ab ".repeat(i * 7 % 24));
    own.file("b.txt", &(0..300).map(line).collect::<String>());
    own.file("c.dat", "\0\x01\0\x02");
    for (name, text) in [("uno.txt", "hola"), (r"sub\dos.txt", "adiós"), (r"sub\otra\tres.txt", "")] {
        own.file(&format!(r"carpeta\{name}"), text);
    }
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ["carpeta", "a.txt", "b.txt", "c.dat"]);
    e.when("delante", |v| v["front"] == true);

    los_textos(&e, &own);
    lo_demas(&e, &own);
    como_se_cierra(&e, &own);
    leave(&e, &dir);
    las_imagenes(&e, &dir);

    dir.is_silent(&["cosas", "a.txt", "Ñandú", "línea", "carpeta", "explorador-vista", "fotos", "a.png"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Espera a que se vea ese y a que se sepa lo que hay dentro.
fn sees(e: &Aparte, own: &Place, name: &str, inside: &str) -> Value {
    let path = own.at(name);
    let is =
        |v: &Value| v["peek"]["path"] == path.to_str().unwrap() && v["peek"]["inside"] == format!("Some({inside})");
    e.when(&format!("«{name}»: {inside}"), is)
}

fn is_shut(e: &Aparte) {
    e.when("cerrada", |v| v["peek"].is_null());
}

/// Hace algo y dice qué parte de la ventana cambia, cuando se para.
fn moves(e: &Aparte, f: impl FnOnce()) -> f32 {
    let r = e.place(&act(Act::Peeked)).unwrap();
    let was = snap();
    f();
    e.when("quieta", |v| v["going"] == false);
    wait(100);
    changed(&was, &snap(), r)
}

fn los_textos(e: &Aparte, own: &Place) {
    pick(e, "a.txt");
    tap(VK_SPACE);
    let text = |goes_on: bool| format!("Text {{ start: \"\", goes_on: {goes_on} }}");
    let v = sees(e, own, "a.txt", &text(false));
    assert_eq!(v["peek"]["text"], "¿Qué tal, Ñandú? 😀\nhasta luego");
    wait(100);
    capture("v-texto");
    // Si cambia mientras se ve, se vuelve a leer.
    own.file("a.txt", "otra cosa");
    e.when("lo nuevo", |v| v["peek"]["text"] == "otra cosa");
    // Lo que cabe entero no se mueve.
    let still = moves(e, || wheel(3.0));
    assert!(still < 0.001, "{still}");

    tap(VK_RIGHT);
    let v = sees(e, own, "b.txt", &text(false));
    assert!(v["peek"]["text"].as_str().unwrap().starts_with("línea 0 \nlínea 1 ab "), "{v}");
    assert_eq!(list(&v, "picked"), ["b.txt"]);
    wait(100);
    capture("v-largo");
    let wheeled = moves(e, || wheel(3.0));
    let paged = moves(e, || tap(VK_NEXT));
    // Con la barra, hasta abajo del todo.
    let bar = e.place(&act(Act::PeekBar)).unwrap();
    let dragged = moves(e, || click(bar.center().0, bar.bottom() - 3));
    println!("de la tarjeta cambia: con la rueda {wheeled}, con una página {paged} y con la barra {dragged}");
    assert!([wheeled, paged, dragged].iter().all(|part| *part > 0.01));
    capture("v-largo-abajo");
    // La lista de debajo sigue donde estaba.
    assert_eq!(e.view()["peek"]["path"], own.at("b.txt").to_str().unwrap());
}

fn lo_demas(e: &Aparte, own: &Place) {
    tap(VK_RIGHT);
    sees(e, own, "c.dat", "Nothing");
    wait(200);
    capture("v-nada");
    for _ in 0..3 {
        tap(VK_LEFT);
    }
    sees(e, own, "carpeta", "Folder { folders: 2, files: 3, bytes: 10, is_over: true }");
    wait(100);
    capture("v-carpeta");
}

/// Hace algo y espera a que en esos sitios, contando desde ese, se vean esos colores. Dice lo que ha tardado.
fn shows(what: &str, (x, y): (i32, i32), all: &[((i32, i32), [u8; 3])], f: impl FnOnce()) {
    let at: Vec<_> = all.iter().map(|((dx, dy), _)| (x + dx, y + dy)).collect();
    let is_near =
        |seen: &u32, want: &[u8; 3]| seen.to_be_bytes()[1..].iter().zip(want).all(|(a, b)| a.abs_diff(*b) < 5);
    let start = Instant::now();
    f();
    until(what, || pixels(&at).iter().zip(all).all(|(seen, (_, want))| is_near(seen, want)));
    println!("{what}: a los {:?}", start.elapsed());
}

fn las_imagenes(e: &Aparte, dir: &Place) {
    let own = Place(dir.folder("fotos"));
    let put = |name: &str, all: &[u8]| std::fs::write(own.at(name), all).unwrap();
    put("a.png", &png(1500, 1000, 8, 2, &quarters(1500, 1000), &[]));
    put("b.png", &png(700, 2100, 8, 2, &points(700, 2100, |_, _| GREEN.to_vec()), &[]));
    let clear = points(60, 40, |x, _| if x < 30 { [&RED[..], &[255]].concat() } else { vec![0; 4] });
    put("c.png", &png(60, 40, 8, 6, &clear, &[]));
    put("d.png", b"nada");
    own.file("e.txt", "un texto");
    enter(e, dir, "fotos");
    pick(e, "e.txt");
    tap(VK_SPACE);
    sees(e, &own, "e.txt", "Text { start: \"\", goes_on: false }");
    wait(100);
    // El medio de lo que se ve: por encima hay 12 puntos más que por debajo.
    let card = e.place(&act(Act::Peeked)).unwrap();
    let mid = (card.center().0, card.center().1 + 6);
    let [_, r, g, b] = pixels(&[(card.x + 20, mid.1 + 100)])[0].to_be_bytes();
    let (back, ready) = ([r, g, b], || _ = e.when("todas", |v| v["missing"] == 0 && v["drawn"] == true));
    tap(VK_ESCAPE);
    is_shut(e);

    pick(e, "a.png");
    let first = [((-200, -150), RED), ((200, -150), GREEN), ((-200, 150), BLUE), ((200, 150), SAND), ((420, 0), back)];
    shows("la primera foto", mid, &first, || tap(VK_SPACE));
    sees(e, &own, "a.png", "Picture");
    capture("v-foto");
    // La siguiente se pide antes de que haga falta.
    ready();
    let high = [((0, -200), GREEN), ((0, 200), GREEN), ((-200, 0), back), ((200, 0), back)];
    shows("la segunda, que ya estaba", mid, &high, || tap(VK_RIGHT));
    capture("v-alta");
    ready();
    // Una pequeña se ve a su tamaño, y por donde no tapa hay un gris.
    let gray = [0x76; 3];
    let clear =
        [((-28, -18), RED), ((-3, 18), RED), ((3, -18), gray), ((28, 18), gray), ((0, -24), back), ((34, 0), back)];
    shows("una pequeña", mid, &clear, || tap(VK_RIGHT));
    capture("v-clara");
    // De una rota, su icono.
    tap(VK_RIGHT);
    sees(e, &own, "d.png", "Picture");
    ready();
    wait(100);
    capture("v-rota");
    for _ in 0..2 {
        tap(VK_LEFT);
    }
    shows("otra vez la primera", mid, &first, || tap(VK_LEFT));
    tap(VK_ESCAPE);
    is_shut(e);
}

fn como_se_cierra(e: &Aparte, own: &Place) {
    tap(VK_ESCAPE);
    is_shut(e);
    // Aunque se deje apretada, la barra espaciadora solo hace algo una vez.
    for _ in 0..4 {
        key(VK_SPACE, true);
    }
    key(VK_SPACE, false);
    sees(e, own, "carpeta", "Folder { folders: 2, files: 3, bytes: 10, is_over: true }");
    wait(300);
    assert!(!e.view()["peek"].is_null());
    tap(VK_SPACE);
    is_shut(e);
    // Con su botón, y pulsando fuera de ella. Debajo no se elige nada.
    for outside in [false, true] {
        tap(VK_SPACE);
        sees(e, own, "carpeta", "Folder { folders: 2, files: 3, bytes: 10, is_over: true }");
        let card = e.place(&act(Act::Peeked)).unwrap();
        if outside {
            click(card.center().0, card.bottom() + 10);
        } else {
            // Están los dos: lo de detrás y el botón, que va encima.
            click(card.right() - 20, card.y + 20);
        }
        is_shut(e);
        assert_eq!(list(&e.view(), "picked"), ["carpeta"]);
    }
}
