//! Que las herramientas de Tessera ocupen el lugar de las de Windows desde donde se abran.
//!
//! Windows deja poner delante de un programa otro que lo abra: el valor `Debugger` de su
//! clave en *Image File Execution Options*, que solo escribe un administrador. Es lo que
//! hace «Replace Task Manager» en Process Explorer. Aquí apunta al puente ([`crate::bridge`]),
//! una copia de este ejecutable en Archivos de programa, donde los demás no pueden cambiarla.
//!
//! El valor vale para todos los programas con ese nombre, estén donde estén. Si puede haberlos de
//! otros, la clave se reparte según la ruta (`UseFilter`) y solo se cambian los de Windows.
//!
//! O queda entero o no queda nada, y lo que haya puesto otro programa no se toca.
//!
//! Las carpetas no necesitan una clave de aquí ([`crate::folders`]), pero sí el puente: cuentan como una más.

use crate::programs::{EXPLORER, OWN, Own, TASKS};
use crate::win::{self, wide};
use crate::{bridge, folders, frame, helper, log, paths};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_core::bridge::{
    Found, ORDER, PROBE, Part, State, Whose, is_bridge, is_piece, piece, state as state_of, value,
};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

/// Lo pone. Las tres se ejecutan ya como administrador.
pub const PUT: &str = "--sustituir";
/// Lo quita.
pub const BACK: &str = "--devolver";
/// Quita esto y el ayudante, con una sola confirmación.
pub const LEAVE: &str = "--dejar";

/// El número sube cuando cambia lo que hace el puente.
const FILE: &str = "puente-3.exe";
const KEYS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const VALUE: PCWSTR = w!("Debugger");
/// Con un 1, Windows mira las partes de la clave, y cada una habla de un solo archivo.
const FILTER: PCWSTR = w!("UseFilter");
const PATH: PCWSTR = w!("FilterFullPath");

// ------------------------------------------------------------------- mirar

fn key(own: &Own) -> String {
    let path = own.original();
    format!(r"{KEYS}\{}", path.rsplit('\\').next().unwrap_or(&path).to_lowercase())
}

/// Un texto de la clave; vacío si no está. Algo que no se sabe leer es de otro.
fn text(key: &str, name: PCWSTR) -> String {
    win::registry_text(HKEY_LOCAL_MACHINE, key, name)
}

fn has(key: &str, name: PCWSTR) -> bool {
    let key = wide(key);
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), name, RRF_RT_ANY, None, None, None) };
    r != ERROR_FILE_NOT_FOUND
}

/// Los nombres de lo que hay dentro de una clave.
fn inside(key: &str) -> Vec<String> {
    let key = wide(key);
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), None, KEY_READ, &mut k) != ERROR_SUCCESS {
            return out;
        }
        // Un nombre no pasa de 255 letras.
        let mut name = [0u16; 256];
        for i in 0..256 {
            let mut n = name.len() as u32;
            let to = Some(PWSTR(name.as_mut_ptr()));
            if RegEnumKeyExW(k, i, to, &mut n, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    out
}

/// Lo que hay puesto en el lugar de una herramienta.
fn find(own: &Own) -> Found {
    let key = key(own);
    let part = |name: String| {
        let at = format!(r"{key}\{name}");
        Part { path: text(&at, PATH), value: text(&at, VALUE), name }
    };
    Found { value: text(&key, VALUE), filter: has(&key, FILTER), parts: inside(&key).into_iter().map(part).collect() }
}

/// Los archivos de los que se habla uno a uno. Ninguno: de todos los que se llamen así.
fn files(own: &Own) -> Vec<String> {
    if own.exact { own.originals() } else { vec![] }
}

fn folder() -> Option<(PathBuf, String)> {
    helper::dir().map(|d| (d.clone(), d.display().to_string()))
}

/// Las que Windows tiene.
fn tools() -> impl Iterator<Item = &'static Own> {
    OWN.iter().filter(|o| Path::new(&o.original()).is_file())
}

/// El puente de esta versión, si está puesto.
pub fn here() -> Option<PathBuf> {
    folder().map(|(dir, _)| dir.join(FILE)).filter(|f| f.is_file())
}

/// Las carpetas también pueden abrirse con lo de Tessera, o ya se abren.
fn with_folders() -> bool {
    EXPLORER.path().is_some() && folders::are_free()
}

/// Lo que ha puesto otro programa en su lugar.
fn theirs(own: &Own) -> Option<String> {
    let dir = folder().map_or(String::new(), |(_, name)| name);
    let other = |w| if let Whose::Other(v) = w { Some(v.to_string()) } else { None };
    find(own).whose(&files(own), &dir, own.key).into_iter().find_map(other)
}

/// Nadie la reemplaza todavía.
fn free(own: &Own) -> bool {
    find(own).whose(&files(own), "", own.key).iter().all(|w| *w == Whose::Nobody)
}

/// El nombre del puente, si el que hay puesto es de Tessera.
fn ours(own: &Own, dir: &str) -> Option<String> {
    let file = |w| if let Whose::Ours(f) = w { Some(f.to_string()) } else { None };
    find(own).whose(&files(own), dir, own.key).into_iter().find_map(file)
}

/// Cómo está. Se lee del registro cada vez: también pueden cambiarlo otros.
pub fn state() -> State {
    let Some((dir, name)) = folder() else { return State::Off };
    let found: Vec<(&Own, Found)> = tools().map(|o| (o, find(o))).collect();
    let places = found.iter().flat_map(|(own, f)| f.whose(&files(own), &name, own.key));
    // A las carpetas les basta con que esté el puente de esta versión.
    let folders = with_folders().then(|| if here().is_some() { Whose::Ours(FILE) } else { Whose::Nobody });
    let there = |w| matches!(w, Whose::Ours(f) if dir.join(f).is_file());
    state_of(&places.chain(folders).map(|w| (w, there(w))).collect::<Vec<_>>(), FILE)
}

/// El puente que Windows abre en lugar de este programa, si es de Tessera y está.
pub fn bridge_for(path: &str) -> Option<(&'static Own, PathBuf)> {
    let own = OWN.iter().find(|o| o.originals().iter().any(|p| p.eq_ignore_ascii_case(path)))?;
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

/// Ese puente se abre como cualquier otro programa.
pub fn opens(bridge: &Path) -> bool {
    use std::os::windows::io::IntoRawHandle;
    let child = Command::new(bridge).args([ORDER, TASKS.key, "x", PROBE]).spawn();
    child.is_ok_and(|c| probed(HANDLE(c.into_raw_handle() as _)).is_ok())
}

/// Abre la herramienta como lo haría cualquiera, a ver si contesta el puente.
fn probe(own: &Own) -> Result<i32> {
    use std::os::windows::io::IntoRawHandle;
    let mut code = Err(ErrorKind::NotFound.into());
    for path in own.originals().iter().filter(|p| Path::new(p).is_file()) {
        let child = patiently(Duration::from_secs(10), || Command::new(path).arg(PROBE).spawn())?;
        code = Ok(probed(HANDLE(child.into_raw_handle() as _))?);
    }
    code
}

fn write(key: &str, name: PCWSTR, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    let key = wide(key);
    let (from, n) = (Some(data.as_ptr() as _), data.len() as u32);
    let r = unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), name, kind.0, from, n) };
    r.ok().map_err(|_| failed(r))
}

fn write_text(key: &str, name: PCWSTR, text: &str) -> Result<()> {
    write(key, name, REG_SZ, &wide(text).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>())
}

/// Borra un valor, o la clave entera si no se dice cuál. Lo que ya no está, borrado está.
fn erase(key: &str, name: Option<PCWSTR>) -> Result<()> {
    let key = wide(key);
    let key = PCWSTR(key.as_ptr());
    let r = match name {
        Some(name) => unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, key, name) },
        None => unsafe { RegDeleteKeyExW(HKEY_LOCAL_MACHINE, key, KEY_WOW64_64KEY.0, None) },
    };
    if [ERROR_SUCCESS, ERROR_FILE_NOT_FOUND].contains(&r) { Ok(()) } else { Err(failed(r)) }
}

/// Si todas las reemplaza ya otro programa se pone solo el puente, que es lo que hace falta para las carpetas.
pub fn put() -> Result<()> {
    let (dir, _) = folder().ok_or(ErrorKind::NotFound)?;
    let done = put_all(&tools().filter(|o| theirs(o).is_none()).collect::<Vec<_>>(), &dir);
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
    let body = helper::own_bytes()?;
    patiently(most, || {
        let mut f = std::fs::File::create(&file)?;
        f.write_all(&body)?;
        f.sync_all()
    })?;
    // Si aquí no se dejan abrir programas de esta manera, el de Windows tampoco se podría.
    let args = format!("{ORDER} {} x {PROBE}", TASKS.key);
    probed(patiently(most, || bridge::open_past(&file, &args).map_err(failed))?)?;
    // El archivo ya está comprobado: si ahora se va la luz, o está todo o no está el valor.
    for own in tools {
        let (key, text) = (key(own), value(&file.display().to_string(), own.key));
        for (i, path) in files(own).iter().enumerate() {
            let part = format!(r"{key}\{}", piece(i));
            write_text(&part, PATH, path)?;
            write_text(&part, VALUE, &text)?;
        }
        if own.exact {
            // Lo último: hasta aquí Windows no mira las partes.
            write(&key, FILTER, REG_DWORD, &1u32.to_le_bytes())?;
        } else {
            write_text(&key, VALUE, &text)?;
        }
        let name = dir.display().to_string();
        if !find(own).whose(&files(own), &name, own.key).iter().all(|w| *w == Whose::Ours(FILE)) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        probe(own)?;
    }
    Ok(())
}

pub fn back() -> Result<()> {
    let (dir, name) = folder().ok_or(ErrorKind::NotFound)?;
    let mut done = Ok(());
    for own in &OWN {
        let (key, found) = (key(own), find(own));
        let mut all = vec![];
        if own.exact {
            let parts: Vec<_> = found.parts.iter().filter(|p| is_piece(&p.name)).collect();
            // Lo primero: sin él Windows deja de mirarlas.
            if found.only_ours() {
                all.push(erase(&key, Some(FILTER)));
            }
            all.extend(parts.iter().map(|p| erase(&format!(r"{key}\{}", p.name), None)));
        } else if ours(own, &name).is_some() {
            all.push(erase(&key, Some(VALUE)));
        }
        if all.is_empty() {
            continue;
        }
        if let Some(e) = all.into_iter().find_map(Result::err) {
            done = Err(e);
        } else if win::is_hollow(HKEY_LOCAL_MACHINE, PCWSTR(wide(&key).as_ptr())) {
            let _ = erase(&key, None);
        }
    }
    // Sin el puente y con el valor puesto no se abriría el de Windows.
    if done.is_ok() {
        sweep(&dir, None);
        let _ = std::fs::remove_dir(dir);
    }
    done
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
    let put: Vec<&Own> = tools().filter(|o| bridge_for(&o.original()).is_some()).collect();
    // El Administrador de tareas también lo abre Windows con permisos, y por ese camino ha de salir
    // el suyo. Los demás, no: probarlo pediría otra confirmación para nada.
    let raised = |o: &Own| match helper::as_admin(&o.original(), PROBE, owner) {
        Ok(code) => code as i32 == bridge::PROBED_ADMIN,
        Err(e) => e == ERROR_CANCELLED.0,
    };
    put.iter().all(|o| probe(o).is_ok_and(|c| c == plain) && (!win::split() || o.key != TASKS.key || raised(o)))
}

/// Cuáles son, y desde dónde sigue saliendo la de Windows.
fn list(tools: &[&Own]) -> String {
    tools.iter().map(|o| format!("\n• {}. {}", o.name.0, o.keeps)).collect()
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
            Self::Put => {
                let set = frame::settings().tools;
                let put = |o: &&Own| (o.enabled)(&set) && bridge_for(&o.original()).is_some();
                let folders = folders::are_ours().then_some(&EXPLORER);
                let which = list(&tools().filter(put).chain(folders).collect::<Vec<_>>());
                return format!("Listo: estas herramientas de Tessera ya salen desde otros programas.\n{which}");
            }
            Self::Unfit => "No se puso: con el cambio, las de Windows no se abrían bien. Todo queda como estaba.",
            Self::Left => {
                "Está puesto, pero con el cambio las de Windows no se abren bien. Quítalo en el menú de Tessera."
            }
            Self::Back => "Vuelven a salir las de Windows.",
            Self::Taken => {
                let other = OWN.iter().find_map(theirs).unwrap_or_default();
                return format!("Ya las reemplaza otro programa. Quítalo allí primero. {other}").trim_end().into();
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
    if on && tools().all(|o| theirs(o).is_some()) && !with_folders() {
        return Outcome::Taken;
    }
    let back = || {
        // Antes que el puente: sin él, Windows no podría abrir ninguna.
        let _ = folders::leave().inspect_err(|e| log::line(&format!("carpetas: {e}")));
        admin(BACK)
    };
    let done = match if on { admin(PUT) } else { back() } {
        Ok(0) if !on => Outcome::Back,
        Ok(0) if check(owner) => Outcome::Put,
        Ok(0) => {
            log::line("reemplazo: las de Windows no se abren bien con él");
            if back() == Ok(0) { Outcome::Unfit } else { Outcome::Left }
        }
        Err(e) if e == ERROR_CANCELLED.0 => Outcome::Cancelled,
        Ok(e) | Err(e) => {
            log::line(&format!("reemplazo: {}", Error::from_raw_os_error(e as i32)));
            Outcome::Failed
        }
    };
    // Según lo que haya quedado, y solo con Tessera en marcha: es ella quien las quita al cerrarse.
    if bridge::is_there() {
        let _ = folders::apply(&frame::settings().tools).inspect_err(|e| log::line(&format!("carpetas: {e}")));
    }
    done
}

/// Lo ofrece una vez por herramienta al abrir la versión que la trae; después queda en el menú de
/// Tessera. Si se quedó a medias, ofrece quitarlo, no repararlo: si el archivo lo borró un antivirus,
/// volver a ponerlo sería insistir. Dice si preguntó algo.
pub fn offer() -> bool {
    const ASKED: &str = "sustituir.json";
    let state = state();
    if state == State::Broken {
        let text = "Falta una pieza de Tessera y las herramientas de Windows a las que reemplaza no se abren.\n\n¿Quieres dejarlas como estaban? Windows te pedirá confirmación.";
        if win::say(text, MB_YESNO | MB_ICONWARNING) == IDYES {
            win::say(&change(false, HWND::default()).text(), MB_OK | MB_ICONINFORMATION);
        }
        return true;
    }
    let set = frame::settings().tools;
    let explorer = (with_folders() && here().is_none()).then_some(&EXPLORER);
    let ready = tools().filter(|o| o.path().is_some() && free(o)).chain(explorer);
    let ready: Vec<&Own> = ready.filter(|o| (o.enabled)(&set)).collect();
    let mut asked: Vec<String> = paths::load(ASKED).unwrap_or_default();
    let new: Vec<&Own> = ready.iter().copied().filter(|o| !asked.iter().any(|k| k == o.key)).collect();
    if new.is_empty() {
        return false;
    }
    asked.extend(new.iter().map(|o| o.key.to_string()));
    // Si no se puede apuntar, tampoco se pregunta: se repetiría cada vez.
    if paths::save(ASKED, &asked).is_err() {
        return false;
    }
    if win::say(&question(&ready, state != State::Off), MB_YESNO | MB_ICONQUESTION) == IDYES {
        win::say(&change(true, HWND::default()).text(), MB_OK | MB_ICONINFORMATION);
    }
    true
}

/// `also`: ya hay otras puestas.
fn question(tools: &[&Own], also: bool) -> String {
    let also = if also { " también" } else { "" };
    let first = match tools {
        [_] => format!("¿Quieres que esta herramienta de Tessera ocupe{also} el lugar de la de Windows?"),
        _ => format!("¿Quieres que estas herramientas de Tessera ocupen{also} el lugar de las de Windows?"),
    };
    let which = list(tools);
    format!(
        "{first}\n{which}\n\nDesde los demás sitios sale lo de Tessera: el teclado, Windows+R, un juego u otro programa. Lo de Windows sigue en tu equipo, y sale siempre que Tessera esté cerrada o falle.\n\nWindows te pedirá confirmación una vez. Puedes cambiarlo cuando quieras en el menú de Tessera."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::{CALCULATOR, EXPLORER};

    #[test]
    fn se_dice_que_se_reemplaza_y_que_no() {
        let both = question(&[&TASKS, &CALCULATOR], false);
        assert!(both.starts_with("¿Quieres que estas herramientas de Tessera ocupen el lugar de las de Windows?\n\n• Administrador de tareas. Con Ctrl+Alt+Supr"));
        assert!(both.contains("\n• Calculadora. "));
        let one = question(&[&CALCULATOR], true);
        assert!(one.starts_with(
            "¿Quieres que esta herramienta de Tessera ocupe también el lugar de la de Windows?\n\n• Calculadora. "
        ));
        assert!(!one.contains("Administrador"));
        assert!(question(&[&EXPLORER], true).contains("\n\n• Explorador de archivos. La Papelera, «Este equipo»"));
    }

    #[test]
    fn donde_se_escribe() {
        assert!(key(&TASKS).ends_with(r"Image File Execution Options\taskmgr.exe"));
        assert!(key(&CALCULATOR).ends_with(r"Image File Execution Options\calc.exe"));
        // Hay otros programas que se llaman calc.exe.
        assert_eq!((files(&TASKS).len(), files(&CALCULATOR)), (0, CALCULATOR.originals()));
    }
}
