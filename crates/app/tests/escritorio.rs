//! Pruebas de extremo a extremo: arrancan el programa real, crean ventanas y
//! comprueban qué hace Windows con ellas. Necesitan una sesión con escritorio.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_app::win::{self, hwnd};
use windows::Win32::UI::WindowsAndMessaging::*;

const CONFIG: &str = r##"
[theme]
colors = { acento = "#7AA2F7" }
[tiling]
gap_inner = 10
gap_outer = 10
[animations]
duration_ms = 200
[borders]
enabled = true
active = "$acento"
[[bar]]
height = 30
left = [{ type = "workspaces" }]
right = [{ type = "text", text = "{cpu} {ram} {time:%H:%M}" }]
[[widget]]
anchor = "bottom-right"
width = 200
background = "#101010CC"
children = [
  { type = "graph", value = "cpu", height = 30 },
  { type = "ring", value = "ram" },
  { type = "gauge", value = "disk:C" },
  { type = "text", text = "{net_down} {volume} {uptime} {battery} {custom:eco}" },
]
[[source]]
name = "eco"
command = ["cmd.exe", "/c", "echo hola"]
[keys]
"ctrl+alt+shift+f11" = "layout next"
[[rule]]
title = "flotante*"
float = true
"##;

/// Un solo recorrido: el programa es de instancia única y el escritorio es
/// compartido, así que las comprobaciones no pueden ir en paralelo.
#[test]
fn recorrido_completo() {
    let t = Tessera::start(CONFIG);

    // Mosaico.
    let a = window("ventana a", false);
    let b = window("ventana b", false);
    until("a y b en mosaico", || settled(&t, a) && settled(&t, b));
    let f = window("flotante", false);
    until("regla de ventana flotante", || t.ask("query state")["wm"].to_string().contains(&f.to_string()));
    assert!(t.tile(f).is_none());

    // La barra reserva su espacio.
    let state = t.ask("query state");
    assert_eq!(state["surfaces"].as_array().unwrap().len(), 2, "{state}");
    assert!(state["wm"]["monitors"][0]["area"]["y"].as_i64().unwrap() >= 30, "{state}");

    // Disposiciones.
    for l in ["master", "columns", "rows", "grid", "monocle", "dwindle"] {
        t.ask(&format!("layout {l}"));
        until(l, || settled(&t, a) && settled(&t, b));
    }

    // Escritorios: se ocultan y vuelven al mismo sitio.
    t.ask("workspace 5");
    until("ventanas ocultas", || !visible(a) && !visible(b) && !visible(f));
    let saved = std::fs::read_to_string(t.dir.join("estado.json")).unwrap();
    assert!(saved.contains(&a.to_string()), "lo oculto debe quedar anotado: {saved}");
    t.ask("workspace 1");
    until("ventanas de vuelta", || visible(a) && visible(b) && visible(f) && settled(&t, a) && settled(&t, b));

    // El canal de control no lanza programas.
    assert!(t.try_ask("exec cmd.exe").unwrap()["error"].is_string());

    // Configuración inválida: se conserva la anterior. Válida: se aplica sola.
    let file = t.dir.join("tessera.toml");
    std::fs::write(&file, "[tiling]\nno_existe = 1").unwrap();
    until("aviso de error", || t.ask("query state")["config_error"].is_string());
    assert!(settled(&t, a));
    let before = t.tile(a).unwrap();
    std::fs::write(&file, CONFIG.replace("gap_outer = 10", "gap_outer = 60")).unwrap();
    until("recarga automática", || t.tile(a).is_some_and(|r| r.x > before.x) && settled(&t, a));

    // Pantalla completa: se pausa y la barra desaparece.
    let game = window("flotante juego", true);
    let full = win::screens()[0].full;
    unsafe { SetWindowPos(hwnd(game), Some(HWND_TOP), full.x, full.y, full.w, full.h, SWP_SHOWWINDOW).unwrap() };
    let _ = unsafe { SetForegroundWindow(hwnd(game)) };
    until("pausa en pantalla completa", || t.ask("query stats")["activity"]["fullscreen"] == true);
    let s = t.ask("query state");
    assert_eq!(s["surfaces"][0]["visible"], false, "{s}");
    let paints = t.ask("query stats")["paints"].clone();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(t.ask("query stats")["paints"], paints, "no debe dibujar durante un juego");
    close(game);
    until("reanudación", || t.ask("query stats")["activity"]["fullscreen"] == false);

    // Al cerrar una ventana, la otra ocupa el hueco.
    close(b);
    until("hueco ocupado", || t.tile(b).is_none() && settled(&t, a));

    // Salida limpia: nada queda oculto.
    t.ask("workspace 3");
    until("a oculta", || !visible(a));
    t.ask("quit");
    until("a recuperada al salir", || visible(a));

    // Cierre forzado: el siguiente arranque la recupera.
    drop(t);
    let mut t = Tessera::start(CONFIG);
    until("a gestionada", || settled(&t, a));
    t.ask("workspace 3");
    until("a oculta otra vez", || !visible(a));
    t.child.kill().unwrap();
    t.child.wait().unwrap();
    assert!(!visible(a));
    tessera_app::recovery::rescue_from_disk();
    until("a rescatada", || visible(a));
    close(a);
    close(f);
}
