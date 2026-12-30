//! Quién abre las carpetas mientras Tessera está en marcha, desde donde se pidan: otro programa, el Explorador de
//! Windows, el escritorio, la barra o Windows+E. Cambia el registro del usuario y lo deja como estaba.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, id};
use tessera_app::{folders, replace};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const THEIRS: &str = "CabinetWClass";
const PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// Lo que usan todas las partes.
struct World {
    t: Tessera,
    /// Dentro hay las carpetas `alfa`, `beta` y otra de nombre raro, un acceso directo a `beta` y tres archivos.
    own: Place,
}

type Part = fn(&World);

fn many(class: &str) -> Vec<isize> {
    win::top_level().into_iter().filter(|h| win::class(*h) == class && visible(id(*h))).map(id).collect()
}

fn titles(class: &str) -> Vec<String> {
    many(class).into_iter().map(|h| win::title(hwnd(h))).collect()
}

/// Dónde pulsar en uno de los archivos que enseña Windows.
fn on(h: isize, is: &dyn Fn(&str) -> bool) -> Option<(i32, i32)> {
    // Con el dibujo basta, y el nombre puede ser más corto que el hueco.
    let middle = |r: RECT| (r.left + (r.right - r.left).min(60) / 2, (r.top + r.bottom) / 2);
    theirs(h).into_iter().find(|(name, _)| is(name)).map(|(_, r)| middle(r))
}

fn double(h: isize, is: &dyn Fn(&str) -> bool) {
    until_ms(20_000, "verlo", || on(h, is).is_some());
    wait(300);
    let (x, y) = on(h, is).unwrap();
    click(x, y);
    click(x, y);
}

/// Lo que hace un programa para abrir algo.
fn open(what: &str, verb: Option<&str>) -> bool {
    touch();
    let (file, verb) = (HSTRING::from(what), verb.map(HSTRING::from));
    let verb = verb.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    unsafe { ShellExecuteW(None, verb, &file, None, None, SW_SHOWNORMAL) }.0 as isize > 32
}

fn opens(path: &Path) {
    assert!(open(path.to_str().unwrap(), None));
}

type Named = fn(&HSTRING) -> *const ITEMIDLIST;
/// Las dos maneras de nombrar algo del disco que usan los programas. A Windows no siempre le parecen lo mismo.
const NAMED: [Named; 2] = [
    |path| unsafe { ILCreateFromPathW(path) },
    |path| {
        let mut id = std::ptr::null_mut();
        unsafe { SHParseDisplayName(path, None, &mut id, 0, None) }.unwrap();
        id
    },
];

/// Lo que hace un programa para enseñar algo elegido, como un navegador lo que acaba de bajar.
fn reveal(folder: &Path, names: &[&str], named: Named) {
    touch();
    let (folder, all) = (folder.to_path_buf(), names.iter().map(|n| folder.join(n)).collect::<Vec<_>>());
    let done = std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let of = |p: &PathBuf| named(&HSTRING::from(p.as_path()));
        let (dir, items) = (of(&folder), all.iter().map(of).collect::<Vec<_>>());
        let start = Instant::now();
        // Sin decir nada de dentro, lo elegido es ella, en la suya.
        let items = (!items.is_empty()).then_some(&items[..]);
        (SHOpenFolderAndSelectItems(dir, items, 0), start.elapsed())
    });
    let (done, time) = done.join().unwrap();
    println!("  enseñar {names:?}: {done:?} en {time:?}");
    // Si nadie le contestara se quedaría parado veinte segundos.
    assert!(done.is_ok() && time < Duration::from_secs(3));
}

/// Una ventana del Explorador de Windows, delante.
fn explorer(what: &str, title: &str) -> isize {
    let before = many(THEIRS);
    Command::new("explorer.exe").arg(what).status().unwrap();
    let mut found = None;
    until_ms(30_000, title, || {
        found = many(THEIRS).into_iter().find(|h| !before.contains(h) && win::title(hwnd(*h)).contains(title));
        found.is_some()
    });
    let h = found.unwrap();
    wait(1500);
    touch();
    win::to_front(hwnd(h));
    until("delante", || front() == h);
    h
}

/// Espera a que esa ventana entre en otra carpeta, ella misma.
fn enters(h: isize, title: &str) {
    let start = Instant::now();
    until(title, || win::title(hwnd(h)).contains(title));
    println!("  en «{title}» a los {:?}", start.elapsed());
    wait(700);
    assert!(find(EXPLORADOR).is_none() && many(THEIRS) == [h], "ha salido otra");
    assert_eq!(front(), h);
}

/// Espera a que sea el de Windows el que se abre.
fn is_theirs(title: &str) {
    until(&format!("«{title}», en el de Windows"), || titles(THEIRS).iter().any(|t| t.contains(title)));
    wait(500);
    assert!(find(EXPLORADOR).is_none(), "ha salido el de Tessera");
}

fn clean() {
    for k in [VK_CONTROL, VK_MENU, VK_LWIN, VK_SHIFT] {
        key(k, false);
    }
    let all = || [many(THEIRS), many(EXPLORADOR)].concat();
    all().into_iter().for_each(close);
    let start = Instant::now();
    while !all().is_empty() && start.elapsed().as_secs() < 8 {
        wait(50);
    }
    // Que no quede ningún puente de la parte anterior.
    while running("puente-3.exe") && start.elapsed().as_secs() < 8 {
        wait(100);
    }
}

fn running(name: &str) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("IMAGENAME eq {name}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(name)
}

fn run(order: &str) -> bool {
    Command::new(exe("tessera.exe")).arg(order).status().unwrap().success()
}

/// Lo que hay escrito para este usuario sobre las carpetas.
fn keys() -> String {
    let of = |place: &str| {
        let key = format!(r"HKCU\Software\Classes\{place}");
        let out = Command::new("reg").args(["query", &key, "/s"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    ["Directory", "Drive", "Folder"].map(of).join("\n").trim().into()
}

/// Lo que sale en el menú de Windows de una carpeta, por orden de letras. Con una marca, lo de un doble clic.
fn menu_of(path: &Path) -> Vec<String> {
    let path = path.to_path_buf();
    let list = move || unsafe {
        OleInitialize(None).unwrap();
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None).unwrap();
        let m: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
        let menu = CreatePopupMenu().unwrap();
        m.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL).ok().unwrap();
        let first = GetMenuDefaultItem(menu, 1, GMDI_USEDISABLED);
        let one = |i: i32| {
            let mut text = [0u16; 200];
            let n = GetMenuStringW(menu, i as u32, Some(&mut text), MF_BYPOSITION);
            format!("{}{}", if i as u32 == first { "*" } else { "" }, String::from_utf16_lossy(&text[..n as usize]))
        };
        let mut all: Vec<_> = (0..GetMenuItemCount(Some(menu))).map(one).collect();
        all.sort();
        all
    };
    std::thread::spawn(list).join().unwrap()
}

fn link(at: &Path, to: &Path) {
    let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:A); $s.TargetPath=$env:B; $s.Save()";
    let mut c = Command::new("powershell");
    assert!(c.args(["-NoProfile", "-Command", script]).env("A", at).env("B", to).status().unwrap().success());
}

/// Donde está el puente.
fn bridge() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap()).join(r"Tessera\puente-3.exe")
}

/// Pase lo que pase, las pruebas siguientes no encuentran nada de esta.
struct Back;

impl Drop for Back {
    fn drop(&mut self) {
        println!("quitar: {}", run(replace::BACK));
        clean();
    }
}

impl World {
    /// Espera a que el de Tessera esté delante, en esa carpeta (o en el inicio) y con eso elegido.
    fn shows(&self, path: Option<&Path>, picked: &[&str]) -> Value {
        let start = Instant::now();
        until("el de Tessera", || find(EXPLORADOR).is_some());
        let (h, seen) = (find(EXPLORADOR).unwrap(), start.elapsed());
        let mut last = Value::Null;
        until(&format!("{path:?} con {picked:?}"), || {
            last = view_of(h, &self.t.dir, "explorador");
            last["path"].as_str() == path.map(|p| p.to_str().unwrap())
                && last["reading"] == false
                && list(&last, "picked") == picked
        });
        until("delante", || front() == h);
        println!("  se ve a los {seen:?}, y con lo suyo a los {:?}", start.elapsed());
        wait(700);
        assert_eq!(front(), h, "ya no está delante");
        last
    }

    fn settings(&self, text: &str) {
        std::fs::write(self.t.dir.join("tessera.toml"), format!("{DEFAULT}\n{text}")).unwrap();
        self.t.ask("reload");
    }

    /// Lo que se elige en el menú de Tessera, en el hueco de la barra.
    fn choose(&self, item: &str) {
        let (start, first) = (self.t.button("Panel(Launcher)").unwrap(), self.t.button("App(0)").unwrap());
        right_click((start.right() + first.x) / 2, start.center().1);
        self.t.choose("Tessera");
        self.t.choose(item);
    }

    fn another_program(&self) {
        let (own, strange) = (&self.own, self.own.at("uno, dos & tres ñ 日本 (100%)"));
        for (verb, path) in [(Some("open"), &own.0), (Some("explore"), &own.at("alfa")), (None, &strange)] {
            assert!(open(path.to_str().unwrap(), verb));
            self.shows(Some(path), &[]);
        }
        opens(Path::new(r"C:\"));
        self.shows(Some(Path::new(r"C:\")), &[]);
        touch();
        let beta = own.at("beta");
        assert!(Command::new("cmd").args(["/c", "start", "", beta.to_str().unwrap()]).status().unwrap().success());
        self.shows(Some(&beta), &[]);
        opens(&own.at("alfa"));
        self.shows(Some(&own.at("alfa")), &[]);
        opens(&own.at("atajo.lnk"));
        // Cada una, en su pestaña.
        assert_eq!(self.shows(Some(&beta), &[])["tabs"].as_array().unwrap().len(), 5);
        capture("p-otro");
    }

    /// Lo que no está en ningún disco sigue en el de Windows.
    fn not_a_folder(&self) {
        for what in ["shell:RecycleBinFolder", PC] {
            assert!(open(what, None));
            until(what, || many(THEIRS).len() == 1);
            wait(500);
            assert!(find(EXPLORADOR).is_none(), "{what}");
            clean();
        }
    }

    fn with_the_keyboard(&self) {
        let start = || {
            touch();
            chord(&[VK_LWIN, VK_E]);
            self.shows(None, &[])
        };
        start();
        let panel = &self.t.ask("query state")["panel"];
        assert!(panel.is_null(), "se ha abierto el inicio de Tessera: {panel}");
        opens(&self.own.0);
        self.shows(Some(&self.own.0), &[]);
        // Con ella abierta, vuelve al inicio.
        assert_eq!(start()["tabs"].as_array().unwrap().len(), 2);
        assert!(many(THEIRS).is_empty());
    }

    fn picked(&self) {
        let own = &self.own;
        for (name, named) in ["b.txt", "c.txt"].into_iter().zip(NAMED) {
            reveal(&own.0, &[name], named);
            self.shows(Some(&own.0), &[name]);
            until("sin puente", || !running("puente-3.exe"));
            assert_eq!(Some(front()), find(EXPLORADOR), "delante, cuando el puente ya se ha ido");
        }
        // Varios, y otra vez enseguida.
        reveal(&own.0, &["a.txt", "c.txt", "beta"], NAMED[0]);
        self.shows(Some(&own.0), &["beta", "a.txt", "c.txt"]);
        for (i, name) in [r"b.txt", r"alfa\x.txt", r"alfa\x.txt", r"a.txt"].into_iter().enumerate() {
            let path = own.at(name);
            let (folder, name) = (path.parent().unwrap(), path.file_name().unwrap().to_str().unwrap());
            reveal(folder, &[name], NAMED[i % 2]);
            self.shows(Some(folder), &[name]);
        }
        // El teclado es suyo.
        tap(VK_DOWN);
        let h = find(EXPLORADOR).unwrap();
        until("el siguiente", || list(&view_of(h, &self.t.dir, "explorador"), "picked") == ["atajo.lnk"]);
    }

    fn picked_folder(&self) {
        for (name, named) in ["alfa", "beta"].into_iter().zip(NAMED) {
            reveal(&self.own.at(name), &[], named);
            self.shows(Some(&self.own.0), &[name]);
        }
    }

    fn on_another_drive(&self) {
        let own = Place(PathBuf::from(format!(r"D:\tessera-prueba-{}", std::process::id())));
        if !Path::new(r"D:\").exists() {
            return println!("  no hay otra");
        }
        own.file("a.txt", "a");
        own.file("b.txt", "b");
        let done = catch_unwind(AssertUnwindSafe(|| {
            for (name, named) in ["a.txt", "b.txt"].into_iter().zip(NAMED) {
                reveal(&own.0, &[name], named);
                self.shows(Some(&own.0), &[name]);
            }
            reveal(&own.0, &[], NAMED[0]);
            let name = own.0.file_name().unwrap().to_str().unwrap();
            self.shows(Some(Path::new(r"D:\")), &[name]);
        }));
        clean();
        std::fs::remove_dir_all(&own.0).unwrap();
        done.unwrap();
    }

    /// Dentro de una ventana del Explorador de Windows sigue ella misma.
    fn inside_theirs(&self) {
        let h = explorer(self.own.0.to_str().unwrap(), "cosas");
        double(h, &|n| n == "alfa");
        enters(h, "alfa");
        double(h, &|n| n == "dentro");
        enters(h, "dentro");
        chord(&[VK_MENU, VK_LEFT]);
        until("atrás", || win::title(hwnd(h)).contains("alfa"));
        chord(&[VK_MENU, VK_LEFT]);
        until("atrás", || win::title(hwnd(h)).contains("cosas"));
        double(h, &|n| n == "atajo" || n == "atajo.lnk");
        enters(h, "beta");
    }

    fn inside_this_pc(&self) {
        let h = explorer(PC, "PC");
        double(h, &|n| n.contains("(C:)"));
        enters(h, "(C:)");
    }

    fn in_their_second_tab(&self) {
        let own = self.own.0.to_str().unwrap();
        let h = explorer(own, "cosas");
        chord(&[VK_CONTROL, VK_T]);
        until("otra pestaña", || !win::title(hwnd(h)).starts_with("cosas"));
        wait(2000);
        // En la nueva, la misma carpeta escrita en la dirección.
        chord(&[VK_MENU, VK_D]);
        wait(500);
        write(own);
        tap(VK_RETURN);
        until("en la segunda", || win::title(hwnd(h)).starts_with("cosas"));
        wait(1500);
        double(h, &|n| n == "alfa");
        enters(h, "alfa");
        chord(&[VK_CONTROL, VK_TAB]);
        until("la primera sigue en la suya", || win::title(hwnd(h)).starts_with("cosas"));
    }

    /// Varias a la vez, o con Ctrl, son para abrirlas aparte.
    fn apart_from_theirs(&self) {
        let h = explorer(self.own.0.to_str().unwrap(), "cosas");
        let at = |name: &str| on(h, &|n| n == name).unwrap();
        let tabs = |want: &[&str]| {
            let mut last = vec![];
            until(&format!("{want:?}"), || {
                let Some(ours) = find(EXPLORADOR) else { return false };
                let v = view_of(ours, &self.t.dir, "explorador");
                last = v["tabs"].as_array().map_or(vec![], |t| t.iter().map(|t| t["name"].to_string()).collect());
                last.sort();
                last == want.iter().map(|w| format!("{w:?}")).collect::<Vec<_>>()
            });
            assert!(win::title(hwnd(h)).starts_with("cosas"), "la suya se ha movido");
        };
        click(at("alfa").0, at("alfa").1);
        key(VK_CONTROL, true);
        click(at("beta").0, at("beta").1);
        key(VK_CONTROL, false);
        tap(VK_RETURN);
        tabs(&["alfa", "beta"]);
        gone(EXPLORADOR);
        touch();
        win::to_front(hwnd(h));
        until("delante", || front() == h);
        click(at("alfa").0, at("alfa").1);
        wait(800);
        key(VK_CONTROL, true);
        opens(&self.own.at("alfa"));
        tabs(&["alfa"]);
    }

    fn on_the_desktop(&self) {
        let own = PathBuf::from(std::env::var("USERPROFILE").unwrap()).join(r"Desktop\la del escritorio");
        std::fs::create_dir_all(&own).unwrap();
        // Con la consola de la máquina de pruebas delante no se ve el escritorio.
        let over: Vec<_> = many("CASCADIA_HOSTING_WINDOW_CLASS").into_iter().map(hwnd).collect();
        let show = |how| over.iter().for_each(|h| _ = unsafe { ShowWindow(*h, how) });
        show(SW_MINIMIZE);
        let done = catch_unwind(AssertUnwindSafe(|| {
            let desk = id(unsafe { FindWindowW(w!("Progman"), None) }.unwrap());
            double(desk, &|n| n == "la del escritorio");
            self.shows(Some(&own), &[]);
        }));
        clean();
        show(SW_RESTORE);
        std::fs::remove_dir_all(&own).unwrap();
        done.unwrap();
    }

    /// La ventana con que otro programa pide un archivo entra ella misma, como siempre.
    fn in_a_dialog(&self) {
        let own = self.own.0.clone();
        let thread = std::thread::spawn(move || unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).unwrap();
            let at: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(own.as_path()), None).unwrap();
            d.SetFolder(&at).unwrap();
            d.SetTitle(w!("Elegir algo")).unwrap();
            // Se cierra sin elegir nada.
            assert!(d.Show(None).is_err());
        });
        let dialog = || win::top_level().into_iter().find(|h| win::title(*h) == "Elegir algo").map(id);
        until("la ventana", || dialog().is_some());
        let h = dialog().unwrap();
        touch();
        win::to_front(hwnd(h));
        wait(1000);
        double(h, &|n| n == "alfa");
        until("dentro", || on(h, &|n| n == "dentro").is_some());
        assert!(find(EXPLORADOR).is_none() && many(THEIRS).is_empty());
        close(h);
        thread.join().unwrap();
    }

    fn on_the_bar(&self) {
        let app = || self.t.ask("query state")["apps"][0].clone();
        assert_eq!(app()["key"], "microsoft.windows.explorer");
        let (x, y) = self.t.button("App(0)").unwrap().center();
        click(x, y);
        self.shows(None, &[]);
        // Las suyas salen en ese mismo botón.
        until("en su botón", || app()["windows"].as_array().is_some_and(|w| w.len() == 1));
        right_click(x, y);
        self.t.choose("Nueva ventana");
        until("dos", || many(EXPLORADOR).len() == 2);
        wait(700);
        click_with([MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], x, y);
        until("tres", || many(EXPLORADOR).len() == 3);
        right_click(x, y);
        self.t.choose("Abrir la versión de Windows");
        until("el de Windows", || many(THEIRS).len() == 1);
    }

    /// Si se lo lleva un antivirus, lo primero que se abre con él falla, y con eso ya se nota.
    fn without_the_bridge(&self) {
        let (file, kept) = (bridge(), self.own.at("puente"));
        std::fs::copy(&file, &kept).unwrap();
        std::fs::remove_file(&file).unwrap();
        let done = catch_unwind(AssertUnwindSafe(|| {
            assert!(!open(self.own.0.to_str().unwrap(), None));
            // El aviso de que no se encuentra, u otra ventana.
            explorer(PC, "PC");
            until("sin claves", || keys().is_empty());
            opens(&self.own.0);
            is_theirs("cosas");
        }));
        std::fs::rename(&kept, &file).unwrap();
        self.settings("");
        done.unwrap();
        until("otra vez", folders::are_ours);
    }

    fn turned_off(&self) {
        self.settings("[tools]\nexplorer = false\n");
        until("sin claves", || keys().is_empty());
        opens(&self.own.0);
        is_theirs("cosas");
        clean();
        touch();
        chord(&[VK_LWIN, VK_E]);
        until("Windows+E, el de Windows", || many(THEIRS).len() == 1);
        self.settings("");
        until("otra vez", folders::are_ours);
    }

    /// Desde el menú de Tessera, con ella en marcha.
    fn with_the_menu(&self) {
        self.choose("Ocupar el lugar de las");
        until("sin claves", || keys().is_empty());
        until("sin puente", || !bridge().exists());
        opens(&self.own.0);
        is_theirs("cosas");
        clean();
        self.choose("Ocupar el lugar de las");
        until("otra vez", folders::are_ours);
        opens(&self.own.0);
        self.shows(Some(&self.own.0), &[]);
    }

    /// Cerrada a la fuerza: se abren con el de Windows desde el primer momento, y luego se recoge todo.
    fn killed(&self) {
        unsafe { OpenProcess(PROCESS_TERMINATE, false, self.t.pid).and_then(|p| TerminateProcess(p, 9)) }.unwrap();
        opens(&self.own.0);
        is_theirs("cosas");
        until("sin claves", || keys().is_empty());
    }
}

#[test]
fn carpetas() {
    let dir = Place::new("explorador-carpetas");
    let own = Place(dir.folder("cosas"));
    for name in [r"alfa\dentro\mas", "beta", "uno, dos & tres ñ 日本 (100%)"] {
        own.folder(name);
    }
    for name in ["a.txt", "b.txt", "c.txt", r"alfa\x.txt"] {
        own.file(name, name);
    }
    link(&own.at("atajo.lnk"), &own.at("beta"));
    assert!(folders::are_free(), "ya las abre otro programa");
    assert_eq!(keys(), "");
    let before = menu_of(&own.at("alfa"));
    let _back = Back;
    assert!(run(replace::PUT));
    // Con el puente puesto y Tessera cerrada no cambia nada.
    assert_eq!(keys(), "");

    let w = World { t: Tessera::start(DEFAULT), own };
    until("las claves", folders::are_ours);
    assert_eq!(menu_of(&w.own.at("alfa")), before);

    // Todas, aunque falle alguna: así se sabe de una vez todo lo que falla.
    let parts: &[(&str, Part)] = &[
        ("otro programa", World::another_program),
        ("lo que no es una carpeta", World::not_a_folder),
        ("Windows+E", World::with_the_keyboard),
        ("enseñar archivos", World::picked),
        ("enseñar una carpeta", World::picked_folder),
        ("en otra unidad", World::on_another_drive),
        ("en el Explorador de Windows", World::inside_theirs),
        ("en Este equipo", World::inside_this_pc),
        ("en su segunda pestaña", World::in_their_second_tab),
        ("aparte", World::apart_from_theirs),
        ("en el escritorio", World::on_the_desktop),
        ("en la ventana de abrir", World::in_a_dialog),
        ("en la barra", World::on_the_bar),
        ("sin el puente", World::without_the_bridge),
        ("apagado", World::turned_off),
        ("desde el menú", World::with_the_menu),
        ("cerrada a la fuerza", World::killed),
    ];
    // Con esto se eligen unas pocas.
    let only = std::env::var("PARTES").unwrap_or_default();
    let mut bad = vec![];
    for (name, part) in parts.iter().filter(|p| only.is_empty() || only.split(';').any(|o| o == p.0)) {
        println!("\n== {name}");
        let start = Instant::now();
        if catch_unwind(AssertUnwindSafe(|| part(&w))).is_err() {
            bad.push(*name);
        }
        println!("  {name}: {:?}{}", start.elapsed(), if bad.contains(name) { ", MAL" } else { "" });
        clean();
    }
    println!("--- registro\n{}", w.t.log());
    drop(w);

    // Al cerrarla como siempre no queda nada, sin esperar a nadie.
    let t = Tessera::start(DEFAULT);
    until("las claves", folders::are_ours);
    drop(t);
    assert_eq!(keys(), "");
    assert!(bad.is_empty(), "mal: {bad:?}");
    let _ = std::fs::remove_dir_all(&dir.0);
}
