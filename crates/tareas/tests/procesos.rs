//! La página de procesos, con Tessera en marcha: lo que se elige es lo que se termina.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn quiet(exe: &Path) -> Child {
    let args = ["-n", "120", "127.0.0.1"];
    Command::new(exe).args(args).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap()
}

fn pids(r: &Value) -> Vec<u32> {
    r["pids"].as_array().into_iter().flatten().filter_map(|p| p.as_u64()).map(|p| p as u32).collect()
}

fn alive(c: &mut Child) -> bool {
    c.try_wait().unwrap().is_none()
}

#[test]
fn procesos() {
    let t = Tessera::start(DEFAULT);
    let a = open("azul", NORMAL);
    until("en el mosaico y activa", || t.tile(a).is_some() && t.ask("query state")["foreground"] == a);
    t.ask("send 2");
    until("en otro escritorio", || !visible(a));

    // Las ventanas de otro escritorio siguen siendo aplicaciones.
    let tm = Tareas::start(DEFAULT);
    let me = std::process::id();
    until("en Aplicaciones", || tm.rows().iter().any(|r| r["section"] == "apps" && pids(r).contains(&me)));
    let own = tm.child.id();
    assert!(tm.rows().iter().any(|r| r["section"] == "apps" && pids(r).contains(&own)), "falta él mismo");
    wait(500);
    capture("t-procesos");

    // Dos programas con nombre propio, para distinguirlos de cualquier otro.
    let dir = std::env::temp_dir().join(format!("tessera-pings-{me}"));
    std::fs::create_dir_all(&dir).unwrap();
    let copies = ["prueba-uno.exe", "prueba-dos.exe", "prueba-tres.exe"].map(|n| dir.join(n));
    for c in &copies {
        std::fs::copy(win::windows_dir().join(r"System32\ping.exe"), c).unwrap();
    }
    let [mut one, mut two, mut three] = copies.each_ref().map(|c| quiet(c));
    let has = |pid: u32| tm.rows().iter().position(|r| pids(r) == [pid]);
    let spot = |pid: u32| rect(&tm.rows()[has(pid).unwrap()]["rect"]).center();

    // Escribiendo en el filtro, Supr no termina nada.
    until("al frente", || front() == tm.hwnd);
    write("ping");
    until("filtrada", || tm.view()["filter"] == "ping" && has(one.id()).is_some() && has(three.id()).is_some());
    wait(300);
    capture("t-filtro");
    tap(VK_DELETE);
    wait(700);
    assert!(alive(&mut one) && alive(&mut two) && alive(&mut three));

    // Se elige lo que se pulsó aunque la lista cambie antes de soltar.
    let (x, y) = spot(two.id());
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y) };
    wait(100);
    press(MOUSEEVENTF_LEFTDOWN);
    let mut noise: Vec<Child> = (0..6).map(|_| quiet(&copies[0])).collect();
    wait(1500);
    noise.iter_mut().for_each(|c| {
        let _ = c.kill();
        let _ = c.wait();
    });
    press(MOUSEEVENTF_LEFTUP);
    until("el elegido", || tm.view()["selected_pids"] == serde_json::json!([two.id()]));
    tap(VK_DELETE);
    until("terminado", || !alive(&mut two));
    assert!(alive(&mut one) && alive(&mut three));
    until("fuera de la lista", || has(two.id()).is_none());

    // El menú actúa sobre lo que se pulsó aunque la lista cambie con él abierto.
    let (x, y) = spot(three.id());
    right_click(x, y);
    until("menú", || !tm.view()["menu"].is_null());
    one.kill().unwrap();
    let _ = one.wait();
    let mut last = quiet(&copies[0]);
    wait(1500);
    capture("t-menu");
    println!("{}", tm.view()["menu"]);
    tm.choose("Finalizar tarea");
    until("terminado desde el menú", || !alive(&mut three));
    assert!(alive(&mut last));
    last.kill().unwrap();
    let _ = last.wait();

    // Quita el filtro, y ordena por memoria.
    tap(VK_ESCAPE);
    until("sin filtro", || tm.view()["filter"] == "");

    // En otro escritorio no lee nada, y al volver sigue.
    let count = || tm.view()["count"].as_u64().unwrap();
    t.ask("workspace 3");
    until("oculta", || !visible(tm.hwnd));
    wait(300);
    let before = count();
    wait(3000);
    assert_eq!(count(), before, "lee aunque no se vea");
    t.ask("workspace 1");
    until("vuelve a leer", || count() > before + 1);
    let _ = std::fs::remove_dir_all(dir);
}
