//! Las bibliotecas de Windows que usa el explorador: cuáles pide antes de empezar y de qué carpeta las saca. Se mira el
//! ejecutable que se publica: sin optimizar pide otras que no usa.
#![cfg(all(windows, not(debug_assertions)))]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use std::path::Path;
use tessera_app::win::{self, id};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn bibliotecas() {
    let own = Place::new("explorador-bibliotecas");
    let copy = among_fakes(&exe("tessera-explorador.exe"), &own.at("programa"));
    own.file("cosas/a.txt", "a");
    let e = Aparte::explorador_from(&copy, &own.at("cosas"));
    at(&e, &own.at("cosas"));
    // Los iconos, las copias y lo que enseña Windows van cada uno en su proceso.
    painted(&e);
    pick(&e, "a.txt");
    chord(&[VK_CONTROL, VK_C]);
    chord(&[VK_CONTROL, VK_V]);
    are(&e, &own, "cosas", &["a - Copy.txt", "a.txt"]);
    chord(&[VK_MENU, VK_RETURN]);
    let mut sheet = None;
    until_ms(20_000, "las propiedades", || {
        let ours = |h| win::class(h) == "#32770" && Path::new(&win::path_of(win::pid(h))) == copy;
        sheet = win::top_level().into_iter().find(|h| ours(*h) && visible(id(*h))).map(id);
        sheet.is_some()
    });
    close(sheet.unwrap());
    drop(e);
    until_ms(20_000, "queda libre", || std::fs::remove_dir_all(&own.0).is_ok());
}
