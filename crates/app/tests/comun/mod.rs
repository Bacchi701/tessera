//! Utilidades para arrancar el programa real y crear ventanas de prueba.
#![allow(dead_code)]

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, id};
use tessera_core::center::{Ask, Dial, Tell, Watch};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub struct Tessera {
    pub child: Option<Child>,
    pub pid: u32,
    pub dir: PathBuf,
}

impl Tessera {
    pub fn start(config: &str) -> Self {
        Self::launch(&exe("tessera.exe"), config, false, None)
    }
    /// Como si una vez anterior hubiera dejado un archivo en su carpeta.
    pub fn start_after(config: &str, name: &str, text: &str) -> Self {
        Self::launch(&exe("tessera.exe"), config, false, Some((name, text)))
    }
    /// Una copia que está en otra carpeta.
    pub fn start_from(exe: &Path, config: &str) -> Self {
        Self::launch(exe, config, false, None)
    }
    /// Con los permisos de un programa corriente, aunque la prueba sea de
    /// administrador: así Windows le impide tocar las ventanas de la prueba.
    pub fn start_limited(config: &str) -> Self {
        Self::launch(&exe("tessera.exe"), config, true, None)
    }
    fn launch(exe: &Path, config: &str, limited: bool, left: Option<(&str, &str)>) -> Self {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let dir = std::env::temp_dir().join(format!("tessera-prueba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tessera.toml"), config).unwrap();
        if let Some((name, text)) = left {
            std::fs::write(dir.join(name), text).unwrap();
        }
        // El cliente del canal y el programa comparten estas carpetas.
        unsafe {
            std::env::set_var("TESSERA_CONFIG_DIR", &dir);
            std::env::set_var("TESSERA_STATE_DIR", &dir);
        }
        let child = (!limited).then(|| Command::new(exe).spawn().unwrap());
        let pid = child.as_ref().map_or_else(|| spawn_limited(&exe.display().to_string()), Child::id);
        let t = Self { child, pid, dir };
        until("arranque", || t.try_ask("query state").is_ok());
        t
    }
    pub fn try_ask(&self, line: &str) -> Result<Value, String> {
        tessera_app::ipc::request(line)
    }
    pub fn ask(&self, line: &str) -> Value {
        let v = self.try_ask(line).unwrap();
        assert!(v.get("error").is_none(), "{line}: {v}");
        v["data"].clone()
    }
    pub fn tile(&self, h: isize) -> Option<Rect> {
        let s = self.ask("query state");
        Some(rect(&s["tiles"].as_array()?.iter().find(|t| t["window"] == h)?["rect"]))
    }
    /// Dónde está el botón que da una orden, en la barra o en el panel abierto.
    pub fn button(&self, does: &str) -> Option<Rect> {
        let s = self.ask("query state");
        s["buttons"].as_array()?.iter().find(|b| b["does"] == does).map(|b| rect(&b["rect"]))
    }
    /// Un elemento de los menús abiertos, por cómo empieza su texto.
    pub fn item(&self, text: &str) -> Option<Value> {
        let s = self.ask("query state");
        let levels = s["menu"].as_array()?.iter().rev();
        let all = levels.flat_map(|l| l["items"].as_array().cloned().unwrap_or_default());
        all.into_iter().find(|i| i["text"].as_str().is_some_and(|t| t.starts_with(text)) && i["active"] == true)
    }
    /// Pulsa un elemento de los menús abiertos.
    pub fn choose(&self, text: &str) {
        until(text, || self.item(text).is_some());
        let (x, y) = rect(&self.item(text).unwrap()["rect"]).center();
        click(x, y);
    }
    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("tessera.log")).unwrap_or_default()
    }
}

impl Drop for Tessera {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- estado\n{:#?}", self.try_ask("query state"));
            for h in win::top_level().into_iter().filter(|h| win::class(*h).starts_with("PruebaTessera")) {
                eprintln!("{} visible {:?} total {:?}", id(h), win::visible_rect(h), win::window_rect(h));
            }
        }
        let _ = self.try_ask("quit");
        std::thread::sleep(Duration::from_millis(500));
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
        eprintln!("--- registro\n{}", self.log());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Un ejecutable de Tessera ya compilado. `CARGO_BIN_EXE_…` solo existe para los del propio
/// paquete.
pub fn exe(name: &str) -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let found = own.ancestors().skip(1).map(|d| d.join(name)).find(|p| p.is_file());
    found.unwrap_or_else(|| panic!("falta {name}: antes hay que compilar todo con `cargo build --release`"))
}

/// Sin estas no arranca ningún programa hecho con Rust.
const LEAST: [&str; 4] = ["api-ms-win-core-synch-l1-2-0.dll", "bcryptprimitives.dll", "kernel32.dll", "ntdll.dll"];

/// Las bibliotecas que pide un ejecutable antes de empezar, y las que pide al usarlas.
fn libraries(exe: &Path) -> [BTreeSet<String>; 2] {
    let all = std::fs::read(exe).unwrap();
    let number = |at: usize, size: usize| all[at..at + size].iter().rev().fold(0, |n, b| n << 8 | *b as usize);
    let head = number(0x3c, 4);
    let options = head + 24;
    let sections = options + number(head + 20, 2);
    // De dónde estará en memoria a dónde está en el archivo.
    let place = |at: usize| {
        let of = |i| [12, 16, 20].map(|n| number(sections + 40 * i + n, 4));
        let own = (0..number(head + 6, 2)).map(of).find(|[from, size, _]| (*from..from + size).contains(&at));
        own.map(|[from, _, file]| at - from + file).unwrap()
    };
    let text = |at: usize| {
        let name = all[place(at)..].split(|b| *b == 0).next().unwrap();
        String::from_utf8_lossy(name).to_ascii_lowercase()
    };
    // Una tabla con un renglón por biblioteca, que acaba en uno vacío.
    let table = |n: usize, line: usize, name: usize| match number(options + 112 + 8 * n, 4) {
        0 => BTreeSet::new(),
        at => (0..).map(|i| number(place(at) + line * i + name, 4)).take_while(|n| *n != 0).map(text).collect(),
    };
    [table(1, 20, 12), table(13, 32, 4)]
}

/// Copia un ejecutable a una carpeta donde hay archivos que se llaman como las bibliotecas que usa y no lo son: tiene
/// que cogerlas de Windows. Antes de empezar no puede pedir ninguna de más, porque la cargarían todos sus procesos,
/// también los que duran un momento.
pub fn among_fakes(exe: &Path, dir: &Path) -> PathBuf {
    let [first, later] = libraries(exe);
    println!("antes de empezar: {first:?}\nal usarlas: {later:?}");
    assert!(first.iter().all(|l| LEAST.contains(&l.as_str())), "{first:?}");
    std::fs::create_dir_all(dir).unwrap();
    for name in later.iter().map(String::as_str).chain(["dxva2.dll", "uxtheme.dll", "version.dll"]) {
        std::fs::write(dir.join(name), "no es una biblioteca").unwrap();
    }
    let copy = dir.join(exe.file_name().unwrap());
    std::fs::copy(exe, &copy).unwrap();
    copy
}

/// El Administrador de tareas de Tessera. Si hay una Tessera en marcha, usa su carpeta.
pub struct Tareas {
    pub child: Child,
    pub hwnd: isize,
    dir: PathBuf,
    own: bool,
}

pub const TAREAS: &str = "TesseraTareas";
/// El Administrador de tareas de Windows.
pub const WINDOWS: &str = "TaskManagerWindow";

pub fn find(class: &str) -> Option<isize> {
    win::top_level().into_iter().find(|h| win::class(*h) == class && win::in_taskbar(*h, false)).map(id)
}

/// La cierra. Su proceso tiene que terminar con ella: si no, la siguiente no saldría.
pub fn gone(class: &str) {
    if let Some(h) = find(class) {
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(win::hwnd(h))) };
        close(h);
        until("cerrado", || find(class).is_none());
        if let Ok(p) = process {
            let start = Instant::now();
            // Los de Windows se toman su tiempo.
            let most = if class.starts_with("Tessera") { 3000 } else { 15000 };
            let end = unsafe { WaitForSingleObject(p, most) };
            println!("{class}: proceso fuera en {:?}", start.elapsed());
            assert_eq!(end, WAIT_OBJECT_0, "{class}: sigue el proceso");
            let _ = unsafe { CloseHandle(p) };
        }
    }
    wait(500);
}

/// El hilo de la ventana de Tessera, parado o en marcha.
pub fn main_thread(stop: bool) {
    thread_of(unsafe { FindWindowW(w!("TesseraMain"), None) }.unwrap(), stop);
}

/// El hilo de una ventana, parado o en marcha.
pub fn thread_of(h: HWND, stop: bool) {
    unsafe {
        let t = OpenThread(THREAD_SUSPEND_RESUME, false, GetWindowThreadProcessId(h, None)).unwrap();
        if stop {
            SuspendThread(t)
        } else {
            ResumeThread(t)
        };
        let _ = CloseHandle(t);
    }
}

/// La carpeta que usa un programa aparte: la de la Tessera que haya en marcha o, si no hay, una
/// propia. Devuelve si es propia.
fn place(config: &str) -> (PathBuf, bool) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let shared = std::env::var_os("TESSERA_STATE_DIR").map(PathBuf::from);
    if let Some(dir) = shared.filter(|d| d.join("tessera.toml").is_file()) {
        return (dir, false);
    }
    let dir = std::env::temp_dir().join(format!("aparte-prueba-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tessera.toml"), config).unwrap();
    unsafe {
        std::env::set_var("TESSERA_CONFIG_DIR", &dir);
        std::env::set_var("TESSERA_STATE_DIR", &dir);
    }
    (dir, true)
}

impl Tareas {
    pub fn start(config: &str) -> Self {
        Self::start_after(config, "")
    }
    /// `kept` es lo que recuerda de la última vez.
    pub fn start_after(config: &str, kept: &str) -> Self {
        let (dir, own) = place(config);
        if !kept.is_empty() {
            std::fs::write(dir.join("tareas.json"), kept).unwrap();
        }
        let mut child = Command::new(exe("tessera-tareas.exe")).spawn().unwrap();
        until("la ventana", || {
            assert!(child.try_wait().unwrap().is_none(), "se cerró solo");
            find(TAREAS).is_some()
        });
        let t = Self { child, hwnd: find(TAREAS).unwrap(), dir, own };
        // En estas páginas no se lee cada segundo.
        let still = |v: &Value| ["startup", "history", "services"].iter().any(|p| v["page"] == *p);
        until("dos lecturas", || {
            let v = t.view();
            v["count"].as_u64() >= Some(2) || still(&v)
        });
        t
    }
    /// Lo que enseña ahora mismo.
    pub fn view(&self) -> Value {
        view_of(self.hwnd, &self.dir, "tareas")
    }
    pub fn rows(&self) -> Vec<Value> {
        self.view()["rows"].as_array().cloned().unwrap_or_default()
    }
    /// Pulsa un elemento de su menú.
    pub fn choose(&self, text: &str) {
        choose_in(|| self.view(), text);
    }
}

pub fn choose_in(view: impl Fn() -> Value, text: &str) {
    let find = || {
        let v = view();
        v["menu"].as_array()?.iter().find(|i| i["text"].as_str().is_some_and(|t| t.starts_with(text))).cloned()
    };
    until(text, || find().is_some_and(|i| i["active"] == true));
    let (x, y) = rect(&find().unwrap()["rect"]).center();
    click(x, y);
}

/// Un programa de Tessera que va aparte. Si hay una Tessera en marcha, usa su carpeta.
pub struct Aparte {
    pub child: Child,
    pub hwnd: isize,
    name: &'static str,
    dir: PathBuf,
    own: bool,
}

pub const FOTOS: &str = "TesseraFotos";
pub const DISCO: &str = "TesseraDisco";
pub const CALCULADORA: &str = "TesseraCalculadora";
pub const NOTAS: &str = "TesseraNotas";
pub const EXPLORADOR: &str = "TesseraExplorador";

impl Aparte {
    /// El visor de fotos. Sin ninguna, se abre vacío.
    pub fn fotos(config: &str, photo: Option<&Path>) -> Self {
        Self::start("fotos", FOTOS, config, photo)
    }
    /// El mapa del disco. Sin ninguna carpeta, el del disco de Windows.
    pub fn disco(config: &str, dir: Option<&Path>) -> Self {
        Self::start("disco", DISCO, config, dir)
    }
    pub fn calculadora(config: &str) -> Self {
        Self::start("calculadora", CALCULADORA, config, None)
    }
    /// El Administrador de tareas, sin esperar a que haya leído nada.
    pub fn tareas(config: &str) -> Self {
        Self::start("tareas", TAREAS, config, None)
    }
    /// El bloc de notas. Sin ningún archivo, con lo que hubiera la última vez.
    pub fn notas(config: &str, file: Option<&Path>) -> Self {
        Self::start("notas", NOTAS, config, file)
    }
    /// El explorador de archivos. Sin ninguna carpeta, en el inicio.
    pub fn explorador(config: &str, folder: Option<&Path>) -> Self {
        Self::start("explorador", EXPLORADOR, config, folder)
    }
    /// Una copia del explorador que está en otra carpeta.
    pub fn explorador_from(exe: &Path, folder: &Path) -> Self {
        Self::launch(exe, "explorador", EXPLORADOR, "", Some(folder))
    }
    fn start(name: &'static str, class: &str, config: &str, target: Option<&Path>) -> Self {
        Self::launch(&exe(&format!("tessera-{name}.exe")), name, class, config, target)
    }
    fn launch(exe: &Path, name: &'static str, class: &str, config: &str, target: Option<&Path>) -> Self {
        let (dir, own) = place(config);
        let mut child = Command::new(exe).args(target).spawn().unwrap();
        let ours = |pid: u32| win::top_level().into_iter().find(|h| win::class(*h) == class && win::pid(*h) == pid);
        until("la ventana", || {
            assert!(child.try_wait().unwrap().is_none(), "se cerró solo");
            ours(child.id()).is_some_and(|h| visible(id(h)))
        });
        let hwnd = ours(child.id()).map(id).unwrap();
        Self { child, hwnd, name, dir, own }
    }
    /// Lo que enseña ahora mismo.
    pub fn view(&self) -> Value {
        view_of(self.hwnd, &self.dir, self.name)
    }
    /// Espera a que lo que enseña sea así.
    pub fn when(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        until(what, || {
            last = self.view();
            f(&last)
        });
        last
    }
    /// Dónde está lo que hace eso, si se ve.
    pub fn place(&self, act: &str) -> Option<Rect> {
        let v = self.view();
        let b = v["buttons"].as_array().unwrap().iter().find(|b| b["act"] == act && b["rect"].is_object());
        b.map(|b| rect(&b["rect"]))
    }
    pub fn button(&self, act: &str) -> (i32, i32) {
        self.place(act).unwrap_or_else(|| panic!("no está {act}")).center()
    }
    pub fn press(&self, act: &str) {
        let (x, y) = self.button(act);
        click(x, y);
    }
    /// Pulsa un elemento de su menú.
    pub fn choose(&self, text: &str) {
        choose_in(|| self.view(), text);
    }
}

impl Drop for Aparte {
    fn drop(&mut self) {
        if std::thread::panicking() && self.child.try_wait().is_ok_and(|s| s.is_none()) {
            eprintln!("--- {}\n{:#}", self.name, self.view());
        }
        close(self.hwnd);
        wait(500);
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Si la prueba ha fallado con un menú o una ventana de Windows delante, quien los enseña no acabaría nunca.
        if std::thread::panicking() {
            win::top_level().into_iter().filter(|h| win::class(*h) == "TesseraAbrir").map(win::pid).for_each(finish);
        }
        if self.own {
            eprintln!("--- registro\n{}", std::fs::read_to_string(self.dir.join("tessera.log")).unwrap_or_default());
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// Acaba con un proceso de Tessera que se ha quedado a medias.
fn finish(pid: u32) {
    let _ = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid).and_then(|p| TerminateProcess(p, 1)) };
}

/// Lo que enseña uno de los programas que van aparte, con esa carpeta.
pub fn view_of(h: isize, dir: &Path, name: &str) -> Value {
    let file = dir.join(format!("{name}-vista.json"));
    let _ = std::fs::remove_file(&file);
    let _ = unsafe { PostMessageW(Some(hwnd(h)), tessera_app::frame::WM_DESCRIBE, WPARAM(0), LPARAM(0)) };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(v) = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice(&d).ok()) {
            return v;
        }
        wait(5);
    }
    capture("fallo");
    panic!("{name} no contesta");
}

impl Drop for Tareas {
    fn drop(&mut self) {
        if std::thread::panicking() && self.child.try_wait().is_ok_and(|s| s.is_none()) {
            let mut v = self.view();
            v["rows"] = v["rows"].as_array().map_or(0, Vec::len).into();
            eprintln!("--- tareas\n{v:#}");
        }
        close(self.hwnd);
        wait(500);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.own {
            eprintln!("--- registro\n{}", std::fs::read_to_string(self.dir.join("tessera.log")).unwrap_or_default());
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

pub fn spawn_limited(exe: &str) -> u32 {
    use windows::Win32::Security::*;
    use windows::core::PWSTR;
    unsafe {
        let (mut own, mut token) = (HANDLE::default(), HANDLE::default());
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own).unwrap();
        DuplicateTokenEx(own, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut token).unwrap();
        let mut sid = PSID::default();
        windows::Win32::Security::Authorization::ConvertStringSidToSidW(w!("S-1-16-8192"), &mut sid).unwrap();
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0x20 } };
        let size = size_of_val(&label) as u32 + GetLengthSid(sid);
        SetTokenInformation(token, TokenIntegrityLevel, &label as *const _ as _, size).unwrap();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let mut line = win::wide(&format!("\"{exe}\""));
        let line = Some(PWSTR(line.as_mut_ptr()));
        let flags = PROCESS_CREATION_FLAGS(0);
        CreateProcessAsUserW(Some(token), None, line, None, None, false, flags, None, None, &si, &mut pi).unwrap();
        pi.dwProcessId
    }
}

/// El centro de control o los avisos. Lo que Windows les contaría sale de un guion, y lo que le piden se
/// apunta en lugar de hacerse.
pub struct Paneles<'a> {
    t: &'a Tessera,
    says: Vec<Tell>,
    read: usize,
    /// Desde cuándo se ha mirado si queda algún aviso sin ver, cada vez que se ha mirado.
    pub news: Vec<i64>,
}

impl<'a> Paneles<'a> {
    pub fn new(t: &'a Tessera) -> Self {
        Self { t, says: vec![], read: 0, news: vec![] }
    }

    /// Lo que Windows cuenta desde ahora de una cosa. Que algo no se pudo hacer lo cuenta una vez.
    pub fn says(&mut self, t: Tell) {
        let kind = std::mem::discriminant(&t);
        self.says.retain(|o| std::mem::discriminant(o) != kind);
        self.says.push(t);
        self.tell();
        self.says.retain(|t| !matches!(t, Tell::Failed(_)));
    }

    /// Windows no contesta.
    pub fn hush(&mut self) {
        self.says.clear();
        self.tell();
    }

    fn tell(&self) {
        let script = serde_json::json!({"says": self.says}).to_string();
        std::fs::write(self.t.dir.join("centro.json"), script).unwrap();
    }

    /// Lo que se le ha pedido a Windows desde la última vez que se miró. Lo del punto del reloj, que puede
    /// llegar en cualquier momento, va aparte.
    pub fn asked(&mut self) -> Vec<Ask> {
        let all = std::fs::read_to_string(self.t.dir.join("centro-pedido.txt")).unwrap_or_default();
        let new: Vec<Ask> = all.lines().skip(self.read).map(|l| serde_json::from_str(l).unwrap()).collect();
        self.read += new.len();
        let since = |a: &Ask| if let Ask::Watch(Watch::News(since)) = a { Some(*since) } else { None };
        self.news.extend(new.iter().filter_map(since));
        new.into_iter().filter(|a| since(a).is_none()).collect()
    }

    /// Se le pide justo eso, y nada más. En qué orden se quitan unos avisos da igual.
    pub fn asks(&mut self, want: &[Ask]) {
        let (mut all, mut want) = (vec![], want.to_vec());
        until(&format!("se pide {want:?}"), || {
            all.extend(self.asked());
            all.len() >= want.len()
        });
        wait(100);
        all.extend(self.asked());
        for a in all.iter_mut().chain(&mut want) {
            if let Ask::Dismiss(ids) = a {
                ids.sort_unstable();
            }
        }
        assert_eq!(all, want);
    }

    pub fn state(&self) -> Value {
        self.t.ask("query state")
    }
    pub fn shows(&self) -> Value {
        self.state()["shows"].clone()
    }
    pub fn window(&self) -> Option<isize> {
        self.state()["panel"].as_i64().map(|p| p as isize)
    }
    /// Se lee eso en algún sitio del panel.
    pub fn reads(&self, text: &str) -> bool {
        self.shows()["texts"].as_array().is_some_and(|all| all.iter().any(|t| t == text))
    }
    /// Lo que tiene marcado el teclado.
    pub fn on(&self) -> String {
        self.shows()["on"].as_str().unwrap_or_default().into()
    }
    /// El proceso que le pregunta a Windows.
    pub fn side(&self) -> Option<u32> {
        self.shows()["side"].as_u64().map(|p| p as u32)
    }
    /// Cuántos menús hay abiertos, uno dentro de otro.
    pub fn menus(&self) -> usize {
        self.state()["menu"].as_array().map_or(0, Vec::len)
    }

    /// Espera a que nada se mueva.
    pub fn still(&self) {
        until("todo quieto", || self.state()["moving"] == false);
    }
    /// Dónde están las cosas cuyo nombre empieza así.
    pub fn like(&self, name: &str) -> Vec<Rect> {
        let s = self.state();
        let all = s["buttons"].as_array().unwrap().iter();
        all.filter(|b| b["does"].as_str().is_some_and(|d| d.starts_with(name))).map(|b| rect(&b["rect"])).collect()
    }
    pub fn has(&self, d: Dial) -> bool {
        !self.like(&format!("Dial({d:?})")).is_empty()
    }
    /// Dónde está algo, cuando todo se ha parado.
    pub fn place(&self, d: Dial) -> Rect {
        until(&format!("hay {d:?}"), || self.has(d));
        self.still();
        self.like(&format!("Dial({d:?})"))[0]
    }
    /// Con el puntero encima de la lista, la rueda hasta que eso se vea.
    pub fn bring(&self, d: Dial, turns: f32) {
        for _ in 0..20 {
            if self.has(d) {
                return;
            }
            wheel(turns);
            wait(60);
            self.still();
        }
        self.place(d);
    }
    pub fn press(&self, d: Dial) {
        let (x, y) = self.place(d).center();
        click(x, y);
    }
    pub fn menu_of(&self, d: Dial) {
        let (x, y) = self.place(d).center();
        right_click(x, y);
    }
}

/// Un archivo de la carpeta en el que se haya escrito ese texto, de cualquiera de las dos formas de
/// guardarlo.
pub fn written(dir: &Path, text: &str) -> Option<PathBuf> {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let has = |all: &[u8], what: &[u8]| all.windows(what.len()).any(|w| w == what);
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.is_file());
    files.into_iter().find(|p| std::fs::read(p).is_ok_and(|all| has(&all, text.as_bytes()) || has(&all, &wide)))
}

/// Lo que hay a la vista, de delante atrás: al fallar algo, qué tapaba a qué.
pub fn on_screen() -> String {
    let line = |h: HWND| {
        let r = win::window_rect(h).filter(|r| r.w > 0 && r.h > 0 && visible(id(h)))?;
        let top = if win::style(h).1.contains(WS_EX_TOPMOST) { ", siempre encima" } else { "" };
        let hidden = if win::is_cloaked(h) { ", tapada por Windows" } else { "" };
        let at = format!("{}x{} en {}, {}", r.w, r.h, r.x, r.y);
        Some(format!("  {} «{}» {at}{top}{hidden}\n", win::class(h), win::title(h)))
    };
    win::top_level().into_iter().filter_map(line).collect()
}

pub fn until(what: &str, f: impl FnMut() -> bool) {
    until_ms(10_000, what, f);
}

pub fn until_ms(ms: u64, what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        if start.elapsed() > Duration::from_millis(ms) {
            let h = unsafe { GetForegroundWindow() };
            println!("al frente: {} {} «{}»\n{}", id(h), win::class(h), win::title(h), on_screen());
            capture("fallo");
            panic!("no se cumplió: {what}");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let data = GetWindowLongPtrW(h, GWLP_USERDATA);
        let (min_w, min_h, secret) = ((data & 0xFFFF) as i32, (data >> 16 & 0xFFFF) as i32, data >> 32 != 0);
        match m {
            WM_GETMINMAXINFO if min_w > 0 && !secret => {
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: min_w, y: min_h };
                return LRESULT(0);
            }
            // Un programa que impone su mínimo sin declararlo.
            WM_WINDOWPOSCHANGING if min_w > 0 && secret => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                (p.cx, p.cy) = (p.cx.max(min_w), p.cy.max(min_h));
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

#[derive(Clone, Copy)]
pub struct Shape {
    pub style: WINDOW_STYLE,
    pub color: u32,
    /// Tamaño mínimo que impone, y si lo oculta cuando Windows pregunta.
    pub min: (i32, i32),
    pub secret: bool,
    /// Lo que tarda en atender a Windows después de mostrarse, en milisegundos.
    pub busy: u64,
}

pub const NORMAL: Shape = Shape { style: WS_OVERLAPPEDWINDOW, color: 0xFFFFFF, min: (0, 0), secret: false, busy: 0 };

pub fn window(title: &str, popup: bool) -> isize {
    open(title, Shape { style: if popup { WS_POPUP } else { WS_OVERLAPPEDWINDOW }, ..NORMAL })
}

/// Ventana de prueba en su propio hilo, como si fuera otro programa.
pub fn open(title: &str, shape: Shape) -> isize {
    let (tx, rx) = channel();
    let title = win::wide(title);
    std::thread::spawn(move || unsafe {
        let class = win::wide(&format!("PruebaTessera{:06x}", shape.color));
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: PCWSTR(class.as_ptr()),
            hbrBackground: CreateSolidBrush(COLORREF(shape.color)),
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_APPWINDOW,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            shape.style,
            100,
            100,
            500,
            400,
            None,
            None,
            Some(win::instance()),
            None,
        )
        .unwrap();
        let data = shape.min.0 as isize | (shape.min.1 as isize) << 16 | (shape.secret as isize) << 32;
        SetWindowLongPtrW(h, GWLP_USERDATA, data);
        // Quien abre un programa acaba de pulsar algo.
        touch();
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        tx.send(id(h)).unwrap();
        wait(shape.busy);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
    rx.recv().unwrap()
}

/// Una ventana lisa y quieta de lado a lado: lo que se abra después tendrá eso detrás, y no la
/// consola. Con vidrio, cada parpadeo de su cursor cambia lo que se ve y obliga a Windows a
/// componer otra vez todo lo que tiene delante. La barra queda fuera: con algo a pantalla completa,
/// los programas de Tessera descansan.
pub fn backdrop() -> isize {
    let (h, r) = (open("Fondo", NORMAL), win::screens()[0].work);
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd(h), None, r.x, r.y, r.w, r.h, flags) }.unwrap();
    h
}

/// Lo que pone en algo de una ventana de Windows.
pub fn text_of(h: HWND) -> String {
    let mut text = [0u16; 500];
    let to = LPARAM(text.as_mut_ptr() as isize);
    let n = unsafe { SendMessageW(h, WM_GETTEXT, Some(WPARAM(text.len())), Some(to)) };
    String::from_utf16_lossy(&text[..n.0 as usize])
}

pub fn close(h: isize) {
    let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)) }.as_bool()
}

pub fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Mientras vive, esta prueba ocupa todos los núcleos.
pub struct Busy(Arc<AtomicBool>);

impl Busy {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let on = Arc::new(AtomicBool::new(true));
        for _ in 0..std::thread::available_parallelism().unwrap().get() {
            let on = on.clone();
            std::thread::spawn(move || {
                while on.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
        }
        Self(on)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

pub fn key(k: VIRTUAL_KEY, down: bool) {
    let flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() };
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    wait(30);
}

pub fn tap(k: VIRTUAL_KEY) {
    key(k, true);
    key(k, false);
}

pub fn write(text: &str) {
    for c in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let ki = KEYBDINPUT { wScan: c, dwFlags: flags, ..Default::default() };
            let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
            unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
        }
        wait(20);
    }
}

pub fn click(x: i32, y: i32) {
    click_with([MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP], x, y);
}

pub fn click_with(button: [MOUSE_EVENT_FLAGS; 2], x: i32, y: i32) {
    let _ = unsafe { SetCursorPos(x, y) };
    wait(60);
    for flags in button {
        press(flags);
        wait(40);
    }
}

/// Un botón del ratón, donde esté el puntero.
pub fn press(flags: MOUSE_EVENT_FLAGS) {
    let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
}

/// Lo último que se pulsa es para la prueba. Sin eso, Windows no la deja poner una ventana delante:
/// dependería de lo que hiciera la prueba anterior.
pub fn touch() {
    press(MOUSE_EVENT_FLAGS(0));
}

/// Le da a una ventana un aviso del ratón tal cual, sin mover el puntero. El sitio, en la pantalla.
pub fn tell(h: isize, msg: u32, at: (i32, i32)) {
    let mut p = POINT { x: at.0, y: at.1 };
    let _ = unsafe { ScreenToClient(hwnd(h), &mut p) };
    let at = LPARAM((p.y << 16 | p.x & 0xFFFF) as isize);
    let _ = unsafe { PostMessageW(Some(hwnd(h)), msg, WPARAM(0), at) };
}

/// Lleva el puntero a un sitio poco a poco, como una mano.
pub fn glide(to: (i32, i32)) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    for i in 1..=12 {
        let _ = unsafe { SetCursorPos(p.x + (to.0 - p.x) * i / 12, p.y + (to.1 - p.y) * i / 12) };
        wait(15);
    }
}

/// Arrastra algo con el botón pulsado, poco a poco.
pub fn drag(from: (i32, i32), to: (i32, i32)) {
    let _ = unsafe { SetCursorPos(from.0, from.1) };
    wait(60);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(40);
    glide(to);
    wait(40);
    press(MOUSEEVENTF_LEFTUP);
    wait(40);
}

pub fn right_click(x: i32, y: i32) {
    click_with([MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP], x, y);
}

/// El botón del ratón que va atrás, donde esté el puntero.
pub fn click_back() {
    for flags in [MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP] {
        let mi = MOUSEINPUT { dwFlags: flags, mouseData: XBUTTON1 as u32, ..Default::default() };
        let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
        wait(40);
    }
}

/// La rueda, hacia abajo. Con un respiro después, como la de verdad: si llegan varias muescas en el
/// mismo instante Windows las junta en un aviso, y a veces se le pierde una. Y si la siguiente llega justo
/// cuando el programa recoge la de antes, se la da dos veces: como el programa y esta espera despiertan con
/// el mismo reloj, la siguiente sale un poco después de él.
pub fn wheel(turns: f32) {
    let mi = MOUSEINPUT { dwFlags: MOUSEEVENTF_WHEEL, mouseData: (turns * -120.0) as i32 as u32, ..Default::default() };
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    wait(15);
    let woken = Instant::now();
    while woken.elapsed().as_millis() < 4 {
        std::hint::spin_loop();
    }
}

/// Un atajo: mantiene las primeras y pulsa la última.
pub fn chord(keys: &[VIRTUAL_KEY]) {
    keys.iter().for_each(|k| key(*k, true));
    keys.iter().rev().for_each(|k| key(*k, false));
}

pub fn front() -> isize {
    id(unsafe { GetForegroundWindow() })
}

/// Un rectángulo tal como viene en el estado.
pub fn rect(v: &Value) -> Rect {
    let n = |k: &str| v[k].as_i64().unwrap() as i32;
    Rect::new(n("x"), n("y"), n("w"), n("h"))
}

pub fn settled(t: &Tessera, h: isize) -> bool {
    let (Some(want), Some(have)) = (t.tile(h), win::visible_rect(hwnd(h))) else { return false };
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    near(want.x, have.x) && near(want.y, have.y) && near(want.w, have.w) && near(want.h, have.h)
}

/// Color de un punto de la pantalla.
pub fn pixel(x: i32, y: i32) -> u32 {
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        c
    }
}

/// La configuración de serie con un tema claro, de fondo `#F4F5F9`.
pub fn light_theme() -> String {
    let dark = "fondo = \"#11131AF2\", panel = \"#1A1D27CC\", texto = \"#E6E8EF\"";
    let light = "fondo = \"#F4F5F9F2\", panel = \"#FFFFFFCC\", texto = \"#1B1D26\"";
    assert_eq!(DEFAULT.matches(dark).count(), 1);
    DEFAULT.replace(dark, light)
}

/// Un punto de la pantalla se ve de un color. Al encoger, el compositor redondea un poco.
pub fn looks(at: (i32, i32), color: u32) -> bool {
    let part = |c: u32, i: u32| (c >> (8 * i) & 0xFF) as i32;
    let now = pixel(at.0, at.1);
    let same = (0..3).all(|i| (part(now, i) - part(color, i)).abs() <= 4);
    if !same {
        println!("en {at:?} se ve {now:06x} y no {color:06x}");
    }
    same
}

/// El color de varios puntos, de una sola mirada. Con vidrio, mirar cada uno cuesta un cuadro.
pub fn pixels(at: &[(i32, i32)]) -> Vec<u32> {
    let (info, px) = shot();
    let color = |&(x, y): &(i32, i32)| {
        let i = (((info.biHeight - 1 - y) * info.biWidth + x) * 4) as usize;
        px[i] as u32 | (px[i + 1] as u32) << 8 | (px[i + 2] as u32) << 16
    };
    at.iter().map(color).collect()
}

/// Deja en el registro una captura de pantalla reducida, para poder verla desde
/// la integración continua. Se toma al instante; la conversión viene después.
pub fn capture(name: &str) {
    let file = std::env::temp_dir().join(format!("tessera-{name}.bmp"));
    std::fs::write(&file, screen_bmp()).unwrap();
    let script = r#"Add-Type -A System.Drawing
        $i=[Drawing.Image]::FromFile($env:BMP); $m=New-Object IO.MemoryStream
        $i.Save($m,[Drawing.Imaging.ImageFormat]::Jpeg); 'JPG:'+$env:NOMBRE+':'+[Convert]::ToBase64String($m.ToArray())"#;
    let args = ["-NoProfile", "-Command", script];
    let _ = Command::new("powershell").args(args).env("BMP", &file).env("NOMBRE", name).status();
}

/// Cuánto resalta lo que se ve en un trozo de la pantalla, de 0 a 255: mucho si hay un texto
/// o un icono, poco si es un fondo liso o desenfocado.
pub fn contrast(r: Rect) -> u32 {
    let (info, px) = shot();
    let light = |x: i32, y: i32| {
        let at = (((info.biHeight - 1 - y) * info.biWidth + x) * 4) as usize;
        px[at..at + 3].iter().map(|c| *c as u32).sum::<u32>() / 3
    };
    let (mut low, mut high) = (255, 0);
    for (y, x) in (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (y, x))) {
        let now = light(x, y);
        (low, high) = (low.min(now), high.max(now));
    }
    high - low
}

/// Lo claro que es de media un trozo de la pantalla, de 0 a 255.
pub fn lightness(r: Rect) -> u32 {
    let (info, px) = shot();
    let light = |x: i32, y: i32| {
        let at = (((info.biHeight - 1 - y) * info.biWidth + x) * 4) as usize;
        px[at..at + 3].iter().map(|c| *c as u32).sum::<u32>() / 3
    };
    let sum: u32 =
        (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (x, y))).map(|(x, y)| light(x, y)).sum();
    sum / (r.w * r.h) as u32
}

/// El proceso que compone la pantalla. Lo que le cuesta un vidrio no sale en el gasto de
/// Tessera; sin tarjeta gráfica, lo paga entero el procesador.
pub fn compositor() -> u32 {
    let script = "Get-Process dwm | ? SessionId -eq (Get-Process -Id $PID).SessionId | % Id";
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

/// Lo que ha trabajado un proceso, en milisegundos de procesador. Sale de sus ciclos: el tiempo que
/// da `GetProcessTimes` va de 15,6 en 15,6 ms, y a quien solo despierta un instante le puede tocar
/// uno entero.
pub fn cpu_ms(pid: u32) -> f64 {
    try_cpu(pid).unwrap()
}

/// Lo mismo, o nada si ya no está o no se deja mirar.
pub fn try_cpu(pid: u32) -> Option<f64> {
    use windows::Win32::System::WindowsProgramming::*;
    /// Los que caben en un milisegundo.
    static RATE: LazyLock<f64> = LazyLock::new(|| {
        let own = || {
            let mut n = 0;
            unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n) }.unwrap();
            n
        };
        let one = |_| {
            let (start, from) = (Instant::now(), own());
            while start.elapsed() < Duration::from_millis(10) {}
            (own() - from) as f64 / start.elapsed().as_secs_f64() / 1000.0
        };
        // La mayor: si a mitad le quitan el procesador, sale de menos.
        (0..10).map(one).fold(0.0, f64::max)
    });
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut n = 0;
        let read = QueryProcessCycleTime(h, &mut n);
        let _ = CloseHandle(h);
        read.ok().map(|_| n as f64 / *RATE)
    }
}

/// Lo que ocupa un proceso y no comparte con otros, en MB.
pub fn memory(pid: u32) -> f64 {
    try_memory(pid).unwrap()
}

/// Lo mismo, o nada si ya no está o no se deja mirar.
pub fn try_memory(pid: u32) -> Option<f64> {
    use windows::Win32::System::ProcessStatus::*;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut m =
            PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let read = GetProcessMemoryInfo(h, &mut m as *mut _ as _, m.cb);
        let _ = CloseHandle(h);
        read.ok().map(|_| m.PrivateWorkingSetSize as f64 / 1_048_576.0)
    }
}

/// Lo que ha trabajado cada proceso, en milisegundos, y lo que ocupa, en MB.
pub fn everyone() -> BTreeMap<u32, (f64, f64)> {
    use windows::Win32::System::ProcessStatus::*;
    let (mut all, mut n) = (vec![0u32; 4096], 0);
    unsafe { EnumProcesses(all.as_mut_ptr(), size_of_val(&all[..]) as u32, &mut n) }.unwrap();
    all.truncate(n as usize / size_of::<u32>());
    all.into_iter().filter_map(|p| Some((p, (try_cpu(p)?, try_memory(p)?)))).collect()
}

/// Por ciento de un núcleo del programa y del compositor de Windows, y MB propios.
#[derive(Debug)]
pub struct Cost {
    pub own: f64,
    pub dwm: f64,
    pub ram: f64,
}

impl std::fmt::Display for Cost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.2} % de un núcleo y {:.1} MB; Windows al componerlo, {:.2} %", self.own, self.ram, self.dwm)
    }
}

/// Lo que gastan entre todos mientras se hace algo.
pub fn cost(pids: &[u32], during: impl FnOnce()) -> Cost {
    let dwm = compositor();
    let now = || (pids.iter().map(|p| cpu_ms(*p)).sum::<f64>(), cpu_ms(dwm));
    let (before, start) = (now(), Instant::now());
    during();
    let (after, tenths) = (now(), start.elapsed().as_secs_f64() * 10.0);
    let ram = pids.iter().map(|p| memory(*p)).sum();
    Cost { own: (after.0 - before.0) / tenths, dwm: (after.1 - before.1) / tenths, ram }
}

pub fn alive(pid: u32) -> bool {
    unsafe {
        OpenProcess(PROCESS_SYNCHRONIZE, false, pid).is_ok_and(|h| {
            let gone = WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
            let _ = CloseHandle(h);
            !gone
        })
    }
}

fn screen_bmp() -> Vec<u8> {
    let (info, px) = shot();
    let mut out = Vec::with_capacity(px.len() + 54);
    out.extend(b"BM");
    out.extend((px.len() as u32 + 54).to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(54u32.to_le_bytes());
    out.extend(unsafe { std::slice::from_raw_parts(&info as *const _ as *const u8, 40) });
    out.extend(px);
    out
}

/// Una foto de la pantalla, para ver luego qué ha cambiado.
pub fn snap() -> Vec<u8> {
    shot().1
}

/// Qué parte de ese trozo de la pantalla ha cambiado entre dos fotos, de 0 a 1.
pub fn changed(a: &[u8], b: &[u8], r: Rect) -> f32 {
    let full = win::screens()[0].full;
    let at = |x: i32, y: i32| (((full.h - 1 - y) * full.w + x) * 4) as usize;
    let differs = |i: usize| (0..3).any(|c| a[i + c].abs_diff(b[i + c]) > 6);
    let rows = |y: i32| (r.x..r.right()).filter(|x| differs(at(*x, y))).count();
    (r.y..r.bottom()).map(rows).sum::<usize>() as f32 / (r.w * r.h) as f32
}

/// Lo que se ve en la pantalla principal, por filas y desde la de abajo.
fn shot() -> (BITMAPINFOHEADER, Vec<u8>) {
    unsafe {
        let r = win::screens()[0].full;
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, r.w, r.h);
        let old = SelectObject(dc, bmp.into());
        BitBlt(dc, 0, 0, r.w, r.h, Some(screen), r.x, r.y, SRCCOPY).unwrap();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.w,
                biHeight: r.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (r.w * r.h * 4) as usize];
        SelectObject(dc, old);
        GetDIBits(dc, bmp, 0, r.h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (info.bmiHeader, px)
    }
}

/// Los equipos de la integración continua no tienen tarjeta gráfica: se le pide a
/// Windows que ponga los efectos de todas formas, para poder ver el vidrio.
/// Solo al mirar las capturas: con `--nocapture`.
pub fn force_effects() {
    if std::env::args().any(|a| a == "--nocapture") {
        effects("New-Item $k -Force -ErrorAction SilentlyContinue | Out-Null; Set-ItemProperty $k ForceEffectMode 2");
    }
}

/// Como viene Windows en un equipo sin tarjeta gráfica, sin efectos: los de otra prueba siguen puestos al acabar.
pub fn usual_effects() {
    effects("Remove-ItemProperty $k ForceEffectMode -ErrorAction SilentlyContinue");
}

fn effects(change: &str) {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let key = r"$k = 'HKLM:\SOFTWARE\Microsoft\Windows\Dwm'";
    let script = format!("{key}; {change}; Stop-Process -Name dwm -Force; Start-Sleep 4");
    let _ = Command::new("powershell").args(["-NoProfile", "-Command", &script]).status();
    wait(1000);
}
