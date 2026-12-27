//! Programas externos: comandos de atajos y datos definidos en `[[source]]`.
//! Siempre se lanzan directamente, sin `cmd` ni PowerShell de por medio.

use std::ffi::OsStr;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::bridge;
use tessera_core::catalog::{Group, is_steam_game};
use tessera_core::config::Program;
use tessera_core::files::discreet;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetProcessId, OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::{log, photos, replace, win};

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
    let run = || {
        let mut c = Command::new(std::env::current_exe()?);
        c.args([how.order(), target]).creation_flags(CREATE_NO_WINDOW);
        if let Some(home) = std::env::var_os("USERPROFILE") {
            c.current_dir(home);
        }
        c.spawn()
    };
    let child = run().map_err(|e| format!("no se pudo abrir {}: {e}", discreet(target)))?;
    // Quien recibió el clic es Tessera, y así lo que se abra puede ponerse delante.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

/// Se llama a sí mismo para algo que Windows hace cargando decenas de bibliotecas: así se van con ese
/// proceso, y lo que enseñe no para la ventana. Espera a que termine: con qué código, y lo que ha
/// escrito.
pub fn errand(args: &[&OsStr]) -> (Option<i32>, Vec<u8>) {
    let run = || {
        let mut c = Command::new(std::env::current_exe()?);
        c.args(args).creation_flags(CREATE_NO_WINDOW);
        let child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        // Quien recibió el clic es este, y así lo que salga puede ponerse delante.
        let _ = unsafe { AllowSetForegroundWindow(child.id()) };
        child.wait_with_output()
    };
    match run() {
        Ok(o) => (o.status.code(), o.stdout),
        Err(e) => {
            log::line(&format!("encargo: {e}"));
            (None, vec![])
        }
    }
}

/// Un programa de Tessera que ocupa el lugar de uno de Windows.
pub struct Own {
    /// Cómo se le nombra al pedirlo desde fuera.
    pub key: &'static str,
    pub exe: &'static str,
    /// Dentro de la carpeta de Windows.
    pub replaces: &'static str,
}

pub const OWN: &[Own] = &[Own { key: "taskmgr", exe: "tessera-tareas.exe", replaces: r"System32\Taskmgr.exe" }];

impl Own {
    pub fn original(&self) -> String {
        win::windows_dir().join(self.replaces).display().to_string()
    }
}

fn own_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// El de Tessera que ocupa el lugar de este ejecutable, si está junto a `tessera.exe`.
pub fn stand_in(path: &str) -> Option<PathBuf> {
    stand_in_at(&own_dir()?, path)
}

fn stand_in_at(dir: &Path, path: &str) -> Option<PathBuf> {
    let own = OWN.iter().find(|o| o.original().eq_ignore_ascii_case(path))?;
    Some(dir.join(own.exe)).filter(|p| p.is_file())
}

/// Al revés: a cuál de Windows reemplaza, si es uno de los de Tessera.
pub fn stands_for(path: &str) -> Option<String> {
    let dir = own_dir()?;
    let same = |o: &&Own| dir.join(o.exe).display().to_string().eq_ignore_ascii_case(path);
    OWN.iter().find(same).map(Own::original)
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
    name: photos::NAME,
    group: Group::Media,
};

pub const EXTRA: [Extra; 2] = [DISK, PHOTOS];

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

/// El Administrador de tareas de Windows.
pub fn task_manager() -> String {
    win::windows_dir().join(r"System32\Taskmgr.exe").display().to_string()
}

/// Abre uno de los de Tessera, desde un hilo corto para no parar a nadie. Si no se puede,
/// se cierra con un error o no enseña nada, abre `instead`, que es el de Windows.
pub fn open_own(exe: PathBuf, args: &'static [&'static str], instead: String) {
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
            if let Err(e) = open_windows(&instead) {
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

/// Trabajo de ese proceso. Si algo falla, Windows enseña por qué.
pub fn open_here(how: How, target: &str) -> windows::core::Result<()> {
    let file = win::wide(target);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let owner = owner()?;
        if how == How::Folder {
            let item = ILCreateFromPathW(PCWSTR(file.as_ptr()));
            let shown = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
            hand_over(owner, 0);
            return shown;
        }
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
            hwnd: owner,
            lpVerb: if how == How::Admin { w!("runas") } else { w!("open") },
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info)?;
        hand_over(owner, GetProcessId(info.hProcess));
        Ok(())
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

    #[test]
    fn los_de_tessera_se_abren_por_donde_estan() {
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

    #[test]
    fn solo_reemplaza_si_el_ejecutable_esta() {
        let dir = std::env::temp_dir().join(format!("tessera-propios-{}", std::process::id()));
        let (with, empty) = (dir.join("con"), dir.join("sin"));
        std::fs::create_dir_all(&with).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(with.join("tessera-tareas.exe"), "").unwrap();
        let windows = win::windows_dir().join(r"system32\TASKMGR.EXE").display().to_string();
        assert_eq!(stand_in_at(&with, &windows), Some(with.join("tessera-tareas.exe")));
        assert_eq!(stand_in_at(&empty, &windows), None);
        for other in [r"C:\Windows\System32\notepad.exe", r"D:\otro\taskmgr.exe", ""] {
            assert_eq!(stand_in_at(&with, other), None);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
