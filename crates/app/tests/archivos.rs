//! Los archivos del inicio: el proceso que los busca y cómo entran en la lista mientras se
//! escribe, se elige o se hace clic. Con respuestas preparadas; el índice de Windows, en
//! `indice.rs`.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::json;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Instant, UNIX_EPOCH};
use tessera_app::clipboard;
use tessera_app::files::{ORDER, Search};
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use tessera_core::files::Question;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[test]
fn archivos() {
    // Con los textos en las manos de Windows: la primera vez que se abre uno habiendo otro programa para
    // ellos, pregunta con cuál.
    let t = Tessera::start(&format!("{DEFAULT}\n[tools]\nnotepad = false\n"));
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);

    // ------------------------------------------------- el proceso, con respuestas preparadas
    let s = Search::open(exe("tessera.exe"), || {});
    let dir = t.dir.join("archivos");
    std::fs::create_dir_all(&dir).unwrap();
    let ran = dir.join("ejecutado.txt");
    // Lo que contesta al momento y lo que contesta después de mirar todos los nombres.
    let fake_both = |off: bool, first: (u64, &[&str]), rest: (u64, &[&str])| {
        let now = UNIX_EPOCH.elapsed().unwrap().as_secs();
        let one = |name: &&str| {
            let path = dir.join(name);
            let text = if name.ends_with(".cmd") { "@echo si> \"%~dp0ejecutado.txt\"" } else { "hola" };
            std::fs::write(&path, text).unwrap();
            json!({"path": path, "changed": now})
        };
        let mut found: Vec<_> = first.1.iter().map(one).collect();
        found.push(json!({"path": dir.join("informe borrado.txt"), "changed": now}));
        let late: Vec<_> = rest.1.iter().map(one).collect();
        let all = json!({"off": off, "wait_ms": first.0, "found": found, "rest_ms": rest.0, "rest": late});
        std::fs::write(t.dir.join("archivos.json"), all.to_string()).unwrap();
    };
    let fake = |ms: u64, off: bool, names: &[&str]| fake_both(off, (ms, names), (0, &[]));
    // Las letras seguidas se juntan, y lo borrado no sale.
    fake(300, false, &["informe.txt", "informe viejo.txt"]);
    for (n, text) in [(101, "in"), (102, "inf"), (103, "info")] {
        s.ask(Question { n, text: text.into(), now: false }).unwrap();
    }
    let mut seen = vec![];
    until("la última", || {
        seen.extend(s.answer());
        seen.last().is_some_and(|a| a.n == 103)
    });
    assert!(seen.iter().all(|a| a.n != 102), "{:?}", seen.iter().map(|a| a.n).collect::<Vec<_>>());
    assert_eq!(seen.last().unwrap().found.len(), 2);
    // Los que salen al mirar todos los nombres, detrás y sin repetir.
    fake_both(false, (0, &["informe.txt"]), (0, &["el informe.txt", "informe.txt"]));
    s.ask(Question { n: 104, text: "informe".into(), now: false }).unwrap();
    let mut all = None;
    until("todos", || {
        all = s.answer().filter(|a| a.n == 104 && !a.more);
        all.is_some()
    });
    let all: Vec<_> = all.unwrap().found.into_iter().map(|f| (f.path, f.loose)).collect();
    let path = |name: &str| dir.join(name).display().to_string();
    assert_eq!(all, [(path("informe.txt"), false), (path("el informe.txt"), true)]);
    let pid = s.pid().unwrap();
    drop(s);
    until_ms(1000, "se va con quien pregunta", || !alive(pid));
    // Atascado, y sin que nadie lo mate: como si Tessera se hubiera cerrado de golpe.
    fake(60_000, false, &[]);
    let mut c = Command::new(exe("tessera.exe"));
    let mut lost = c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut input = lost.stdin.take().unwrap();
    writeln!(input, r#"{{"n": 1, "text": "informe", "now": false}}"#).unwrap();
    wait(500);
    assert!(lost.try_wait().unwrap().is_none());
    drop(input);
    until_ms(1000, "termina solo", || lost.try_wait().unwrap().is_some());

    // ------------------------------------------------- en el inicio
    let a = window("una ventana", false);
    until("mosaico", || settled(&t, a));
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    let toggle = |open: bool| {
        tap(VK_LWIN);
        until("inicio", || if open { panel().is_some_and(|p| p == front()) } else { panel().is_none() });
        wait(350);
    };
    let shows = || state()["shows"].clone();
    let titles = || -> Vec<String> {
        let s = shows();
        s["sections"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap().into()).collect()
    };
    let selected = || -> Option<String> {
        let s = shows();
        let all = s["sections"].as_array()?.iter().flat_map(|s| s["items"].as_array().cloned().unwrap_or_default());
        all.map(|n| n.as_str().unwrap().to_string()).nth(s["selected"].as_u64()? as usize)
    };
    let listed = || -> Vec<String> {
        let s = shows();
        let files = s["sections"].as_array().unwrap().iter().find(|s| s["title"] == "Archivos").cloned();
        let names = files.map_or(vec![], |f| f["items"].as_array().unwrap().clone());
        names.iter().map(|n| n.as_str().unwrap().into()).collect()
    };
    const FILES: [&str; 3] = ["informe.txt", "informe viejo.txt", "instalar informe.cmd"];
    let look_for = |text: &str| {
        if panel().is_some() {
            toggle(false);
        }
        toggle(true);
        write(text);
        until("escrito", || shows()["query"] == text);
    };
    let search = |ms: u64, text: &str| {
        fake(ms, false, &FILES);
        look_for(text);
    };
    let both = || titles() == ["Archivos", ""];
    let web = "Buscar en la web «informe»";

    search(300, "informe");
    until("llegan", both);
    assert_eq!(selected().as_deref(), Some("informe.txt"));
    wait(300);
    capture("archivos");
    println!("quien busca ocupa {:.1} MB", memory(shows()["files"]["pid"].as_u64().unwrap() as u32));
    // Al seguir escribiendo no desaparecen mientras llega la respuesta.
    fake(3000, false, &FILES);
    write(" v");
    until("sigue escrito", || shows()["query"] == "informe v");
    assert!(both() && shows()["files"]["pending"] == true);
    assert_eq!(selected().as_deref(), Some("informe viejo.txt"));

    // Los que llevan lo escrito a mitad de una palabra llegan después, sin mover lo primero.
    fake_both(false, (0, &["informe.txt"]), (1500, &["preinforme.txt"]));
    look_for("informe");
    until("los primeros", || listed() == ["informe.txt"]);
    assert!(shows()["files"]["pending"] == true);
    let all = ["informe.txt", "preinforme.txt"];
    until("los demás, debajo", || listed() == all);
    assert_eq!(selected().as_deref(), Some("informe.txt"));
    // Y no se van y vuelven mientras se buscan otra vez.
    tap(VK_BACK);
    until("contestado otra vez", || {
        assert_eq!(listed(), all);
        shows()["query"] == "inform" && shows()["files"]["pending"] == false
    });

    // Lo que se eligió no cambia al llegar.
    search(1500, "informe");
    tap(VK_END);
    until("la web", || selected().as_deref() == Some(web));
    assert_eq!(titles(), [""]);
    until("llegan debajo de lo elegido", both);
    assert_eq!(selected().as_deref(), Some(web));

    // Con un botón pulsado la lista no cambia.
    search(1000, "informe");
    let row = t.button("Pick(0)").unwrap().center();
    let _ = unsafe { SetCursorPos(row.0, row.1) };
    press(MOUSEEVENTF_LEFTDOWN);
    wait(2000);
    assert_eq!(titles(), [""]);
    let r = win::window_rect(hwnd(panel().unwrap())).unwrap();
    glide((r.right() + 60, r.y - 20));
    press(MOUSEEVENTF_LEFTUP);
    until("al soltar", both);
    assert!(panel().is_some());

    // Con prisa se abre lo mismo que esperando, y no la web.
    let note = |name: &str| {
        let fits = |t: String| t.strip_prefix(name).is_some_and(|r| r.starts_with(['.', ' ']) && !r.starts_with(" v"));
        win::top_level().into_iter().filter(|h| win::pid(*h) != std::process::id()).find(|h| fits(win::title(*h)))
    };
    let opened = |name: &str, ms: u64| {
        let start = Instant::now();
        until_ms(ms, "se va el inicio", || panel().is_none());
        println!("«{name}» a los {} ms", start.elapsed().as_millis());
        until("abierto", || note(name).is_some());
        close(id(note(name).unwrap()));
        until("cerrado", || note(name).is_none());
    };
    search(800, "informe");
    tap(VK_RETURN);
    wait(200);
    assert!(panel().is_some(), "espera a los archivos");
    opened("informe", 5000);
    // A los que van detrás solo si no hay otra cosa que abrir.
    fake_both(false, (0, &["informe.txt"]), (60_000, &["preinforme.txt"]));
    look_for("informe");
    until("los primeros", || listed() == ["informe.txt"]);
    tap(VK_RETURN);
    opened("informe", 1500);
    fake_both(false, (0, &[]), (800, &["zqinforme.txt"]));
    look_for("qinforme");
    until("solo la web", || shows()["files"]["pid"].is_number() && titles() == [""]);
    tap(VK_RETURN);
    wait(200);
    assert!(panel().is_some(), "espera a todos los nombres");
    opened("zqinforme", 5000);

    // Lo que ejecuta algo, solo si se elige.
    search(800, "instalar");
    tap(VK_RETURN);
    until("sale", both);
    wait(600);
    assert!(panel().is_some() && selected().is_none() && !ran.exists());
    capture("ejecutable");
    tap(VK_DOWN);
    until("elegido", || selected().as_deref() == Some("instalar informe.cmd"));
    tap(VK_RETURN);
    until("elegido, sí", || ran.exists());

    // Si no contesta, Intro hace lo que hay a los 2 s: son letras sueltas de un programa.
    let map = || unsafe { FindWindowW(None, w!("Character Map")) }.ok();
    search(60_000, "chrmap");
    let first = selected().unwrap();
    tap(VK_RETURN);
    let start = Instant::now();
    until_ms(5000, "sin archivos", || map().is_some());
    println!("«{first}» abierto a los {} ms", start.elapsed().as_millis());
    close(id(map().unwrap()));
    until("mapa cerrado", || map().is_none());

    // El menú de un archivo.
    search(0, "informe");
    until("llegan para el menú", both);
    let row = t.button("Pick(0)").unwrap();
    right_click(row.x + 20, row.y + row.h / 2);
    until("menú del archivo", || t.item("Copiar la ruta").is_some());
    wait(400);
    capture("menu-archivo");
    assert!(t.item("Abrir su ubicación").is_some());
    t.choose("Copiar la ruta");
    let copied = || clipboard::paste(hwnd(a), clipboard::LINE);
    until("copiada", || copied() == dir.join("informe.txt").display().to_string());
    until("vuelve al inicio", || state()["menu"].is_null() && panel() == Some(front()));

    // Con la búsqueda de Windows apagada lo dice, y Intro sigue yendo a la web.
    toggle(false);
    fake(0, true, &[]);
    toggle(true);
    write("zzzz");
    until("lo dice", both);
    assert_eq!(selected().as_deref(), Some("Buscar en la web «zzzz»"));
    capture("apagada");
    let pid = shows()["files"]["pid"].as_u64().unwrap() as u32;
    toggle(false);
    until_ms(1000, "al cerrar no queda nada", || !alive(pid));
    // Pero no en cada búsqueda.
    toggle(true);
    write("character map");
    until("contestado", || shows()["files"]["pending"] == false && shows()["files"]["off"] == true);
    assert_eq!(titles(), [""]);
    toggle(false);

    // Se puede quitar.
    let bar = t.button("Panel(Launcher)").unwrap();
    right_click(bar.right() + 60, bar.center().1);
    t.choose("Personalizar");
    t.choose("Archivos en el inicio");
    until("guardado", || std::fs::read_to_string(t.dir.join("tessera.toml")).unwrap().contains("files = false"));
    // Una vez por cada menú abierto.
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    until("sin menú", || state()["menu"].is_null());
    fake(0, false, &FILES);
    toggle(true);
    write("informe");
    wait(800);
    assert!(titles() == [""] && shows()["files"]["pid"].is_null());
    toggle(false);
    println!("final {}", t.ask("query stats"));
    close(a);
}
