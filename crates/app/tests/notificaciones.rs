//! Iconos de notificación: Tessera los recibe, los enseña en su panel y les pasa los
//! clics, y el Explorador conserva siempre los mismos.
#![cfg(windows)]

mod comun;

use comun::*;
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const CALL: u32 = WM_APP + 77;
const NUMBER: u32 = 7;

/// Lo que ha oído cada programa: su ventana y el aviso.
static HEARD: Mutex<Vec<(isize, u32)>> = Mutex::new(vec![]);

fn data(h: isize) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd(h),
        uID: NUMBER,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: CALL,
        hIcon: unsafe { LoadIconW(None, if h % 4 == 0 { IDI_WARNING } else { IDI_INFORMATION }) }.unwrap(),
        ..Default::default()
    };
    // Cada uno se llama como su ventana.
    let name = win::wide(&win::title(hwnd(h)));
    d.szTip[..name.len()].copy_from_slice(&name);
    d
}

fn notify(what: NOTIFY_ICON_MESSAGE, h: isize) -> bool {
    unsafe { Shell_NotifyIconW(what, &data(h)) }.as_bool()
}

unsafe extern "system" fn program(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == CALL {
            HEARD.lock().unwrap().push((id(h), lp.0 as u32 & 0xFFFF));
        } else if m == RegisterWindowMessageW(w!("TaskbarCreated")) {
            register(id(h));
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

/// Como hacen los programas al arrancar y cuando se reinicia el Explorador.
fn register(h: isize) {
    notify(NIM_ADD, h);
    let mut d = data(h);
    d.Anonymous.uVersion = unsafe { GetWindowLongPtrW(hwnd(h), GWLP_USERDATA) } as u32;
    let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &d) };
}

/// Un programa sin ventana a la vista que pone un icono.
fn resident(title: &str, version: u32, parent: Option<HWND>) -> isize {
    let (tx, rx) = channel();
    let (title, parent) = (win::wide(title), parent.map(id));
    std::thread::spawn(move || unsafe {
        let class = w!("PruebaResidente");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(program),
            hInstance: win::instance(),
            lpszClassName: class,
            ..Default::default()
        });
        let (ex, style) = (WS_EX_TOOLWINDOW, WS_POPUP);
        let (name, hold) = (PCWSTR(title.as_ptr()), Some(win::instance()));
        let h = CreateWindowExW(ex, class, name, style, 0, 0, 0, 0, parent.map(hwnd), None, hold, None).unwrap();
        SetWindowLongPtrW(h, GWLP_USERDATA, version as isize);
        register(id(h));
        tx.send(id(h)).unwrap();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
    rx.recv().unwrap()
}

fn heard(h: isize) -> Vec<u32> {
    HEARD.lock().unwrap().iter().filter(|e| e.0 == h).map(|e| e.1).collect()
}

fn whereabouts(h: isize) -> Option<Rect> {
    let cb = size_of::<NOTIFYICONIDENTIFIER>() as u32;
    let who = NOTIFYICONIDENTIFIER { cbSize: cb, hWnd: hwnd(h), uID: NUMBER, ..Default::default() };
    let r = unsafe { Shell_NotifyIconGetRect(&who) }.ok()?;
    Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

#[test]
fn iconos_de_notificacion() {
    // Los que ya estaban antes de abrir Tessera. Al que solo recibe mensajes no le
    // llegan los avisos generales.
    let early = resident("Programa temprano", 4, None);
    let quiet = resident("Programa callado", 3, Some(HWND_MESSAGE));
    let bar = win::taskbar().map(id).expect("el Explorador tiene su barra");
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let names =
        || -> Vec<String> { state()["icons"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().into()).collect() };
    let shown = |n: &str| names().iter().any(|x| x == n);
    until("recibe los iconos", || state()["hosting"] == true);
    until("los que ya estaban", || shown("Programa temprano") && shown("Programa callado") && shown("Tessera"));
    let late = resident("Programa tardío", 0, None);
    until("uno nuevo", || shown("Programa tardío"));
    println!("iconos: {:?}", names());

    // La flecha abre un panel de Tessera y la barra de Windows sigue oculta.
    until("la barra de Windows oculta", || !visible(bar));
    let place = |does: &str| {
        let s = state();
        s["buttons"].as_array().unwrap().iter().find(|b| b["does"] == does).map(|b| rect(&b["rect"]))
    };
    let arrow = place("Panel(Tray)").expect("la flecha está en la barra");
    assert_eq!(whereabouts(early), Some(arrow), "cerrado, los iconos están en la flecha");
    let (x, y) = arrow.center();
    click(x, y);
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    until("panel de iconos", || panel().is_some_and(|p| p == front()));
    wait(500);
    capture("iconos");
    assert!(!visible(bar), "no vuelve la barra de Windows");
    let picks = || {
        let s = state();
        s["buttons"].as_array().unwrap().iter().filter(|b| b["does"].as_str().unwrap().starts_with("Pick")).count()
    };
    assert_eq!(picks(), names().len());

    // Cada clic llega a su programa, en el orden en que los manda el Explorador.
    let icon = |n: &str| {
        let i = names().iter().position(|x| x == n).unwrap();
        place(&format!("Pick({i})")).unwrap()
    };
    let r = icon("Programa temprano");
    assert_eq!(whereabouts(early), Some(r), "abierto, cada uno está en su sitio");
    let (x, y) = r.center();
    click(x, y);
    let left = [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT];
    until("clic", || heard(early) == left);
    capture("icono");
    click_with([MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP], x, y);
    until("clic derecho", || heard(early).ends_with(&[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]));
    let (x, y) = icon("Programa tardío").center();
    click(x, y);
    click(x, y);
    let (down, up) = (WM_LBUTTONDOWN, WM_LBUTTONUP);
    until("doble clic", || heard(late) == [WM_MOUSEMOVE, down, up, down, up, WM_LBUTTONDBLCLK]);
    assert!(heard(quiet).is_empty(), "{:?}", heard(quiet));
    assert!(panel().is_some(), "sigue abierto hasta que se use otra ventana");

    // Con el teclado: el primero, y el siguiente.
    tap(VK_RIGHT);
    tap(VK_RIGHT);
    tap(VK_RETURN);
    let second = names()[1].clone();
    let who = [("Programa temprano", early), ("Programa callado", quiet), ("Programa tardío", late)];
    let who = who.iter().find(|w| w.0 == second).map(|w| w.1);
    println!("el segundo es {second}: {:?}", who.map(heard));

    // Lo que cambia mientras se ve, se ve.
    let _ = unsafe { SetWindowTextW(hwnd(late), w!("Otro nombre")) };
    assert!(notify(NIM_MODIFY, late));
    until("nombre nuevo", || shown("Otro nombre") && !shown("Programa tardío"));
    let before = picks();
    assert!(notify(NIM_DELETE, quiet));
    until("quitado", || !shown("Programa callado") && picks() == before - 1);
    register(quiet);
    until("puesto otra vez", || shown("Programa callado") && picks() == before);
    tap(VK_ESCAPE);
    until("panel cerrado", || panel().is_none());

    // Un programa que termina sin quitar su icono.
    close(early);
    until("retirado", || !shown("Programa temprano"));

    // Los programas piden su progreso a la barra de Windows, y todavía pueden.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
        list.HrInit().unwrap();
        let a = open("con progreso", NORMAL);
        list.SetProgressValue(hwnd(a), 1, 2).unwrap();
        close(a);
    }

    // Sin panel propio, la flecha enseña la barra de Windows.
    let file = t.dir.join("tessera.toml");
    std::fs::write(&file, DEFAULT.replace("icons = true", "icons = false")).unwrap();
    until("deja de recibirlos", || state()["hosting"] == false);
    assert!(notify(NIM_MODIFY, late), "el Explorador los tiene todos");
    t.ask("toggle tray");
    until("la barra de Windows", || visible(bar));
    std::fs::write(&file, DEFAULT).unwrap();
    until("vuelve a recibirlos", || state()["hosting"] == true && shown("Otro nombre"));

    // El Explorador se reinicia.
    let kill = |what: &str| std::process::Command::new("taskkill").args(["/F", "/IM", what]).status().unwrap();
    assert!(kill("explorer.exe").success());
    let gone = std::time::Instant::now();
    while win::taskbar().is_none_or(|h| id(h) == bar) {
        assert!(gone.elapsed() < Duration::from_secs(60), "Windows no volvió a abrir el Explorador");
        if gone.elapsed() > Duration::from_secs(15) {
            let _ = std::process::Command::new("explorer.exe").spawn();
            wait(5000);
        }
        wait(100);
    }
    println!("el Explorador vuelve en {:?}", gone.elapsed());
    let bar = win::taskbar().map(id).unwrap();
    until("los recibe otra vez", || state()["hosting"] == true && shown("Otro nombre") && shown("Tessera"));
    until("la barra nueva también se oculta", || !visible(bar));
    // Mientras termina de arrancar se pone otra vez delante, y los programas hablan solo con él.
    // Puede que nadie cambie de ventana en ese rato.
    let over = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd(bar), Some(HWND_TOPMOST), 0, 0, 0, 0, over) }.unwrap();
    let after = resident("Programa posterior", 4, None);
    until("uno más", || shown("Programa posterior"));

    // Al salir, el Explorador se queda con todos.
    t.ask("quit");
    until("cerrado", || t.try_ask("query state").is_err());
    until("la barra de Windows vuelve", || visible(bar));
    for (name, h) in [("posterior", after), ("tardío", late), ("callado", quiet)] {
        assert!(notify(NIM_MODIFY, h), "el Explorador no tiene el {name}");
    }
    let mut other = data(after);
    other.uID = NUMBER + 1;
    let known = unsafe { Shell_NotifyIconW(NIM_MODIFY, &other) }.as_bool();
    assert!(!known, "el Explorador dice que no a los que no conoce");
    for h in [quiet, late, after] {
        notify(NIM_DELETE, h);
        close(h);
    }
}
