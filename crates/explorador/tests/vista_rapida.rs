//! La vista rápida, con la barra espaciadora: qué se ve de cada archivo, pasar de uno a otro y cerrarla.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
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

    dir.is_silent(&["cosas", "a.txt", "Ñandú", "línea", "carpeta", "explorador-vista"]);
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
