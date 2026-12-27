//! La calculadora de Tessera en el lugar de la de Windows: con su tecla, desde el inicio y desde
//! otros programas. Cambia el registro del equipo y lo deja como estaba.
#![cfg(windows)]

mod comun;

use comun::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use tessera_app::{replace, win};
use tessera_core::bridge::State;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const KEYS: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";

/// Las ventanas que puede enseñar la de Windows: la de la Tienda o, si no está, la de Windows Server.
fn windows() -> Option<isize> {
    let packaged = |h: &isize| win::title(win::hwnd(*h)).starts_with("Calc");
    find("CalcFrame").or_else(|| find("ApplicationFrameWindow").filter(packaged))
}

fn close_windows() {
    if let Some(h) = windows() {
        close(h);
    }
    until("la de Windows, cerrada", || windows().is_none());
    wait(300);
}

fn reg(args: &[&str]) -> Option<String> {
    let out = Command::new("reg").args(args).output().unwrap();
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().into())
}

/// Lo que hay en la clave de un programa y dentro de ella.
fn values(name: &str) -> Option<String> {
    reg(&["query", &format!(r"{KEYS}\{name}"), "/s"])
}

fn run(order: &str) -> bool {
    Command::new(exe("tessera.exe")).arg(order).status().unwrap().success()
}

/// Pase lo que pase, las pruebas siguientes no encuentran nada de esta.
struct Back;

impl Drop for Back {
    fn drop(&mut self) {
        println!("quitado: {}", run(replace::BACK));
        [windows(), find(CALCULADORA), find(WINDOWS), find(TAREAS)].into_iter().flatten().for_each(close);
        wait(1000);
    }
}

/// La abre otro programa, que acaba de recibir un clic.
fn launch(program: &Path, args: &[&str]) {
    press(MOUSE_EVENT_FLAGS(0));
    drop(Command::new(program).args(args).spawn().unwrap());
}

fn opens(what: &str) {
    until(what, || find(CALCULADORA).is_some_and(|h| h == front()));
    assert!(windows().is_none(), "{what}: sale también la de Windows");
    gone(CALCULADORA);
}

#[test]
fn calculadora_en_su_lugar() {
    assert_eq!(replace::state(), State::Off);
    let before = ["calc.exe", "taskmgr.exe"].map(values);
    println!("antes: {before:?}");
    let _back = Back;
    let system = win::windows_dir().join("System32");
    let calc = system.join("calc.exe");
    let narrow = win::windows_dir().join(r"SysWOW64\cmd.exe");

    // Con su tecla. Flota encima de lo demás, y en la barra se llama como la de Windows.
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let under = window("Debajo", false);
    until("colocada", || t.tile(under).is_some());
    let whole = t.tile(under);
    tap(VK_LAUNCH_APP2);
    until("con su tecla", || find(CALCULADORA).is_some_and(|h| h == front()));
    let ours = find(CALCULADORA).unwrap();
    let button = || {
        let all = state()["apps"].as_array().cloned().unwrap_or_default();
        all.into_iter().find(|a| a["windows"].as_array().is_some_and(|w| w.contains(&ours.into())))
    };
    until("en la barra", || button().is_some());
    let named = button().unwrap()["name"].as_str().unwrap().to_string();
    println!("en la barra: {named}");
    assert!(["Calculadora", "Calculator"].contains(&named.as_str()), "{named}");
    wait(500);
    assert_eq!((t.tile(ours), t.tile(under)), (None, whole), "no tiene que mover las demás");
    capture("calculadora-flota");
    // La de Windows sigue a mano, con el botón derecho.
    let of_windows = "Abrir la versión de Windows";
    let all = state()["apps"].as_array().cloned().unwrap();
    let i = all.iter().position(|a| a["windows"].as_array().is_some_and(|w| w.contains(&ours.into()))).unwrap();
    let (x, y) = t.button(&format!("App({i})")).unwrap().center();
    right_click(x, y);
    until(of_windows, || t.item(of_windows).is_some());
    wait(300);
    capture("calculadora-menu");
    t.choose(of_windows);
    until("la de Windows, desde la barra", || windows().is_some());
    close_windows();
    gone(CALCULADORA);

    // Desde el inicio, por como se llama.
    let search = || {
        t.ask("toggle launcher");
        until("inicio", || state()["panel"].as_i64().is_some_and(|p| p as isize == front()));
        write("calcu");
        wait(700);
    };
    search();
    capture("calculadora-inicio");
    tap(VK_RETURN);
    opens("desde el inicio");

    // Sin tocar nada de Windows, otro programa abre la suya.
    launch(&calc, &[]);
    until("la de Windows", || windows().is_some());
    assert!(find(CALCULADORA).is_none());
    close_windows();

    // Puesta en su lugar, sale desde cualquier programa, también de los de 32 bits.
    assert!(run(replace::PUT));
    println!("puesto: {}", values("calc.exe").unwrap());
    assert!(replace::state() == State::On && replace::check(Default::default()));
    launch(&calc, &[]);
    opens("desde otro programa");
    launch(Path::new("cmd.exe"), &["/c", "start calc"]);
    opens("con «start calc»");
    launch(&narrow, &["/c", "calc.exe"]);
    opens("desde uno de 32 bits");
    // Otro programa que se llama igual no tiene nada que ver.
    let dir = std::env::temp_dir().join(format!("otra-calculadora-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other: PathBuf = dir.join("calc.exe");
    std::fs::copy(system.join("whoami.exe"), &other).unwrap();
    let said = Command::new(&other).output().unwrap();
    assert!(said.status.success() && String::from_utf8_lossy(&said.stdout).contains('\\'), "{said:?}");
    let _ = std::fs::remove_dir_all(dir);
    assert!(find(CALCULADORA).is_none());

    // La de Windows, aunque la de Tessera esté puesta en su lugar.
    search();
    let (x, y) = t.button("Pick(0)").unwrap().center();
    right_click(x, y);
    t.choose(of_windows);
    until("la de Windows, desde el inicio", || windows().is_some());
    assert!(find(CALCULADORA).is_none());
    close_windows();

    // Apagada en Personalizar.
    let text =
        format!("{DEFAULT}\n[tools]\ncalculator = false\n[[rule]]\nclass = \"TesseraCalculadora\"\nfloat = false\n");
    std::fs::write(t.dir.join("tessera.toml"), text).unwrap();
    t.ask("reload");
    wait(500);
    launch(&calc, &[]);
    until("apagada", || windows().is_some());
    assert!(find(CALCULADORA).is_none());
    close_windows();
    // Una regla de cada uno manda más: esta la coloca con las demás.
    let mut child = Command::new(exe("tessera-calculadora.exe")).spawn().unwrap();
    until("colocada con las demás", || find(CALCULADORA).is_some_and(|h| t.tile(h).is_some()));
    gone(CALCULADORA);
    let _ = child.wait();
    close(under);
    drop(t);

    // Con Tessera cerrada, la de Windows.
    launch(&calc, &[]);
    until("con Tessera cerrada", || windows().is_some());
    assert!(find(CALCULADORA).is_none());
    close_windows();

    // Se quita y no queda nada.
    assert!(run(replace::BACK));
    assert_eq!((["calc.exe", "taskmgr.exe"].map(values), replace::state()), (before.clone(), State::Off));

    // Otro programa ya la reemplaza: no se toca, ni al poner ni al quitar lo demás.
    let key = format!(r"{KEYS}\calc.exe");
    let theirs = r"C:\Tools\otra.exe";
    reg(&["add", &key, "/v", "Debugger", "/t", "REG_SZ", "/d", theirs, "/f"]).unwrap();
    let left = values("calc.exe");
    assert!(run(replace::PUT) && replace::state() == State::On);
    assert_eq!(values("calc.exe"), left);
    assert!(run(replace::BACK) && replace::state() == State::Off);
    assert_eq!((values("calc.exe"), values("taskmgr.exe")), (left, before[1].clone()));
    reg(&["delete", &key, "/f"]).unwrap();

    // O solo la de otra carpeta: la de Tessera se pone a su lado y al quitarla queda como estaba.
    let part = format!(r"{key}\suya");
    reg(&["add", &key, "/v", "UseFilter", "/t", "REG_DWORD", "/d", "1", "/f"]).unwrap();
    reg(&["add", &part, "/v", "FilterFullPath", "/t", "REG_SZ", "/d", r"D:\otra\calc.exe", "/f"]).unwrap();
    reg(&["add", &part, "/v", "Debugger", "/t", "REG_SZ", "/d", theirs, "/f"]).unwrap();
    let left = values("calc.exe");
    assert!(run(replace::PUT) && replace::state() == State::On);
    assert!(run(replace::BACK) && replace::state() == State::Off);
    assert_eq!(values("calc.exe"), left);
    reg(&["delete", &key, "/f"]).unwrap();
}
