//! Que las herramientas de Tessera ocupen el lugar de las de Windows desde donde se abran.
//!
//! Windows deja poner delante de un programa otro que lo abra: el valor `Debugger` de su
//! clave en *Image File Execution Options*, que solo escribe un administrador. Es lo que
//! hace «Replace Task Manager» en Process Explorer. Aquí apunta al puente ([`crate::bridge`]),
//! una copia de este ejecutable en Archivos de programa, donde los demás no pueden cambiarla.
//!
//! O queda entero o no queda nada, y lo que haya puesto otro programa no se toca.

use crate::programs::{self, OWN, Own};
use crate::win::{self, wide};
use crate::{bridge, frame, helper, log, paths};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_core::bridge::{ORDER, PROBE, State, Whose, is_bridge, state as state_of, value, whose};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

/// Lo pone. Las tres se ejecutan ya como administrador.
pub const PUT: &str = "--sustituir";
/// Lo quita.
pub const BACK: &str = "--devolver";
/// Quita esto y el ayudante, con una sola confirmación.
pub const LEAVE: &str = "--dejar";

/// El número sube cuando cambia lo que hace el puente.
const FILE: &str = "puente-1.exe";
const KEYS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const VALUE: PCWSTR = w!("Debugger");

// ------------------------------------------------------------------- mirar

fn key(own: &Own) -> Vec<u16> {
    let name = own.replaces.rsplit('\\').next().unwrap_or(own.replaces).to_lowercase();
    wide(&format!(r"{KEYS}\{name}"))
}

/// Lo que hay puesto; vacío si nada.
fn read(own: &Own) -> String {
    let key = key(own);
    let mut buf = vec![0u16; 1024];
    let mut n = size_of_val(&buf[..]) as u32;
    let r = unsafe {
        let to = Some(buf.as_mut_ptr() as _);
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), VALUE, RRF_RT_REG_SZ, None, to, Some(&mut n))
    };
    match r {
        ERROR_SUCCESS => String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').into(),
        ERROR_FILE_NOT_FOUND => String::new(),
        // Algo que no se sabe leer es de otro.
        _ => "?".into(),
    }
}

/// La clave reparte según la ruta del programa: la escribió alguien que sabe lo que quiere.
fn filtered(own: &Own) -> bool {
    let key = key(own);
    let r = unsafe {
        let key = PCWSTR(key.as_ptr());
        RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("UseFilter"), RRF_RT_ANY, None, None, None)
    };
    r != ERROR_FILE_NOT_FOUND
}

fn folder() -> Option<(PathBuf, String)> {
    helper::dir().map(|d| (d.clone(), d.display().to_string()))
}

/// Nadie la reemplaza todavía.
fn free(own: &Own) -> bool {
    read(own).is_empty() && !filtered(own)
}

/// El nombre del puente, si el que hay puesto es de Tessera.
fn ours(own: &Own, dir: &str) -> Option<String> {
    match whose(&read(own), dir, own.key) {
        Whose::Ours(f) => Some(f.into()),
        _ => None,
    }
}

/// Cómo está. Se lee del registro cada vez: también pueden cambiarlo otros.
pub fn state() -> State {
    let Some((dir, name)) = folder() else { return State::Off };
    let values: Vec<String> = OWN.iter().map(|o| if filtered(o) { "?".into() } else { read(o) }).collect();
    let mut tools = vec![];
    for (own, v) in OWN.iter().zip(&values) {
        let w = whose(v, &name, own.key);
        tools.push((w, matches!(w, Whose::Ours(f) if dir.join(f).is_file())));
    }
    state_of(&tools, FILE)
}

/// El puente que Windows abre en lugar de este programa, si es de Tessera y está.
pub fn bridge_for(path: &str) -> Option<(&'static Own, PathBuf)> {
    let own = OWN.iter().find(|o| o.original().eq_ignore_ascii_case(path))?;
    let (dir, name) = folder()?;
    let file = dir.join(ours(own, &name)?);
    file.is_file().then_some((own, file))
}

// ---------------------------------------------------- cambiar, ya elevado

fn failed(e: WIN32_ERROR) -> Error {
    Error::from_raw_os_error(e.0 as i32)
}

/// Un antivirus puede tener cogido un archivo recién escrito: se le da un rato.
fn patiently<T>(most: Duration, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        match f() {
            Err(e) if [32, 5].contains(&e.raw_os_error().unwrap_or(0)) && start.elapsed() < most => {
                std::thread::sleep(Duration::from_millis(250));
            }
            r => return r,
        }
    }
}

/// Espera al que se abrió para probar y dice si era el puente.
fn probed(process: HANDLE) -> Result<i32> {
    unsafe {
        let ended = WaitForSingleObject(process, 10_000) == WAIT_OBJECT_0;
        let mut code = 0;
        let _ = GetExitCodeProcess(process, &mut code);
        if !ended {
            // Se abrió otra cosa.
            let _ = TerminateProcess(process, 1);
        }
        let _ = CloseHandle(process);
        let known = [bridge::PROBED, bridge::PROBED_ADMIN].contains(&(code as i32));
        if ended && known { Ok(code as i32) } else { Err(ErrorKind::Other.into()) }
    }
}

/// Abre la herramienta como lo haría cualquiera, a ver si contesta el puente.
fn probe(own: &Own) -> Result<i32> {
    use std::os::windows::io::IntoRawHandle;
    let child = patiently(Duration::from_secs(10), || Command::new(own.original()).arg(PROBE).spawn())?;
    probed(HANDLE(child.into_raw_handle() as _))
}

pub fn put() -> Result<()> {
    let (dir, name) = folder().ok_or(ErrorKind::NotFound)?;
    let tools: Vec<&Own> = OWN.iter().filter(|o| free(o) || (ours(o, &name).is_some() && !filtered(o))).collect();
    if tools.is_empty() {
        return Err(failed(ERROR_ALREADY_ASSIGNED));
    }
    let done = put_all(&tools, &dir);
    if done.is_err() {
        let _ = back();
    } else {
        sweep(&dir, Some(FILE));
    }
    done
}

fn put_all(tools: &[&Own], dir: &Path) -> Result<()> {
    let most = Duration::from_secs(10);
    let file = dir.join(FILE);
    std::fs::create_dir_all(dir)?;
    // Se escriben los bytes: una copia arrastraría la marca de «descargado de internet», y
    // Windows a veces se niega a abrir así lo que la lleva.
    let body = std::fs::read(std::env::current_exe()?)?;
    patiently(most, || {
        let mut f = std::fs::File::create(&file)?;
        f.write_all(&body)?;
        f.sync_all()
    })?;
    // Si aquí no se dejan abrir programas de esta manera, el de Windows tampoco se podría.
    let args = format!("{ORDER} {} x {PROBE}", tools[0].key);
    probed(patiently(most, || bridge::open_past(&file, &args).map_err(failed))?)?;
    // El archivo ya está comprobado: si ahora se va la luz, o está todo o no está el valor.
    for own in tools {
        let (key, text) = (key(own), value(&file.display().to_string(), own.key));
        let data = wide(&text);
        let r = unsafe {
            let to = PCWSTR(key.as_ptr());
            let (from, n) = (Some(data.as_ptr() as _), size_of_val(&data[..]) as u32);
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, to, VALUE, REG_SZ.0, from, n)
        };
        r.ok().map_err(|_| failed(r))?;
        if read(own) != text {
            return Err(ErrorKind::PermissionDenied.into());
        }
        probe(own)?;
    }
    Ok(())
}

pub fn back() -> Result<()> {
    let (dir, name) = folder().ok_or(ErrorKind::NotFound)?;
    let mut done = Ok(());
    for own in OWN.iter().filter(|o| ours(o, &name).is_some()) {
        let key = key(own);
        let key = PCWSTR(key.as_ptr());
        let r = unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, key, VALUE) };
        if r != ERROR_SUCCESS {
            done = Err(failed(r));
        } else if empty(key) {
            let _ = unsafe { RegDeleteKeyExW(HKEY_LOCAL_MACHINE, key, KEY_WOW64_64KEY.0, None) };
        }
    }
    // Sin el puente y con el valor puesto no se abriría el de Windows.
    if done.is_ok() {
        sweep(&dir, None);
        let _ = std::fs::remove_dir(dir);
    }
    done
}

fn empty(key: PCWSTR) -> bool {
    unsafe {
        let (mut k, mut keys, mut values) = (HKEY::default(), 1u32, 1u32);
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, None, KEY_READ, &mut k) != ERROR_SUCCESS {
            return false;
        }
        let (a, b) = (Some(&raw mut keys), Some(&raw mut values));
        let r = RegQueryInfoKeyW(k, None, None, None, a, None, None, b, None, None, None, None);
        let _ = RegCloseKey(k);
        r == ERROR_SUCCESS && keys == 0 && values == 0
    }
}

/// Borra los puentes, menos `keep`.
fn sweep(dir: &Path, keep: Option<&str>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if is_bridge(&name) && Some(name.as_str()) != keep {
            let _ = patiently(Duration::from_secs(2), || std::fs::remove_file(f.path()));
        }
    }
}

pub fn leave() -> Result<()> {
    let done = back();
    if helper::installed() { helper::remove().and(done) } else { done }
}

// ------------------------------------------------------------- desde Tessera

/// Con el reemplazo puesto, ¿se abren los dos? Sin permisos de administrador.
pub fn check(owner: HWND) -> bool {
    let plain = if win::elevated() { bridge::PROBED_ADMIN } else { bridge::PROBED };
    OWN.iter().filter(|o| bridge_for(&o.original()).is_some()).all(|o| {
        // Windows también lo abre con permisos, y por ese camino ha de salir el suyo.
        let raised = || match helper::as_admin(&o.original(), PROBE, owner) {
            Ok(code) => code as i32 == bridge::PROBED_ADMIN,
            Err(e) => e == ERROR_CANCELLED.0,
        };
        probe(o).is_ok_and(|c| c == plain) && (!win::split() || raised())
    })
}

/// Cómo acabó un cambio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Put,
    /// Se puso, no valía y se quitó.
    Unfit,
    /// No valía y sigue puesto.
    Left,
    Back,
    /// Es de otro programa.
    Taken,
    Cancelled,
    Failed,
}

impl Outcome {
    pub const ALL: [Outcome; 7] =
        [Self::Put, Self::Unfit, Self::Left, Self::Back, Self::Taken, Self::Cancelled, Self::Failed];

    pub fn text(self) -> String {
        match self {
            Self::Put => "Listo: el Administrador de tareas de Tessera sale desde cualquier sitio. Con Ctrl+Alt+Supr sigue saliendo el de Windows.",
            Self::Unfit => "No se puso: con él, el de Windows no se abría bien. Todo queda como estaba.",
            Self::Left => "Está puesto, pero con él el de Windows no se abre bien. Quítalo en el menú de Tessera.",
            Self::Back => "Vuelve a salir el de Windows.",
            Self::Taken => {
                let other = OWN.iter().map(read).find(|v| !v.is_empty()).unwrap_or_default();
                return format!("Ya lo reemplaza otro programa. Quítalo allí primero. {other}").trim_end().into();
            }
            Self::Cancelled => "No se hizo ningún cambio.",
            Self::Failed => "No se pudo hacer el cambio.",
        }
        .into()
    }
}

/// Lo pone o lo quita, con la confirmación de Windows. Espera a que termine.
pub fn change(on: bool, owner: HWND) -> Outcome {
    let Ok(me) = std::env::current_exe() else { return Outcome::Failed };
    let admin = |what| helper::as_admin(&me.display().to_string(), what, owner);
    if on && state() == State::Off && !OWN.iter().any(free) {
        return Outcome::Taken;
    }
    match admin(if on { PUT } else { BACK }) {
        Ok(0) if !on => Outcome::Back,
        Ok(0) if check(owner) => Outcome::Put,
        Ok(0) => {
            log::line("reemplazo: el de Windows no se abre bien con él");
            if admin(BACK) == Ok(0) { Outcome::Unfit } else { Outcome::Left }
        }
        Ok(c) if c == ERROR_ALREADY_ASSIGNED.0 => Outcome::Taken,
        Err(e) if e == ERROR_CANCELLED.0 => Outcome::Cancelled,
        Ok(e) | Err(e) => {
            log::line(&format!("reemplazo: {}", Error::from_raw_os_error(e as i32)));
            Outcome::Failed
        }
    }
}

fn say(text: &str, how: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let text = wide(text);
    // Encima de todo: Tessera está colocando ventanas y alguna la taparía.
    let how = how | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Tessera"), how) }
}

/// Lo ofrece una vez al abrir la versión que lo trae; después queda en el menú de Tessera.
/// Si se quedó a medias, ofrece quitarlo, no repararlo: si el archivo lo borró un antivirus,
/// volver a ponerlo sería insistir.
pub fn offer() {
    const ASKED: &str = "sustituir.json";
    let state = state();
    if state == State::Broken {
        let text = "Falta una pieza de Tessera y el Administrador de tareas de Windows no se abre.\n\n¿Quieres dejarlo como estaba? Windows te pedirá confirmación.";
        if say(text, MB_YESNO | MB_ICONWARNING) == IDYES {
            say(&change(false, HWND::default()).text(), MB_OK | MB_ICONINFORMATION);
        }
        return;
    }
    let tools = frame::settings().tools;
    let ready = |o: &&Own| bridge::enabled(o, &tools) && programs::stand_in(&o.original()).is_some() && free(o);
    let mut asked: Vec<String> = paths::load(ASKED).unwrap_or_default();
    let new: Vec<String> = OWN.iter().filter(ready).map(|o| o.key.to_string()).filter(|k| !asked.contains(k)).collect();
    if state != State::Off || new.is_empty() {
        return;
    }
    asked.extend(new);
    // Si no se puede apuntar, tampoco se pregunta: se repetiría cada vez.
    if paths::save(ASKED, &asked).is_err() {
        return;
    }
    let text = "¿Quieres que el Administrador de tareas de Tessera ocupe el lugar del de Windows?\n\nSaldrá lo abras desde donde lo abras: el menú Inicio de Windows, un juego u otro programa. El de Windows sigue en tu equipo. Sale con Ctrl+Alt+Supr, con F12 y siempre que Tessera esté cerrada o falle.\n\nWindows te pedirá confirmación una vez. Puedes cambiarlo cuando quieras en el menú de Tessera.";
    if say(text, MB_YESNO | MB_ICONQUESTION) == IDYES {
        say(&change(true, HWND::default()).text(), MB_OK | MB_ICONINFORMATION);
    }
}
