//! La ventana corriente de los programas que van aparte.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::process::Command;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn ventana() {
    force_effects();
    backdrop();
    let mut t = Tareas::start(DEFAULT);
    wait(1500);
    println!("vidrio: {}", t.view()["glass"]);
    capture("t-ventana");
    println!("{}", t.view());

    // Se abre una sola vez.
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    let mut second = Command::new(exe("tessera-tareas.exe")).spawn().unwrap();
    until("la segunda se va", || second.try_wait().unwrap().is_some());
    assert_eq!(second.wait().unwrap().code(), Some(0));
    until("vuelve delante", || front() == t.hwnd);
    assert_eq!(win::top_level().into_iter().filter(|h| win::class(*h) == TAREAS).count(), 1);
    wait(400);

    // Se repinta al destaparla: igual que antes de taparla. La columna de páginas no cambia sola.
    let r = win::visible_rect(hwnd(t.hwnd)).unwrap();
    let column = |r: tessera_core::geom::Rect| -> Vec<u32> {
        pixels(&(0..40).map(|i| (r.x + 20 + i * 3, r.y + 60 + i * 4)).collect::<Vec<_>>())
    };
    // Recién restaurada todavía se está moviendo.
    let mut before = column(r);
    until("quieta", || {
        wait(400);
        let last = std::mem::replace(&mut before, column(r));
        last == before
    });
    let over = open("encima", NORMAL);
    let place = SWP_SHOWWINDOW | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd(over), Some(HWND_TOPMOST), r.x, r.y, r.w, r.h, place) }.unwrap();
    until("tapada", || looks(r.center(), 0xFFFFFF));
    close(over);
    until("destapada", || column(r) == before);

    // Se dibuja mientras cambia de tamaño, sin soltar el botón.
    let (mut had, none) = (windows::core::BOOL(0), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    unsafe {
        SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, Some(&mut had as *mut _ as _), none).unwrap();
        SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, 1, None, none).unwrap();
        SetWindowPos(hwnd(t.hwnd), None, 40, 40, 700, 500, SWP_NOZORDER).unwrap();
    }
    wait(400);
    let r = win::visible_rect(hwnd(t.hwnd)).unwrap();
    let inside = pixel(r.right() - 12, r.bottom() - 6);
    let _ = unsafe { SetCursorPos(r.right() - 1, r.center().1) };
    wait(100);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(100);
    glide((r.right() + 180, r.center().1));
    let width = || win::visible_rect(hwnd(t.hwnd)).unwrap();
    until("estirada", || width().w > r.w + 170);
    wait(300);
    let wide = width();
    capture("t-estirada");
    let drawn = looks((wide.right() - 12, wide.bottom() - 6), inside);
    press(MOUSEEVENTF_LEFTUP);
    unsafe { SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, had.0 as u32, None, none).unwrap() };
    assert!(drawn, "lo nuevo no se dibuja hasta soltar");

    // Un hueco estrecho, como los del mosaico.
    unsafe { SetWindowPos(hwnd(t.hwnd), None, 40, 40, 300, 300, SWP_NOZORDER).unwrap() };
    wait(500);
    capture("t-estrecha");
    println!("estrecha {:?}", win::visible_rect(hwnd(t.hwnd)));

    // Con dos ventanas de colores detrás se lee, y se ve que están.
    let light = open("clara", Shape { color: 0xF0F0F0, ..NORMAL });
    let red = open("roja", Shape { color: 0x2020E0, ..NORMAL });
    unsafe {
        SetWindowPos(hwnd(light), None, 20, 20, 420, 640, SWP_NOZORDER).unwrap();
        SetWindowPos(hwnd(red), None, 440, 20, 520, 640, SWP_NOZORDER).unwrap();
        SetWindowPos(hwnd(t.hwnd), None, 60, 60, 860, 560, SWP_NOZORDER).unwrap();
    }
    win::to_front(hwnd(t.hwnd));
    wait(2500);
    capture("t-vidrio");
    let r = win::visible_rect(hwnd(t.hwnd)).unwrap();
    let names = tessera_core::geom::Rect::new(r.x + 12, r.y + 44, 150, 100);
    println!("contraste de la columna: {}", contrast(names));
    assert!(contrast(names) > 60);

    // Si lo que compone la pantalla se reinicia, el vidrio vuelve a enseñar lo de detrás.
    if !t.view()["glass"].is_null() {
        let at = (r.x + 70, r.bottom() - 60);
        let through = pixel(at.0, at.1);
        force_effects();
        until("vidrio otra vez", || looks(at, through));

        // Con todo quieto se mira cada vez menos qué ventanas hay detrás. Si cambia la de delante, al momento.
        let glances = || t.view()["glances"].as_u64().unwrap();
        wait(8000);
        let was = glances();
        wait(9000);
        let (calm, was) = (glances() - was, glances());
        let other = open("otra", Shape { color: 0x20E020, ..NORMAL });
        until_ms(500, "se mira al momento", || glances() > was);
        close(other);
        println!("quieta, mira {calm} veces en 9 segundos");
        assert!(calm <= 3, "{calm} veces");
        // Y la que se va ella sola deja de verse.
        win::to_front(hwnd(t.hwnd));
        wait(8000);
        let at = (r.right() - 12, r.bottom() - 6);
        let through = pixel(at.0, at.1);
        close(red);
        until("ya no está detrás", || !looks(at, through));
    }
    close(light);
    close(red);

    // Al cerrarla no queda nada.
    close(t.hwnd);
    until_ms(1000, "proceso fuera", || t.child.try_wait().unwrap().is_some());

    // Cerrada nada más salir y vuelta a abrir enseguida, sale otra vez, y con su vidrio.
    for _ in 0..4 {
        let mut c = Command::new(exe("tessera-tareas.exe")).spawn().unwrap();
        until("sale", || find(TAREAS).is_some_and(|h| win::pid(hwnd(h)) == c.id()));
        close(find(TAREAS).unwrap());
        until("cerrada", || find(TAREAS).is_none());
        let mut next = Command::new(exe("tessera-tareas.exe")).spawn().unwrap();
        until("la primera se va", || c.try_wait().unwrap().is_some());
        until("sale la segunda", || {
            assert!(next.try_wait().unwrap().is_none(), "se fue también");
            find(TAREAS).is_some_and(|h| win::pid(hwnd(h)) == next.id())
        });
        close(find(TAREAS).unwrap());
        assert_eq!(next.wait().unwrap().code(), Some(0));
    }
    let state = std::path::PathBuf::from(std::env::var_os("TESSERA_STATE_DIR").unwrap());
    assert!(!state.join("vidrio-tareas.json").exists(), "un cierre cuenta como un fallo del vidrio");
    drop(t);

    // Vuelve a una pantalla que existe, y en claro.
    let kept = r#"{"rect":{"x":-9000,"y":-9000,"w":800,"h":600},"own":{"page":"performance"}}"#;
    let t = Tareas::start_after(&light_theme(), kept);
    let r = win::visible_rect(hwnd(t.hwnd)).unwrap();
    let (x, y) = r.center();
    assert!(win::screens()[0].work.contains(x, y), "{r:?}");
    wait(4000);
    capture("t-rendimiento");
    let v = t.view();
    println!("{}", v["meters"]);
    assert_eq!(v["page"], "performance");
    // Procesador, memoria y red salen en cualquier equipo.
    assert!(v["meters"].as_array().unwrap().len() >= 3);

    chord(&[VK_CONTROL, VK_4]);
    until("inicio", || t.view()["page"] == "startup");
    wait(400);
    capture("t-inicio");
    println!("{}", t.view()["entries"]);
}
