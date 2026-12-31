//! Las bibliotecas de Windows que usa Tessera: cuáles pide antes de empezar y de qué carpeta las saca. Se mira el
//! ejecutable que se publica: sin optimizar pide otras que no usa.
#![cfg(all(windows, not(debug_assertions)))]

mod comun;

use comun::*;
use tessera_app::center;
use tessera_app::side::Side;
use tessera_core::center::{Ask, Tell, Watch};

#[test]
fn bibliotecas() {
    let dir = std::env::temp_dir().join(format!("tessera-bibliotecas-{}", std::process::id()));
    let copy = among_fakes(&exe("tessera.exe"), &dir);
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
