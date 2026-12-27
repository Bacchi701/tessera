//! Los apartados que son una lista: Historial, Usuarios, Detalles y Servicios.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use tessera_app::win::hwnd;
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Sus columnas, en el orden en que se leen.
const PID: usize = 0;
const STATE: usize = 1;
const USER: usize = 2;
const BITS: usize = 5;
/// Las de un servicio.
const ID: usize = 0;
const NUMBER: usize = 1;
const NOW: usize = 2;

fn cell(r: &Value, n: usize) -> &str {
    r["cells"][n].as_str().unwrap_or_default()
}

fn quiet(exe: &str, args: &[&str]) -> Child {
    Command::new(exe).args(args).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap()
}

fn alive(c: &mut Child) -> bool {
    c.try_wait().unwrap().is_none()
}

/// La prioridad de un proceso y en qué procesadores puede correr.
fn settings(pid: u32) -> (u32, usize, usize) {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).unwrap();
        let (mut own, mut all) = (0, 0);
        GetProcessAffinityMask(p, &mut own, &mut all).unwrap();
        let class = GetPriorityClass(p);
        let _ = CloseHandle(p);
        (class, own, all)
    }
}

struct Pages(Tareas);

impl Pages {
    fn go(&self, n: u16, name: &str) {
        chord(&[VK_CONTROL, VIRTUAL_KEY(VK_1.0 + n)]);
        until(name, || self.0.view()["page"] == name);
    }
    fn find(&self, f: impl Fn(&Value) -> bool) -> Option<Value> {
        self.0.rows().into_iter().find(|r| f(r))
    }
    /// Escribe en el filtro lo que deja una sola fila, y devuelve dónde está.
    fn only(&self, text: &str, f: impl Fn(&Value) -> bool) -> (i32, i32) {
        while self.0.view()["filter"] != "" {
            tap(VK_ESCAPE);
            wait(50);
        }
        write(text);
        until(text, || self.0.view()["filter"] == text && self.find(&f).is_some_and(|r| !r["rect"].is_null()));
        rect(&self.find(&f).unwrap()["rect"]).center()
    }
    /// Pulsa un elemento del menú de una fila.
    fn menu(&self, at: (i32, i32), path: &[&str]) {
        right_click(at.0, at.1);
        until("menú", || !self.0.view()["menu"].is_null());
        for text in path {
            self.0.choose(text);
        }
    }
    fn button(&self, text: &str) {
        until(text, || self.0.view()["button"] == json!({ "text": text, "on": true }));
        let (x, y) = rect(&self.0.view()["end"]).center();
        click(x, y);
    }
}

#[test]
fn apartados() {
    let me = std::env::var("USERNAME").unwrap();
    let mut p = Pages(Tareas::start(DEFAULT));
    until("al frente", || front() == p.0.hwnd);
    let own = p.0.child.id().to_string();

    // Detalles: un proceso por fila, con su dueño y para qué procesador es.
    p.go(5, "details");
    let is_own = |r: &Value| cell(r, PID) == own;
    until("con su dueño", || p.find(is_own).is_some_and(|r| cell(&r, USER) == me));
    let r = p.find(is_own).unwrap();
    assert_eq!(
        (r["name"].as_str(), cell(&r, STATE), cell(&r, BITS)),
        (Some("tessera-tareas.exe"), "En ejecución", "x64")
    );
    wait(600);
    capture("t-detalles");
    // Los que no se dejan preguntar también tienen dueño.
    let csrss = p.find(|r| r["name"] == "csrss.exe").unwrap();
    assert!(!cell(&csrss, USER).is_empty() && cell(&csrss, USER) != "–", "{csrss}");
    let nameless: Vec<Value> = p.0.rows().into_iter().filter(|r| cell(r, USER) == "–").collect();
    println!("sin dueño: {nameless:?}");

    // Cada página recuerda su orden.
    let (x, y) = rect(&p.0.view()["heads"]["memory"]).center();
    click(x, y);
    until("por memoria", || p.0.view()["sort"] == json!(["memory", false]));
    let sizes = |rows: Vec<Value>| rows.iter().map(|r| r["memory"].as_u64().unwrap() >> 20).collect::<Vec<_>>();
    // Con el puntero encima el orden se queda como estaba.
    until("ordenado", || {
        let sizes = sizes(p.0.rows());
        sizes.windows(2).all(|w| w[0] + 1 >= w[1])
    });
    p.go(0, "processes");
    assert_eq!(p.0.view()["sort"], json!(["cpu", false]));
    p.go(5, "details");
    assert_eq!(p.0.view()["sort"], json!(["memory", false]));

    // La prioridad y los procesadores, de un proceso que es de la prueba.
    let mut root = quiet("cmd.exe", &["/c", "ping -n 120 127.0.0.1"]);
    let (pid, number) = (root.id(), root.id().to_string());
    let at = p.only(&number, |r| cell(r, PID) == number);
    p.menu(at, &["Prioridad"]);
    wait(300);
    capture("t-submenu");
    p.0.choose("Baja");
    until("prioridad baja", || settings(pid).0 == IDLE_PRIORITY_CLASS.0);
    until("menú cerrado", || p.0.view()["menu"].is_null());
    let (_, before, all) = settings(pid);
    assert_eq!(before, all);
    p.menu(at, &["Afinidad", "CPU 0"]);
    until("sin el primero", || settings(pid).1 == all & !1);
    // El menú sigue abierto y dice cómo está.
    let on = |text: &str| {
        let v = p.0.view();
        v["menu"].as_array().and_then(|m| m.iter().find(|i| i["text"] == text)).map(|i| i["on"] == true)
    };
    until("dice cómo está", || on("CPU 0") == Some(false) && on("Todos") == Some(false));
    p.0.choose("CPU 0");
    until("todos otra vez", || settings(pid).1 == all && on("Todos") == Some(true));
    tap(VK_ESCAPE);
    until("se cierra un nivel", || on("CPU 0").is_none() && on("Modo de eficiencia").is_some());
    tap(VK_ESCAPE);
    until("menú cerrado", || p.0.view()["menu"].is_null());

    // Con todos los que salieron de él.
    let children = || p.find(|r| r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("ping.exe")));
    tap(VK_ESCAPE);
    until("el que abrió", || children().is_some());
    let at = p.only(&number, |r| cell(r, PID) == number);
    p.menu(at, &["Finalizar árbol"]);
    wait(300);
    capture("t-arbol");
    println!("{}", p.0.view()["menu"]);
    p.0.choose("Finalizar los");
    until("terminado", || !alive(&mut root));
    tap(VK_ESCAPE);
    until("y el que abrió", || p.0.view()["filter"] == "" && children().is_none());

    // Usuarios: la sesión propia, desplegada.
    p.go(4, "users");
    let session = |r: &Value| r["depth"] == 0 && r["name"] == me.as_str();
    until("quien usa el equipo", || p.find(session).is_some());
    let inside = |r: &Value| r["depth"] == 1 && r["pids"].as_array().unwrap().contains(&json!(p.0.child.id()));
    until("con sus programas", || p.find(inside).is_some());
    wait(400);
    capture("t-usuarios");
    let (x, y) = rect(&p.find(session).unwrap()["rect"]).center();
    click(x, y);
    until("elegida", || p.0.view()["button"] == json!({ "text": "Desconectar", "on": true }));
    // Una sesión no se termina con una tecla.
    tap(VK_DELETE);
    wait(600);
    assert_eq!((p.0.view()["doing"].clone(), p.0.view()["selected"].as_str()), (Value::Null, Some(me.as_str())));

    // Servicios: uno que no hace falta, arrancado, reiniciado y parado.
    p.go(6, "services");
    until("los servicios", || p.0.rows().len() > 50);
    wait(300);
    capture("t-servicios");
    println!("{}", p.0.view()["note"]);
    let service = |r: &Value| cell(r, ID).eq_ignore_ascii_case("seclogon");
    let state = || p.find(service).map(|r| (cell(&r, NOW).to_string(), cell(&r, NUMBER).to_string()));
    let is = |s: &str| state().is_some_and(|(now, _)| now == s) && p.0.view()["doing"].is_null();
    let at = p.only("seclogon", service);
    let had = state().unwrap().0;
    println!("seclogon: {had}");
    click(at.0, at.1);
    if had != "Detenido" {
        p.button("Detener");
        until("detenido", || is("Detenido"));
    }
    p.button("Iniciar");
    until("en marcha", || is("En ejecución"));
    let first = state().unwrap().1;
    p.menu(at, &["Reiniciar"]);
    until_ms(30_000, "reiniciado", || is("En ejecución") && state().unwrap().1 != first);
    p.menu(at, &["Detener"]);
    until("detenido", || is("Detenido"));
    if had != "Detenido" {
        p.button("Iniciar");
        until("como estaba", || is("En ejecución"));
    }

    // De un servicio a su proceso, y de vuelta.
    let events = |r: &Value| cell(r, ID).eq_ignore_ascii_case("EventLog");
    let at = p.only("eventlog", events);
    let number = cell(&p.find(events).unwrap(), NUMBER).to_string();
    p.menu(at, &["Ir a detalles"]);
    until("su proceso", || {
        let v = p.0.view();
        v["page"] == "details" && v["selected_pids"] == json!([number.parse::<u32>().unwrap()])
    });
    let host = |r: &Value| cell(r, PID) == number;
    until("a la vista", || p.find(host).is_some_and(|r| !r["rect"].is_null()));
    wait(400);
    capture("t-elegido");
    let at = rect(&p.find(host).unwrap()["rect"]).center();
    p.menu(at, &["Ir a los servicios"]);
    until("sus servicios", || p.0.view()["page"] == "services" && p.0.view()["filter"] == number.as_str());
    assert!(p.find(events).is_some());
    tap(VK_ESCAPE);

    // Lo que no se puede hacer se dice, y da tiempo a leerlo.
    p.go(0, "processes");
    let shell = |r: &Value| r["path"].as_str().unwrap().to_lowercase().ends_with(r"\windows\explorer.exe");
    let at = p.only("explorer", shell);
    click(at.0, at.1);
    tap(VK_DELETE);
    let no = "Windows lo necesita para funcionar";
    until("lo dice", || p.0.view()["note"] == no);
    wait(2500);
    assert_eq!(p.0.view()["note"], no);
    until("y luego se quita", || p.0.view()["note"].as_str().unwrap().ends_with(" procesos"));
    tap(VK_ESCAPE);

    // Historial: lo que ha ido anotando Windows.
    p.go(2, "history");
    until_ms(60_000, "el historial", || !p.0.rows().is_empty());
    wait(400);
    capture("t-historial");
    let v = p.0.view();
    println!("{} · {} filas", v["note"], v["rows"].as_array().unwrap().len());
    assert!(v["note"].as_str().unwrap().starts_with("Desde el "), "{}", v["note"]);
    let shell = |r: &Value| r["path"].as_str().unwrap().eq_ignore_ascii_case(r"C:\Windows\explorer.exe");
    assert!(p.find(shell).is_some());
    let read = v["count"].as_u64().unwrap();
    p.button("Actualizar");
    until_ms(60_000, "actualizado", || p.0.view()["count"].as_u64().unwrap() > read);

    // La próxima vez se abre donde estaba, y cada página con su orden.
    close(p.0.hwnd);
    until("cerrado", || p.0.child.try_wait().unwrap().is_some());
    let dir = PathBuf::from(std::env::var_os("TESSERA_STATE_DIR").unwrap());
    let mut again = Command::new(exe("tessera-tareas.exe")).spawn().unwrap();
    until("otra vez", || find(TAREAS).is_some());
    let h = find(TAREAS).unwrap();
    until("donde estaba", || view_of(h, &dir, "tareas")["page"] == "history");
    tessera_app::win::to_front(hwnd(h));
    until("al frente", || front() == h);
    chord(&[VK_CONTROL, VK_6]);
    until("con su orden", || view_of(h, &dir, "tareas")["sort"] == json!(["memory", false]));
    close(h);
    let _ = again.wait();
}
