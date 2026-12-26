//! Ir a otro escritorio y volver enseguida: todo sigue en el orden en que estaba.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::Value;
use tessera_core::config::DEFAULT;

#[test]
fn ir_y_volver() {
    let t = Tessera::start(DEFAULT);
    until("lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    let all = [("azul", 0xC08040), ("roja", 0x4060D0), ("verde", 0x40A060)].map(|(name, color)| {
        let h = open(name, Shape { color, ..NORMAL });
        until(name, || settled(&t, h));
        h
    });
    // Los programas de la barra, los huecos de cada ventana y la que se estaba usando.
    let apps = |s: &Value| -> Vec<Value> { s["apps"].as_array().unwrap().iter().map(|a| a["key"].clone()).collect() };
    let order = || {
        let s = t.ask("query state");
        (apps(&s), s["tiles"].clone(), s["wm"]["workspaces"][0]["focused"].clone())
    };
    wait(500);
    let before = order();
    println!("{before:?}");
    let back = |pause: &str| {
        until("de vuelta", || {
            // Mientras vuelven, ningún programa pierde su sitio en la barra.
            assert_eq!(apps(&t.ask("query state")), before.0, "{pause}");
            all.iter().all(|h| visible(*h) && settled(&t, *h))
        });
        wait(150);
        assert_eq!(order(), before, "{pause}");
    };
    // Según cuándo se vuelva, a cada ventana la pilla ocultándose, oculta o saliendo.
    for pause in [0, 5, 10, 15, 20, 30, 40, 50, 60, 80, 120] {
        t.ask("workspace 5");
        until("ocultas", || all.iter().all(|h| !visible(*h)));
        wait(pause);
        t.ask("workspace 1");
        back(&format!("{pause} ms después de ocultarse"));
    }
    for pause in [0, 60, 150, 250, 330, 400] {
        t.ask("workspace 5");
        wait(pause);
        t.ask("workspace 1");
        back(&format!("{pause} ms después de irse"));
    }
    all.into_iter().for_each(close);
}
