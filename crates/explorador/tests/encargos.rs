//! Lo que hace el proceso aparte cuando Windows pregunta algo, contestando como lo haría una persona.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tessera_app::win;
use tessera_core::deeds::{Job, Outcome, Seed};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::Owned;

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
    let there = |name: &str| holds(&dir, name);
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

    comprimidos(&dir, owner);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Lo que hay en una de sus carpetas.
fn holds(dir: &Place, name: &str) -> String {
    let all = std::fs::read_dir(dir.at(name)).unwrap();
    let mut own: Vec<_> = all.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    own.sort();
    own.join(" ")
}

/// Quien restaura copias de seguridad crea carpetas aunque no le dejen, y las pruebas pueden nacer con ese permiso
/// puesto. Quienes nazcan desde ahora, tampoco lo tendrán.
fn without_privileges() {
    use windows::Win32::Security::{AdjustTokenPrivileges, TOKEN_ADJUST_PRIVILEGES};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token).unwrap();
        AdjustTokenPrivileges(*Owned::new(token), true, None, 0, None, None).unwrap();
    }
}

/// Los que piden contraseña, lo que está en uso y las carpetas donde no se puede escribir.
fn comprimidos(dir: &Place, owner: isize) {
    let text = |name: &str| dir.at(name).to_str().unwrap().to_string();
    let none = Outcome::default;
    let left = |zip: &str, stopped| Outcome { left: vec![text(zip)], stopped, ..none() };
    let made = |zip: &str, name: &str| Outcome { steps: vec![(text(zip), text(name))], ..none() };
    for name in ["a.txt", "b.txt"] {
        dir.file(&format!(r"zip\de\{name}"), name);
    }
    // Windows no sabe ponerle contraseña a un zip.
    let mut c = Command::new(r"C:\Program Files\7-Zip\7z.exe");
    let out =
        c.current_dir(dir.at(r"zip\de")).args(["a", "-pabc", r"..\clave.zip", "a.txt", "b.txt"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");

    // La pide por cada archivo hasta que se acierta. Si no sale ninguno, no queda la carpeta que los iba a llevar.
    let zip = r"zip\clave.zip";
    let unpack = |zip: &str| Errand::new(owner, Job::Unpack(vec![text(zip)]));
    let answer = |button: &str| {
        let q = Question::new("Password needed");
        println!("{:?}", q.reads());
        if button == "OK" {
            write("abc");
        }
        q.press(button);
        q.is_gone();
    };
    // Al saltarse uno, Windows dice además que no ha podido copiarlo, en la misma ventana que cuenta cómo va.
    let skip = || {
        answer("Skip File");
        Question::new("1 Interrupted Action").press("Skip");
    };
    let e = unpack(zip);
    answer("Cancel");
    assert_eq!((e.end("sin contraseña"), &*holds(dir, "zip")), (left(zip, true), "clave.zip de"));
    let e = unpack(zip);
    skip();
    skip();
    assert_eq!((e.end("saltarse los dos"), &*holds(dir, "zip")), (left(zip, false), "clave.zip de"));
    let e = unpack(zip);
    skip();
    answer("OK");
    let some = Outcome { stopped: true, ..made(zip, r"zip\clave") };
    assert_eq!((e.end("saltarse uno"), &*holds(dir, r"zip\clave")), (some, "b.txt"));
    // De ese ya no la vuelve a pedir: Windows se acuerda.
    let e = unpack(zip);
    let all = |zip: &str, name: &str| (made(zip, name), "a.txt b.txt");
    assert_eq!((e.end("otra vez"), &*holds(dir, r"zip\clave (2)")), all(zip, r"zip\clave (2)"));
    let zip = r"zip\otra.zip";
    std::fs::copy(dir.at(r"zip\clave.zip"), dir.at(zip)).unwrap();
    let e = unpack(zip);
    answer("OK");
    assert_eq!((e.end("con contraseña"), &*holds(dir, r"zip\otra")), all(zip, r"zip\otra"));

    // Lo que está en uso no entra. Si era lo único, no queda ninguno.
    let pack = |names: &[&str]| Errand::new(owner, Job::Pack(names.iter().map(|n| text(n)).collect()));
    let busy = std::fs::File::options().read(true).write(true).share_mode(0).open(dir.at(r"zip\de\a.txt")).unwrap();
    let (a, b) = (r"zip\de\a.txt", r"zip\de\b.txt");
    for (names, button, want, there) in [
        (&[a][..], "Skip", none(), "a.txt b.txt"),
        (&[a, b], "Cancel", none(), "a.txt b.txt"),
        (
            &[a, b],
            "Skip",
            Outcome { steps: vec![(String::new(), text(r"zip\de\a.zip"))], ..none() },
            "a.txt a.zip b.txt",
        ),
    ] {
        let e = pack(names);
        Question::new("File In Use").press(button);
        assert_eq!((e.end(button), &*holds(dir, r"zip\de")), (want, there), "{names:?}");
    }
    drop(busy);

    // Donde no se puede escribir. El zip, Windows ofrece dejarlo en el escritorio.
    dir.file(r"zip\no\c.txt", "c");
    std::fs::copy(dir.at(r"zip\de\a.zip"), dir.at(r"zip\no\b.zip")).unwrap();
    std::fs::copy(dir.at(zip), dir.at(r"zip\no\d.zip")).unwrap();
    let icacls = |args: &[&str]| {
        let out = Command::new("icacls").arg(dir.at(r"zip\no")).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    icacls(&["/deny", "*S-1-1-0:(W,AD,WD)"]);
    without_privileges();
    let e = pack(&[r"zip\no\c.txt"]);
    Question::new("Compressed Archive Folders").press("No");
    assert_eq!(e.end("comprimir donde no se puede"), none());
    // Con una cosa sola y con varias, que necesitan una carpeta.
    for zip in [r"zip\no\b.zip", r"zip\no\d.zip"] {
        let e = unpack(zip);
        let q = Question::new("Destination Folder Access Denied");
        println!("{zip}: {:?}", q.reads());
        close(q.window);
        assert_eq!(e.end("extraer donde no se puede"), left(zip, true));
    }
    icacls(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(holds(dir, r"zip\no"), "b.zip c.txt d.zip");
}
