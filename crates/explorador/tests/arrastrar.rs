//! Archivos que lleva el ratón: de un sitio a otro de la ventana, desde ella a otros programas y al revés.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que hay en la carpeta de la prueba.
const ALL: [&str; 5] = ["alfa", "beta", "a.txt", "b.txt", "c.txt"];
const LEFT: [MOUSE_EVENT_FLAGS; 2] = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP];
const RIGHT: [MOUSE_EVENT_FLAGS; 2] = [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP];
/// Dónde se ponen las dos ventanas, una al lado de la otra.
const OURS: Rect = Rect { x: 0, y: 0, w: 510, h: 700 };
const THEIRS: Rect = Rect { x: 516, y: 0, w: 504, h: 700 };

#[test]
fn se_llevan_archivos_con_el_raton() {
    let dir = Place::new("explorador-arrastrar");
    let (own, theirs) = (Place(dir.folder("cosas")), Place(dir.folder("suyas")));
    ["alfa", "beta"].iter().for_each(|name| _ = own.folder(name));
    ALL[2..].iter().for_each(|name| _ = own.file(name, name));
    ["uno.txt", "dos.txt"].iter().for_each(|name| _ = theirs.file(name, name));
    let many = Place(dir.folder("otras"));
    (0..3000).for_each(|i| _ = many.file(&format!(r"muchos\{i}.dat"), "x"));

    let mut e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ALL);
    e.when("delante", |v| v["front"] == true);
    println!("antes de llevar nada: {:?}", memory(e.child.id()));
    dentro(&e, &own);
    abrirse(&e, &own);
    al_panel(&e, &own);
    con_el_derecho(&e, &own);
    println!("después de llevar unos cuantos: {:?}", memory(e.child.id()));

    set(e.hwnd, OURS);
    let there = explorer(&theirs);
    al_explorador(&e, &own, &theirs, there);
    del_explorador(&e, &own, there);
    muchos(&e, &many, &theirs, there);
    comprimidos(&e, &own, &dir);
    println!("al final: {:?}", memory(e.child.id()));
    // Con todo ya en su sitio no queda nada en marcha.
    wait(1500);
    let before = cpu_ms(e.child.id());
    wait(3000);
    let spent = cpu_ms(e.child.id()) - before;
    println!("quieto después de todo, en 3 s gasta {spent} ms");
    assert!(spent < 60.0, "{spent}");
    irse(&mut e, &many, &theirs, there);

    close(there);
    dir.is_silent(&["cosas", "alfa", "beta", "suyas", ".txt", "muchos", "explorador-arrastrar"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Lo que se está llevando con un botón apretado. Se suelta al acabar, también si la prueba falla.
struct Drag([MOUSE_EVENT_FLAGS; 2]);

impl Drag {
    fn new(button: [MOUSE_EVENT_FLAGS; 2], from: (i32, i32)) -> Self {
        glide(from);
        wait(60);
        press(button[0]);
        wait(40);
        Self(button)
    }
    fn to(self, at: (i32, i32)) -> Self {
        glide(at);
        self
    }
    fn let_go(self) {}
}

impl Drop for Drag {
    fn drop(&mut self) {
        press(self.0[1]);
        wait(40);
    }
}

fn place(e: &Aparte, name: &str) -> Rect {
    let i = names(&e.view()).iter().position(|n| *n == name).unwrap_or_else(|| panic!("no está «{name}»"));
    e.place(&act(Act::Item(i))).unwrap()
}

/// Coge uno por su nombre.
fn take(e: &Aparte, button: [MOUSE_EVENT_FLAGS; 2], name: &str) -> Drag {
    let r = place(e, name);
    Drag::new(button, (r.x + 40, r.center().1))
}

/// Lo que se lee junto al puntero con algo por encima de la ventana.
fn reads(e: &Aparte, text: &str) {
    e.when(&format!("«{text}» junto al puntero"), |v| v["over"] == text);
}

fn dentro(e: &Aparte, own: &Place) {
    // A una carpeta de las que se ven.
    let start = Instant::now();
    let d = take(e, LEFT, "a.txt").to(place(e, "alfa").center());
    reads(e, "Mover a alfa");
    println!("el primero, en {:?}", start.elapsed());
    d.let_go();
    says(e, "Se ha movido «a.txt» a «alfa»");
    are(e, own, "", &["alfa", "beta", "b.txt", "c.txt"]);
    assert_eq!(own.read(r"alfa\a.txt"), Some("a.txt".into()));
    e.press("Undo");
    says(e, "Deshecho: mover «a.txt»");
    are(e, own, "", &ALL);

    // Donde ya está no pasa nada, y con Ctrl se hace otro.
    let blank = e.button("List");
    let d = take(e, LEFT, "a.txt").to(blank);
    reads(e, "");
    key(VK_CONTROL, true);
    reads(e, "Copiar en cosas");
    d.let_go();
    key(VK_CONTROL, false);
    let v = are(e, own, "", &["alfa", "beta", "a - Copy.txt", "a.txt", "b.txt", "c.txt"]);
    e.when("elegida", |v| list(v, "picked") == ["a - Copy.txt"]);
    assert!(v["note"].is_null(), "{}", v["note"]);
    back(e, VK_Z, "Deshecho: copiar «a.txt»");
    are(e, own, "", &ALL);

    // Varios a la vez. Se puede cambiar de idea hasta el final.
    pick(e, "a.txt");
    key(VK_SHIFT, true);
    tap(VK_DOWN);
    key(VK_SHIFT, false);
    e.when("dos", |v| list(v, "picked") == ["a.txt", "b.txt"]);
    let d = take(e, LEFT, "b.txt").to(place(e, "alfa").center());
    reads(e, "Mover a alfa");
    key(VK_CONTROL, true);
    reads(e, "Copiar en alfa");
    key(VK_CONTROL, false);
    reads(e, "Mover a alfa");
    d.let_go();
    says(e, "Se han movido 2 elementos a «alfa»");
    are(e, own, "", &["alfa", "beta", "c.txt"]);
    back(e, VK_Z, "Deshecho: mover 2 elementos");
    are(e, own, "", &ALL);

    // Escape lo deja todo como estaba, y al soltar después el botón no pasa nada.
    let d = take(e, LEFT, "c.txt").to(place(e, "alfa").center());
    reads(e, "Mover a alfa");
    tap(VK_ESCAPE);
    e.when("nada por encima", |v| v["over"].is_null());
    d.let_go();
    pick(e, "b.txt");
    are(e, own, "", &ALL);
}

/// Lo que se señala un rato se abre, sin soltar lo que se lleva.
fn abrirse(e: &Aparte, own: &Place) {
    let d = take(e, LEFT, "b.txt").to(place(e, "beta").center());
    reads(e, "Mover a beta");
    let start = Instant::now();
    capture("l-carpeta");
    at(e, &own.at("beta"));
    println!("la carpeta se ha abierto antes de {:?}", start.elapsed());
    let d = d.to(e.button("List"));
    reads(e, "Mover a beta");
    d.let_go();
    are(e, own, "beta", &["b.txt"]);
    let v = e.when("elegido", |v| list(v, "picked") == ["b.txt"]);
    assert_eq!((v["note"].is_null(), &v["focus"]), (true, &Value::from("List")), "{}", v["note"]);
    back(e, VK_Z, "Deshecho: mover «b.txt»");
    leave(e, own);
    are(e, own, "", &ALL);

    // En una pestaña que hay detrás. Si se suelta en ella, va a su carpeta sin abrirla.
    let (x, y) = place(e, "beta").center();
    click_with([MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], x, y);
    let v = e.when("otra detrás", |v| v["tabs"].as_array().unwrap().len() == 2);
    let tab = act(Act::Tab(v["tabs"][1]["id"].as_u64().unwrap()));
    let start = Instant::now();
    let d = take(e, LEFT, "c.txt").to(e.button(&tab));
    let moved = start.elapsed();
    reads(e, "Mover a beta");
    println!("a la pestaña, en {:?}, con {moved:?} de movimientos", start.elapsed());
    d.let_go();
    says(e, "Se ha movido «c.txt» a «beta»");
    are(e, own, "", &["alfa", "beta", "a.txt", "b.txt"]);
    back(e, VK_Z, "Deshecho: mover «c.txt»");
    are(e, own, "", &ALL);
    let d = take(e, LEFT, "c.txt").to(e.button(&tab));
    reads(e, "Mover a beta");
    at(e, &own.at("beta"));
    capture("l-pestaña");
    let d = d.to(e.button("List"));
    reads(e, "Mover a beta");
    d.let_go();
    are(e, own, "beta", &["c.txt"]);
    back(e, VK_Z, "Deshecho: mover «c.txt»");
    chord(&[VK_CONTROL, VK_W]);
    at(e, &own.0);
    are(e, own, "", &ALL);
}

/// Al panel de al lado: una carpeta anclada y la Papelera.
fn al_panel(e: &Aparte, own: &Place) {
    let (x, y) = place(e, "alfa").center();
    right_click(x, y);
    e.when("su menú", |v| items(v).contains(&"Poner en el panel"));
    e.choose("Poner en el panel");
    let pin = act(Act::To(to(&own.at("alfa"))));
    until("anclada", || e.place(&pin).is_some());
    let d = take(e, LEFT, "a.txt").to(e.button(&pin));
    reads(e, "Mover a alfa");
    d.let_go();
    says(e, "Se ha movido «a.txt» a «alfa»");
    back(e, VK_Z, "Deshecho: mover «a.txt»");
    are(e, own, "", &ALL);

    let bin = act(Act::Windows("shell:RecycleBinFolder".into()));
    let d = take(e, LEFT, "c.txt").to(e.button(&bin));
    reads(e, "Mover a la Papelera");
    wait(200);
    capture("l-papelera");
    d.let_go();
    says(e, "«c.txt» está en la Papelera");
    are(e, own, "", &["alfa", "beta", "a.txt", "b.txt"]);
    back(e, VK_Z, "Deshecho: borrar «c.txt»");
    are(e, own, "", &ALL);
}

/// Con el botón derecho se pregunta qué hacer. Sin moverlo, sale el menú de siempre.
fn con_el_derecho(e: &Aparte, own: &Place) {
    let choices = |v: &Value| items(v).iter().filter(|t| !t.is_empty()).eq(&["Copiar aquí", "Mover aquí", "Cancelar"]);
    let d = take(e, RIGHT, "a.txt").to(place(e, "beta").center());
    reads(e, "Mover a beta");
    d.let_go();
    e.when("lo pregunta", choices);
    wait(200);
    capture("l-derecho");
    e.choose("Copiar aquí");
    says(e, "Se ha copiado «a.txt» en «beta»");
    assert_eq!(own.read(r"beta\a.txt"), Some("a.txt".into()));
    back(e, VK_Z, "Deshecho: copiar «a.txt»");

    for leaves in [|e: &Aparte| e.choose("Cancelar"), |_: &Aparte| tap(VK_ESCAPE)] {
        let d = take(e, RIGHT, "a.txt").to(place(e, "beta").center());
        reads(e, "Mover a beta");
        d.let_go();
        e.when("lo pregunta", choices);
        leaves(e);
        e.when("sin menú", |v| v["menu"].is_null());
        are(e, own, "", &ALL);
    }
    let r = place(e, "b.txt");
    right_click(r.x + 40, r.center().1);
    e.when("su menú", |v| items(v).contains(&"Cortar"));
    tap(VK_ESCAPE);
    e.when("sin menú", |v| v["menu"].is_null());
    assert_eq!(list(&e.view(), "picked"), ["b.txt"]);
}

fn set(h: isize, r: Rect) {
    unsafe { SetWindowPos(hwnd(h), Some(HWND_TOP), r.x, r.y, r.w, r.h, SWP_SHOWWINDOW) }.unwrap();
    wait(500);
}

/// El dibujo de uno de los archivos que enseña otro programa. Puede que no diga su extensión.
fn spot(h: isize, name: &str) -> Option<(i32, i32)> {
    let bare = name.trim_end_matches(".txt");
    let look = || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let all = uia.ElementFromHandle(hwnd(h))?.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            let (own, r) = (String::from_utf16_lossy(&e.CurrentName()?), e.CurrentBoundingRectangle()?);
            if (own == name || own == bare) && r.right > r.left && e.CurrentControlType()? == UIA_ListItemControlTypeId
            {
                return Ok(Some((r.left + 14, (r.top + r.bottom) / 2)));
            }
        }
        windows::core::Result::Ok(None)
    };
    look().ok().flatten()
}

fn find(what: &str, is_it: impl Fn(windows::Win32::Foundation::HWND) -> bool) -> isize {
    let mut found = None;
    until_ms(30_000, what, || {
        found = win::top_level().into_iter().find(|h| visible(id(*h)) && is_it(*h)).map(id);
        found.is_some()
    });
    found.unwrap()
}

/// El Explorador de Windows, en esa carpeta y al lado de la nuestra.
fn explorer(folder: &Place) -> isize {
    Command::new("explorer.exe").arg(&folder.0).status().unwrap();
    let h = find("el Explorador", |h| win::class(h) == "CabinetWClass" && win::title(h).contains("suyas"));
    until_ms(30_000, "lo que hay en él", || spot(h, "uno.txt").is_some());
    set(h, THEIRS);
    h
}

/// Un sitio del Explorador en el que no hay nada.
const THERE: (i32, i32) = (THEIRS.x + 280, 480);

fn al_explorador(e: &Aparte, own: &Place, theirs: &Place, there: isize) {
    let d = take(e, LEFT, "b.txt").to(THERE);
    wait(400);
    capture("l-al-explorador");
    e.when("nada por encima", |v| v["over"].is_null());
    d.let_go();
    until("movido", || theirs.read("b.txt").is_some());
    are(e, own, "", &["alfa", "beta", "a.txt", "c.txt"]);

    let d = take(e, LEFT, "a.txt").to(THERE);
    key(VK_CONTROL, true);
    wait(300);
    d.let_go();
    key(VK_CONTROL, false);
    until("copiado", || theirs.read("a.txt").is_some());
    wait(300);
    are(e, own, "", &["alfa", "beta", "a.txt", "c.txt"]);

    // Allí también se puede preguntar qué hacer.
    let d = take(e, RIGHT, "c.txt").to(THERE);
    wait(300);
    d.let_go();
    let menu = find("su menú", |h| win::class(h) == "#32768");
    println!("menú del Explorador: {:?}", win::window_rect(hwnd(menu)));
    capture("l-derecho-explorador");
    tap(VK_ESCAPE);
    until("sin menú", || !visible(menu));
    are(e, own, "", &["alfa", "beta", "a.txt", "c.txt"]);

    // Y vuelve el que se ha ido.
    win::to_front(hwnd(there));
    until("está allí", || spot(there, "b.txt").is_some());
    let d = Drag::new(LEFT, spot(there, "b.txt").unwrap()).to(e.button("List"));
    reads(e, "Mover a cosas");
    d.let_go();
    are(e, own, "", &ALL);
    assert_eq!(theirs.read("b.txt"), None);
    until("delante", || front() == e.hwnd);
}

fn del_explorador(e: &Aparte, own: &Place, there: isize) {
    win::to_front(hwnd(there));
    let blank = e.button("List");
    let d = Drag::new(LEFT, spot(there, "uno.txt").unwrap()).to(blank);
    reads(e, "Mover a cosas");
    // Lo que se lee va debajo del puntero, en claro. El Explorador lo pide apagado, y con ello encima se veía solo la
    // primera vez.
    until("el letrero", || pixel(blank.0 + 30, blank.1 + 23) & 0xFF > 0xC0);
    capture("l-del-explorador");
    key(VK_CONTROL, true);
    reads(e, "Copiar en cosas");
    d.let_go();
    key(VK_CONTROL, false);
    let with = ["alfa", "beta", "a.txt", "b.txt", "c.txt", "uno.txt"];
    let v = are(e, own, "", &with);
    e.when("elegido", |v| list(v, "picked") == ["uno.txt"]);
    assert!(v["note"].is_null(), "{}", v["note"]);
    back(e, VK_Z, "Deshecho: copiar «uno.txt»");
    are(e, own, "", &ALL);

    // Pasa por encima y se va.
    win::to_front(hwnd(there));
    let from = spot(there, "uno.txt").unwrap();
    let d = Drag::new(LEFT, from).to(place(e, "alfa").center());
    reads(e, "Mover a alfa");
    let d = d.to(from);
    e.when("nada por encima", |v| v["over"].is_null());
    d.let_go();

    let d = Drag::new(RIGHT, spot(there, "dos.txt").unwrap()).to(place(e, "beta").center());
    reads(e, "Mover a beta");
    d.let_go();
    e.when("lo pregunta", |v| items(v).contains(&"Mover aquí"));
    e.choose("Mover aquí");
    says(e, "Se ha movido «dos.txt» a «beta»");
    until("ya no está allí", || spot(there, "dos.txt").is_none());
    back(e, VK_Z, "Deshecho: mover «dos.txt»");
    until("está allí", || spot(there, "dos.txt").is_some());
}

/// Lo más que tarda la ventana en contestar mientras no se cumpla algo.
fn slowest(e: &Aparte, what: &str, mut done: impl FnMut() -> bool) -> Duration {
    let mut most = Duration::ZERO;
    until_ms(90_000, what, || {
        let start = Instant::now();
        e.view();
        most = most.max(start.elapsed());
        done()
    });
    most
}

fn count(folder: &Path) -> usize {
    std::fs::read_dir(folder).map_or(0, |d| d.count())
}

/// Mientras otro copia tres mil archivos de aquí, o al revés, la ventana sigue contestando.
fn muchos(e: &Aparte, many: &Place, theirs: &Place, there: isize) {
    chord(&[VK_CONTROL, VK_T]);
    chord(&[VK_CONTROL, VK_L]);
    write(many.0.to_str().unwrap());
    tap(VK_RETURN);
    at(e, &many.0);
    let d = take(e, LEFT, "muchos").to(THERE);
    key(VK_CONTROL, true);
    wait(300);
    let start = Instant::now();
    d.let_go();
    key(VK_CONTROL, false);
    let long = slowest(e, "los tres mil allí", || count(&theirs.at("muchos")) == 3000);
    println!("tres mil al Explorador, en {:?}: lo más que ha tardado en contestar, {long:?}", start.elapsed());
    assert!(long < Duration::from_secs(1), "{long:?}");

    // Y vuelven de allí a otra carpeta.
    many.folder("aquí");
    e.when("la otra", |v| names(v).contains(&"aquí"));
    wait(1500);
    win::to_front(hwnd(there));
    until("está allí", || spot(there, "muchos").is_some());
    let d = Drag::new(LEFT, spot(there, "muchos").unwrap()).to(place(e, "aquí").center());
    reads(e, "Mover a aquí");
    key(VK_CONTROL, true);
    reads(e, "Copiar en aquí");
    let start = Instant::now();
    d.let_go();
    key(VK_CONTROL, false);
    let long = slowest(e, "los tres mil aquí", || count(&many.at(r"aquí\muchos")) == 3000);
    println!("tres mil del Explorador, en {:?}: lo más que ha tardado en contestar, {long:?}", start.elapsed());
    assert!(long < Duration::from_secs(1), "{long:?}");
    says(e, "Se ha copiado «muchos» en «aquí»");
    std::fs::remove_dir_all(theirs.at("muchos")).unwrap();
    chord(&[VK_CONTROL, VK_W]);
}

/// Abre algo con 7-Zip, al lado de la nuestra.
fn seven_zip(path: &Path) -> (Child, isize) {
    let run = Command::new(r"C:\Program Files\7-Zip\7zFM.exe").arg(path).spawn().unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    let h = find("7-Zip", |h| win::class(h) == "7-Zip::FM" && win::title(h).contains(name));
    set(h, THEIRS);
    win::to_front(hwnd(h));
    until("lo que lleva", || spot(h, "x.txt").is_some());
    (run, h)
}

/// Se cierra sin ayuda: no se ha quedado esperando a nadie.
fn is_free((mut run, h): (Child, isize)) {
    close(h);
    until("7-Zip se cierra solo", || run.try_wait().unwrap().is_some());
}

/// Con 7-Zip, que espera a que se acabe con lo que ha llevado. Si es de un archivo comprimido, entonces lo borra.
fn comprimidos(e: &Aparte, own: &Place, dir: &Place) {
    let zip = dir.at("paquete.zip");
    ["x.txt", "y.txt"].iter().for_each(|name| _ = dir.file(&format!(r"dentro\{name}"), name));
    let made = Command::new(r"C:\Program Files\7-Zip\7z.exe").arg("a").arg(&zip).arg(dir.at(r"dentro\*")).output();
    assert!(made.unwrap().status.success());
    let its = seven_zip(&zip);
    let d = Drag::new(LEFT, spot(its.1, "x.txt").unwrap()).to(e.button("List"));
    e.when("algo que se puede soltar", |v| v["over"].as_str().is_some_and(|o| !o.is_empty()));
    println!("de 7-Zip: {}", e.view()["over"]);
    capture("l-7zip");
    d.let_go();
    let with = ["alfa", "beta", "a.txt", "b.txt", "c.txt", "x.txt"];
    are(e, own, "", &with);
    assert_eq!(own.read("x.txt"), Some("x.txt".into()));
    is_free(its);

    // Con el botón derecho solo deja llevar los de una carpeta. Espera a que se conteste, y entretanto la ventana
    // sigue.
    let its = seven_zip(&dir.at("dentro"));
    let d = Drag::new(RIGHT, spot(its.1, "y.txt").unwrap()).to(place(e, "beta").center());
    e.when("algo que se puede soltar", |v| v["over"].as_str().is_some_and(|o| !o.is_empty()));
    d.let_go();
    e.when("lo pregunta", |v| items(v).contains(&"Copiar aquí"));
    wait(1000);
    e.choose("Copiar aquí");
    says(e, "Se ha copiado «y.txt» en «beta»");
    assert_eq!(own.read(r"beta\y.txt"), Some("y.txt".into()));
    back(e, VK_Z, "Deshecho: copiar «y.txt»");
    assert!(dir.at(r"dentro\y.txt").exists());
    is_free(its);
    std::fs::remove_file(own.at("x.txt")).unwrap();
    are(e, own, "", &ALL);
}

/// Si se cierra con otro programa leyendo aún lo que salió de ella, lo acaba.
fn irse(e: &mut Aparte, many: &Place, theirs: &Place, there: isize) {
    set(there, THEIRS);
    chord(&[VK_CONTROL, VK_T]);
    chord(&[VK_CONTROL, VK_L]);
    write(many.0.to_str().unwrap());
    tap(VK_RETURN);
    at(e, &many.0);
    let d = take(e, LEFT, "muchos").to(THERE);
    key(VK_CONTROL, true);
    wait(300);
    d.let_go();
    key(VK_CONTROL, false);
    close(e.hwnd);
    let start = Instant::now();
    until_ms(20_000, "cerrada", || e.child.try_wait().unwrap().is_some());
    println!("cerrada en {:?}, con {} allí", start.elapsed(), count(&theirs.at("muchos")));
    until_ms(60_000, "los tres mil allí", || count(&theirs.at("muchos")) == 3000);
}
