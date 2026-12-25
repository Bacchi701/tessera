//! Abrir programas: quedan delante, no dependen de Tessera y no le dejan nada en la
//! memoria.
#![cfg(windows)]

mod comun;

use comun::*;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que puede quedar de más, en MB.
const LEFT_MB: f64 = 1.5;

/// Procesos vivos que lanzó otro.
fn children(pid: u32) -> String {
    let script = format!("(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').Name");
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().into()
}

#[test]
fn lo_que_se_abre_queda_delante_y_aparte() {
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = window("una ventana", false);
    until("mosaico", || settled(&t, a));
    wait(2000);
    let memory = || t.ask("query stats")["private_working_set_mb"].as_f64().unwrap();
    let before = memory();

    // Desde el inicio: un cuadro de los de siempre, que flota, y una aplicación de Windows.
    for (text, title, tiled) in [("character map", "Character Map", false), ("luz nocturna", "Settings", true)] {
        tap(VK_LWIN);
        until("inicio", || state()["panel"].as_i64().is_some_and(|p| p as isize == front()));
        write(text);
        wait(200);
        tap(VK_RETURN);
        until(title, || win::title(hwnd(front())) == title);
        until("en su sitio", || !tiled || settled(&t, front()));
        wait(700);
        assert_eq!(win::title(hwnd(front())), title);
        capture("abrir");
        println!("con {title}: {} MB; depende de Tessera: «{}»", memory(), children(t.pid));
        assert_eq!(children(t.pid), "");
        close(front());
        until("cerrado", || win::title(hwnd(front())) != title);
        wait(500);
    }

    // Desde la barra, donde Tessera no llega a tener el teclado.
    let button = state()["buttons"].as_array().unwrap().iter().find(|b| b["does"] == "App(0)").unwrap().clone();
    assert_eq!(state()["apps"][0]["key"], "microsoft.windows.explorer");
    let (x, y) = rect(&button["rect"]).center();
    click(x, y);
    until("el Explorador", || win::class(hwnd(front())) == "CabinetWClass" && settled(&t, front()));
    wait(700);
    capture("carpeta");
    close(front());
    until("cerrado", || win::class(hwnd(front())) != "CabinetWClass");

    wait(2000);
    let after = memory();
    println!("memoria: {before} MB antes y {after} MB después");
    assert!(after < before + LEFT_MB, "{before} {after}");
    close(a);
}
