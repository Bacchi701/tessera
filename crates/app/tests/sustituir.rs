//! Las herramientas de Tessera en el lugar de las de Windows. Cambia el registro del equipo
//! y lo deja como estaba.
#![cfg(windows)]

mod comun;

use comun::*;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};
use std::time::Instant;
use tessera_app::{replace, win};
use tessera_core::bridge::{State, value};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, NTSTATUS};
use windows::Win32::System::Diagnostics::Debug::CheckRemoteDebuggerPresent;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::BOOL;

const KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

/// Lo que haría Windows con el reemplazo puesto.
fn through(args: &str) {
    let mut c = Command::new(exe("tessera.exe"));
    c.args(["--puente", "taskmgr", "taskmgr.exe"]).args(args.split_whitespace());
    assert!(c.status().unwrap().success());
}

/// Con el reemplazo puesto, como cualquier otro programa.
fn windows(args: &str) {
    drop(Command::new("taskmgr.exe").args(args.split_whitespace()).spawn().unwrap());
}

fn debugged(h: isize) -> bool {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_INFORMATION, false, win::pid(win::hwnd(h))).unwrap();
        let mut yes = BOOL(0);
        CheckRemoteDebuggerPresent(p, &mut yes).unwrap();
        let _ = CloseHandle(p);
        yes.as_bool()
    }
}

/// Todo Tessera, parada o en marcha.
fn freeze(t: &Tessera, stop: bool) {
    windows_core::link!("ntdll.dll" "system" fn NtSuspendProcess(process: HANDLE) -> NTSTATUS);
    windows_core::link!("ntdll.dll" "system" fn NtResumeProcess(process: HANDLE) -> NTSTATUS);
    unsafe {
        let p = OpenProcess(PROCESS_SUSPEND_RESUME, false, t.pid).unwrap();
        if stop { NtSuspendProcess(p) } else { NtResumeProcess(p) }.ok().unwrap();
        let _ = CloseHandle(p);
    }
}

/// Espera a que salga, sin que la prueba termine si no sale.
fn comes(class: &str) -> bool {
    let start = Instant::now();
    while find(class).is_none() && start.elapsed().as_secs() < 8 {
        wait(30);
    }
    println!("{class} en {:?}", start.elapsed());
    find(class).is_some()
}

fn running(name: &str) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("IMAGENAME eq {name}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(name)
}

/// `open` abre el Administrador de tareas como lo haría otro programa.
fn everything(open: &dyn Fn(&str)) {
    let open = |args: &str| {
        // Quien abre un programa acaba de pulsar algo.
        press(MOUSE_EVENT_FLAGS(0));
        open(args);
        Instant::now()
    };
    let start = open("/2");
    until("con Tessera cerrada", || find(WINDOWS).is_some());
    println!("cerrada: el de Windows en {:?}", start.elapsed());
    assert!(!debugged(find(WINDOWS).unwrap()));
    gone(WINDOWS);

    let t = Tessera::start(DEFAULT);
    for (args, page) in [("", "processes"), ("/2", "processes"), ("/0 /startup", "startup")] {
        let start = open(args);
        until("delante", || find(TAREAS).is_some_and(|h| h == front()));
        println!("«{args}»: delante en {:?}", start.elapsed());
        // Siempre la misma ventana.
        until(page, || view_of(find(TAREAS).unwrap(), &t.dir, "tareas")["page"] == page);
        assert!(find(WINDOWS).is_none());
    }
    tap(VK_F12);
    until("F12", || find(WINDOWS).is_some());
    gone(WINDOWS);
    gone(TAREAS);
    // Y si no estaba abierta, también va directa a esa página.
    open("/0 /startup");
    until("inicio", || find(TAREAS).is_some());
    until("en inicio", || view_of(find(TAREAS).unwrap(), &t.dir, "tareas")["page"] == "startup");
    gone(TAREAS);

    open("/3");
    until("Ctrl+Alt+Supr", || find(WINDOWS).is_some());
    assert!(find(TAREAS).is_none());
    gone(WINDOWS);

    // Tessera ocupada con otra cosa: contesta igual.
    main_thread(true);
    open("/2");
    let there = comes(TAREAS);
    main_thread(false);
    assert!(there && find(WINDOWS).is_none(), "no sale con Tessera ocupada");
    gone(TAREAS);

    // Parada del todo: el de Windows, y al volver no sale el suyo con retraso.
    freeze(&t, true);
    open("/2");
    let there = comes(WINDOWS);
    freeze(&t, false);
    assert!(there, "no sale con Tessera parada");
    wait(1500);
    assert!(find(TAREAS).is_none());
    gone(WINDOWS);

    // Apagada en Personalizar, sin tocar nada más.
    std::fs::write(t.dir.join("tessera.toml"), format!("{DEFAULT}\n[tools]\ntask_manager = false\n")).unwrap();
    t.ask("reload");
    wait(500);
    open("/2");
    until("apagada", || find(WINDOWS).is_some());
    assert!(find(TAREAS).is_none());
    gone(WINDOWS);
}

fn run(order: &str) -> ExitStatus {
    Command::new(exe("tessera.exe")).arg(order).status().unwrap()
}

/// Lo que hay en la clave, si existe.
fn values() -> Option<String> {
    let out = Command::new("reg").args(["query", KEY]).output().unwrap();
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().into())
}

fn debugger() -> Option<String> {
    let text = values()?;
    let line = text.lines().find(|l| l.trim_start().starts_with("Debugger"))?;
    Some(line.split_once("REG_SZ")?.1.trim().into())
}

fn set_debugger(to: Option<&str>) {
    let mut c = Command::new("reg");
    match to {
        Some(v) => c.args(["add", KEY, "/v", "Debugger", "/t", "REG_SZ", "/d", v, "/f"]),
        None => c.args(["delete", KEY, "/v", "Debugger", "/f"]),
    };
    assert!(c.status().unwrap().success());
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap()).join("Tessera")
}

/// Pase lo que pase, las pruebas siguientes no encuentran nada de esta.
struct Back;

impl Drop for Back {
    fn drop(&mut self) {
        println!("{:?}", run(replace::BACK));
        [WINDOWS, TAREAS].into_iter().filter_map(find).for_each(close);
        wait(1000);
    }
}

#[test]
fn sustituir() {
    println!("administrador {}, con dos permisos {}", win::elevated(), win::split());
    let before = values();
    assert_eq!(replace::state(), State::Off);
    let _back = Back;
    everything(&through);

    assert!(run(replace::PUT).success());
    let bridge = dir().join("puente-2.exe");
    let ours = value(&bridge.display().to_string(), "taskmgr");
    assert_eq!(debugger(), Some(ours.clone()));
    assert!(replace::state() == State::On && replace::check(HWND::default()));
    everything(&windows);
    // Quien lo abre desde Ctrl+Alt+Supr.
    drop(Command::new("LaunchTM.exe").arg("/3").spawn().unwrap());
    until("LaunchTM", || find(WINDOWS).or(find(TAREAS)).is_some());
    println!("LaunchTM /3 abre el de Windows: {}", find(WINDOWS).is_some());
    gone(WINDOWS);

    // El de Tessera, roto: sale el de Windows y ningún puente se queda dando vueltas.
    let broken = std::env::temp_dir().join(format!("tessera-rota-{}", std::process::id()));
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::copy(exe("tessera.exe"), broken.join("tessera.exe")).unwrap();
    std::fs::copy(win::windows_dir().join(r"System32\where.exe"), broken.join("tessera-tareas.exe")).unwrap();
    let t = Tessera::start_from(&broken.join("tessera.exe"), DEFAULT);
    windows("");
    until("el de Windows", || find(WINDOWS).is_some());
    until("sin puentes", || !running("puente-2.exe"));
    gone(WINDOWS);
    drop(t);
    let _ = std::fs::remove_dir_all(broken);

    // Uno de otra versión se nota, y ponerlo otra vez lo cambia por el de esta.
    let old = dir().join("puente-0.exe");
    std::fs::copy(&bridge, &old).unwrap();
    set_debugger(Some(&value(&old.display().to_string(), "taskmgr")));
    assert_eq!(replace::state(), State::Old);
    assert!(run(replace::PUT).success());
    assert!(replace::state() == State::On && !old.exists());

    // Falta el archivo: se nota, y quitarlo lo limpia todo.
    std::fs::remove_file(&bridge).unwrap();
    assert_eq!(replace::state(), State::Broken);
    assert!(run(replace::BACK).success());
    assert_eq!((values(), replace::state(), dir().exists()), (before.clone(), State::Off, false));

    // De otro programa: ninguna de las dos órdenes lo toca, y lo demás se pone igual.
    let theirs = r#""C:\Tools\procexp64.exe""#;
    set_debugger(Some(theirs));
    assert!(run(replace::PUT).success() && replace::state() == State::On);
    assert_eq!(debugger().as_deref(), Some(theirs));
    assert!(run(replace::BACK).success() && replace::state() == State::Off);
    assert_eq!(debugger().as_deref(), Some(theirs));
    set_debugger(None);

    // El archivo no se puede escribir: falla y no deja el valor.
    std::fs::create_dir_all(dir()).unwrap();
    let busy = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(&bridge).unwrap();
    assert!(!run(replace::PUT).success());
    assert_eq!(debugger(), None);
    drop(busy);
    assert!(run(replace::BACK).success() && !dir().exists());

    // Desde el menú de Tessera, de ida y de vuelta.
    let t = Tessera::start(DEFAULT);
    let choose = || {
        let start = t.button("Panel(Launcher)").unwrap();
        let first = t.button("App(0)").map_or(win::screens()[0].full.w / 2, |a| a.x);
        right_click((start.right() + first) / 2, start.center().1);
        t.choose("Tessera");
        t.choose("Ocupar el lugar de las");
    };
    choose();
    until("puesto", || replace::state() == State::On);
    wait(3000);
    assert_eq!((debugger(), replace::state()), (Some(ours), State::On));
    capture("s-aviso");
    windows("");
    until("el de Tessera", || find(TAREAS).is_some());
    gone(TAREAS);
    choose();
    until("quitado", || replace::state() == State::Off && !dir().exists());
    drop(t);
}
