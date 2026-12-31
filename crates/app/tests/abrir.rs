//! Abrir programas: quedan delante, no dependen de Tessera y no le dejan nada en la
//! memoria.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::Value;
use std::time::{Duration, Instant};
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
    // Con el Bloc de notas y el Explorador de Windows, que también se pueden elegir.
    let t = Tessera::start(&format!("{DEFAULT}\n[tools]\nnotepad = false\nexplorer = false\n"));
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = window("una ventana", false);
    until("mosaico", || settled(&t, a));
    wait(2000);
    let memory = || t.ask("query stats")["private_working_set_mb"].as_f64().unwrap();
    let before = memory();

    // El botón de la barra en el que está una ventana.
    let owner = |h: isize| {
        let s = state();
        let own = |a: &&Value| a["windows"].as_array().unwrap().iter().any(|w| *w == h);
        s["apps"].as_array().unwrap().iter().find(own).map(|a| a["key"].as_str().unwrap().to_string())
    };

    let open = |text: &str, title: &str, hold: u64| {
        tap(VK_LWIN);
        until("inicio", || state()["panel"].as_i64().is_some_and(|p| p as isize == front()));
        write(text);
        wait(200);
        key(VK_RETURN, true);
        wait(hold);
        key(VK_RETURN, false);
        until(title, || win::title(hwnd(front())) == title);
        wait(500);
        assert_eq!(win::title(hwnd(front())), title, "sigue delante");
    };
    let shut = |title: &str| {
        close(front());
        until("cerrado", || win::title(hwnd(front())) != title);
        wait(300);
    };

    // Lo que se tarde en soltar la tecla no cambia nada, aunque para Windows sea haber
    // seguido usando otra cosa.
    for hold in [0, 20, 40, 60, 90, 150] {
        open("character map", "Character Map", hold);
        shut("Character Map");
    }

    // Uno de los de siempre y dos aplicaciones de Windows.
    for (text, title) in
        [("character map", "Character Map"), ("notepad", "Untitled - Notepad"), ("luz nocturna", "Settings")]
    {
        open(text, title, 30);
        until("en su sitio", || settled(&t, front()) || title == "Character Map");
        capture("abrir");
        println!("con {title}: {} MB; depende de Tessera: «{}»", memory(), children(t.pid));
        // Se reconoce como el programa de la lista y no solo por la ruta de su ejecutable.
        let key = owner(front()).unwrap();
        println!("en la barra: {key}");
        assert!(!key.contains(r":\"), "{key}");
        // El ayudante que lo abrió se va enseguida, y nada más cuelga de Tessera.
        until("sin procesos a su cargo", || children(t.pid).is_empty());
        shut(title);
    }

    // Desde la barra, donde Tessera no llega a tener el teclado.
    let button = state()["buttons"].as_array().unwrap().iter().find(|b| b["does"] == "App(0)").unwrap().clone();
    assert_eq!(state()["apps"][0]["key"], "microsoft.windows.explorer");
    let (x, y) = rect(&button["rect"]).center();
    click(x, y);
    until("el Explorador", || win::class(hwnd(front())) == "CabinetWClass" && settled(&t, front()));
    wait(700);
    capture("carpeta");
    assert_eq!(owner(front()).as_deref(), Some("microsoft.windows.explorer"), "en el botón que se pulsó");
    close(front());
    until("cerrado", || win::class(hwnd(front())) != "CabinetWClass");

    // Con vidrio, Windows guarda unos segundos lo que usó para dibujar el inicio: casi 1 MB que no
    // es de ningún montón de Tessera y que se va solo. Lo que cuenta es lo que se queda.
    wait(2000);
    let start = Instant::now();
    let after = loop {
        let now = memory();
        if now < before + LEFT_MB || start.elapsed() > Duration::from_secs(10) {
            break now;
        }
        wait(500);
    };
    println!("memoria: {before} MB antes y {after} MB después; de más, durante {:?}", start.elapsed());
    assert!(after < before + LEFT_MB, "{before} {after}");
    close(a);
}
