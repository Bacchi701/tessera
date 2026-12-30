//! Programas externos: comandos de atajos y datos definidos en `[[source]]`.
//! Siempre se lanzan directamente, sin `cmd` ni PowerShell de por medio.

use std::cell::Cell;
use std::ffi::{OsStr, c_void};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::bridge;
use tessera_core::catalog::{Group, is_steam_game};
use tessera_core::config::{Program, Tools};
use tessera_core::files::discreet;
use tessera_core::route;
use tessera_core::visit::{self, PICK};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE, SetStdHandle};
use windows::Win32::System::Threading::{GetProcessId, OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, s, w};

use crate::win::{self, wide};
use crate::{copies, frame, log, openers, replace};

/// Clase de la ventana desde la que se abren los programas: Tessera no la toma por uno.
pub const OWNER: &str = "TesseraAbrir";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: u64 = 4096;
/// Lo que se espera a que un programa enseñe su ventana.
const SHOWN: Duration = Duration::from_secs(3);
/// Lo que se le da a uno de Tessera antes de abrir el de Windows.
const OPENING: Duration = Duration::from_secs(5);

fn command(argv: &[String]) -> Command {
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]).stdin(Stdio::null()).stderr(Stdio::null());
    if let Some(home) = std::env::var_os("USERPROFILE") {
        c.current_dir(home);
    }
    c
}

pub fn launch(argv: &[String]) -> Result<(), String> {
    command(argv).stdout(Stdio::null()).spawn().map(drop).map_err(|e| format!("no se pudo abrir {}: {e}", argv[0]))
}

/// Herramienta de Windows, por su ruta completa y sin que asome una consola.
pub fn system_tool(name: &str, args: &[&str]) -> Result<(), String> {
    system(name, args).spawn().map(drop).map_err(|e| format!("no se pudo ejecutar {name}: {e}"))
}

/// Igual, pero espera a que termine y comprueba que salió bien.
pub fn system_wait(name: &str, args: &[&str]) -> Result<(), String> {
    match system(name, args).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name} terminó con {s}")),
        Err(e) => Err(format!("no se pudo ejecutar {name}: {e}")),
    }
}

fn system(name: &str, args: &[&str]) -> Command {
    let path = win::windows_dir().join("System32").join(name);
    let mut c = Command::new(path);
    c.args(args).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Detrás de esta orden van unos archivos, para [`open_files`].
pub const FILES: &str = "--abrir-archivos";

/// Cómo se abre algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Con la aplicación asociada, como un doble clic.
    Normal,
    /// Con permisos de administrador, si el usuario los concede.
    Admin,
    /// Su carpeta, con él elegido.
    Folder,
}

impl How {
    const ORDERS: [(How, &str); 3] =
        [(How::Normal, "--abrir"), (How::Admin, "--abrir-admin"), (How::Folder, "--mostrar")];

    pub fn parse(order: &str) -> Option<How> {
        Self::ORDERS.into_iter().find(|(_, o)| *o == order).map(|(how, _)| how)
    }
    fn order(self) -> &'static str {
        Self::ORDERS.into_iter().find(|(how, _)| *how == self).map_or("", |(_, o)| o)
    }
}

pub fn open(target: &str) -> Result<(), String> {
    open_as(How::Normal, target)
}

/// Abre algo. Lo hace otro proceso que termina
/// enseguida: para abrir algo Windows carga unas cuarenta bibliotecas, a veces de otros
/// programas, y puede tardar medio segundo. Aquí se quedarían en la memoria y pararían
/// el dibujo.
pub fn open_as(how: How, target: &str) -> Result<(), String> {
    itself([how.order(), target]).map_err(|e| format!("no se pudo abrir {}: {e}", discreet(target)))
}

/// Lo mismo con unos archivos, como un doble clic en el explorador de Windows: [`open_files`].
pub fn open_all(files: &[String]) -> std::io::Result<()> {
    itself(std::iter::once(FILES).chain(files.iter().map(String::as_str)))
}

fn itself<'a>(args: impl IntoIterator<Item = &'a str>) -> std::io::Result<()> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(args).creation_flags(CREATE_NO_WINDOW);
    if let Some(home) = std::env::var_os("USERPROFILE") {
        c.current_dir(home);
    }
    let child = c.spawn()?;
    // Quien recibió el clic es Tessera, y así lo que se abra puede ponerse delante.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

/// Se llama a sí mismo para algo que Windows hace cargando decenas de bibliotecas: así se van con ese
/// proceso, y lo que enseñe no para la ventana. `input` es lo que no puede ir en la orden, que la ve
/// cualquiera. Espera a que termine: con qué código, y lo que ha escrito.
pub fn errand(args: &[&OsStr], input: &[u8]) -> (Option<i32>, Vec<u8>) {
    let run = || {
        let mut child = begin(args, if input.is_empty() { Stdio::null() } else { Stdio::piped() })?;
        // Desde otro hilo: el que no lo lea todo antes de contestar no se queda esperando, ni este a él.
        std::thread::scope(|s| {
            if let Some(mut to) = child.stdin.take() {
                s.spawn(move || to.write_all(input));
            }
            child.wait_with_output()
        })
    };
    match run() {
        Ok(o) => (o.status.code(), o.stdout),
        Err(e) => {
            log::line(&format!("encargo: {e}"));
            (None, vec![])
        }
    }
}

/// Lo mismo, pero solo hasta que contesta: lo que le quede por hacer lo acaba él solo. `tell` le dice lo que
/// no puede ir en la orden.
pub fn question(args: &[&OsStr], tell: impl FnOnce(&mut ChildStdin) -> std::io::Result<()> + Send) -> Vec<u8> {
    let run = || {
        let mut child = begin(args, Stdio::piped())?;
        let (to, from, mut said) = (child.stdin.take(), child.stdout.take(), vec![]);
        std::thread::scope(|s| {
            s.spawn(move || to.map(|mut to| tell(&mut to)));
            from.map_or(Ok(0), |mut from| from.read_to_end(&mut said))
        })?;
        Ok::<_, std::io::Error>(said)
    };
    run().unwrap_or_else(|e| {
        log::line(&format!("encargo: {e}"));
        vec![]
    })
}

/// Quien hace un encargo ya ha contestado, y quien se lo pidió deja de esperar.
pub fn answered() {
    let _ = std::io::stdout().flush();
    // SAFETY: por ahí ya no va a decir nada más: se cierra lo que se quita.
    unsafe {
        if let Ok(own) = GetStdHandle(STD_OUTPUT_HANDLE) {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, HANDLE::default());
            let _ = CloseHandle(own);
        }
    }
}

fn begin(args: &[&OsStr], input: Stdio) -> std::io::Result<Child> {
    let mut c = Command::new(std::env::current_exe()?);
    let c = c.args(args).creation_flags(CREATE_NO_WINDOW);
    let child = c.stdin(input).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    // Quien recibió el clic es este, y así lo que salga puede ponerse delante.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(child)
}

/// Un programa de Tessera que ocupa el lugar de uno de Windows.
pub struct Own {
    /// Cómo se le nombra al pedirlo desde fuera.
    pub key: &'static str,
    exe: &'static str,
    /// En español y en inglés.
    pub name: (&'static str, &'static str),
    /// Los de Windows, dentro de su carpeta. El primero es el que se abre si no sale el de Tessera.
    windows: &'static [&'static str],
    /// Solo esos archivos: hay programas de otros que se llaman igual.
    pub exact: bool,
    /// Cómo está el de Windows en la lista de programas, si es de la Tienda.
    pub listed: Option<&'static str>,
    /// El que está en la lista donde no hay Tienda, como en Windows Server.
    older: Option<&'static str>,
    /// Lleva pestañas: abrirlo otra vez lleva a la ventana que haya, si no se pide otra con [`copies::NEW`].
    pub tabs: bool,
    /// Desde dónde sigue saliendo el de Windows cuando lo reemplaza.
    pub keeps: &'static str,
    /// Su nombre en `[tools]`, y si está encendido.
    pub setting: &'static str,
    pub enabled: fn(&Tools) -> bool,
}

pub const TASKS: Own = Own {
    key: "taskmgr",
    exe: "tessera-tareas.exe",
    name: ("Administrador de tareas", "Task Manager"),
    windows: &[r"System32\Taskmgr.exe"],
    exact: false,
    listed: None,
    older: None,
    tabs: false,
    keeps: "Con Ctrl+Alt+Supr y con F12 sigue saliendo el de Windows.",
    setting: "task_manager",
    enabled: |t| t.task_manager,
};

/// El de Windows solo abre la aplicación de la Tienda, y hay otros `calc.exe`.
pub const CALCULATOR: Own = Own {
    key: "calc",
    exe: "tessera-calculadora.exe",
    name: ("Calculadora", "Calculator"),
    windows: &[r"System32\calc.exe", r"SysWOW64\calc.exe"],
    exact: true,
    listed: Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
    older: Some(r"System32\win32calc.exe"),
    tabs: false,
    keeps: "En el menú Inicio de Windows sigue saliendo la de Windows; en el de Tessera, no.",
    setting: "calculator",
    enabled: |t| t.calculator,
};

/// Solo ocupa su lugar en Tessera. En el del registro hay ya algo del propio Windows, que lleva al de la
/// Tienda, y con cuál se abren los textos se elige en su Configuración ([`openers`]).
pub const NOTES: Own = Own {
    key: "notepad",
    exe: "tessera-notas.exe",
    name: ("Bloc de notas", "Notepad"),
    windows: &[r"System32\notepad.exe", "notepad.exe", r"SysWOW64\notepad.exe"],
    exact: true,
    listed: Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
    older: None,
    tabs: true,
    keeps: "",
    setting: "notepad",
    enabled: |t| t.notepad,
};

/// `explorer.exe` es también el escritorio de Windows y su barra: en su lugar no se pone nada. Lo que cambia
/// es con qué se abren las carpetas ([`crate::folders`]).
pub const EXPLORER: Own = Own {
    key: "folder",
    exe: "tessera-explorador.exe",
    name: ("Explorador de archivos", "File Explorer"),
    windows: &["explorer.exe"],
    exact: true,
    listed: Some("Microsoft.Windows.Explorer"),
    older: None,
    tabs: true,
    keeps: "La Papelera, «Este equipo», los comprimidos y los móviles se siguen abriendo con el de Windows.",
    setting: "explorer",
    enabled: |t| t.explorer,
};

/// Los que ocupan su lugar en todo Windows, con el puente.
pub static OWN: [Own; 2] = [TASKS, CALCULATOR];
/// Los que lo ocupan en Tessera.
pub static HERE: [Own; 4] = [TASKS, CALCULATOR, NOTES, EXPLORER];

impl Own {
    pub fn by_key(key: &str) -> Option<&'static Own> {
        OWN.iter().find(|o| o.key == key)
    }

    /// El que ocupa el lugar de ese programa de Windows, por su ruta o por su dirección en la lista
    /// de programas.
    pub fn instead_of(target: &str) -> Option<&'static Own> {
        HERE.iter().find(|o| o.is_original(target.strip_prefix(LISTED).unwrap_or_default(), target))
    }

    /// Si el de Windows es ese, por su identificador en la lista de programas o por su ruta.
    pub fn is_original(&self, id: &str, path: &str) -> bool {
        let mut all = self.windows.iter().chain(&self.older).map(|p| in_windows(p));
        self.listed.is_some_and(|l| l.eq_ignore_ascii_case(id)) || all.any(|p| p.eq_ignore_ascii_case(path))
    }

    /// El que es este ejecutable.
    pub fn of(path: &str) -> Option<&'static Own> {
        let dir = own_dir()?;
        HERE.iter().find(|o| dir.join(o.exe).display().to_string().eq_ignore_ascii_case(path))
    }

    /// Dónde está, si está junto a `tessera.exe`.
    pub fn path(&self) -> Option<PathBuf> {
        Some(own_dir()?.join(self.exe)).filter(|p| p.is_file())
    }

    /// Los de Windows a los que reemplaza.
    pub fn originals(&self) -> Vec<String> {
        self.windows.iter().map(|p| in_windows(p)).collect()
    }

    /// El de Windows.
    pub fn original(&self) -> String {
        self.originals().swap_remove(0)
    }
}

fn in_windows(path: &str) -> String {
    win::windows_dir().join(path).display().to_string()
}

fn own_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// Un programa de Tessera que no ocupa el lugar de ninguno: sale en el inicio con los demás.
pub struct Extra {
    /// Con lo que se guarda. Su ruta no sirve: cambia si se mueve la carpeta de Tessera.
    pub id: &'static str,
    exe: &'static str,
    /// En español y en inglés.
    pub name: (&'static str, &'static str),
    pub group: Group,
}

pub const DISK: Extra = Extra {
    id: "tessera:disco",
    exe: "tessera-disco.exe",
    name: ("Mapa del disco", "Disk map"),
    group: Group::Utilities,
};

const PHOTOS: Extra = Extra {
    id: "tessera:fotos",
    exe: "tessera-fotos.exe",
    // Como sale en la lista de Windows para abrir una foto.
    name: openers::PHOTOS.name,
    group: Group::Media,
};

/// La Calculadora y el Bloc de notas, cuando Windows no tiene el suyo.
const SPARE: [Extra; 2] = [
    Extra { id: "tessera:calculadora", exe: CALCULATOR.exe, name: CALCULATOR.name, group: Group::Utilities },
    Extra { id: "tessera:notas", exe: NOTES.exe, name: NOTES.name, group: Group::Utilities },
];

pub const EXTRA: [Extra; 4] = {
    let [calculator, notes] = SPARE;
    [DISK, PHOTOS, calculator, notes]
};

impl Extra {
    /// Dónde está, si está junto a `tessera.exe`.
    pub fn path(&self) -> Option<PathBuf> {
        Some(own_dir()?.join(self.exe)).filter(|p| p.is_file())
    }
    pub fn by_id(id: &str) -> Option<Extra> {
        EXTRA.into_iter().find(|e| e.id.eq_ignore_ascii_case(id))
    }
    /// El que es este ejecutable.
    pub fn of(path: &str) -> Option<Extra> {
        let dir = own_dir()?;
        EXTRA.into_iter().find(|e| dir.join(e.exe).display().to_string().eq_ignore_ascii_case(path))
    }
}

/// Abre uno de los de Tessera, desde un hilo corto para no parar a nadie. Si no se puede,
/// se cierra con un error o no enseña nada, se hace `instead`: abrir el de Windows.
pub fn open_own(exe: PathBuf, args: Vec<String>, instead: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let body = move || {
        let mut c = Command::new(&exe);
        c.args(args);
        if let Some(home) = std::env::var_os("USERPROFILE") {
            c.current_dir(home);
        }
        // Lo que diga por la consola no es de nadie.
        let quiet = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        let start = Instant::now();
        let failed = match quiet.spawn() {
            Ok(mut child) => {
                let _ = unsafe { AllowSetForegroundWindow(child.id()) };
                loop {
                    let ended = child.try_wait().ok().flatten();
                    let shown = ended.is_none() && win::top_level().into_iter().any(|h| win::pid(h) == child.id());
                    match verdict(ended.map(|s| s.success()), shown, start.elapsed()) {
                        Some(true) => break None,
                        Some(false) => {
                            // Si apareciera ahora habría dos.
                            let _ = child.kill();
                            break Some(ended.map_or_else(|| "no enseña nada".into(), |s| s.to_string()));
                        }
                        None => std::thread::sleep(Duration::from_millis(50)),
                    }
                }
            }
            Err(e) => Some(e.to_string()),
        };
        if let Some(why) = failed {
            log::line(&format!("{} no se pudo abrir ({why}): va el de Windows", exe.display()));
            if let Err(e) = instead() {
                log::line(&e);
            }
        }
    };
    let _ = std::thread::Builder::new().name("propio".into()).stack_size(128 * 1024).spawn(body);
}

/// Si ya se sabe cómo acabó lo de abrirlo: `Some(false)`, hay que abrir el de Windows.
fn verdict(ended: Option<bool>, shown: bool, waited: Duration) -> Option<bool> {
    // Terminar bien es que lo atendió la copia que ya estaba abierta.
    ended.or(shown.then_some(true)).or((waited >= OPENING).then_some(false))
}

/// Abre el de Windows de verdad, aunque se haya puesto otro en su lugar.
pub fn open_windows(path: &str) -> Result<(), String> {
    let Some((own, bridge)) = replace::bridge_for(path) else { return open(path) };
    let child = Command::new(&bridge).args([bridge::ORDER, own.key, path, bridge::ORIGINAL]).spawn();
    let child = child.map_err(|e| format!("no se pudo abrir {path}: {e}"))?;
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

/// Enseña algo en el explorador de Windows: una carpeta, o lo que él sepa abrir y no tenga ruta.
pub fn explorer(what: &str) -> Command {
    let mut c = Command::new(win::windows_dir().join("explorer.exe"));
    // Lee las órdenes a su manera: sin comillas, una coma le parte la ruta.
    c.raw_arg(format!("\"{what}\""));
    c
}

/// Lo mismo en el de Tessera, si le toca a él: una carpeta, o la de algo que se quiere ver elegido.
fn in_tessera(how: How, target: &str, tools: &Tools) -> Option<Command> {
    let exe = EXPLORER.path().filter(|_| (EXPLORER.enabled)(tools))?;
    let path = copies::long(PathBuf::from(target)).to_string_lossy().into_owned();
    let (args, folder) = match how {
        How::Folder if route::is_whole(&path) => (vec![PICK.into(), path.clone()], route::parent(&path)?),
        How::Normal if route::is_whole(&path) && Path::new(&path).is_dir() => (vec![path.clone()], path.as_str()),
        _ => return None,
    };
    if visit::is_special(folder, &win::windows_dir().to_string_lossy()) {
        return None;
    }
    let mut c = Command::new(exe);
    c.args(args);
    Some(c)
}

/// Trabajo de ese proceso. Si algo falla, Windows enseña por qué.
pub fn open_here(how: How, target: &str) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
    let owner = owner()?;
    if let Some(mut c) = in_tessera(how, target, &frame::settings().tools) {
        match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                hand_over(owner, child.id());
                if child.try_wait().ok().flatten().is_none_or(|s| s.success()) {
                    return Ok(());
                }
                log::line("el explorador de Tessera no se pudo abrir: va el de Windows");
            }
            Err(e) => log::line(&format!("el explorador de Tessera no se pudo abrir ({e}): va el de Windows")),
        }
    }
    let verb = match how {
        How::Folder => {
            let file = win::wide(target);
            let shown = unsafe {
                let item = ILCreateFromPathW(PCWSTR(file.as_ptr()));
                let shown = SHOpenFolderAndSelectItems(item, None, 0);
                ILFree(Some(item));
                shown
            };
            hand_over(owner, 0);
            return shown;
        }
        How::Admin => w!("runas"),
        How::Normal => w!("open"),
    };
    hand_over(owner, execute(owner, verb, target, None)?);
    Ok(())
}

/// Abre unos archivos, cada uno con su programa y desde su carpeta. Trabajo de ese proceso. Si alguno falla,
/// Windows enseña por qué y se sigue con los demás.
pub fn open_files(files: &[String]) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
    let owner = owner()?;
    let mut last = 0;
    for file in files {
        // Un acceso directo dice él mismo desde qué carpeta.
        let from = route::parent(file).filter(|_| route::ext(route::name(file)) != "lnk");
        match execute(owner, PCWSTR::null(), file, from) {
            Ok(program) => last = program,
            // La persona ha dicho que no.
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => {}
            Err(e) => log::line(&format!("no se pudo abrir un archivo: {}", e.message())),
        }
    }
    hand_over(owner, last);
    Ok(())
}

/// Abre un archivo desde su carpeta como si fuera de otro tipo, que se dice como en el registro de Windows. Si no se
/// puede, no enseña nada.
pub fn open_with(owner: HWND, class: &str, file: &str) -> windows::core::Result<()> {
    let class = win::wide(class);
    let how = SHELLEXECUTEINFOW {
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_FLAG_NO_UI,
        hwnd: owner,
        lpClass: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    run(how, file, route::parent(file)).map(|_| ())
}

/// Abre algo con ese verbo o, si no se dice ninguno, con el que tenga. Devuelve el proceso que ha empezado, si
/// ha empezado alguno.
fn execute(owner: HWND, verb: PCWSTR, target: &str, from: Option<&str>) -> windows::core::Result<u32> {
    run(SHELLEXECUTEINFOW { hwnd: owner, lpVerb: verb, ..Default::default() }, target, from)
}

fn run(how: SHELLEXECUTEINFOW, target: &str, from: Option<&str>) -> windows::core::Result<u32> {
    let (file, from) = (win::wide(target), from.map(win::wide));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: how.fMask | SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: from.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..how
    };
    unsafe {
        ShellExecuteExW(&mut info)?;
        Ok(GetProcessId(info.hProcess))
    }
}

/// Ventana sin tamaño desde la que se abren los programas. Windows solo enseña delante
/// su confirmación de administrador si se pide desde una ventana activa; si no, la deja
/// parpadeando en su barra de tareas, que Tessera esconde.
pub fn owner() -> windows::core::Result<HWND> {
    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
    unsafe {
        let name = win::wide(OWNER);
        let name = PCWSTR(name.as_ptr());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&class);
        // En el centro de lo que se está usando, para que los avisos salgan ahí.
        let (x, y) = win::window_rect(GetForegroundWindow()).unwrap_or_default().center();
        let style = WS_POPUP | WS_VISIBLE;
        let me = Some(win::instance());
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, name, w!("Tessera"), style, x, y, 0, 0, None, None, me, None)?;
        win::to_front(h);
        Ok(h)
    }
}

/// Atiende un momento las ventanas de este hilo, para uno de esos procesos que esperan a que Windows acabe. Devuelve
/// si se ha pulsado alguna tecla.
pub fn attend(ms: u32) -> bool {
    let mut typed = false;
    unsafe {
        MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            typed |= m.message == WM_KEYDOWN && m.lParam.0 & (1 << 30) == 0;
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    typed
}

thread_local! {
    /// Se ha puesto delante una ventana de este proceso que no es la de [`owner`].
    static CAME: Cell<bool> = const { Cell::new(false) };
}

/// Se apunta las que se pongan delante. Mirando de vez en cuando con [`is_open`] se escapa la que se cierra nada más
/// salir.
pub fn notice() {
    unsafe extern "system" fn came(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
        CAME.set(CAME.get() || win::class(h) != OWNER);
    }
    let (e, own) = (EVENT_SYSTEM_FOREGROUND, std::process::id());
    let _ = unsafe { SetWinEventHook(e, e, None, Some(came), own, 0, WINEVENT_OUTOFCONTEXT) };
}

/// Ha habido alguna desde la última vez.
pub fn has_come() -> bool {
    CAME.take()
}

/// Este proceso enseña una ventana con su barra de título: un asistente, o algo que pregunta.
pub fn is_open() -> bool {
    let me = std::process::id();
    let shown = |h| unsafe { IsWindowVisible(h) }.as_bool() && win::style(h).0.contains(WS_CAPTION);
    win::top_level().into_iter().any(|h| win::pid(h) == me && shown(h))
}

/// Sigue delante hasta que lo abierto enseñe su ventana y se lo cede. Si terminara antes,
/// Windows activaría lo que hubiera debajo y lo nuevo podría salir sin el teclado.
fn hand_over(owner: HWND, program: u32) {
    let start = Instant::now();
    unsafe {
        while GetForegroundWindow() == owner && start.elapsed() < SHOWN {
            // Cualquier tecla que se suelte retira el permiso: se renueva cada vez.
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let own = |h: &HWND| program != 0 && win::pid(*h) == program && win::in_taskbar(*h, false);
            if let Some(h) = win::top_level().into_iter().find(own) {
                win::to_front(h);
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                // Se sigue escribiendo: que vaya a donde iba.
                if m.message == WM_KEYDOWN && m.lParam.0 & (1 << 30) == 0 {
                    return;
                }
                DispatchMessageW(&m);
            }
            MsgWaitForMultipleObjectsEx(None, 15, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

/// Termina un proceso sin preguntarle, como el Administrador de tareas.
pub fn kill(pid: u32) -> Result<(), String> {
    let done = unsafe {
        OpenProcess(PROCESS_TERMINATE, false, pid).and_then(|p| {
            let done = TerminateProcess(p, 1);
            let _ = CloseHandle(p);
            done
        })
    };
    done.map_err(|e| format!("no se pudo finalizar la tarea: {}", e.message()))
}

/// Por dónde empieza la dirección de un programa de la lista de instalados.
pub const LISTED: &str = r"shell:AppsFolder\";

/// Con qué se abre un programa de la lista de instalados.
pub fn address(id: &str) -> String {
    match Extra::by_id(id).and_then(|e| e.path()) {
        Some(path) => path.display().to_string(),
        None if is_steam_game(id) => id.into(),
        None => format!("{LISTED}{id}"),
    }
}

/// El nombre de un ejecutable sin su carpeta.
pub fn plain(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    file.strip_suffix(".exe").unwrap_or(file).into()
}

/// La descripción que lleva dentro un ejecutable.
pub fn description(path: &str) -> Option<String> {
    inside(path, "FileDescription")
}

/// Quién lo hace.
pub fn maker(path: &str) -> Option<String> {
    inside(path, "CompanyName")
}

/// Uno de los textos que lleva dentro un ejecutable. Lo que los lee no se carga hasta que hace falta.
fn inside(path: &str, what: &str) -> Option<String> {
    type Size = unsafe extern "system" fn(PCWSTR, *mut u32) -> u32;
    type Read = unsafe extern "system" fn(PCWSTR, u32, u32, *mut c_void) -> BOOL;
    let file = wide(path);
    let file = PCWSTR(file.as_ptr());
    unsafe {
        let measure: Size = win::optional(w!("version.dll"), s!("GetFileVersionInfoSizeW"))?;
        let read: Read = win::optional(w!("version.dll"), s!("GetFileVersionInfoW"))?;
        let size = measure(file, std::ptr::null_mut());
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut data = vec![0u64; (size as usize).div_ceil(8)];
        read(file, 0, size, data.as_mut_ptr() as _).ok().ok()?;
        text_of(&data, what)
    }
}

/// El tamaño de cada cosa lo dice el propio ejecutable: no se lee nada de fuera de `data`.
fn text_of(data: &[u64], what: &str) -> Option<String> {
    type Ask = unsafe extern "system" fn(*const c_void, PCWSTR, *mut *mut c_void, *mut u32) -> BOOL;
    let value: Ask = unsafe { win::optional(w!("version.dll"), s!("VerQueryValueW")) }?;
    let all: &[u16] = unsafe { data.align_to() }.1;
    let ask = |what: &str| {
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        let what = wide(what);
        let ok = unsafe { value(data.as_ptr() as _, PCWSTR(what.as_ptr()), &mut at, &mut len) };
        let from = (at as usize).checked_sub(data.as_ptr() as usize).filter(|_| ok.as_bool())?;
        let there = all.get(from / 2..)?;
        Some(&there[..there.len().min(len as usize)])
    };
    let [language, page] = *ask(r"\VarFileInfo\Translation")?.first_chunk()?;
    let text = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{what}"))?;
    let text = String::from_utf16_lossy(text.split(|c| *c == 0).next()?);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Ejecuta en segundo plano y entrega la primera línea de la salida. `running`
/// se suelta cuando no queda ningún hilo esperando al programa.
pub fn collect(p: &Program, running: Arc<()>, done: impl FnOnce(String) + Send + 'static) {
    let argv = p.command.clone();
    let body = move || done(output(&argv, running).unwrap_or_default());
    let _ = std::thread::Builder::new().name("fuente".into()).stack_size(128 * 1024).spawn(body);
}

fn output(argv: &[String], running: Arc<()>) -> Option<String> {
    let mut child = command(argv).creation_flags(CREATE_NO_WINDOW).stdout(Stdio::piped()).spawn().ok()?;
    let out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        // Si el programa dejó un proceso hijo con la salida abierta, este hilo
        // sigue bloqueado aunque el programa ya se haya cerrado.
        let _running = running;
        let mut buf = Vec::new();
        let _ = out.take(MAX_OUTPUT).read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    while !reader.is_finished() && start.elapsed() < TIMEOUT {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Terminó, se pasó de tiempo o escribió de más: en todos los casos se cierra.
    let _ = child.kill();
    let _ = child.wait();
    if !reader.is_finished() {
        return None;
    }
    let buf = reader.join().ok()?;
    String::from_utf8_lossy(&buf).lines().next().map(|l| l.trim().chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuando_se_da_por_abierto() {
        let at = Duration::from_secs;
        assert_eq!(verdict(Some(true), false, at(0)), Some(true)); // otra copia lo atendió
        assert_eq!(verdict(Some(false), false, at(0)), Some(false));
        assert_eq!(verdict(None, true, at(1)), Some(true));
        assert_eq!([verdict(None, false, at(4)), verdict(None, false, at(5))], [None, Some(false)]);
    }

    /// Un trozo de lo que lleva un ejecutable de su versión, con el tamaño que dice tener lo suyo y si son letras.
    fn block(name: &str, size: u16, letters: bool, own: &[u16], inside: &[Vec<u16>]) -> Vec<u16> {
        let mut all = vec![0, size, letters.into()];
        all.extend(name.encode_utf16().chain([0]));
        for part in [own].into_iter().chain(inside.iter().map(Vec::as_slice)) {
            all.resize(all.len().next_multiple_of(2), 0);
            all.extend(part);
        }
        all[0] = all.len() as u16 * 2;
        all
    }

    #[test]
    fn la_descripcion_de_un_programa() {
        let of = |size: u16| {
            let text: Vec<u16> = "El de música".encode_utf16().collect();
            let group = |name, inside| block(name, 0, true, &[], &[inside]);
            let texts = group("StringFileInfo", group("0c0a04b0", block("FileDescription", size, true, &text, &[])));
            let languages = group("VarFileInfo", block("Translation", 4, false, &[0xc0a, 0x4b0], &[]));
            let mut all = block("VS_VERSION_INFO", 0, false, &[], &[languages, texts]);
            // Acaba con el texto. Detrás, en la memoria, hay otra cosa.
            let end = all.len();
            all.extend("Lo de otro, que no es suyo".encode_utf16().chain([0; 4]));
            let (words, _) = all.as_chunks::<4>();
            let words: Vec<u64> = words.iter().map(|w| unsafe { std::mem::transmute(*w) }).collect();
            assert_eq!(end % 4, 0);
            text_of(&words[..end / 4], "FileDescription")
        };
        assert_eq!(of(12).as_deref(), Some("El de música"));
        assert_eq!(of(2).as_deref(), Some("El"));
        assert_eq!(of(0), None);
        // El tamaño lo dice el propio ejecutable, y Windows da por bueno hasta el doble de lo que hay.
        assert_eq!(of(24).as_deref(), Some("El de música"));
    }

    /// Es el otro proceso de la prueba siguiente: dice cuánto le ha llegado y con qué acaba.
    #[test]
    #[ignore = "la llama otra prueba"]
    fn quien_hace_un_encargo() {
        let mut all = vec![];
        std::io::stdin().read_to_end(&mut all).unwrap();
        println!("[{} {:?}]", all.len(), all.last());
    }

    #[test]
    fn a_quien_hace_un_encargo_le_llega_todo() {
        let run = |input: &[u8]| {
            let args = ["--ignored", "--exact", "--nocapture", "programs::tests::quien_hace_un_encargo"];
            let (code, out) = errand(&args.map(OsStr::new), input);
            assert_eq!(code, Some(0));
            String::from_utf8_lossy(&out).into_owned()
        };
        let long = "ñandú\r\n".repeat(200_000);
        let out = run(long.as_bytes());
        assert!(out.contains(&format!("[{} Some(10)]", long.len())), "{out}");
        assert!(run(&[]).contains("[0 None]"));
        // El que acaba sin querer saber nada no deja esperando, por mucho que diga.
        assert_eq!(errand(&[OsStr::new("--list")], long.as_bytes()).0, Some(0));
    }

    /// No es una prueba: contesta con lo que le digan y luego sigue con lo suyo un buen rato.
    #[test]
    #[ignore]
    fn quien_contesta_y_sigue() {
        let mut all = vec![];
        std::io::stdin().read_to_end(&mut all).unwrap();
        println!("[{} {:?}]", all.len(), all.last());
        answered();
        std::thread::sleep(Duration::from_secs(5));
    }

    #[test]
    fn a_quien_pregunta_le_basta_la_respuesta() {
        let start = Instant::now();
        let args = ["--ignored", "--exact", "--nocapture", "programs::tests::quien_contesta_y_sigue"];
        let long = "ñandú\r\n".repeat(200_000);
        let out = question(&args.map(OsStr::new), |to| to.write_all(long.as_bytes()));
        assert!(String::from_utf8_lossy(&out).contains(&format!("[{} Some(10)]", long.len())));
        assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
        // Tampoco se queda esperando a quien no escucha.
        let deaf = question(&[OsStr::new("--list")], |to| to.write_all(long.as_bytes()));
        assert!(!deaf.is_empty());
    }

    #[test]
    fn a_quien_reemplaza_cada_uno() {
        let of = |target: &str| Own::instead_of(target).map(|o| o.key);
        let windows = |p: &str| win::windows_dir().join(p).display().to_string();
        assert_eq!(of(&windows(r"system32\TASKMGR.EXE")), Some("taskmgr"));
        assert_eq!([of(&windows(r"System32\calc.exe")), of(&windows(r"syswow64\Calc.exe"))], [Some("calc"); 2]);
        assert_eq!(of(r"shell:AppsFolder\microsoft.windowscalculator_8wekyb3d8bbwe!app"), Some("calc"));
        assert_eq!(of(&windows(r"System32\win32calc.exe")), Some("calc"));
        assert_eq!([of(&windows(r"system32\notepad.exe")), of(&windows("Notepad.exe"))], [Some("notepad"); 2]);
        assert_eq!(of(r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"), Some("notepad"));
        let write = windows(r"System32\write.exe");
        for other in [write.as_str(), r"D:\otro\taskmgr.exe", r"D:\otro\calc.exe", "calc.exe", LISTED, ""] {
            assert_eq!(of(other), None, "{other}");
        }
        assert_eq!(CALCULATOR.original(), windows(r"System32\calc.exe"));
        let off = Tools { task_manager: false, ..Default::default() };
        assert_eq!(HERE.each_ref().map(|o| (o.enabled)(&off)), [false, true, true, true]);
        // El puente no sabe nada del bloc de notas: Windows ya tiene algo puesto en su sitio.
        assert_eq!(OWN.each_ref().map(|o| Own::by_key(o.key).is_some()), [true; 2]);
        assert!(Own::by_key(NOTES.key).is_none());
        // Ni pone nada en el del Explorador, que es también el escritorio.
        assert_eq!(
            [of(&windows("EXPLORER.EXE")), of(r"shell:AppsFolder\Microsoft.Windows.Explorer")],
            [Some("folder"); 2]
        );
        assert!(OWN.iter().all(|o| !o.is_original("", &windows("explorer.exe"))));
    }

    /// En una sola prueba, porque hay programas que están en las dos listas y corren a la vez.
    #[test]
    fn los_de_tessera_cuentan_si_esta_su_ejecutable() {
        for own in &HERE {
            assert_eq!(own.path(), None);
            let path = own_dir().unwrap().join(own.exe);
            std::fs::write(&path, "").unwrap();
            let there = own.path();
            std::fs::remove_file(&path).unwrap();
            assert_eq!(there, Some(path.clone()));
            assert_eq!(Own::of(&path.display().to_string().to_uppercase()).map(|o| o.key), Some(own.key));
        }
        assert!(Own::of(r"D:\otra\tessera-tareas.exe").is_none());

        for e in EXTRA {
            assert_eq!(e.path(), None);
            let path = own_dir().unwrap().join(e.exe);
            std::fs::write(&path, "").unwrap();
            let to = address(e.id);
            std::fs::remove_file(&path).unwrap();
            assert_eq!(to, path.display().to_string());
            assert_eq!(Extra::of(&to.to_uppercase()).map(|o| o.id), Some(e.id));
        }
        assert!(Extra::of(r"D:\otra\tessera-disco.exe").is_none());
        assert_eq!(address("steam://rungameid/10"), "steam://rungameid/10");
        assert_eq!(address("Otro.Programa"), r"shell:AppsFolder\Otro.Programa");
    }
}
