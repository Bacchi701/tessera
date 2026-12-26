//! Pruebas de extremo a extremo: arrancan el programa real, crean ventanas y
//! comprueban qué hace Windows con ellas. Necesitan una sesión con escritorio.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_app::tweaks;
use tessera_app::win::{self, hwnd};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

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

    // El escritorio vacío sube los widgets; al volver a una ventana quedan detrás.
    let widget = t.ask("query state")["surfaces"][1]["window"].as_i64().unwrap() as isize;
    until("widget detrás de las ventanas", || below(widget, a) && below(widget, b));

    // Los huecos que hay, sin mirar de quién es cada uno.
    let gaps = || {
        let s = t.ask("query state");
        let all = s["tiles"].as_array().unwrap().iter().map(|t| rect(&t["rect"]));
        let mut all: Vec<_> = all.map(|r| (r.x, r.y, r.w, r.h)).collect();
        all.sort();
        all
    };
    // Con Windows enseñando la ventana mientras se arrastra, y solo su contorno.
    let usual = whole_while_dragging(None);
    for whole in [true, false] {
        whole_while_dragging(Some(whole));
        // Arrastrar una ventana sobre otra las intercambia.
        let swap = || {
            let (had, ra, rb) = (gaps(), t.tile(a).unwrap(), t.tile(b).unwrap());
            let done = |to| t.tile(a) == Some(to) && gaps() == had && settled(&t, a) && settled(&t, b);
            println!("{ra:?} sobre {rb:?}, viéndose entera: {whole}");
            drag((ra.x + ra.w / 2, ra.y + 15), rb.center());
            until("intercambio al arrastrar", || done(rb));
            drag((rb.x + rb.w / 2, rb.y + 15), ra.center());
            until("intercambio de vuelta", || done(ra));
        };
        swap();

        // Arrastrar el borde de la principal cambia el reparto. `a` tiene el foco.
        t.ask("layout master");
        until("principal", || settled(&t, a) && settled(&t, b));
        if t.tile(a).unwrap().x > 10 {
            t.ask("swap main");
            until("a es la principal", || t.tile(a).unwrap().x == 10 && settled(&t, a));
        }
        let main = t.tile(a).unwrap();
        // Abajo, donde la ventana flotante no tapa el borde.
        let edge = (main.right() + 2, main.bottom() - 40);
        drag(edge, (edge.0 - 100, edge.1));
        until("reparto al cambiar el tamaño", || {
            t.tile(a).is_some_and(|r| (r.w - (main.w - 100)).abs() < 12) && settled(&t, a) && settled(&t, b)
        });
        t.ask("balance");
        t.ask("layout dwindle");
        until("reparto uniforme", || settled(&t, a) && settled(&t, b));

        // Aunque la otra sea más pequeña, los huecos siguen como estaban.
        swap();
    }
    whole_while_dragging(Some(usual));

    // El canal de control no lanza programas.
    assert!(t.try_ask("exec cmd.exe").unwrap()["error"].is_string());

    // Configuración inválida: se conserva la anterior. Válida: se aplica sola.
    let file = t.dir.join("tessera.toml");
    std::fs::write(&file, "[tiling]\nno_existe = 1").unwrap();
    until("aviso de error", || t.ask("query state")["config_error"].is_string());
    assert!(settled(&t, a));
    let before = t.tile(a).unwrap();
    std::fs::write(&file, CONFIG.replace("gap_outer = 10", "gap_outer = 60")).unwrap();
    until("recarga automática", || t.tile(a).is_some_and(|r| r != before) && settled(&t, a));

    // Atajo global.
    let layout = || t.ask("query state")["wm"]["workspaces"][0]["layout"].clone();
    assert_eq!(layout(), "dwindle");
    press(&[VK_CONTROL, VK_MENU, VK_SHIFT, VK_F11]);
    until("atajo", || layout() == "master");
    t.ask("layout dwindle");

    // Barra de tareas y ajustes de Windows: se aplican y se devuelven.
    let seconds = || tweaks::read(tweaks::ADVANCED, "ShowSecondsInSystemClock");
    let taskbar = || win::taskbar().map(|h| visible(win::id(h)));
    let (old_seconds, old_taskbar) = (seconds(), taskbar());
    let other = if old_seconds == Some(1) { "false" } else { "true" };
    let extra = format!("{CONFIG}\n[taskbar]\nhide = true\n[system]\nclock_seconds = {other}\n");
    std::fs::write(&file, extra).unwrap();
    until("ajuste aplicado", || seconds() == Some((other == "true") as u32));
    if old_taskbar.is_some() {
        until("barra de tareas oculta", || taskbar() == Some(false));
        let area = t.ask("query state")["wm"]["monitors"][0]["area"].clone();
        let bottom = area["y"].as_i64().unwrap() + area["h"].as_i64().unwrap();
        println!("área con la barra de tareas oculta: {area}, borde inferior {bottom}");
        until("espacio de la barra liberado", || {
            let area = t.ask("query state")["wm"]["monitors"][0]["area"].clone();
            let bottom = area["y"].as_i64().unwrap() + area["h"].as_i64().unwrap();
            bottom >= win::screens()[0].full.bottom() as i64 - 2
        });
    }
    std::fs::write(&file, CONFIG).unwrap();
    until("ajuste devuelto", || seconds() == old_seconds);
    until("barra de tareas devuelta", || taskbar() == old_taskbar);

    // Pantalla completa: se pausa y la barra desaparece.
    let game = window("flotante juego", true);
    let full = win::screens()[0].full;
    // Al volver la barra de tareas, Windows recoloca las ventanas con el sitio que
    // tenían un momento antes, y puede deshacer el cambio recién hecho.
    until("a pantalla completa", || {
        let _ = unsafe { SetWindowPos(hwnd(game), Some(HWND_TOP), full.x, full.y, full.w, full.h, SWP_SHOWWINDOW) };
        std::thread::sleep(Duration::from_millis(300));
        win::window_rect(hwnd(game)) == Some(full)
    });
    let _ = unsafe { SetForegroundWindow(hwnd(game)) };
    until("pausa en pantalla completa", || t.ask("query stats")["activity"]["fullscreen"] == true);
    let s = t.ask("query state");
    assert_eq!(s["surfaces"][0]["visible"], false, "{s}");
    let paints = t.ask("query stats")["paints"].clone();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(t.ask("query stats")["paints"], paints, "no debe dibujar durante un juego");
    close(game);
    until("reanudación", || t.ask("query stats")["activity"]["fullscreen"] == false);
    // El widget vuelve a verse donde estaba, y no por encima de las ventanas.
    until("widget a la vista", || visible(widget));
    assert!(below(widget, a) && below(widget, b));

    // Al cerrar una ventana, la otra ocupa el hueco.
    close(b);
    until("hueco ocupado", || t.tile(b).is_none() && settled(&t, a));

    // Salida limpia: nada queda oculto.
    t.ask("workspace 3");
    until("a oculta", || !visible(a));
    t.ask("quit");
    until("a recuperada al salir", || visible(a));

    // Cierre forzado: el proceso guardián la recupera.
    drop(t);
    let t = Tessera::start(CONFIG);
    until("a gestionada", || settled(&t, a));
    // Con ventanas ya abiertas, el widget también sale detrás de ellas.
    let widget = t.ask("query state")["surfaces"][1]["window"].as_i64().unwrap() as isize;
    until("widget al empezar", || visible(widget));
    assert!(below(widget, a));
    t.ask("workspace 3");
    until("a oculta otra vez", || !visible(a));
    let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &t.pid.to_string()]).status();
    until("a rescatada", || visible(a));
    drop(t);

    // `tesserac restore` cierra el programa y devuelve ventanas y ajustes.
    let t = Tessera::start(&format!("{CONFIG}\n[system]\nclock_seconds = {other}\n"));
    until("a gestionada otra vez", || settled(&t, a));
    until("ajuste aplicado otra vez", || seconds() == Some((other == "true") as u32));
    t.ask("workspace 3");
    until("a oculta antes de restaurar", || !visible(a));
    let done = std::process::Command::new(env!("CARGO_BIN_EXE_tesserac")).arg("restore").status().unwrap();
    assert!(done.success());
    until("a devuelta por restore", || visible(a));
    assert_eq!(seconds(), old_seconds);
    assert!(t.try_ask("query state").is_err(), "restore debe cerrar Tessera");
    close(a);
    close(f);
}

/// Si `h` está por debajo de `other` en el orden de apilado.
fn below(h: isize, other: isize) -> bool {
    let mut w = hwnd(other);
    while let Ok(next) = unsafe { GetWindow(w, GW_HWNDNEXT) } {
        if win::id(next) == h {
            return true;
        }
        w = next;
    }
    false
}

/// Si Windows enseña la ventana entera mientras se arrastra, que es lo normal en un equipo
/// con los efectos encendidos. Lo cambia hasta que se cierre la sesión.
fn whole_while_dragging(set: Option<bool>) -> bool {
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let mut had = BOOL(0);
    unsafe {
        SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, Some(&mut had as *mut _ as _), none).unwrap();
        if let Some(on) = set {
            SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, on as u32, None, none).unwrap();
        }
    }
    had.as_bool()
}

/// Arrastre real con el ratón, paso a paso para que Windows lo reconozca.
fn drag(from: (i32, i32), to: (i32, i32)) {
    let button = |flags| {
        let i = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
        };
        assert_eq!(unsafe { SendInput(&[i], size_of::<INPUT>() as i32) }, 1);
        std::thread::sleep(Duration::from_millis(80));
    };
    let _ = unsafe { SetCursorPos(from.0, from.1) };
    std::thread::sleep(Duration::from_millis(80));
    button(MOUSEEVENTF_LEFTDOWN);
    for i in 1..=10 {
        let at = |a: i32, b: i32| a + (b - a) * i / 10;
        let _ = unsafe { SetCursorPos(at(from.0, to.0), at(from.1, to.1)) };
        std::thread::sleep(Duration::from_millis(20));
        if i == 2 {
            until("agarrada", || {
                let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
                unsafe { GetGUIThreadInfo(0, &mut g) }.is_ok() && g.flags.contains(GUI_INMOVESIZE)
            });
        }
    }
    button(MOUSEEVENTF_LEFTUP);
}

fn press(keys: &[VIRTUAL_KEY]) {
    let input = |k: &VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: flags, ..Default::default() } },
    };
    let down = keys.iter().map(|k| input(k, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|k| input(k, KEYEVENTF_KEYUP));
    let all: Vec<INPUT> = down.chain(up).collect();
    assert_eq!(unsafe { SendInput(&all, size_of::<INPUT>() as i32) } as usize, all.len());
}
