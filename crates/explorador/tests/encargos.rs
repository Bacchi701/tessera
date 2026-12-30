//! Lo que hace el proceso aparte cuando Windows pregunta algo, contestando como lo haría una persona.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tessera_app::win;
use tessera_core::deeds::{Job, Outcome, Seed};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// Un encargo, como lo pide la ventana.
struct Errand(Child);

impl Errand {
    fn new(owner: isize, job: Job) -> Self {
        let mut c = Command::new(exe("tessera-explorador.exe"));
        let mut child = c.arg("--hacer").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let _ = unsafe { AllowSetForegroundWindow(child.id()) };
        let order = serde_json::json!({"owner": owner, "job": job, "gift": null, "spanish": true}).to_string();
        child.stdin.take().unwrap().write_all(order.as_bytes()).unwrap();
        Self(child)
    }

    /// En qué ha quedado.
    fn end(mut self, what: &str) -> Outcome {
        let (to, from) = mpsc::channel();
        let out = self.0.stdout.take().unwrap();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = to.send(BufReader::new(out).read_line(&mut line).map(|_| line));
        });
        let Ok(line) = from.recv_timeout(Duration::from_secs(60)) else {
            // Puede que esté preguntando algo más.
            println!("al frente: {}\n{}", front(), on_screen());
            capture("e-parado");
            let _ = self.0.kill();
            panic!("no acaba: {what}");
        };
        assert!(self.0.wait().unwrap().success());
        let mut said: Value = serde_json::from_str(&line.unwrap()).unwrap();
        serde_json::from_value(said["Over"].take()).unwrap()
    }
}

/// Lo que cuenta Windows de cómo va, cuando ya se ve.
fn progress() -> isize {
    let mut found = None;
    until_ms(25_000, "cómo va", || {
        let mut all = win::top_level().into_iter().filter(|h| win::class(*h) == "OperationStatusWindow");
        found = all.find(|h| visible(win::id(*h))).map(win::id);
        found.is_some()
    });
    found.unwrap()
}

#[test]
fn windows_pregunta_y_se_sabe_en_que_queda() {
    let dir = Place::new("encargos-prueba");
    let owner = window("Dueña", false);
    let text = |name: &str| dir.at(name).to_str().unwrap().to_string();
    let all = |names: &[&str]| names.iter().map(|n| text(n)).collect::<Vec<_>>();
    let steps = |pairs: &[(&str, &str)]| pairs.iter().map(|(a, b)| (text(a), text(b))).collect::<Vec<_>>();
    let there = |name: &str| {
        let mut own: Vec<_> =
            std::fs::read_dir(dir.at(name)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        own.sort();
        own.join(" ")
    };
    let none = Outcome::default;
    let copy = |names: &[&str]| Errand::new(owner, Job::Copy { paths: all(names), to: text("d") });

    // Encima de otro. Lo que no se ha tocado no se cuenta.
    dir.file("a.txt", "nuevo");
    dir.file("b.txt", "b");
    dir.file(r"d\a.txt", "viejo");
    let e = copy(&["a.txt", "b.txt"]);
    Question::new("Replace or Skip Files").press("Skip this file");
    assert_eq!(e.end("saltarse uno"), Outcome { steps: steps(&[("b.txt", r"d\b.txt")]), ..none() });
    assert_eq!(dir.read(r"d\a.txt").as_deref(), Some("viejo"));

    let e = copy(&["a.txt", "b.txt"]);
    Question::new("Replace or Skip Files").press("Replace the files in the destination");
    assert_eq!(e.end("sustituir dos"), Outcome { over: all(&[r"d\a.txt", r"d\b.txt"]), ..none() });
    assert_eq!(dir.read(r"d\a.txt").as_deref(), Some("nuevo"));

    dir.file(r"d\a.txt", "viejo");
    let e = copy(&["a.txt"]);
    Question::new("Replace or Skip Files").press("Compare info for both files");
    let q = Question::new("1 File Conflict");
    wait(500);
    // Las casillas de los dos no tienen nombre.
    let r = win::window_rect(win::hwnd(q.window)).unwrap();
    for x in [39, 281] {
        click(r.x as i32 + x, r.y as i32 + 111);
        wait(300);
    }
    q.press("Continue");
    assert_eq!(e.end("conservar los dos"), Outcome { steps: steps(&[("a.txt", r"d\a (2).txt")]), ..none() });
    assert_eq!((dir.read(r"d\a.txt").as_deref(), there("d")), (Some("viejo"), "a (2).txt a.txt b.txt".into()));

    // Al cancelar la pregunta, Windows ya ha hecho todo lo demás. La página lleva la carpeta de sus imágenes.
    dir.file("página.html", "p");
    dir.file(r"página_files\i.png", "i");
    dir.file("c.txt", "c");
    let e = copy(&["página.html", "a.txt", "página_files", "c.txt"]);
    close(Question::new("Replace or Skip Files").window);
    let own = steps(&[("página.html", r"d\página.html"), ("página_files", r"d\página_files"), ("c.txt", r"d\c.txt")]);
    assert_eq!(e.end("cancelar"), Outcome { steps: own, left: all(&["a.txt"]), stopped: true, ..none() });
    assert_eq!(there("d"), "a (2).txt a.txt b.txt c.txt página.html página_files");

    // Para siempre, solo si se dice que sí.
    for (answer, left) in [("No", Some("c")), ("Yes", None)] {
        let e = Errand::new(owner, Job::Erase(all(&["c.txt"])));
        Question::new("Delete File").press(answer);
        let (stopped, all) = (left.is_some(), if left.is_some() { all(&["c.txt"]) } else { vec![] });
        assert_eq!((e.end(answer), dir.read("c.txt").as_deref()), (Outcome { left: all, stopped, ..none() }, left));
    }

    // Lo que no puede ir a la Papelera se pregunta una sola vez, y lo que puede ir va, se diga lo que se diga.
    let far = |name: &str| format!(r"\\localhost\{}", text(name).replacen(':', "$", 1));
    for answer in ["No", "Yes"] {
        for name in ["r1.txt", "r2.txt", "r3.txt"] {
            dir.file(name, name);
        }
        let e = Errand::new(owner, Job::Bin(vec![far("r1.txt"), text("r3.txt"), far("r2.txt")]));
        let q = Question::new("Delete Multiple Items");
        let says = q.reads();
        assert!(says.iter().any(|t| t == "Are you sure you want to permanently delete these 2 items?"), "{says:?}");
        q.press(answer);
        let out = e.end(answer);
        let binned = out.steps.iter().map(|s| s.0.clone()).collect::<Vec<_>>();
        let left = if answer == "No" { vec![far("r1.txt"), far("r2.txt")] } else { vec![] };
        assert_eq!((binned, &out.left), (all(&["r3.txt"]), &left), "{out:?}");
        let has = |name| dir.read(name).is_some();
        assert_eq!([has("r1.txt"), has("r2.txt"), has("r3.txt")], [answer == "No", answer == "No", false]);
    }

    // Si ya hay uno con ese nombre, Windows le pone otro sin preguntar.
    for (seed, other, inside) in
        [(Seed::Empty, "a (2).txt", ""), (Seed::Bytes(b"algo".to_vec()), "a - Copy.txt", "algo")]
    {
        let e = Errand::new(owner, Job::Make { path: text("a.txt"), seed });
        assert_eq!(e.end("crear"), Outcome { steps: vec![(String::new(), text(other))], ..none() });
        assert_eq!((dir.read("a.txt").as_deref(), dir.read(other).as_deref()), (Some("nuevo"), Some(inside)));
    }

    // Muchos, y se para. Windows cuenta primero la carpeta, y no dice que le falte nada.
    for i in 0..6000 {
        dir.file(&format!(r"muchos\{i}.dat"), "x");
    }
    dir.file("z.txt", "z");
    let start = Instant::now();
    let e = copy(&["muchos", "z.txt"]);
    let shown = progress();
    println!("cómo va se ve a los {:?}", start.elapsed());
    capture("e-avance");
    close(shown);
    let own = steps(&[("muchos", r"d\muchos")]);
    assert_eq!(e.end("parar"), Outcome { steps: own, left: all(&["z.txt"]), stopped: true, ..none() });
    let many = std::fs::read_dir(dir.at(r"d\muchos")).unwrap().count();
    assert!((1..6000).contains(&many), "{many}");
    std::fs::remove_dir_all(&dir.0).unwrap();
}
