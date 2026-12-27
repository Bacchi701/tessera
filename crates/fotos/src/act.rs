//! Lo que el visor le pide a Windows: borrar, imprimir, poner de fondo, abrir con otro programa y
//! elegir una foto. Cada cosa la hace otro proceso que termina con ella, porque Windows carga para
//! eso decenas de bibliotecas: aquí se quedarían en la memoria y pararían la ventana.

use crate::decode::Codecs;
use std::ffi::OsString;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tessera_app::{frame, log, programs, replace, win};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, HSTRING, IUnknown, PCWSTR, Ref, Result, implement, w};

/// Con este código termina el proceso si lo ha borrado para siempre.
const GONE: i32 = 2;
/// Lo que puede pasar entre una ventana del asistente de imprimir y la siguiente.
const CLOSED: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// A la Papelera.
    Delete,
    Print,
    Wallpaper,
    /// Con otro programa, el que se elija.
    With,
    /// Elegir otra foto, empezando por esa carpeta.
    Choose,
}

pub struct Done {
    pub job: Job,
    pub target: PathBuf,
    /// Salió bien, y nadie lo canceló.
    pub ok: bool,
    /// Borrada para siempre: no ha pasado por la Papelera.
    pub gone: bool,
    /// La que se eligió.
    pub chosen: Option<PathBuf>,
}

impl Job {
    const ORDERS: [(Job, &str); 5] = [
        (Job::Delete, "--papelera"),
        (Job::Print, "--imprimir"),
        (Job::Wallpaper, "--fondo"),
        (Job::With, "--abrir-con"),
        (Job::Choose, "--elegir"),
    ];

    pub fn parse(order: &str) -> Option<Job> {
        Self::ORDERS.into_iter().find(|(_, o)| *o == order).map(|(job, _)| job)
    }
    fn order(self) -> &'static str {
        Self::ORDERS.into_iter().find(|(job, _)| *job == self).map_or("", |(_, o)| o)
    }
}

/// Lo manda hacer y avisa cuando termina.
pub fn start(job: Job, target: PathBuf, done: impl FnOnce(Done) + Send + 'static) {
    let body = move || {
        let run = || {
            let mut c = Command::new(std::env::current_exe()?);
            c.arg(job.order()).arg(&target).creation_flags(CREATE_NO_WINDOW.0);
            let child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
            // Quien recibió el clic es el visor, y así lo que salga puede ponerse delante.
            let _ = unsafe { AllowSetForegroundWindow(child.id()) };
            child.wait_with_output()
        };
        let (code, chosen) = match run() {
            Ok(o) => (o.status.code(), unpack(&o.stdout)),
            Err(e) => {
                log::line(&format!("{job:?}: {e}"));
                (None, None)
            }
        };
        let gone = code == Some(GONE);
        done(Done { job, target, ok: gone || code == Some(0), gone, chosen });
    };
    let _ = std::thread::Builder::new().name("encargo".into()).spawn(body);
}

fn pack(path: &Path) -> Vec<u8> {
    path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect()
}

fn unpack(out: &[u8]) -> Option<PathBuf> {
    let units: Vec<u16> = out.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    (!units.is_empty()).then(|| OsString::from_wide(&units).into())
}

/// El trabajo de ese proceso. Devuelve con qué código termina.
pub fn run(job: Job, target: &Path) -> i32 {
    let done = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok()
        .and_then(|_| programs::owner())
        .and_then(|owner| {
            let file = HSTRING::from(target);
            match job {
                Job::Delete => return delete(owner, &file),
                Job::Print => print(owner, &file)?,
                Job::Wallpaper => wallpaper(&file)?,
                Job::With => with(owner, &file)?,
                Job::Choose => {
                    let all = choose(owner, &file)?.as_deref().map(pack).unwrap_or_default();
                    std::io::stdout().write_all(&all)?;
                }
            }
            Ok(0)
        });
    match done {
        Ok(code) => code,
        // Cerrar la ventana sin elegir nada, o decir que no, no es un fallo.
        Err(e) if [ERROR_CANCELLED.to_hresult(), COPYENGINE_E_USER_CANCELLED].contains(&e.code()) => 1,
        Err(e) => {
            log::line(&format!("{job:?}: {}", e.message()));
            1
        }
    }
}

/// Lo que Windows dice de un borrado.
#[derive(Default)]
struct Fate {
    /// Solo se quería saber qué haría: se le para antes de que borre nada.
    trial: bool,
    recycles: AtomicBool,
    binned: AtomicBool,
}

#[implement(IFileOperationProgressSink)]
struct Watch(Arc<Fate>);

type Item<'a> = Ref<'a, IShellItem>;

impl IFileOperationProgressSink_Impl for Watch_Impl {
    fn PreDeleteItem(&self, how: u32, _: Item) -> Result<()> {
        self.0.recycles.store(how & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0, Relaxed);
        if self.0.trial { Err(E_ABORT.into()) } else { Ok(()) }
    }
    fn PostDeleteItem(&self, _: u32, _: Item, _: HRESULT, binned: Item) -> Result<()> {
        self.0.binned.store(binned.is_some(), Relaxed);
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Item, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Si no puede ir a la Papelera se pregunta siempre antes. Cuando no cabe lo hace Windows; con ella
/// apagada no preguntaría, y por eso se mira primero si iría.
fn delete(owner: HWND, file: &HSTRING) -> Result<i32> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(file, None)?;
        let all = |fate: &Arc<Fate>, how: FILEOPERATION_FLAGS| {
            let all: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            all.SetOperationFlags(how)?;
            all.SetOwnerWindow(owner)?;
            all.DeleteItem(&item, &IFileOperationProgressSink::from(Watch(fate.clone())))?;
            all.PerformOperations()?;
            all.GetAnyOperationsAborted()
        };
        let trial = Arc::new(Fate { trial: true, ..Default::default() });
        let _ = all(&trial, FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NO_UI);
        let how = if trial.recycles.load(Relaxed) {
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING
        } else if for_good(file) {
            FOF_NOCONFIRMATION
        } else {
            return Ok(1);
        };
        let fate = Arc::new(Fate::default());
        Ok(match all(&fate, how)?.as_bool() {
            true => 1,
            false if fate.binned.load(Relaxed) => 0,
            false => GONE,
        })
    }
}

fn for_good(file: &HSTRING) -> bool {
    let file = file.to_string_lossy();
    let name = file.rsplit('\\').next().unwrap_or_default();
    let text = if frame::settings().spanish {
        format!("¿Borrar «{name}» para siempre?\n\nNo puede ir a la Papelera.")
    } else {
        format!("Delete “{name}” permanently?\n\nIt can't go to the Recycle Bin.")
    };
    replace::say(&text, MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK
}

/// Con el asistente de Windows para fotos, sea cual sea el programa con el que se abren.
fn print(owner: HWND, file: &HSTRING) -> Result<()> {
    unsafe {
        // El asistente va en este proceso y en otro hilo. Mientras dure, tiene esto en la mano.
        let mut held = 0;
        let mut alive: Option<IUnknown> = None;
        SHCreateThreadRef(&mut held, &mut alive)?;
        SHSetInstanceExplorer(alive.as_ref());
        let mut kind = HKEY::default();
        RegOpenKeyExW(HKEY_CLASSES_ROOT, w!(r"SystemFileAssociations\image"), None, KEY_READ, &mut kind).ok()?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_CLASSKEY,
            hwnd: owner,
            lpVerb: w!("print"),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            hkeyClass: kind,
            ..Default::default()
        };
        let done = ShellExecuteExW(&mut info);
        let _ = RegCloseKey(kind);
        SHSetInstanceExplorer(None::<&IUnknown>);
        drop(alive);
        done?;
        let held = &raw const held;
        // Cuándo tenía abierto algo que atender, la última vez.
        let mut last = None;
        while held.read_volatile() > 0 {
            MsgWaitForMultipleObjectsEx(None, 200, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if is_open() {
                last = Some(Instant::now());
            } else if last.is_some_and(|t| t.elapsed() > CLOSED) {
                // Mientras imprime enseña su ventana. Sin ella solo espera a una impresora que no
                // contesta, y al salir como siempre también podrían esperarla las bibliotecas de
                // su fabricante.
                let _ = TerminateProcess(GetCurrentProcess(), 0);
            }
        }
        Ok(())
    }
}

/// Este proceso enseña una ventana con su barra de título: el asistente, o algo que pregunta.
fn is_open() -> bool {
    let me = std::process::id();
    let shown = |h| unsafe { IsWindowVisible(h) }.as_bool() && win::style(h).0.contains(WS_CAPTION);
    win::top_level().into_iter().any(|h| win::pid(h) == me && shown(h))
}

fn wallpaper(file: &HSTRING) -> Result<()> {
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        desktop.SetWallpaper(None, file)
    }
}

/// Solo esta vez: con cuál se abren siempre se elige en la Configuración de Windows.
fn with(owner: HWND, file: &HSTRING) -> Result<()> {
    let what = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), oaifInFlags: OAIF_EXEC, ..Default::default() };
    unsafe { SHOpenWithDialog(Some(owner), &what) }
}

fn choose(owner: HWND, dir: &HSTRING) -> Result<Option<PathBuf>> {
    unsafe {
        let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let kinds = Codecs::new()?.extensions();
        let kinds = HSTRING::from(kinds.iter().map(|k| format!("*.{k}")).collect::<Vec<_>>().join(";"));
        let name = HSTRING::from(if frame::settings().spanish { "Fotos" } else { "Photos" });
        ask.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(kinds.as_ptr()) }])?;
        ask.SetOptions(ask.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
        if let Ok(at) = SHCreateItemFromParsingName::<_, _, IShellItem>(dir, None) {
            let _ = ask.SetFolder(&at);
        }
        ask.Show(Some(owner))?;
        let path = ask.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chosen = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(chosen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_ruta_va_y_vuelve() {
        // También las que Windows admite y no son texto correcto.
        let odd = PathBuf::from(OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD800, 0x1F4F, 0x61]));
        for path in [PathBuf::from(r"C:\Fotos\Ñandú 🦤.jpg"), odd] {
            assert_eq!(unpack(&pack(&path)), Some(path));
        }
        assert_eq!(unpack(&[]), None);
    }

    #[test]
    fn cada_encargo_tiene_su_orden() {
        for (job, order) in Job::ORDERS {
            assert_eq!((Job::parse(order), job.order()), (Some(job), order));
            // Las de abrir y enseñar en su carpeta las atiende la parte común.
            assert!(programs::How::parse(order).is_none());
        }
        assert_eq!(Job::parse(r"C:\foto.jpg"), None);
    }
}
