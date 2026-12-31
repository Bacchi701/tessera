//! Lo que comparten las pruebas de escritorio del explorador.
#![allow(dead_code)]

use crate::comun::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use tessera_app::copies;
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use tessera_core::tab;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{HWND_TOP, SWP_SHOWWINDOW, SetWindowPos};

pub fn list<'a>(v: &'a Value, what: &str) -> Vec<&'a str> {
    v[what].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect()
}

pub fn names(v: &Value) -> Vec<&str> {
    list(v, "names")
}

/// Los elementos del menú abierto, si lo hay.
pub fn items(v: &Value) -> Vec<&str> {
    v["menu"].as_array().map_or(vec![], |m| m.iter().map(|i| i["text"].as_str().unwrap()).collect())
}

/// Como sale en lo que enseña la ventana.
pub fn act(a: Act) -> String {
    format!("{a:?}")
}

pub fn to(path: &Path) -> tab::Place {
    tab::Place::Folder(path.to_string_lossy().into_owned())
}

/// Espera a que se vea una carpeta, ya leída.
pub fn at(e: &Aparte, path: &Path) -> Value {
    let own = path.to_str().unwrap();
    e.when(&format!("en «{own}»"), |v| v["path"] == own && v["reading"] == false)
}

/// Espera a que no falte ninguna imagen de las que se ven.
pub fn painted(e: &Aparte) -> Value {
    let mut last = Value::Null;
    until_ms(20_000, "las imágenes", || {
        last = e.view();
        last["drawn"] == true && last["missing"] == 0 && last["images"] != 0
    });
    last
}

pub fn double(e: &Aparte, i: usize) {
    let (x, y) = e.button(&act(Act::Item(i)));
    click(x, y);
    click(x, y);
}

/// Elige uno de los que se ven. Si acaba de crearse, espera a que salga.
pub fn pick(e: &Aparte, name: &str) {
    let v = e.when(&format!("«{name}» en la lista"), |v| names(v).contains(&name));
    let i = names(&v).iter().position(|n| *n == name).unwrap();
    e.press(&act(Act::Item(i)));
    e.when(name, |v| list(v, "picked") == [name]);
}

/// Entra en una carpeta de las que se ven, y vuelve.
pub fn enter(e: &Aparte, own: &Place, name: &str) {
    pick(e, name);
    tap(VK_RETURN);
    at(e, &own.at(name));
}

pub fn leave(e: &Aparte, own: &Place) {
    chord(&[VK_MENU, VK_UP]);
    at(e, &own.0);
}

/// Espera a que se vea eso, y a que sea también lo que hay en el disco.
pub fn are(e: &Aparte, own: &Place, folder: &str, want: &[&str]) -> Value {
    let v = e.when(&format!("{want:?}"), |v| names(v) == want);
    let mut real: Vec<_> = std::fs::read_dir(own.at(folder)).unwrap().map(|f| f.unwrap().file_name()).collect();
    let mut want = want.to_vec();
    real.sort();
    want.sort();
    assert_eq!(real, want);
    v
}

/// Se está escribiendo ese nombre. Se puede ver con su extensión o sin ella.
pub fn writing(v: &Value, name: &str) -> bool {
    let rest = v["field"].as_str().and_then(|f| f.strip_prefix(name));
    v["focus"] == "Field(Name)" && rest.is_some_and(|t| t.is_empty() || t.starts_with('.'))
}

pub fn says(e: &Aparte, text: &str) {
    e.when(text, |v| v["note"] == text);
}

/// Deshace o vuelve a hacer lo último, y espera a que se diga.
pub fn back(e: &Aparte, k: VIRTUAL_KEY, text: &str) {
    chord(&[VK_CONTROL, k]);
    says(e, text);
}

/// No ha quedado ninguna carpeta de paso. Las de las pruebas llevan una palabra detrás, y las del explorador el número
/// de quien las hace.
pub fn no_nests() {
    let is_nest = |n: &str| n.strip_prefix("tessera-").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
    let all = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().map(|f| f.file_name());
    let nests: Vec<_> = all.filter(|n| is_nest(&n.to_string_lossy())).collect();
    assert!(nests.is_empty(), "{nests:?}");
}

/// Los Windows de servidor vienen de fábrica sin miniaturas.
pub fn with_photos() {
    let advanced = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    let args = ["add", advanced, "/v", "IconsOnly", "/t", "REG_DWORD", "/d", "0", "/f"];
    assert!(Command::new("reg").args(args).output().unwrap().status.success());
}

/// Hace algo y espera a que en esos sitios, contando desde ese, se vean esos colores. Dice lo que ha tardado.
pub fn paints(what: &str, (x, y): (i32, i32), all: &[((i32, i32), [u8; 3])], f: impl FnOnce()) {
    let at: Vec<_> = all.iter().map(|((dx, dy), _)| (x + dx, y + dy)).collect();
    let is_near =
        |seen: &u32, want: &[u8; 3]| seen.to_be_bytes()[1..].iter().zip(want).all(|(a, b)| a.abs_diff(*b) < 5);
    let start = Instant::now();
    f();
    until(what, || pixels(&at).iter().zip(all).all(|(seen, (_, want))| is_near(seen, want)));
    println!("{what}: a los {:?}", start.elapsed());
}

/// Pone una ventana en un sitio, delante de las demás.
pub fn set(h: isize, r: Rect) {
    unsafe { SetWindowPos(hwnd(h), Some(HWND_TOP), r.x, r.y, r.w, r.h, SWP_SHOWWINDOW) }.unwrap();
    wait(500);
}

pub const LEFT: [MOUSE_EVENT_FLAGS; 2] = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP];
pub const RIGHT: [MOUSE_EVENT_FLAGS; 2] = [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP];

/// Lo que se está llevando con un botón apretado. Se suelta al acabar, también si la prueba falla.
pub struct Drag([MOUSE_EVENT_FLAGS; 2]);

impl Drag {
    pub fn new(button: [MOUSE_EVENT_FLAGS; 2], from: (i32, i32)) -> Self {
        glide(from);
        wait(60);
        press(button[0]);
        wait(40);
        Self(button)
    }
    pub fn to(self, at: (i32, i32)) -> Self {
        glide(at);
        self
    }
    pub fn let_go(self) {}
}

impl Drop for Drag {
    fn drop(&mut self) {
        press(self.0[1]);
        wait(40);
    }
}

/// Lo que se lee en la ventana de otro programa, dónde está y qué es.
pub fn parts(h: isize) -> Vec<(String, RECT, UIA_CONTROLTYPE_ID)> {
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

/// Los archivos que enseña el Explorador de Windows, o el escritorio.
pub fn theirs(h: isize) -> Vec<(String, RECT)> {
    let is = |(_, r, kind): &(String, RECT, UIA_CONTROLTYPE_ID)| r.right > r.left && *kind == UIA_ListItemControlTypeId;
    parts(h).into_iter().filter(is).map(|(name, r, _)| (name, r)).collect()
}

/// El dibujo de uno de esos archivos. Puede que no se vea su extensión.
pub fn spot(h: isize, name: &str) -> Option<(i32, i32)> {
    let bare = name.trim_end_matches(".txt");
    let found = theirs(h).into_iter().find(|(own, _)| own == name || own == bare);
    found.map(|(_, r)| (r.left + 14, (r.top + r.bottom) / 2))
}

pub struct Place(pub PathBuf);

impl Place {
    /// La carpeta de una prueba, que es también donde guarda las cosas el programa.
    pub fn new(name: &str) -> Self {
        // La temporal puede venir con un nombre corto.
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let own = Self(copies::long(dir));
        own.file("tessera.toml", DEFAULT);
        // SAFETY: solo hay una prueba en cada ejecutable, y empieza por aquí.
        unsafe {
            std::env::set_var("TESSERA_CONFIG_DIR", &own.0);
            std::env::set_var("TESSERA_STATE_DIR", &own.0);
        }
        own
    }
    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    /// Escribe un archivo, y hace su carpeta si falta.
    pub fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.at(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
    pub fn folder(&self, name: &str) -> PathBuf {
        std::fs::create_dir_all(self.at(name)).unwrap();
        self.at(name)
    }
    /// Lo que lleva dentro un archivo, si está.
    pub fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.at(name)).ok()
    }
    /// Los nombres no quedan en el registro.
    pub fn is_silent(&self, words: &[&str]) {
        let log = std::fs::read_to_string(self.at("tessera.log")).unwrap_or_default();
        println!("--- registro\n{log}");
        for word in words {
            assert!(!log.contains(word), "{log}");
        }
    }
}

/// Una pregunta de Windows, o un asistente. Se contesta con el ratón, y lo que hay que pulsar se busca por lo que se lee.
pub struct Question {
    pub window: isize,
    uia: IUIAutomation,
}

impl Question {
    /// Espera a que Windows pregunte algo, y a que se pueda contestar sin buscar la ventana.
    pub fn new(title: &str) -> Self {
        let kinds = ["OperationStatusWindow", "#32770", "NativeHWNDHost"];
        let mut found = None;
        until_ms(20_000, title, || {
            let mut all = win::top_level().into_iter().filter(|h| visible(id(*h)));
            found = all.find(|h| kinds.contains(&win::class(*h).as_str()) && win::title(*h) == title).map(id);
            found.is_some_and(|h| front() == h)
        });
        Self::of(found.unwrap())
    }

    /// La que hay en esa ventana.
    pub fn of(window: isize) -> Self {
        let uia = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        Self { window, uia }
    }

    /// Lo que se lee en ella, y dónde.
    pub fn parts(&self) -> Vec<(String, (i32, i32))> {
        let parts = || unsafe {
            let own = self.uia.ElementFromHandle(hwnd(self.window))?;
            let all = own.FindAll(TreeScope_Descendants, &self.uia.CreateTrueCondition()?)?;
            let one = |i| {
                let e = all.GetElement(i)?;
                let r = e.CurrentBoundingRectangle()?;
                Ok((String::from_utf16_lossy(&e.CurrentName()?), ((r.left + r.right) / 2, (r.top + r.bottom) / 2)))
            };
            (0..all.Length()?).map(one).collect::<windows::core::Result<_>>()
        };
        parts().unwrap_or_default()
    }

    pub fn reads(&self) -> Vec<String> {
        self.parts().into_iter().map(|p| p.0).filter(|t| !t.is_empty()).collect()
    }

    pub fn press(&self, name: &str) {
        let mut at = None;
        until(name, || {
            at = self.parts().into_iter().find(|p| p.0 == name).map(|p| p.1);
            at.is_some()
        });
        let (x, y) = at.unwrap();
        click(x, y);
    }

    /// Ya no está.
    pub fn is_gone(&self) {
        until("contestada", || !visible(self.window));
    }
}
