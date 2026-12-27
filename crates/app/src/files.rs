//! Los archivos del inicio. Windows ya tiene un índice de ellos: lo consulta un proceso aparte,
//! que nace al escribir y termina al cerrarse el inicio, con todo lo que Windows carga para ello.
//!
//! Lo escrito le llega por su entrada y no por la línea de órdenes, que cualquier programa
//! puede leer, y no se apunta en ningún sitio.

use crate::{log, paths};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::mem::offset_of;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};
use tessera_core::files::{self, Answer, Found, KEPT, Question};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Search::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::AssocIsDangerous;
use windows::core::{GUID, HSTRING, Interface, PWSTR, w};

/// Orden con la que se arranca el proceso que busca.
pub const ORDER: &str = "--buscar";

// ------------------------------------------------------------ quien pregunta

/// El proceso que busca. Al soltarlo, termina.
pub struct Search(Arc<Mutex<Talk>>);

#[derive(Default)]
struct Talk {
    child: Option<Child>,
    /// Lo que se preguntó mientras arrancaba.
    early: Option<Question>,
    /// El número de lo último que se preguntó.
    last: u32,
    answer: Option<Answer>,
    over: bool,
}

fn lock(t: &Mutex<Talk>) -> MutexGuard<'_, Talk> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

impl Search {
    /// Lo arranca sin esperar a que esté listo. `wake` se llama desde otro hilo cada vez que
    /// hay una respuesta.
    pub fn open(exe: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let talk = Arc::new(Mutex::new(Talk::default()));
        let mine = talk.clone();
        let run = move || {
            follow(&mine, exe, &wake);
            // No arrancó, o se ha caído: lo último se queda sin archivos.
            let mut t = lock(&mine);
            if !t.over {
                (t.over, t.answer) = (true, Some(Answer { n: t.last, ..Default::default() }));
                drop(t);
                wake();
            }
        };
        let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(run);
        Self(talk)
    }

    pub fn ask(&self, q: Question) -> std::io::Result<()> {
        let mut t = lock(&self.0);
        if t.over {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        t.last = q.n;
        match &mut t.child {
            Some(c) => send(c, &q),
            None => {
                t.early = Some(q);
                Ok(())
            }
        }
    }

    /// La última respuesta que haya llegado, si no se había recogido.
    pub fn answer(&self) -> Option<Answer> {
        lock(&self.0).answer.take()
    }

    pub fn pid(&self) -> Option<u32> {
        lock(&self.0).child.as_ref().map(Child::id)
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let mut t = lock(&self.0);
        t.over = true;
        if let Some(c) = &mut t.child {
            let _ = c.kill();
        }
    }
}

fn send(c: &mut Child, q: &Question) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(q)?;
    line.push(b'\n');
    c.stdin.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?.write_all(&line)
}

/// Arranca el proceso y recoge lo que conteste hasta que termine.
fn follow(talk: &Mutex<Talk>, exe: PathBuf, wake: &impl Fn()) {
    let mut c = Command::new(exe);
    c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = c.creation_flags(CREATE_NO_WINDOW.0).spawn() else { return };
    let Some(output) = child.stdout.take() else { return };
    {
        let mut t = lock(talk);
        if t.over {
            let _ = child.kill();
            return;
        }
        if let Some(q) = t.early.take() {
            let _ = send(&mut child, &q);
        }
        t.child = Some(child);
    }
    for line in BufReader::new(output).lines().map_while(Result::ok) {
        if let Ok(a) = serde_json::from_str(&line) {
            lock(talk).answer = Some(a);
            wake();
        }
    }
}

// ------------------------------------------------------------ quien contesta

/// Trabajo del proceso que busca: una línea por pregunta y otra por respuesta. Si llegan
/// varias mientras busca, se queda con la última.
pub fn serve() {
    let next = Arc::new((Mutex::new(None::<Question>), Condvar::new()));
    let theirs = next.clone();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut index = Index::default();
        loop {
            let q = theirs.0.lock().ok().and_then(|q| theirs.1.wait_while(q, |q| q.is_none()).ok()?.take());
            let Some(q) = q else { break };
            let mut line = serde_json::to_vec(&answer(&mut index, &q)).unwrap_or_default();
            line.push(b'\n');
            let mut out = std::io::stdout().lock();
            if out.write_all(&line).and_then(|()| out.flush()).is_err() {
                break;
            }
        }
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if let (Ok(q), Ok(mut slot)) = (serde_json::from_str(&line), next.0.lock()) {
            *slot = Some(q);
            next.1.notify_one();
        }
    }
    // Se cerró el inicio, o ya no hay Tessera. Sin esperar a una consulta atascada.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}

/// Lo que se le dice en las pruebas en lugar de preguntar a Windows.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Script {
    wait_ms: u64,
    off: bool,
    found: Vec<Found>,
}

fn answer(index: &mut Index, q: &Question) -> Answer {
    let script = std::env::var_os("TESSERA_STATE_DIR").and_then(|_| paths::load::<Script>("archivos.json"));
    let (off, all) = match script {
        Some(s) => {
            std::thread::sleep(Duration::from_millis(s.wait_ms));
            (s.off, s.found)
        }
        None if turned_off() => (true, vec![]),
        None => (false, index.look(&q.text)),
    };
    Answer { n: q.n, off, found: present(&q.text, &all) }
}

/// Los que de verdad están, del mejor al peor. El índice tarda en saber que algo se borró.
fn present(text: &str, all: &[Found]) -> Vec<Found> {
    let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let seen = |i: usize| {
        let (f, meta) = (all[i].clone(), std::fs::metadata(&all[i].path).ok()?);
        let folder = meta.is_dir();
        let runs = !folder && f.path.rsplit_once('.').is_some_and(|(_, ext)| runs(ext));
        Some(Found { folder, runs, ..f })
    };
    files::rank(text, all, now).into_iter().filter_map(seen).take(KEPT).collect()
}

/// Lo que Windows da por peligroso y lo que abre un intérprete, si está instalado.
fn runs(ext: &str) -> bool {
    const ALSO: [&str; 9] = ["ahk", "appref-ms", "jar", "pl", "ps1", "py", "pyw", "rb", "sh"];
    ALSO.iter().any(|a| ext.eq_ignore_ascii_case(a))
        || unsafe { AssocIsDangerous(&HSTRING::from(format!(".{ext}"))) }.as_bool()
}

/// Alguien ha desactivado la búsqueda de Windows, o no está. Tessera no la enciende.
fn turned_off() -> bool {
    let (mut start, mut n) = (0u32, 4u32);
    let (key, to) = (w!(r"SYSTEM\CurrentControlSet\Services\WSearch"), Some(&mut start as *mut u32 as _));
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("Start"), RRF_RT_REG_DWORD, None, to, Some(&mut n)) };
    const DISABLED: u32 = 4;
    r == ERROR_FILE_NOT_FOUND || (r == ERROR_SUCCESS && start == DISABLED)
}

/// El lenguaje de siempre de estas consultas, que aquí es SQL.
const DBGUID_DEFAULT: GUID = GUID::from_u128(0xC8B521FB_5CF3_11CE_ADE5_00AA0044773D);
/// Filas que se piden de una vez.
const BATCH: usize = 50;
/// Segundos entre 1601, donde empieza a contar Windows, y 1970.
const EPOCH: u64 = 11_644_473_600;

/// El índice de Windows, con la sesión abierta de una pregunta a otra.
#[derive(Default)]
struct Index {
    session: Option<IDBCreateCommand>,
    failed: bool,
}

/// Dónde deja Windows cada fila.
#[repr(C)]
#[derive(Default)]
struct Row {
    /// La memoria del texto es nuestra desde que llega.
    url: PWSTR,
    changed: FILETIME,
    has_url: u32,
    has_changed: u32,
}

impl Index {
    fn look(&mut self, text: &str) -> Vec<Found> {
        let Some(sql) = files::sql(text, &skipped()) else { return vec![] };
        self.ask(&sql).unwrap_or_else(|e| {
            self.session = None;
            // Una vez basta, y sin lo que se buscaba.
            if !std::mem::replace(&mut self.failed, true) {
                log::line(&format!("búsqueda de archivos: {:#010x}", e.code().0));
            }
            vec![]
        })
    }

    fn ask(&mut self, sql: &str) -> windows::core::Result<Vec<Found>> {
        let session = match self.session.take() {
            Some(s) => s,
            None => connect()?,
        };
        let session = self.session.insert(session);
        let mut out = vec![];
        unsafe {
            let ask: ICommandText = session.CreateCommand(None, &ICommandText::IID)?.cast()?;
            ask.SetCommandText(&DBGUID_DEFAULT, &HSTRING::from(sql))?;
            let mut rows = None;
            ask.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
            let rows: IRowset = rows.ok_or(E_POINTER)?.cast()?;
            let bind = |n, value, status, kind: i32| DBBINDING {
                iOrdinal: n,
                obValue: value,
                obStatus: status,
                dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
                wType: kind as u16,
                ..Default::default()
            };
            let columns = [
                bind(1, offset_of!(Row, url), offset_of!(Row, has_url), DBTYPE_WSTR.0 | DBTYPE_BYREF.0),
                bind(2, offset_of!(Row, changed), offset_of!(Row, has_changed), DBTYPE_FILETIME.0),
            ];
            let mut accessor = HACCESSOR::default();
            let how = DBACCESSOR_ROWDATA.0 as u32;
            rows.cast::<IAccessor>()?.CreateAccessor(how, 2, columns.as_ptr(), 0, &mut accessor, None)?;
            loop {
                let (mut handles, mut got) = ([0usize; BATCH], 0);
                // Windows quiere la dirección de una sola lista; el tamaño de esta dice cuántas
                // filas caben en ella.
                let mut list = [std::ptr::null_mut(); BATCH];
                list[0] = handles.as_mut_ptr();
                rows.GetNextRows(0, 0, &mut got, &mut list)?;
                if got == 0 {
                    return Ok(out);
                }
                for h in &handles[..got.min(BATCH)] {
                    let mut row = Row::default();
                    let read = rows.GetData(*h, accessor, &mut row as *mut Row as _);
                    let ok = |status: u32| read.is_ok() && status == DBSTATUS_S_OK.0 as u32;
                    if ok(row.has_url) && !row.url.is_null() {
                        let url = String::from_utf16_lossy(row.url.as_wide());
                        CoTaskMemFree(Some(row.url.0 as _));
                        let t = (row.changed.dwHighDateTime as u64) << 32 | row.changed.dwLowDateTime as u64;
                        let changed = if ok(row.has_changed) { (t / 10_000_000).saturating_sub(EPOCH) } else { 0 };
                        let same = |path| Found { path, changed, ..Default::default() };
                        out.extend(files::paths(&url).into_iter().map(same));
                    }
                }
                let none = std::ptr::null_mut();
                rows.ReleaseRows(got, handles.as_ptr(), std::ptr::null(), none, none)?;
            }
        }
    }
}

fn connect() -> windows::core::Result<IDBCreateCommand> {
    let to = w!("provider=Search.CollatorDSO;EXTENDED PROPERTIES=\"Application=Windows\"");
    unsafe {
        let open: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
        let mut source = None;
        open.GetDataSource(None, CLSCTX_INPROC_SERVER.0, to, &IDBInitialize::IID, &mut source)?;
        let source: IDBInitialize = source.ok_or(E_POINTER)?.cast()?;
        source.Initialize()?;
        source.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast()
    }
}

/// Lo que guardan los programas y el menú Inicio: Windows también lo tiene en su índice, y no
/// es de nadie que busque algo suyo.
fn skipped() -> Vec<String> {
    let local = std::env::var_os("LOCALAPPDATA").and_then(|p| Some(PathBuf::from(p).parent()?.to_path_buf()));
    let shared = std::env::var_os("ProgramData").map(PathBuf::from);
    [local, shared].into_iter().flatten().filter_map(|p| p.into_os_string().into_string().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabe_que_ejecuta_algo() {
        assert!(["exe", "CMD", "msi", "vbs", "py", "Ps1", "jar"].into_iter().all(runs));
        assert!(!["txt", "pdf", "docx", "jpg", "mp4", "zip", ""].into_iter().any(runs));
    }
}
