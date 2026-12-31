//! Historial de aplicaciones. Windows anota cada hora lo que gasta cada programa y guarda un
//! mes; aquí solo se lee, lo mismo que enseña su Administrador de tareas y con la cuenta de
//! quien lo abre. Son muchos miles de anotaciones: las junta un proceso corto, y lo que
//! ocupan se va con él.

use crate::processes::drives;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use tessera_app::index::Index;
use tessera_app::programs::{self, description, plain};
use tessera_core::usage::{History, Program, Record, Used, sum};
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Time::*;
use windows::core::{HSTRING, PWSTR, s, w};

/// Con lo que se llama a ese proceso.
pub const ORDER: &str = "--historial";
/// Sin ventana de consola y sin quitarle el sitio a nadie.
const QUIET: u32 = 0x0800_0000 | 0x0000_4000;
/// Lo que se le espera.
const PATIENCE: Duration = Duration::from_secs(60);
/// Un historial de verdad no llega ni a la décima parte.
const MOST: u64 = 16 << 20;

const DAY: u64 = 864_000_000_000;

/// Lo pide y lo espera. Si este programa se cierra, el otro también termina.
pub fn ask() -> Result<History, String> {
    let run = || {
        let mut c = Command::new(std::env::current_exe()?);
        c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(QUIET);
        let mut child = c.spawn()?;
        // Mientras esto siga abierto, sabe que alguien lo espera.
        let _held = child.stdin.take();
        let mut text = vec![];
        if let Some(out) = child.stdout.take() {
            out.take(MOST).read_to_end(&mut text)?;
        }
        child.wait()?;
        Ok(text)
    };
    let text: std::io::Result<Vec<u8>> = run();
    let text = text.map_err(|e| e.to_string())?;
    serde_json::from_slice::<Result<History, String>>(&text)
        .unwrap_or_else(|_| Err("el historial no ha llegado entero".into()))
}

/// Trabajo de ese proceso.
pub fn serve() -> i32 {
    // Sale si quien lo pidió ya no está, o si Windows no contesta.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(1);
    });
    std::thread::spawn(|| {
        std::thread::sleep(PATIENCE);
        std::process::exit(1);
    });
    let text = serde_json::to_vec(&read()).unwrap_or_default();
    let mut out = std::io::stdout();
    (out.write_all(&text).and_then(|()| out.flush())).is_err() as i32
}

/// Las tablas de Windows.
const NET: u32 = 0;
const SPENT: u32 = 1;
const NOTICES: u32 = 2;

fn read() -> Result<History, String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let table = Table::open()?;
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
    let (mut all, mut since, mut without_net) = (vec![], u64::MAX, false);
    let drives = drives();
    for which in [SPENT, NET, NOTICES] {
        let mut found = vec![];
        // De semana en semana ocupa menos a la vez. Windows guarda uno o dos meses.
        let read = (0..9).rev().try_for_each(|week| {
            let to = now - week * 7 * DAY;
            // Sin repetir lo que caiga justo en medio.
            table.read(which, to - 7 * DAY, to - (week > 0) as u64 * 10_000, |time, r| {
                since = since.min(time);
                found.push(r);
            })?;
            found = sum(found.drain(..), &drives).into_iter().map(again).collect();
            Ok(())
        });
        match read {
            Ok(()) => all.append(&mut found),
            Err(e) if which == SPENT => return Err(e),
            Err(_) => without_net |= which == NET,
        }
    }
    let (index, clock) = (Index::load(), clock_mhz());
    let mut gone = Program::default();
    let mut programs = vec![];
    // Ya no lleva las rutas de dentro: juntarlo otra vez solo une las tres tablas.
    for u in sum(all, &[]) {
        let p = program(u, index.as_ref(), clock);
        if p.name.is_empty() {
            gone.cpu_ms += p.cpu_ms;
            gone.net += p.net;
            gone.notices += p.notices;
        } else {
            programs.push(p);
        }
    }
    if gone != Program::default() {
        programs.push(gone);
    }
    Ok(History { programs, since: local_day(since), without_net })
}

/// Lo ya sumado, para seguir sumando.
fn again(u: Used) -> Record {
    Record { who: u.who, package: u.package, cycles: u.cycles, net: u.net, notices: u.notices }
}

fn program(u: Used, index: Option<&Index>, clock: u64) -> Program {
    let (name, path) = if u.package {
        package(&u.who, index)
    } else if u.who.starts_with(r"\\") && !u.who.starts_with(r"\\?\") {
        // Otro equipo puede no contestar en mucho rato: no se le pregunta.
        (plain(&u.who), u.who.clone())
    } else if !u.who.contains('\\') {
        // Las partes de Windows que no tienen un archivo.
        (u.who.clone(), String::new())
    } else if std::fs::metadata(&u.who).is_ok_and(|m| m.is_file()) {
        (description(&u.who).unwrap_or_else(|| plain(&u.who)), u.who.clone())
    } else {
        Default::default()
    };
    let cpu_ms = u.cycles / (clock * 1000);
    Program { id: u.who.to_lowercase(), name, path, cpu_ms, net: u.net, notices: u.notices }
}

/// Cómo se llama un paquete de la Tienda y cómo está en la lista de instalados. Nada si ya no está.
pub fn package(family: &str, index: Option<&Index>) -> (String, String) {
    let start = format!("{}!", family.to_lowercase());
    let known = index.and_then(|i| i.apps.iter().find(|a| a.id.to_lowercase().starts_with(&start)));
    if let Some(a) = known {
        return (a.name.clone(), programs::address(&a.id));
    }
    let name = || {
        let all =
            PackageManager::new()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &family.into())?;
        let package = all.First()?.Current()?;
        let name = package.DisplayName()?.to_string_lossy();
        windows::core::Result::Ok(if name.is_empty() { package.Id()?.Name()?.to_string_lossy() } else { name })
    };
    (name().unwrap_or_default(), String::new())
}

/// A cuánto va el procesador, en millones de ciclos por segundo: Windows anota ciclos.
fn clock_mhz() -> u64 {
    let (mut mhz, mut size) = (0u32, 4u32);
    let (key, to) = (w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"), (&raw mut mhz).cast());
    let _ =
        unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("~MHz"), RRF_RT_REG_DWORD, None, Some(to), Some(&mut size)) };
    if mhz == 0 { 2500 } else { mhz as u64 }
}

/// Año, mes y día en la hora de aquí.
fn local_day(utc: u64) -> Option<(u16, u16, u16)> {
    let mut here = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTime(None, &system_time(utc).ok()?, &mut here) }.ok()?;
    Some((here.wYear, here.wMonth, here.wDay))
}

fn system_time(v: u64) -> windows::core::Result<SYSTEMTIME> {
    let mut out = SYSTEMTIME::default();
    let v = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    unsafe { FileTimeToSystemTime(&v, &mut out) }.map(|()| out)
}

/// Lo que da `srumapi.dll`, que Microsoft no documenta: por eso se comprueba cada cosa antes
/// de usarla, y si algo no cuadra no hay historial.
#[repr(C)]
struct Set {
    n: u32,
    all: *const Entry,
}

#[repr(C)]
struct Entry {
    time: SYSTEMTIME,
    kind: u32,
    who: PWSTR,
    sid_len: u32,
    sid: *const u8,
    n: u16,
    values: *const Figure,
}

#[repr(C)]
struct Figure {
    id: u32,
    kind: u32,
    value: u64,
    more: usize,
}

/// Una función de una biblioteca, antes de saber cuál.
type Any = unsafe extern "system" fn() -> isize;
type Query = unsafe extern "system" fn(u32, *const SYSTEMTIME, *const SYSTEMTIME, u32, *mut *mut Set) -> u32;
type Free = unsafe extern "system" fn(*mut Set);

struct Table {
    query: Query,
    free: Free,
}

impl Table {
    fn open() -> Result<Table, String> {
        unsafe {
            let lib = LoadLibraryExW(w!("srumapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.message())?;
            let missing = || String::from("esta edición de Windows no da el historial");
            let query = GetProcAddress(lib, s!("SruQueryStats")).ok_or_else(missing)?;
            let free = GetProcAddress(lib, s!("SruFreeRecordSet")).ok_or_else(missing)?;
            // SAFETY: comprobado en la CI con una cuenta corriente y con un administrador.
            Ok(Table { query: std::mem::transmute::<Any, Query>(query), free: std::mem::transmute::<Any, Free>(free) })
        }
    }

    /// Lo anotado entre dos momentos, solo de la cuenta de quien lo pide.
    fn read(&self, which: u32, from: u64, to: u64, mut each: impl FnMut(u64, Record)) -> Result<(), String> {
        const OWN: u32 = 1;
        let time = |v| system_time(v).map_err(|e| e.message());
        let mut set = std::ptr::null_mut();
        let r = unsafe { (self.query)(which, &time(from)?, &time(to)?, OWN, &mut set) };
        if r != 0 {
            return Err(WIN32_ERROR(r).to_hresult().message());
        }
        if set.is_null() {
            return Ok(());
        }
        unsafe {
            let all =
                if (*set).all.is_null() { &[][..] } else { std::slice::from_raw_parts((*set).all, (*set).n as usize) };
            for e in all.iter().filter(|e| !e.who.is_null() && !e.values.is_null()) {
                let values = std::slice::from_raw_parts(e.values, e.n as usize);
                let of = |id: u32| match values.iter().find(|v| v.id == id) {
                    Some(v) if v.kind == 0 => v.value & 0xFFFF_FFFF,
                    Some(v) if v.kind == 1 => v.value,
                    _ => 0,
                };
                let mut r =
                    Record { who: e.who.to_string().unwrap_or_default(), package: e.kind == 2, ..Record::default() };
                match which {
                    SPENT => r.cycles = of(0) + of(1),
                    NET => r.net = of(3) + of(4),
                    _ => r.notices = of(1),
                }
                let mut at = FILETIME::default();
                let _ = SystemTimeToFileTime(&e.time, &mut at);
                each((at.dwHighDateTime as u64) << 32 | at.dwLowDateTime as u64, r);
            }
            (self.free)(set);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_lo_que_anota_windows() {
        let h = read().unwrap();
        println!("{} programas desde {:?}, red {}", h.programs.len(), h.since, !h.without_net);
        for p in &h.programs {
            println!("  {} | {} | {} ms, {} de red, {} de avisos", p.name, p.path, p.cpu_ms, p.net, p.notices);
        }
        assert!(h.since.is_some());
        // Los que siguen en el equipo están donde se dice, y ninguno sale dos veces.
        let there = |p: &&Program| p.cpu_ms > 0 && std::path::Path::new(&p.path).is_file();
        assert!(h.programs.iter().filter(there).count() > 3);
        let mut ids: Vec<&str> = h.programs.iter().map(|p| p.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), h.programs.len());
        assert!(h.programs.iter().all(|p| !p.path.starts_with(r"\Device") && !p.name.contains('\\')));
        // Nadie ha usado más procesador del que hay en dos meses.
        assert!(h.programs.iter().all(|p| p.cpu_ms < 62 * 24 * 3600 * 1000 * 256));
    }

    #[test]
    fn la_hora_se_dice_como_la_de_aqui() {
        // 25 de diciembre de 2026 a mediodía: el mismo día en casi todo el mundo.
        let noon = 134_426_736_000_000_000;
        assert_eq!(local_day(noon).unwrap().0, 2026);
        assert!(clock_mhz() > 500);
    }
}
