//! Los programas de Tessera que ocupan el lugar de uno de Windows.
#![cfg(windows)]

mod comun;

use comun::*;
use std::process::Command;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
use windows::core::w;

const WINDOWS: &str = "TaskManagerWindow";

fn esc() {
    chord(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]);
}

/// La cierra. Su proceso tiene que terminar con ella: si no, la siguiente no saldría.
fn gone(class: &str) {
    if let Some(h) = find(class) {
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(win::hwnd(h))) };
        close(h);
        until("cerrado", || find(class).is_none());
        if let Ok(p) = process {
            let start = std::time::Instant::now();
            let end = unsafe { WaitForSingleObject(p, 3000) };
            println!("{class}: proceso fuera en {:?}", start.elapsed());
            assert_eq!(end, WAIT_OBJECT_0, "{class}: sigue el proceso");
            let _ = unsafe { CloseHandle(p) };
        }
    }
    wait(500);
}

/// El hilo de la ventana de Tessera, parado o en marcha.
fn main_thread(stop: bool) {
    unsafe {
        let main = FindWindowW(w!("TesseraMain"), None).unwrap();
        let id = GetWindowThreadProcessId(main, None);
        let t = OpenThread(THREAD_SUSPEND_RESUME, false, id).unwrap();
        if stop {
            SuspendThread(t)
        } else {
            ResumeThread(t)
        };
        let _ = CloseHandle(t);
    }
}

#[test]
fn administrador_de_tareas() {
    let t = Tessera::start(DEFAULT);
    let button = |h: isize| {
        let s = t.ask("query state");
        let all = s["apps"].as_array().cloned().unwrap_or_default();
        all.iter().find(|a| a["windows"].as_array().is_some_and(|w| w.contains(&h.into()))).map(|a| a["key"].clone())
    };
    until("lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    esc();
    until("el de Tessera", || find(TAREAS).is_some());
    let ours = find(TAREAS).unwrap();
    until("delante", || front() == ours);
    assert!(find(WINDOWS).is_none());
    until("en la barra", || button(ours).is_some());
    let key = button(ours);
    println!("botón {key:?}");
    gone(TAREAS);
    // Mismo botón que el de Windows, en cualquier idioma.
    let mut windows = Command::new("taskmgr.exe").spawn().unwrap();
    until("el de Windows", || find(WINDOWS).is_some_and(|h| button(h) == key));
    gone(WINDOWS);
    let _ = windows.wait();

    // Desde el inicio.
    t.ask("toggle launcher");
    wait(1000);
    write("task manager");
    wait(700);
    tap(VK_RETURN);
    until("desde el inicio", || find(TAREAS).is_some());
    gone(TAREAS);

    // Con Tessera parada también sale.
    main_thread(true);
    esc();
    let start = std::time::Instant::now();
    while find(TAREAS).is_none() && start.elapsed().as_secs() < 8 {
        wait(50);
    }
    let found = find(TAREAS).is_some();
    main_thread(false);
    assert!(found, "no sale con Tessera parada");
    gone(TAREAS);
    drop(t);

    // Uno que se cierra con error al arrancar: sale el de Windows.
    let dir = std::env::temp_dir().join(format!("tessera-rota-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(exe("tessera.exe"), dir.join("tessera.exe")).unwrap();
    std::fs::copy(win::windows_dir().join(r"System32\where.exe"), dir.join("tessera-tareas.exe")).unwrap();
    let t = Tessera::start_from(&dir.join("tessera.exe"), DEFAULT);
    esc();
    until("el de Windows en su lugar", || find(WINDOWS).is_some());
    gone(WINDOWS);
    drop(t);
    let _ = std::fs::remove_dir_all(dir);

    // Apagado, es cosa de Windows.
    let t = Tessera::start(&format!("{DEFAULT}\n[tools]\ntask_manager = false\n"));
    esc();
    until("el de Windows", || find(WINDOWS).is_some());
    assert!(find(TAREAS).is_none());
    gone(WINDOWS);
    drop(t);
}
