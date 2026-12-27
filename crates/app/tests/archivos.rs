//! Los archivos del inicio: el proceso que pregunta al índice de Windows, y cómo entran en la
//! lista mientras se escribe, se elige o se hace clic.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Instant, UNIX_EPOCH};
use tessera_app::clipboard;
use tessera_app::files::{ORDER, Search};
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use tessera_core::files::{Answer, Question};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn powershell(script: &str) -> i32 {
    let status = Command::new("powershell").args(["-NoProfile", "-Command", script]).status();
    status.ok().and_then(|s| s.code()).unwrap_or(-1)
}

/// La búsqueda de Windows, que en la integración continua viene apagada, y unos archivos en
/// Documentos. Al acabar queda todo como estaba.
struct Index {
    woken: bool,
    files: Vec<PathBuf>,
}

impl Index {
    fn on(names: &[&str]) -> Self {
        let wake = "if ((Get-Service wsearch).StartType -eq 'Disabled') { \
            Set-Service wsearch -StartupType Manual; Start-Service wsearch; exit 3 }";
        let woken = powershell(wake) == 3;
        let docs = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        let files: Vec<PathBuf> = names.iter().map(|n| docs.join(n)).collect();
        files.iter().for_each(|f| std::fs::write(f, "hola").unwrap());
        Self { woken, files }
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        self.files.iter().for_each(|f| drop(std::fs::remove_file(f)));
        if self.woken {
            powershell("Stop-Service wsearch -Force; Set-Service wsearch -StartupType Disabled");
        }
    }
}

#[test]
fn archivos() {
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);

    // ------------------------------------------------- el proceso, con el índice de verdad
    let start = Instant::now();
    let s = Search::open(exe("tessera.exe"), || {});
    let mut n = 0;
    let mut ask = |text: &str| -> Answer {
        n += 1;
        s.ask(Question { n, text: text.into() }).unwrap();
        let mut got = None;
        until("contesta", || {
            got = s.answer().filter(|a| a.n == n);
            got.is_some()
        });
        got.unwrap()
    };
    let off = ask("prueba").off;
    println!("primera respuesta a los {} ms, con la búsqueda apagada: {off}", start.elapsed().as_millis());
    {
        let name = "tessera_prueba #1 100%25 l'été ñandú.txt";
        let index = Index::on(&[name, "tessera-guion.txt"]);
        assert_eq!(off, index.woken, "sabe si está apagada");
        let mut has = |text: &str, name: &str| {
            let a = ask(text);
            assert!(!a.off);
            a.found.iter().any(|f| f.path.ends_with(name))
        };
        let start = Instant::now();
        until_ms(90_000, "indexado", || has("prueba", name) && has("guion", "tessera-guion.txt"));
        println!("en el índice a los {} ms", start.elapsed().as_millis());
        for text in ["tessera_prueba", "TESSERA prueba", "l'été", "l'ete", "nandu", "100%", "#1 ñandú", "tessera txt"]
        {
            let start = Instant::now();
            assert!(has(text, name), "{text}");
            println!("«{text}» en {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        }
        for text in ["tessera-guion", "tessera-g", "tessera-guion.txt", "-guion"] {
            println!("«{text}»: {}", has(text, "tessera-guion.txt"));
        }
        // Lo que guardan los programas y el menú Inicio también está en el índice.
        for text in ["txt", "lnk", "settings", "microsoft"] {
            let all = ask(text).found;
            let bad = all.iter().find(|f| f.path.contains(r"\AppData\") || f.path.contains(r"\ProgramData\"));
            println!("«{text}»: {}", all.len());
            assert!(bad.is_none(), "{bad:?}");
        }
        std::fs::remove_file(&index.files[0]).unwrap();
        assert!(!ask("prueba").found.iter().any(|f| f.path.ends_with(name)), "lo borrado no sale");
        println!("quien busca ocupa {:.1} MB", memory(s.pid().unwrap()));
    }

    // ------------------------------------------------- el proceso, con respuestas preparadas
    let dir = t.dir.join("archivos");
    std::fs::create_dir_all(&dir).unwrap();
    let ran = dir.join("ejecutado.txt");
    let fake = |ms: u64, off: bool, names: &[&str]| {
        let now = UNIX_EPOCH.elapsed().unwrap().as_secs();
        let one = |name: &&str| {
            let path = dir.join(name);
            let text = if name.ends_with(".cmd") { "@echo si> \"%~dp0ejecutado.txt\"" } else { "hola" };
            std::fs::write(&path, text).unwrap();
            json!({"path": path, "changed": now})
        };
        let mut found: Vec<_> = names.iter().map(one).collect();
        found.push(json!({"path": dir.join("informe borrado.txt"), "changed": now}));
        std::fs::write(t.dir.join("archivos.json"), json!({"wait_ms": ms, "off": off, "found": found}).to_string())
            .unwrap();
    };
    // Las letras seguidas se juntan, y lo borrado no sale.
    fake(300, false, &["informe.txt", "informe viejo.txt"]);
    for (n, text) in [(101, "in"), (102, "inf"), (103, "info")] {
        s.ask(Question { n, text: text.into() }).unwrap();
    }
    let mut seen = vec![];
    until("la última", || {
        seen.extend(s.answer());
        seen.last().is_some_and(|a| a.n == 103)
    });
    assert!(seen.iter().all(|a| a.n != 102), "{:?}", seen.iter().map(|a| a.n).collect::<Vec<_>>());
    assert_eq!(seen.last().unwrap().found.len(), 2);
    let pid = s.pid().unwrap();
    drop(s);
    until_ms(1000, "se va con quien pregunta", || !alive(pid));
    // Atascado, y sin que nadie lo mate: como si Tessera se hubiera cerrado de golpe.
    fake(60_000, false, &[]);
    let mut c = Command::new(exe("tessera.exe"));
    let mut lost = c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut input = lost.stdin.take().unwrap();
    writeln!(input, r#"{{"n": 1, "text": "informe"}}"#).unwrap();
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
    const FILES: [&str; 3] = ["informe.txt", "informe viejo.txt", "instalar informe.cmd"];
    let search = |ms: u64, text: &str| {
        if panel().is_some() {
            toggle(false);
        }
        fake(ms, false, &FILES);
        toggle(true);
        write(text);
        until("escrito", || shows()["query"] == text);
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
    let named = |start: &str, not: &str| {
        let fits = |s: String| s.starts_with(start) && (not.is_empty() || !s.starts_with(not));
        win::top_level().into_iter().filter(|h| win::pid(*h) != std::process::id()).find(|h| fits(win::title(*h)))
    };
    search(800, "informe");
    tap(VK_RETURN);
    wait(200);
    assert!(panel().is_some(), "espera a los archivos");
    let mut note = None;
    until("abierto", || {
        note = named("informe", "informe viejo");
        note.is_some() && panel().is_none()
    });
    println!("abierto «{}»", win::title(note.unwrap()));
    close(id(note.unwrap()));
    until("cerrado", || named("informe", "").is_none());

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
    let copied = || clipboard::paste(hwnd(a));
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
