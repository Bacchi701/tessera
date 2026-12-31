//! Vaciar la Papelera desde el panel de al lado: lo que dice que ocupa, la pregunta de Windows y lo que queda.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::time::Instant;
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::disk_view::amount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};

const EMPTY: &str = "Vaciar la Papelera…";
const MENU: [&str; 3] = ["Abrir", "", EMPTY];

#[test]
fn se_vacia_la_papelera() {
    let dir = Place::new("explorador-papelera");
    let own = Place(dir.folder("cosas"));
    own.file("a.txt", &"a".repeat(3 << 20));
    own.file("b.txt", "b");
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ["a.txt", "b.txt"]);
    e.when("delante", |v| v["front"] == true);
    pick(&e, "a.txt");
    tap(VK_DELETE);
    are(&e, &own, "", &["b.txt"]);
    let (many, bytes) = holds();
    println!("en la Papelera: {many} cosas, {bytes} bytes");
    assert!(many > 0 && bytes >= 3 << 20);

    // Lo que ocupa llega con el menú ya abierto, o casi.
    let start = Instant::now();
    open(&e);
    let v = e.when("lo que ocupa", |v| last(v)["keys"] == amount(bytes as u64, true));
    println!("el menú, con lo que ocupa, en {:?}", start.elapsed());
    assert!(items(&v) == MENU && last(&v)["active"] == true, "{:#}", v["menu"]);
    wait(300);
    capture("p-menu");

    // Que no: no pasa nada, y se vuelve a la ventana.
    e.choose(EMPTY);
    let q = asked();
    wait(300);
    capture("p-pregunta");
    q.press("No");
    q.is_gone();
    is_quiet(&e);
    assert_eq!(holds(), (many, bytes));

    // Que sí.
    open(&e);
    e.choose(EMPTY);
    let q = asked();
    q.press("Yes");
    let start = Instant::now();
    until("vacía", || holds().0 == 0);
    println!("vacía en {:?}", start.elapsed());
    is_quiet(&e);
    open(&e);
    let v = e.when("apagado, y sin cifra", |v| last(v)["active"] == false && last(v)["keys"] == "");
    assert_eq!(items(&v), MENU);
    wait(300);
    capture("p-vacia");
    tap(VK_ESCAPE);

    // Lo que ya no está en ella no se puede traer.
    chord(&[VK_CONTROL, VK_Z]);
    let v = e.when("qué ha pasado", |v| v["note"].is_string());
    println!("al deshacer: {}", v["note"]);
    are(&e, &own, "", &["b.txt"]);

    dir.is_silent(&["a.txt", "b.txt", "cosas"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Vuelve a estar delante y no dice nada, salvo que aún se lea lo de haber borrado el archivo.
fn is_quiet(e: &Aparte) {
    let v = e.when("delante otra vez", |v| v["front"] == true);
    assert!(v["note"].is_null() || v["note"] == "«a.txt» está en la Papelera", "{}", v["note"]);
}

/// Cuántas cosas hay en ella y lo que ocupan, según Windows.
fn holds() -> (i64, i64) {
    let mut all = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut all) }.unwrap();
    (all.i64NumItems, all.i64Size)
}

/// Abre su menú, con el botón derecho.
fn open(e: &Aparte) {
    let (x, y) = e.button(&act(Act::Windows("shell:RecycleBinFolder".into())));
    right_click(x, y);
    e.when("su menú", |v| items(v) == MENU);
}

fn last(v: &Value) -> &Value {
    &v["menu"][2]
}

/// La pregunta de Windows. Si hay varias cosas se titula de otra manera.
fn asked() -> Question {
    let mut found = None;
    until("la pregunta", || {
        found = ["Delete File", "Delete Folder", "Delete Multiple Items"].into_iter().find(|t| {
            let own = |h: &windows::Win32::Foundation::HWND| tessera_app::win::title(*h) == *t;
            tessera_app::win::top_level().iter().any(own)
        });
        found.is_some()
    });
    let q = Question::new(found.unwrap());
    println!("«{}»: {:?}", found.unwrap(), q.reads());
    q
}
