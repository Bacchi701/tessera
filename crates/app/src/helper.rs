//! Ventanas de programas que se ejecutan como administrador. Windows no deja que
//! un programa normal las mueva, y elevar Tessera entero sería mucho poder para
//! tan poco. En su lugar hay un ayudante opcional que solo sabe colocar, mostrar,
//! ocultar, minimizar y restaurar ventanas: ni abre programas, ni lee nada, ni
//! acepta texto. Cada orden cabe en un mensaje de Windows con dos números.
//!
//! Se instala una vez, con la confirmación de administrador de Windows, en
//! Archivos de programa, donde otros programas no pueden cambiarlo. Una tarea
//! programada sin horario permite arrancarlo cuando aparece una ventana que lo
//! necesita. En cuanto la deja en su sitio se cierra: solo sigue en marcha mientras
//! tenga alguna oculta, porque nadie más podría volver a mostrarla.
//!
//! Con esos permisos no se escribe nada en las carpetas del usuario, donde cualquier
//! programa podría poner en su lugar un enlace a un archivo de Windows.
//!
//! Tessera no puede cambiarlo por su cuenta. Cuando una versión trae uno distinto,
//! ofrece actualizarlo al abrirla; mientras tanto, el anterior sigue sirviendo.

use crate::win::{self, wide};
use crate::{log, paths, programs};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("TesseraHelper");
const NAME: PCWSTR = w!("Tessera");
const PLACE: u32 = WM_APP + 20;
const SHOW: u32 = WM_APP + 21;
const TASK: &str = r"Tessera\Ayudante";
/// El número sube cuando el ayudante cambia, y así se sabe si el instalado es de los de ahora.
const FILE: &str = "ayudante-2.exe";
/// El de la 0.3, que no se iba hasta que se cerraban las ventanas que había colocado.
const OLD: &str = "ayudante.exe";

/// Lo que espera otra orden antes de cerrarse. Cubre una transición y su repaso.
const LINGER: Duration = Duration::from_millis(1500);

pub const INSTALL: &str = "--instalar-ayudante";
pub const REMOVE: &str = "--quitar-ayudante";

// ------------------------------------------------------------- desde Tessera

/// Ventanas que se colocan a través del ayudante.
static RAISED: Mutex<Option<HashSet<isize>>> = Mutex::new(None);

/// Lo que se pidió hacer con ellas cuando no estaba; la última orden es la que vale.
static WAITING: Mutex<Vec<(isize, SHOW_WINDOW_CMD)>> = Mutex::new(Vec::new());

fn raised<T>(f: impl FnOnce(&mut HashSet<isize>) -> T) -> T {
    f(RAISED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// El ayudante, si está y admite órdenes: al irse se quita antes el nombre.
pub fn alive() -> Option<HWND> {
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, CLASS, NAME) }.ok().filter(|h| !h.is_invalid())
}

fn send(msg: u32, h: isize, lp: i64) -> bool {
    alive().is_some_and(|to| unsafe { PostMessageW(Some(to), msg, WPARAM(h as usize), LPARAM(lp as isize)) }.is_ok())
}

/// Coloca una ventana que Windows no nos deja mover. `false` si no hay ayudante.
pub fn place(h: isize, r: Rect) -> bool {
    let ok = send(PLACE, h, pack(r));
    if ok {
        raised(|s| s.insert(h));
    }
    ok
}

/// Como `ShowWindowAsync`, por la vía que haga falta. `false` si hay que llamar al
/// ayudante: la orden queda apuntada para cuando llegue.
pub fn show(h: isize, how: SHOW_WINDOW_CMD) -> bool {
    if !raised(|s| s.contains(&h)) {
        let _ = unsafe { ShowWindowAsync(win::hwnd(h), how) };
        return true;
    }
    if send(SHOW, h, how.0 as i64) {
        return true;
    }
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    waiting.retain(|(o, _)| *o != h);
    waiting.push((h, how));
    false
}

/// Lo que quedó apuntado mientras no estaba. Devuelve si había algo.
pub fn catch_up() -> bool {
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
    for (h, how) in &waiting {
        send(SHOW, *h, how.0 as i64);
    }
    !waiting.is_empty()
}

pub fn forget(h: isize) {
    raised(|s| s.remove(&h));
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(o, _)| *o != h);
}

/// Donde van los que ningún programa corriente puede cambiar.
pub(crate) fn dir() -> Option<PathBuf> {
    // La ruta la da Windows: las variables de entorno las puede cambiar cualquiera.
    let p = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
    let s = unsafe { p.to_string() }.ok();
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _)) };
    s.map(|s| PathBuf::from(s).join("Tessera"))
}

pub fn installed() -> bool {
    dir().is_some_and(|d| [FILE, OLD].iter().any(|f| d.join(f).is_file()))
}

/// El que hay instalado es de una versión anterior.
pub fn outdated() -> bool {
    dir().is_some_and(|d| d.join(OLD).is_file() && !d.join(FILE).is_file())
}

/// Ofrece actualizar el instalado, si es de una versión anterior. Se pregunta una sola vez,
/// al abrir la nueva; después queda en el menú de Tessera. Devuelve si preguntó.
pub fn offer() -> bool {
    const ASKED: &str = "ayudante.json";
    let asked = || paths::load::<String>(ASKED).is_some_and(|f| f == FILE);
    // Si no se puede apuntar, tampoco se pregunta: se repetiría cada vez.
    if !outdated() || asked() || paths::save(ASKED, &FILE).is_err() {
        return false;
    }
    let text = w!(
        "El ayudante que coloca los programas de administrador es el de la versión anterior, que se queda abierto mientras los uses. El nuevo se cierra solo en cuanto termina.\n\n¿Quieres actualizarlo? Windows te pedirá confirmación. Si prefieres dejarlo para más tarde, está en el menú de Tessera."
    );
    let how = MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST;
    if unsafe { MessageBoxW(None, text, w!("Tessera"), how) } == IDYES {
        elevate(INSTALL, HWND::default());
    }
    true
}

pub fn start() -> Result<(), String> {
    programs::system_tool("schtasks.exe", &["/run", "/tn", TASK])
}

/// Pide a Windows ejecutar este mismo programa como administrador para una sola tarea y
/// espera a que acabe. Devuelve si salió bien.
pub fn elevate(what: &str, owner: HWND) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    match as_admin(&me.display().to_string(), what, owner) {
        Ok(0) => true,
        Ok(code) => {
            log::line(&format!("ayudante de administrador: {}", std::io::Error::from_raw_os_error(code as i32)));
            false
        }
        Err(_) => false,
    }
}

/// Ejecuta algo como administrador y espera a que acabe. Quien decide es el usuario en la
/// ventana de confirmación, que sale delante porque se pide desde `owner`. Devuelve el código
/// con que terminó, o el error de Windows si no llegó a abrirse.
pub fn as_admin(file: &str, args: &str, owner: HWND) -> Result<u32, u32> {
    let (file, args) = (wide(file), wide(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| WIN32_ERROR::from_error(&e).unwrap_or(ERROR_GEN_FAILURE).0)?;
        if info.hProcess.is_invalid() {
            return Err(ERROR_GEN_FAILURE.0);
        }
        let ended = WaitForSingleObject(info.hProcess, 60_000);
        let mut code = 1;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if ended == WAIT_OBJECT_0 { Ok(code) } else { Err(ended.0) }
    }
}

// -------------------------------------------------- instalación, ya elevada

/// Lo que contiene el ejecutable en marcha, para copiarlo donde solo escribe un administrador.
///
/// No vale leer su ruta: mientras Windows pide la confirmación, otro programa puede cambiarle el
/// nombre y poner el suyo en ese sitio. Windows sí sabe cómo se llama ahora el que está en marcha.
pub(crate) fn own_bytes() -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let name = || {
        let mut buf = [0u16; 1024];
        let me = win::instance().0;
        let n = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), me, &mut buf) } as usize;
        // Uno que no cabe llega cortado, y podría ser el de otro archivo.
        if n < buf.len() - 1 { String::from_utf16_lossy(&buf[..n]) } else { String::new() }
    };
    let now = name();
    // Mientras esté abierto así, nadie puede cambiarle el nombre ni escribir en él.
    let how = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).clone();
    let mut file = how.open(format!(r"\\?\GLOBALROOT{now}"))?;
    if now.is_empty() || name() != now {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let mut body = vec![];
    file.read_to_end(&mut body)?;
    Ok(body)
}

pub fn install() -> std::io::Result<()> {
    let dir = dir().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(FILE);
    std::fs::write(&file, own_bytes()?)?;
    let sid = win::user_sid()?;
    let path = file.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Coloca las ventanas de programas de administrador para Tessera. Solo se ejecuta cuando hace falta.</Description></RegistrationInfo>
  <Principals><Principal id="U"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="U"><Exec><Command>"{path}"</Command><Arguments>--ayudante</Arguments></Exec></Actions>
</Task>"#
    );
    let xml_file = dir.join("tarea.xml");
    let units: Vec<u8> = [0xFEFFu16].into_iter().chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&xml_file, units)?;
    let made =
        programs::system_wait("schtasks.exe", &["/create", "/f", "/tn", TASK, "/xml", &xml_file.display().to_string()]);
    let _ = std::fs::remove_file(&xml_file);
    if made.is_err() {
        let _ = std::fs::remove_file(&file);
    } else {
        // Desde ahora solo se abre el nuevo.
        dismiss();
        let _ = std::fs::remove_file(dir.join(OLD));
    }
    made.map_err(std::io::Error::other)
}

/// Cierra el que esté en marcha y espera a que suelte su archivo.
fn dismiss() {
    let Some(h) = alive() else { return };
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(h));
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(p) = process {
            WaitForSingleObject(p, 3000);
            let _ = CloseHandle(p);
        }
    }
}

pub fn remove() -> std::io::Result<()> {
    dismiss();
    let r = programs::system_wait("schtasks.exe", &["/delete", "/f", "/tn", TASK]);
    if let Some(d) = dir() {
        for f in [FILE, OLD] {
            let _ = std::fs::remove_file(d.join(f));
        }
        // Solo si quedó vacía.
        let _ = std::fs::remove_dir(d);
    }
    r.map_err(std::io::Error::other)
}

// --------------------------------------------------------------- el ayudante

/// Las ventanas que tiene ocultas.
static HIDDEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Las que siguen existiendo. Mientras quede alguna no se puede ir.
fn hidden() -> std::sync::MutexGuard<'static, Vec<isize>> {
    let mut list = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|h| unsafe { IsWindow(Some(win::hwnd(*h))) }.as_bool());
    list
}

unsafe extern "system" fn proc(me: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let h = win::hwnd(wp.0 as isize);
    // Solo ventanas principales de otros programas.
    let valid = || unsafe {
        IsWindow(Some(h)).as_bool()
            && GetAncestor(h, GA_ROOT) == h
            && win::pid(h) != std::process::id()
            && !win::is_shell(h)
    };
    match msg {
        PLACE if valid() => {
            let r = unpack(lp.0 as i64);
            if r.w > 0 && r.h > 0 {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
                let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.w, r.h, flags) };
            }
        }
        SHOW if valid() => {
            let how = SHOW_WINDOW_CMD(lp.0 as i32);
            let mut hidden = hidden();
            if [SW_HIDE, SW_SHOWNA, SW_MINIMIZE, SW_RESTORE].contains(&how) && hidden.len() < 256 {
                let _ = unsafe { ShowWindowAsync(h, how) };
                hidden.retain(|o| *o != wp.0 as isize);
                if how == SW_HIDE {
                    hidden.push(wp.0 as isize);
                }
            }
        }
        PLACE | SHOW => {}
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(me, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Trabaja mientras Tessera esté abierto y le dé órdenes, o tenga ventanas ocultas.
pub fn run() {
    unsafe {
        if alive().is_some() {
            return;
        }
        let Ok(main) = FindWindowW(crate::app::CLASS_MAIN, PCWSTR::null()) else { return };
        let Ok(owner) = OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(main)) else { return };
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let none = WINDOW_EX_STYLE(0);
        let parent = Some(HWND_MESSAGE);
        let Ok(me) =
            CreateWindowExW(none, CLASS, NAME, WS_POPUP, 0, 0, 0, 0, parent, None, Some(win::instance()), None)
        else {
            return;
        };
        for m in [PLACE, SHOW] {
            let _ = ChangeWindowMessageFilterEx(me, m, MSGFLT_ALLOW, None);
        }
        // Atiende lo que haya. Devuelve si había órdenes y si toca irse ya.
        let attend = || {
            let (mut m, mut orders, mut quit) = (MSG::default(), false, false);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                quit |= m.message == WM_QUIT;
                orders |= [PLACE, SHOW].contains(&m.message);
                DispatchMessageW(&m);
            }
            (orders, quit)
        };
        let mut last = Instant::now();
        loop {
            // Con algo oculto solo despierta si lo llaman, o de tarde en tarde por si
            // esas ventanas se han cerrado.
            let busy = !hidden().is_empty();
            let wait = if busy { Duration::from_secs(60) } else { LINGER.saturating_sub(last.elapsed()) };
            let wait = wait.as_millis() as u32 + 1;
            let r = MsgWaitForMultipleObjectsEx(Some(&[owner]), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if r == WAIT_OBJECT_0 || r == WAIT_FAILED {
                break;
            }
            let (orders, quit) = attend();
            if quit {
                break;
            }
            if orders {
                last = Instant::now();
            }
            if last.elapsed() < LINGER || !hidden().is_empty() {
                continue;
            }
            // Sin nombre ya no le llegan más. Lo que venía de camino, se atiende.
            let _ = SetWindowTextW(me, w!(""));
            std::thread::sleep(Duration::from_millis(20));
            if attend() == (false, false) {
                break;
            }
            let _ = SetWindowTextW(me, NAME);
            last = Instant::now();
        }
        // Nada debe quedar oculto cuando nadie puede volver a mostrarlo.
        for h in hidden().iter() {
            let _ = ShowWindowAsync(win::hwnd(*h), SW_SHOWNA);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Cuatro números de 16 bits en uno de 64.
fn pack(r: Rect) -> i64 {
    [r.x, r.y, r.w, r.h].iter().fold(0u64, |a, v| a << 16 | (*v).clamp(-32768, 32767) as i16 as u16 as u64) as i64
}

fn unpack(v: i64) -> Rect {
    let at = |i: u32| (v as u64 >> i) as u16 as i16 as i32;
    Rect::new(at(48), at(32), at(16), at(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangulos_de_ida_y_vuelta() {
        for r in [Rect::new(0, 0, 1920, 1080), Rect::new(-1928, -8, 976, 1048), Rect::new(5000, -300, 1, 32767)] {
            assert_eq!(unpack(pack(r)), r);
        }
    }

    #[test]
    fn se_copia_el_que_esta_en_marcha() {
        let me = std::env::current_exe().unwrap();
        let body = std::fs::read(&me).unwrap();
        assert!(own_bytes().unwrap() == body);
        // Otro programa lo aparta y pone el suyo en su sitio.
        let away = me.with_extension("apartado");
        std::fs::rename(&me, &away).unwrap();
        std::fs::write(&me, "otro").unwrap();
        let got = own_bytes();
        std::fs::remove_file(&me).unwrap();
        std::fs::rename(&away, &me).unwrap();
        assert!(got.unwrap() == body);
    }
}
