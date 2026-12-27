//! Los programas de Tessera que no ocupan el lugar de ninguno de Windows: se encuentran en el inicio
//! como los demás, y el mapa del disco también en el menú de la barra.
#![cfg(windows)]

mod comun;

use comun::*;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn propios() {
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let shown = || state()["shows"]["sections"][0]["items"][0].as_str().unwrap_or_default().to_string();
    let bar = || {
        let s = state();
        s["apps"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };

    for (text, name, class) in [("mapa del d", "Mapa del disco", DISCO), ("fotos de t", "Fotos de Tessera", FOTOS)] {
        tap(VK_LWIN);
        until("inicio", || state()["panel"].as_i64().is_some_and(|p| p as isize == front()));
        write(text);
        until(name, || shown() == name);
        wait(300);
        capture(&format!("propios-{class}"));
        tap(VK_RETURN);
        until("su ventana", || find(class).is_some_and(|h| h == front()));
        // En la barra, con el mismo nombre que en el inicio y no con el de su ventana.
        until("en la barra", || bar().iter().any(|n| n == name));
        gone(class);
        until("fuera de la barra", || !bar().iter().any(|n| n == name));
    }

    let (start, screen) = (t.button("Panel(Launcher)").unwrap(), win::screens()[0].full);
    right_click(start.right() + (screen.w / 2 - start.right()) / 2, start.center().1);
    t.choose("Mapa del disco");
    until("desde la barra", || find(DISCO).is_some_and(|h| h == front()));
    wait(700);
    capture("propios-barra");
    gone(DISCO);
}
