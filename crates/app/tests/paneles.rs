//! Barra con programas, inicio, centro de control y Alt+Tab, usados como lo haría
//! una persona: con el teclado y el ratón.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn key(k: VIRTUAL_KEY, down: bool) {
    let flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() };
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    wait(30);
}

fn tap(k: VIRTUAL_KEY) {
    key(k, true);
    key(k, false);
}

fn write(text: &str) {
    for c in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let ki = KEYBDINPUT { wScan: c, dwFlags: flags, ..Default::default() };
            let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
            unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
        }
        wait(20);
    }
}

fn click(x: i32, y: i32) {
    let _ = unsafe { SetCursorPos(x, y) };
    wait(60);
    for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
        let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
        let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
        wait(40);
    }
}

fn front() -> isize {
    id(unsafe { GetForegroundWindow() })
}

#[test]
fn escritorio_completo() {
    let t = Tessera::start(DEFAULT);
    let panel = || t.ask("query state")["panel"].as_i64().map(|p| p as isize);
    until("lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    let b = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("mosaico", || settled(&t, a) && settled(&t, b));
    until("en la barra", || {
        let s = t.ask("query state");
        s["apps"].as_array().unwrap().iter().any(|p| p["windows"].as_array().unwrap().len() == 2)
    });
    println!("{}", t.ask("query state")["apps"]);
    wait(800);
    println!("reposo {}", t.ask("query stats"));
    capture("barra");

    // La tecla Windows abre el inicio, no el menú de Windows.
    tap(VK_LWIN);
    until("inicio abierto", || panel().is_some_and(|p| p == front()));
    wait(600);
    capture("inicio");
    println!("inicio {}", t.ask("query stats"));
    write("pant");
    wait(300);
    capture("busqueda");
    for _ in 0..4 {
        tap(VK_BACK);
    }
    write("12*3,5");
    wait(300);
    capture("cuenta");
    tap(VK_ESCAPE);
    until("inicio cerrado", || panel().is_none());
    until("el teclado vuelve", || front() == b);

    // Buscar un programa y abrirlo con Intro.
    tap(VK_LWIN);
    until("inicio otra vez", || panel().is_some_and(|p| p == front()));
    write("character map");
    wait(200);
    tap(VK_RETURN);
    let map = || unsafe { FindWindowW(None, windows::core::w!("Character Map")) }.map(id).unwrap_or(0);
    until("programa abierto", || map() != 0 && front() == map());
    let c = map();
    // Un clic en su botón lo minimiza y otro lo recupera.
    let button = || {
        let s = t.ask("query state");
        let apps = s["apps"].as_array().unwrap().clone();
        let i = apps.iter().position(|a| a["windows"].as_array().unwrap().contains(&c.into()))?;
        let bar = win::screens()[0].full;
        Some((bar.w / 2 - apps.len() as i32 * 21 + 42 * i as i32 + 21, bar.h - 32))
    };
    until("con su botón", || button().is_some());
    wait(500);
    let (x, y) = button().unwrap();
    click(x, y);
    until("minimizado", || unsafe { IsIconic(hwnd(c)) }.as_bool());
    wait(400);
    click(x, y);
    until("recuperado", || front() == c && !unsafe { IsIconic(hwnd(c)) }.as_bool());
    wait(500);
    capture("programa");
    let (r, o) = (win::visible_rect(hwnd(c)).unwrap(), win::visible_rect(hwnd(b)).unwrap());
    let apart = r.x + 2 >= o.right() || o.x + 2 >= r.right() || r.y + 2 >= o.bottom() || o.y + 2 >= r.bottom();
    assert!(apart || t.tile(b) == t.tile(c), "encimadas: {r:?} {o:?}");
    close(c);
    until("cerrado", || map() == 0);
    until("queda la anterior", || front() == b || front() == a);
    let _ = unsafe { SetForegroundWindow(hwnd(b)) };
    wait(600);

    t.ask("toggle controls");
    until("controles", || panel().is_some());
    wait(1500);
    capture("controles");
    // Usar otra ventana lo cierra.
    t.ask("toggle controls");
    until("controles cerrados", || panel().is_none());

    // Un toque rápido de Alt+Tab va a la anterior.
    key(VK_MENU, true);
    tap(VK_TAB);
    key(VK_MENU, false);
    until("la anterior", || front() == a);
    // Mantenerlo enseña todas, también las de otro escritorio.
    t.ask("send 2");
    until("fuera", || !visible(a));
    wait(500);
    key(VK_MENU, true);
    tap(VK_TAB);
    wait(700);
    capture("alttab");
    tap(VK_TAB);
    wait(100);
    key(VK_MENU, false);
    until("cierra", || panel().is_none());
    println!("al frente: {} (azul {a}, roja {b})", front());

    // La barra de Windows se asoma y se vuelve a ir.
    let bar = unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), None) }.map(id).unwrap_or(0);
    if bar != 0 {
        assert!(!visible(bar), "oculta de serie");
        t.ask("toggle taskbar");
        wait(900);
        capture("asomada");
        assert!(visible(bar));
        t.ask("toggle taskbar");
        until("oculta otra vez", || !visible(bar));
    }
    println!("final {}", t.ask("query stats"));

    // Cerrado a la fuerza, el guardián lo devuelve todo.
    t.ask("workspace 1");
    wait(800);
    println!("visibles: azul {} roja {}", visible(a), visible(b));
    let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &t.pid.to_string()]).status();
    until("ventanas recuperadas", || visible(a) && visible(b) && (bar == 0 || visible(bar)));
    let _ = win::exe(hwnd(a));
    close(a);
    close(b);
}
