//! Las bibliotecas de Windows que usa Tessera: cuáles pide antes de empezar y de qué carpeta las saca. Se mira el
//! ejecutable que se publica: sin optimizar pide otras que no usa.
#![cfg(all(windows, not(debug_assertions)))]

mod comun;

use comun::*;
use std::collections::BTreeSet;
use std::path::Path;
use tessera_app::center;
use tessera_app::side::Side;
use tessera_core::center::{Ask, Tell, Watch};

/// Sin estas no arranca ningún programa hecho con Rust.
const LEAST: [&str; 4] = ["api-ms-win-core-synch-l1-2-0.dll", "bcryptprimitives.dll", "kernel32.dll", "ntdll.dll"];

/// Las que pide un ejecutable antes de empezar, y las que pide al usarlas.
fn libraries(exe: &Path) -> [BTreeSet<String>; 2] {
    let all = std::fs::read(exe).unwrap();
    let number = |at: usize, size: usize| all[at..at + size].iter().rev().fold(0, |n, b| n << 8 | *b as usize);
    let head = number(0x3c, 4);
    let options = head + 24;
    let sections = options + number(head + 20, 2);
    // De dónde estará en memoria a dónde está en el archivo.
    let place = |at: usize| {
        let of = |i| [12, 16, 20].map(|n| number(sections + 40 * i + n, 4));
        let own = (0..number(head + 6, 2)).map(of).find(|[from, size, _]| (*from..from + size).contains(&at));
        own.map(|[from, _, file]| at - from + file).unwrap()
    };
    let text = |at: usize| {
        let name = all[place(at)..].split(|b| *b == 0).next().unwrap();
        String::from_utf8_lossy(name).to_ascii_lowercase()
    };
    // Una tabla con un renglón por biblioteca, que acaba en uno vacío.
    let table = |n: usize, line: usize, name: usize| match number(options + 112 + 8 * n, 4) {
        0 => BTreeSet::new(),
        at => (0..).map(|i| number(place(at) + line * i + name, 4)).take_while(|n| *n != 0).map(text).collect(),
    };
    [table(1, 20, 12), table(13, 32, 4)]
}

#[test]
fn bibliotecas() {
    let own = exe("tessera.exe");
    let [first, later] = libraries(&own);
    println!("antes de empezar: {first:?}\nal usarlas: {later:?}");
    // Cada una de más la cargan todos los procesos de Tessera, también los que duran un momento.
    assert!(first.iter().all(|l| LEAST.contains(&l.as_str())), "{first:?}");

    // En la carpeta donde se haya descargado puede haber cualquier cosa que se llame como una de ellas.
    let dir = std::env::temp_dir().join(format!("tessera-bibliotecas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in later.iter().map(String::as_str).chain(["dxva2.dll", "uxtheme.dll", "version.dll"]) {
        std::fs::write(dir.join(name), "no es una biblioteca").unwrap();
    }
    let copy = dir.join("tessera.exe");
    std::fs::copy(&own, &copy).unwrap();
    let t = Tessera::start_from(&copy, "");
    for panel in ["controls", "notices", "launcher"] {
        t.ask(&format!("toggle {panel}"));
        until(panel, || t.ask("query state")["panel"].is_i64());
        t.ask(&format!("toggle {panel}"));
        until("se cierra", || t.ask("query state")["panel"].is_null());
    }
    let (side, mut told) = (Side::<Tell>::open(copy, center::ORDER, || {}), vec![]);
    side.say(&Ask::Watch(Watch::Center { screen: None, cover: 48 })).unwrap();
    until("el centro de control sabe cómo está todo", || {
        told.extend(side.heard());
        assert!(!side.over(), "se ha caído: {told:?}");
        let has = |f: fn(&Tell) -> bool| told.iter().any(f);
        has(|t| matches!(t, Tell::Net(_)))
            && has(|t| matches!(t, Tell::Sound(_)))
            && has(|t| matches!(t, Tell::Light(_)))
    });
    let pid = side.pid().unwrap();
    side.finish();
    until("se va", || !alive(pid));
    drop(t);
    until("queda libre", || std::fs::remove_dir_all(&dir).is_ok());
}
