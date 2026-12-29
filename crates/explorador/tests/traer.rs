//! Lo que traen otros programas y aún no es ningún archivo: algo de un comprimido, de la Papelera de Windows, de una
//! página o de cualquier otro, pegado o arrastrado.
#![cfg(windows)]

mod ayudas;
#[path = "../src/bag.rs"]
mod bag;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use bag::{Bag, How, Thing};
use comun::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tessera_app::clipboard;
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que hay en la carpeta de la prueba.
const ALL: [&str; 2] = ["beta", "a.txt"];
/// Dónde se ponen las dos ventanas, una al lado de la otra.
const OURS: Rect = Rect { x: 0, y: 0, w: 510, h: 700 };
const THEIRS: Rect = Rect { x: 516, y: 0, w: 504, h: 700 };

#[test]
fn se_trae_lo_que_aun_no_es_un_archivo() {
    let dir = Place::new("explorador-traer");
    let own = Place(dir.folder("cosas"));
    own.folder("beta");
    own.file("a.txt", "a.txt");
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ALL);
    e.when("delante", |v| v["front"] == true);
    set(e.hwnd, OURS);
    println!("antes de traer nada: {:?}", memory(e.child.id()));
    pegado(&e, &own);
    despacio(&e, &own);
    comprimido(&e, &own, &dir);
    papelera(&e, &own);
    paginas(&e, &own, &dir);
    println!("al final: {:?}", memory(e.child.id()));
    // Con todo ya en su sitio no queda nada en marcha.
    wait(1500);
    let before = cpu_ms(e.child.id());
    wait(3000);
    let spent = cpu_ms(e.child.id()) - before;
    println!("quieto después de todo, en 3 s gasta {spent} ms");
    assert!(spent < 60.0, "{spent}");
    dir.is_silent(&["cosas", "beta", ".txt", "foto", "lento", "informe", "explorador-traer"]);
}

/// Otro programa, que deja algo en el portapapeles y lo da cuando se lo piden.
struct Other {
    thread: JoinHandle<()>,
    id: u32,
}

impl Other {
    fn new(things: Vec<Thing>, cut: bool) -> Self {
        let (tx, rx) = channel();
        let thread = std::thread::spawn(move || unsafe {
            OleInitialize(None).unwrap();
            let own = Bag::of(&things).with(CFSTR_ZONEIDENTIFIER, &[3, 0, 0, 0]);
            let own = if cut { own.with(CFSTR_PREFERREDDROPEFFECT, &DROPEFFECT_MOVE.0.to_le_bytes()) } else { own };
            let own: IDataObject = own.into();
            OleSetClipboard(&own).unwrap();
            tx.send(GetCurrentThreadId()).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            OleSetClipboard(None).unwrap();
        });
        Self { id: rx.recv().unwrap(), thread }
    }

    fn end(self) {
        unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
        self.thread.join().unwrap();
    }
}

/// Lo que hay apuntado de dónde viene un archivo.
fn zone(path: &Path) -> Option<String> {
    std::fs::read_to_string(format!("{}:Zone.Identifier", path.display())).ok()
}

fn pegado(e: &Aparte, own: &Place) {
    let things =
        [Thing::new("foto.png", "f", How::Block(0)), Thing::new(r"sub\uno.txt", "1", How::Parts(1, Duration::ZERO))];
    // Aunque diga que es para llevárselo, eso solo lo sabe hacer él.
    for cut in [false, true] {
        let other = Other::new(things.to_vec(), cut);
        let start = Instant::now();
        chord(&[VK_CONTROL, VK_V]);
        let v = are(e, own, "", &["beta", "sub", "a.txt", "foto.png"]);
        println!("pegado en {:?}", start.elapsed());
        assert!(v["note"].is_null(), "{}", v["note"]);
        e.when("elegidos", |v| list(v, "picked") == ["sub", "foto.png"]);
        assert_eq!((own.read(r"sub\uno.txt"), own.read("foto.png")), (Some("1".into()), Some("f".into())));
        assert_eq!(zone(&own.at("foto.png")).as_deref(), Some("[ZoneTransfer]\r\nZoneId=3\r\n"));
        back(e, VK_Z, "Deshecho: copiar 2 elementos");
        are(e, own, "", &ALL);
        other.end();
    }

    // Con uno que ya está, pregunta Windows. Si se dice que se reemplace, no se puede deshacer.
    let other = Other::new(vec![Thing::new("a.txt", "otro", How::Block(0))], false);
    chord(&[VK_CONTROL, VK_V]);
    let q = Question::new("Replace or Skip Files");
    println!("{:?}", q.reads());
    capture("t-pregunta");
    q.press("Replace the file in the destination");
    until("reemplazado", || own.read("a.txt").as_deref() == Some("otro"));
    q.is_gone();
    let v = are(e, own, "", &ALL);
    assert!(v["note"].is_null(), "{}", v["note"]);
    chord(&[VK_CONTROL, VK_Z]);
    wait(1000);
    assert_eq!(own.read("a.txt").as_deref(), Some("otro"));
    own.file("a.txt", "a.txt");
    other.end();

    // Lo que no da se dice.
    let other = Other::new(vec![Thing::new("foto.png", "f", How::Never)], false);
    win::to_front(hwnd(e.hwnd));
    e.when("delante", |v| v["front"] == true);
    chord(&[VK_CONTROL, VK_V]);
    says(e, "No se ha podido copiar «foto.png»");
    are(e, own, "", &ALL);
    other.end();
}

/// Lo que tarda en llegar se ve, y se puede parar aunque quien lo trae no conteste. Mientras, la ventana sigue.
fn despacio(e: &Aparte, own: &Place) {
    let slow = |name, wait| Thing::new(name, vec![7; 1_000_000], How::Parts(1 << 16, Duration::from_millis(wait)));
    let other = Other::new(vec![slow("lento.bin", 150), slow("lento2.bin", 8000)], false);
    e.when("callado", |v| v["note"].is_null());
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_V]);
    let q = Question::new("Explorador de archivos");
    println!("la ventana, a los {:?}: {:?}", start.elapsed(), q.reads());
    let reads = |text: &str| q.reads().iter().any(|t| t == text);
    assert!(reads("Copiando 2 elementos") && reads("en «cosas»"));
    let mut long = Duration::ZERO;
    while start.elapsed() < Duration::from_millis(3500) {
        let asked = Instant::now();
        e.view();
        long = long.max(asked.elapsed());
    }
    println!("lo más que ha tardado la nuestra en contestar, {long:?}");
    assert!(long < Duration::from_secs(1), "{long:?}");
    capture("t-despacio");
    stop(q);
    is_as_it_was(e, own);
    other.end();
}

/// Al cerrar la ventana que cuenta cómo va, se para al momento.
fn stop(q: Question) {
    let closed = Instant::now();
    close(q.window);
    q.is_gone();
    println!("parado en {:?}", closed.elapsed());
    assert!(closed.elapsed() < Duration::from_secs(2));
}

/// No ha llegado nada, y no ha quedado nada por ahí.
fn is_as_it_was(e: &Aparte, own: &Place) {
    wait(1000);
    let v = are(e, own, "", &ALL);
    assert!(v["note"].is_null(), "{}", v["note"]);
    // Las capturas de esta prueba también empiezan así, pero son archivos.
    let nests = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|f| f.path().is_dir());
    let nests: Vec<_> = nests.map(|f| f.file_name()).filter(|n| n.to_string_lossy().starts_with("tessera-")).collect();
    assert!(nests.is_empty(), "{nests:?}");
}

fn set(h: isize, r: Rect) {
    unsafe { SetWindowPos(hwnd(h), Some(HWND_TOP), r.x, r.y, r.w, r.h, SWP_SHOWWINDOW) }.unwrap();
    wait(500);
}

/// Lo que se lee en otro programa, y dónde.
fn parts(h: isize) -> Vec<(String, RECT, UIA_CONTROLTYPE_ID)> {
    let look = || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let all = uia.ElementFromHandle(hwnd(h))?.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        let one = |i| {
            let e = all.GetElement(i)?;
            Ok((String::from_utf16_lossy(&e.CurrentName()?), e.CurrentBoundingRectangle()?, e.CurrentControlType()?))
        };
        (0..all.Length()?).map(one).collect::<windows::core::Result<_>>()
    };
    // Si algo cambia mientras se lee, hay que volver a empezar.
    let mut all = None;
    until("leerlo", || {
        all = look().ok();
        all.is_some()
    });
    all.unwrap()
}

/// El dibujo de uno de los archivos que enseña el Explorador. Puede que no diga su extensión.
fn spot(h: isize, name: &str) -> Option<(i32, i32)> {
    let bare = name.trim_end_matches(".txt");
    let is = |(own, r, kind): &(String, RECT, UIA_CONTROLTYPE_ID)| {
        (own == name || own == bare) && r.right > r.left && *kind == UIA_ListItemControlTypeId
    };
    parts(h).into_iter().find(is).map(|(_, r, _)| (r.left + 14, (r.top + r.bottom) / 2))
}

/// El Explorador de Windows, al lado de la nuestra y con algo dentro.
fn explorer(what: &str, title: &str, name: &str) -> isize {
    Command::new("explorer.exe").arg(what).status().unwrap();
    let mut found = None;
    until_ms(30_000, title, || {
        let is = |h: &HWND| win::class(*h) == "CabinetWClass" && win::title(*h).contains(title) && visible(id(*h));
        found = win::top_level().into_iter().find(is).map(id);
        found.is_some()
    });
    let h = found.unwrap();
    set(h, THEIRS);
    win::to_front(hwnd(h));
    until_ms(30_000, name, || spot(h, name).is_some());
    wait(500);
    h
}

/// Si hay un programa llevando algo.
fn is_carrying() -> bool {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(0, &mut g) }.is_ok() && win::class(g.hwndCapture) == "CLIPBRDWNDCLASS"
}

fn drag(from: (i32, i32), to: (i32, i32), e: &Aparte, says: &str) {
    glide(from);
    wait(60);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(40);
    // Un navegador recién abierto tarda en empezar, y si el puntero ya ha salido de su ventana lo deja.
    glide((from.0 + 60, from.1 + 6));
    until("lo lleva", is_carrying);
    glide(to);
    e.when(&format!("«{says}» junto al puntero"), |v| v["over"] == says);
    wait(200);
    capture(&format!("t-{}", says.replace(' ', "-")));
    press(MOUSEEVENTF_LEFTUP);
}

/// De un archivo comprimido, con el Explorador de Windows.
fn comprimido(e: &Aparte, own: &Place, dir: &Place) {
    dir.file(r"dentro\b.txt", "b");
    dir.file(r"dentro\sub\c.txt", "c");
    let zip = dir.at("paquete.zip");
    let mut tar = Command::new(r"C:\Windows\System32\tar.exe");
    tar.arg("-a").arg("-cf").arg(&zip).arg("-C").arg(dir.at("dentro")).args(["b.txt", "sub"]);
    assert!(tar.status().unwrap().success());
    let there = explorer(zip.to_str().unwrap(), "paquete", "b.txt");
    let blank = e.button("List");

    drag(spot(there, "b.txt").unwrap(), blank, e, "Copiar en cosas");
    let v = are(e, own, "", &["beta", "a.txt", "b.txt"]);
    assert!(v["note"].is_null(), "{}", v["note"]);
    e.when("elegido", |v| list(v, "picked") == ["b.txt"]);
    assert_eq!(own.read("b.txt"), Some("b".into()));
    back(e, VK_Z, "Deshecho: copiar «b.txt»");
    are(e, own, "", &ALL);
    // A una de las que se ven, una carpeta entera.
    let i = names(&e.view()).iter().position(|n| *n == "beta").unwrap();
    win::to_front(hwnd(there));
    drag(spot(there, "sub").unwrap(), e.button(&act(Act::Item(i))), e, "Copiar en beta");
    says(e, "Se ha copiado «sub» en «beta»");
    assert_eq!(own.read(r"beta\sub\c.txt"), Some("c".into()));
    back(e, VK_Z, "Deshecho: copiar «sub»");

    // Con el teclado, y cortando.
    for (k, undone) in [(VK_C, Some("Deshecho: copiar «b.txt»")), (VK_X, None)] {
        win::to_front(hwnd(there));
        until("delante", || front() == there);
        let (x, y) = spot(there, "b.txt").unwrap();
        click(x, y);
        wait(300);
        let number = clipboard::number();
        chord(&[VK_CONTROL, k]);
        until("copiado allí", || clipboard::number() != number);
        wait(500);
        win::to_front(hwnd(e.hwnd));
        e.when("delante", |v| v["front"] == true);
        chord(&[VK_CONTROL, VK_V]);
        are(e, own, "", &["beta", "a.txt", "b.txt"]);
        assert_eq!(own.read("b.txt"), Some("b".into()));
        match undone {
            Some(text) => back(e, VK_Z, text),
            None => {
                until("ya no está en él", || spot(there, "b.txt").is_none());
                until("nada que pegar", || !clipboard::has_files());
                std::fs::remove_file(own.at("b.txt")).unwrap();
            }
        }
        are(e, own, "", &ALL);
    }
    close(there);
}

/// De la Papelera de Windows, que solo deja llevárselo. Vuelve con su nombre.
fn papelera(e: &Aparte, own: &Place) {
    let name = format!("tirado-{}.txt", std::process::id());
    own.file(&name, "t");
    let with = ["beta", "a.txt", &name];
    are(e, own, "", &with);
    pick(e, &name);
    tap(VK_DELETE);
    says(e, &format!("«{name}» está en la Papelera"));
    let there = explorer("shell:RecycleBinFolder", "Recycle Bin", &name);
    let i = names(&e.view()).iter().position(|n| *n == "beta").unwrap();
    drag(spot(there, &name).unwrap(), e.button(&act(Act::Item(i))), e, "Mover a beta");
    says(e, &format!("Se ha movido «{name}» a «beta»"));
    assert_eq!(own.read(&format!(r"beta\{name}")), Some("t".into()));
    until("ya no está allí", || spot(there, &name).is_none());
    back(e, VK_Z, &format!("Deshecho: mover «{name}»"));
    until("está allí", || spot(there, &name).is_some());
    assert_eq!(own.read(&format!(r"beta\{name}")), None);
    close(there);
    are(e, own, "", &ALL);
}

/// Lo que se tarda en descargar lo que más tarda.
const LONG: Duration = Duration::from_secs(9);

/// Una página con una imagen, un enlace y dos cosas que se descargan al soltarlas. Dice en qué dirección está.
fn page() -> String {
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1,
        8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF,
        0xC0, 0xF0, 0x1F, 0, 5, 0, 1, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42,
        0x60, 0x82,
    ];
    const HTML: &str = "<!doctype html><title>Una prueba</title><body style='margin:0;font-size:40px'>
        <img src='/foto.png' alt='Una foto' style='display:block;width:300px;height:160px;background:#48c'>
        <a href='https://example.com/uno' style='display:block;padding:10px'>Un enlace</a>
        <div draggable=true style='padding:10px;background:#cd8' ondragstart=\"event.dataTransfer.setData(
            'DownloadURL', 'application/pdf:informe.pdf:' + location.origin + '/informe.pdf')\">Un informe</div>
        <div draggable=true style='padding:10px;background:#dc8' ondragstart=\"event.dataTransfer.setData(
            'DownloadURL', 'application/pdf:libro.pdf:' + location.origin + '/libro.pdf')\">Un libro</div>";
    let own = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/", own.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in own.incoming().flatten() {
            std::thread::spawn(move || {
                let mut lines = BufReader::new(&s).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                lines.take_while(|l| !l.is_empty()).for_each(drop);
                let (kind, what): (_, &[u8]) = match first.split(' ').nth(1) {
                    Some("/") => ("text/html; charset=utf-8", HTML.as_bytes()),
                    Some("/foto.png") => ("image/png", PNG),
                    Some(path @ ("/informe.pdf" | "/libro.pdf")) => {
                        std::thread::sleep(if path == "/libro.pdf" { LONG } else { LONG / 6 });
                        ("application/pdf", b"%PDF-1.4 informe")
                    }
                    _ => ("text/plain", b""),
                };
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n", what.len());
                let _ = (&s).write_all(&[head.as_bytes(), b"Connection: close\r\n\r\n", what].concat());
            });
        }
    });
    at
}

/// De una página, con los navegadores que haya.
fn paginas(e: &Aparte, own: &Place, dir: &Place) {
    let at = page();
    for (name, exe) in [
        ("edge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        ("chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
    ] {
        if !Path::new(exe).exists() {
            println!("no está {name}");
            continue;
        }
        let profile = format!("--user-data-dir={}", dir.folder(name).display());
        let mut run = Command::new(exe)
            .args(["--no-first-run", "--no-default-browser-check", "--force-renderer-accessibility", &profile])
            .arg(format!("--app={at}"))
            .spawn()
            .unwrap();
        let mut found = None;
        until_ms(60_000, name, || {
            found = win::top_level().into_iter().find(|h| win::title(*h).contains("Una prueba")).map(id);
            found.is_some()
        });
        let h = found.unwrap();
        set(h, THEIRS);
        win::to_front(hwnd(h));
        let spot = |text: &str| {
            let is = |p: &(String, RECT, UIA_CONTROLTYPE_ID)| p.0 == text && p.1.right > p.1.left;
            let mut at = None;
            until_ms(30_000, text, || {
                at = parts(h).into_iter().find(is).map(|(_, r, _)| (r.left + 60, (r.top + r.bottom) / 2));
                at.is_some()
            });
            at.unwrap()
        };
        spot("Un libro");
        wait(1500);
        capture(&format!("t-{name}"));
        let blank = e.button("List");
        // Chrome no dice cómo se llama la foto: está justo encima del enlace.
        let link = spot("Un enlace");
        for (from, file, inside) in [
            ((link.0, link.1 - 100), "foto.png", None),
            (link, "Un enlace.url", Some("[InternetShortcut]\r\nURL=https://example.com/uno\r\n")),
            (spot("Un informe"), "informe.pdf", Some("%PDF-1.4 informe")),
        ] {
            win::to_front(hwnd(h));
            wait(500);
            let start = Instant::now();
            drag(from, blank, e, "Copiar en cosas");
            let v = e.when(file, |v| names(v).contains(&file) && list(v, "picked") == [file]);
            println!("{name}: {file} en {:?}", start.elapsed());
            assert!(v["note"].is_null(), "{}", v["note"]);
            inside.iter().for_each(|text| assert_eq!(own.read(file).as_deref(), Some(*text)));
            let mark = zone(&own.at(file));
            println!("{name}: {file} con la marca {mark:?}");
            // Al abrir un enlace de los de siempre Windows no tiene nada que preguntar.
            assert_eq!(mark.is_some_and(|m| m.contains("ZoneId=3")), file != "Un enlace.url");
            back(e, VK_Z, &format!("Deshecho: copiar «{file}»"));
            are(e, own, "", &ALL);
        }
        // Mientras se descarga tampoco contesta, y se puede dejar de esperar.
        e.when("callado", |v| v["note"].is_null());
        win::to_front(hwnd(h));
        wait(500);
        let start = Instant::now();
        drag(spot("Un libro"), blank, e, "Copiar en cosas");
        let q = Question::new("Explorador de archivos");
        println!("{name}: la ventana, a los {:?}: {:?}", start.elapsed(), q.reads());
        assert!(q.reads().iter().any(|t| t == "Esperando a que acabe la descarga"));
        capture(&format!("t-{name}-libro"));
        stop(q);
        is_as_it_was(e, own);
        // Si se le pidiera que se cerrase, preguntaría por lo que aún descarga.
        run.kill().unwrap();
        run.wait().unwrap();
        win::to_front(hwnd(e.hwnd));
    }
}
