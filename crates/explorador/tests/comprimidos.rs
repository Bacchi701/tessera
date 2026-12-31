//! Comprimir y extraer desde la ventana: lo que ofrece el menú, el nombre del zip nuevo, lo que lleva dentro y deshacerlo.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod documentos;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::time::Instant;
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const PACK: &str = "Comprimir en un zip";
const UNPACK: &str = "Extraer";

/// Lo que va dentro.
const INSIDE: [(&str, &str); 3] = [("a.txt", "a"), (r"dos\ñandú 日本.txt", "1"), (r"dos\más\b.txt", "b")];

#[test]
fn se_comprime_y_se_extrae() {
    let dir = Place::new("explorador-comprimidos");
    let own = Place(dir.folder("cosas"));
    for (name, what) in INSIDE {
        own.file(name, what);
    }
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ["dos", "a.txt"]);
    e.when("delante", |v| v["front"] == true);

    // Todo lo que hay. Se llama como aquello en lo que se abre el menú, y se puede escribir otro nombre.
    chord(&[VK_CONTROL, VK_A]);
    let v = menu(&e, "a.txt");
    assert!(list(&v, "picked").len() == 2 && !items(&v).contains(&UNPACK), "{:?}", items(&v));
    capture("z-comprimir");
    let start = Instant::now();
    e.choose(PACK);
    let v = e.when("su nombre", |v| writing(v, "a"));
    println!("comprimido en {:?}", start.elapsed());
    assert_eq!(list(&v, "picked"), ["a.zip"]);
    wait(300);
    capture("z-nombre");
    write("todo");
    tap(VK_RETURN);
    are(&e, &own, "", &["dos", "a.txt", "todo.zip"]);

    // Lo mismo que había, en una carpeta que se llama como él.
    let v = menu(&e, "todo.zip");
    let all = items(&v);
    let i = all.iter().position(|t| *t == UNPACK).unwrap();
    assert!(all[i - 1].starts_with("Abrir con") && all[i + 1] == "Vista rápida", "{all:?}");
    capture("z-extraer");
    let start = Instant::now();
    e.choose(UNPACK);
    let v = e.when("extraído", |v| list(v, "picked") == ["todo"]);
    println!("extraído en {:?}", start.elapsed());
    assert_eq!(v["note"], Value::Null);
    are(&e, &own, "", &["dos", "todo", "a.txt", "todo.zip"]);
    for (name, what) in INSIDE {
        assert_eq!(own.read(&format!(r"todo\{name}")).as_deref(), Some(what), "{name}");
    }

    back(&e, VK_Z, "Deshecho: extraer «todo.zip»");
    are(&e, &own, "", &["dos", "a.txt", "todo.zip"]);
    back(&e, VK_Z, "Deshecho: cambiar el nombre de «a.zip»");
    back(&e, VK_Z, "Deshecho: comprimir 2 elementos");
    are(&e, &own, "", &["dos", "a.txt"]);
    back(&e, VK_Y, "Hecho otra vez: comprimir 2 elementos");
    are(&e, &own, "", &["dos", "a.txt", "a.zip"]);

    // Uno con un archivo solo, que queda tal cual, y uno que no se puede abrir.
    std::fs::write(own.at("b.zip"), documentos::zip(&[("una.txt", "1")])).unwrap();
    own.file("roto.zip", "esto no es un zip");
    e.when("los otros dos", |v| names(v).len() == 5);
    menu(&e, "b.zip");
    e.choose(UNPACK);
    e.when("extraído", |v| list(v, "picked") == ["una.txt"]);
    assert_eq!(own.read("una.txt").as_deref(), Some("1"));
    menu(&e, "roto.zip");
    e.choose(UNPACK);
    says(&e, "No se ha podido sacar nada de «roto.zip»");
    wait(300);
    capture("z-roto");
    are(&e, &own, "", &["dos", "a.txt", "a.zip", "b.zip", "roto.zip", "una.txt"]);

    dir.is_silent(&["cosas", ".zip", ".txt", "ñandú", "explorador-comprimidos"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Abre su menú con el botón derecho.
fn menu(e: &Aparte, name: &str) -> Value {
    let i = names(&e.view()).iter().position(|n| *n == name).unwrap();
    let (x, y) = e.button(&act(Act::Item(i)));
    right_click(x, y);
    let v = e.when(&format!("el menú de «{name}»"), |v| items(v).contains(&PACK));
    wait(300);
    v
}
