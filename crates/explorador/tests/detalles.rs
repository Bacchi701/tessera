//! El panel de detalles: cómo se pone y se quita, lo que se lee de cada cosa, su foto y su ancho.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod documentos;
#[path = "../../fotos/tests/muestras/mod.rs"]
mod muestras;

use ayudas::*;
use comun::*;
use documentos::sound;
use muestras::{BLUE, GREEN, RED, SAND, png, quarters};
use serde_json::Value;
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn se_ven_los_datos() {
    with_photos();
    let dir = Place::new("explorador-detalles");
    let own = Place(dir.folder("cosas"));
    own.file(r"carpeta\uno.txt", "hola");
    own.file("hoja.txt", "¿Qué tal, Ñandú?");
    std::fs::write(own.at("foto.png"), png(1500, 1000, 8, 2, &quarters(1500, 1000), &[])).unwrap();
    std::fs::write(own.at("sonido.wav"), sound(10)).unwrap();

    let mut e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ["carpeta", "foto.png", "hoja.txt", "sonido.wav"]);
    e.when("delante", |v| v["front"] == true);
    assert!(e.view()["facts"].is_null());
    chord(&[VK_MENU, VK_P]);
    // Sin nada elegido, la carpeta.
    let parent = dir.0.to_str().unwrap();
    tells(&e, &["cosas", "Ubicación", parent, "Contiene", "3 archivos, 1 carpeta · "], "aqui");
    lo_elegido(&e, &own);
    let edge = la_foto(&e, &own);
    // Con su botón se quita y se pone.
    e.press(&act(Act::Facts));
    e.when("sin él", |v| v["facts"].is_null());
    e.press(&act(Act::Facts));
    e.when("con él", |v| v["facts"].is_array());
    chord(&[VK_CONTROL, VK_SHIFT, VK_W]);
    until("cerrada", || e.child.try_wait().unwrap().is_some());
    drop(e);

    // La próxima vez sigue ahí, igual de ancho.
    dir.file("tessera.toml", &light_theme());
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    at(&e, &own.0);
    e.when("delante", |v| v["front"] == true);
    assert_eq!(e.place(&act(Act::FactsEdge)), Some(edge));
    pick(&e, "foto.png");
    tells(&e, &["foto", "Dimensions", "900 × 900"], "claro");
    drop(e);
    dir.is_silent(&["cosas", "carpeta", "hoja", "foto", "sonido", "explorador-detalles", "900"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Espera a que en el panel se lea todo eso, por ese orden, y a que no falte nada por saber. Los renglones se parten por
/// donde toque, y por eso los espacios no cuentan. En esta máquina las extensiones no se enseñan. Después guarda lo que se
/// ve.
fn tells(e: &Aparte, all: &[&str], picture: &str) -> Value {
    let plain = |text: &str| text.split_whitespace().collect::<String>();
    let is = |v: &Value| {
        let text = plain(&v["facts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<String>());
        let has = |from: usize, own: &&str| text[from..].find(&plain(own)).map(|at| from + at + plain(own).len());
        v["missing"] == 0 && v["drawn"] == true && all.iter().try_fold(0, has).is_some()
    };
    let v = e.when(&format!("{all:?}"), is);
    println!("{}", v["facts"]);
    wait(100);
    capture(&format!("d-{picture}"));
    v
}

fn lo_elegido(e: &Aparte, own: &Place) {
    pick(e, "sonido.wav");
    let dates = ["Modificado", "Hoy,", "Creado", "Hoy,"];
    let sound = [&["sonido", "Tipo", "Tamaño", "79 KB"][..], &dates, &["Length", "00:00:10", "Bit rate", "64kbps"]];
    let v = tells(e, &sound.concat(), "sonido");
    assert_eq!(list(&v, "facts").len(), 13);
    pick(e, "hoja.txt");
    // De un texto no hay nada más que decir: el nombre y cuatro datos.
    let v = tells(e, &[&["hoja", "Tipo", "Tamaño", "1 KB"][..], &dates].concat(), "hoja");
    assert_eq!(list(&v, "facts").len(), 9);
    // Si cambia mientras se ve, también aquí.
    own.file("hoja.txt", &"a ".repeat(4096));
    tells(e, &["hoja", "Tamaño", "8 KB"], "hoja-otra");
    pick(e, "carpeta");
    tells(e, &["carpeta", "Tipo", "Modificado", "Creado"], "carpeta");
    chord(&[VK_CONTROL, VK_E]);
    tells(e, &["4 elementos elegidos", "Tipo", "3 archivos, 1 carpeta"], "varios");
}

/// La foto se ve entera en su hueco, y crece al ensancharlo. Dice dónde queda el borde del panel.
fn la_foto(e: &Aparte, own: &Place) -> Rect {
    let quarters_at = |w: i32, h: i32| [((-w, -h), RED), ((w, -h), GREEN), ((-w, h), BLUE), ((w, h), SAND)];
    let edge = || e.place(&act(Act::FactsEdge)).unwrap();
    let was = edge();
    let ((x, y), top) = (was.center(), was.y + 14);
    // El panel mide 260 de ancho; el hueco, 28 menos, y de alto tres cuartos de eso, hasta 240.
    let mid = (x + 130, top + 87);
    paints("la foto", mid, &quarters_at(112, 73), || pick(e, "foto.png"));
    tells(e, &["foto", "Tipo", "Tamaño", "Modificado", "Creado", "Dimensions", "1500 × 1000"], "foto");
    let mid = (x - 100 + 180, top + 120);
    paints("más grande", mid, &quarters_at(162, 107), || drag((x, y), (x - 100, y)));
    let now = edge();
    assert_eq!(now, Rect { x: was.x - 100, ..was });
    // Otra en el mismo archivo.
    let other = || std::fs::write(own.at("foto.png"), png(900, 900, 8, 2, &quarters(900, 900), &[])).unwrap();
    paints("otra", mid, &quarters_at(117, 117), other);
    tells(e, &["foto", "Dimensions", "900 × 900"], "otra-foto");
    now
}
