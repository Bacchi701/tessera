//! Lo que enseña Windows: su menú entero, las propiedades, con qué abrir un archivo y con quién compartirlo. Ahí entra
//! el código de todos los programas que se han apuntado a esos menús, y por eso va en un proceso que acaba con ello.

use crate::{apps, items, recents};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::CString;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use tessera_app::{log, programs, side, win};
use tessera_core::browse_menu::{App, Verb};
use tessera_core::route;
use windows::ApplicationModel::DataTransfer::{DataPackageOperation, DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{OleFlushClipboard, OleInitialize};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, IUnknown, Interface, Owned, PCSTR, PCWSTR, PSTR, Ref, Result, factory, w};

/// Lo que se le dice al programa para que solo haga esto.
pub const ORDER: &str = "--windows";
/// Cómo llama Windows en su menú a las propiedades, a quitar algo de los recientes y de los favoritos, y a expulsar.
const SHEET: &str = "properties";
const FORGET: &str = "remove";
const UNSTAR: &str = "unpinfromhomefile";
const EJECT: &str = "eject";
/// El inicio de su explorador.
const HOME: PCWSTR = w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}");
/// Los números que puede dar a lo que hay en él.
const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
/// Lo que se espera al menú, o a la ventana de las propiedades. Lo que haya apuntado en ellos un programa roto podría no
/// acabar nunca.
const BUILDS: Duration = Duration::from_secs(30);
/// Lo que se queda después de lo último que se ha visto: hay quien sigue con ello en otro hilo y no lo dice.
const AFTER: Duration = Duration::from_secs(3);
/// Lo que se espera a lo que dice que no ha acabado, si no enseña ninguna ventana.
const ALONE: Duration = Duration::from_secs(60);
/// Lo que se espera a la ventana de compartir, y lo más que se está con ella: puede que nadie diga que ha acabado.
const ASKS: Duration = Duration::from_secs(10);
const SHARES: Duration = Duration::from_secs(600);

#[derive(Serialize, Deserialize)]
pub struct Order {
    /// La ventana a la que se vuelve.
    pub from: isize,
    pub task: Task,
}

#[derive(Serialize, Deserialize)]
pub enum Task {
    /// Con qué se pueden abrir los archivos que acaban así.
    Apps(String),
    /// Que se abran con ese programa. Si no se dice cuál, Windows pregunta con qué abrir uno.
    With {
        paths: Vec<String>,
        app: Option<App>,
    },
    Properties(Vec<String>),
    /// El menú de esos archivos o, si no hay ninguno, el de la carpeta.
    Menu {
        folder: String,
        paths: Vec<String>,
        /// Dónde sale, en la pantalla.
        at: (i32, i32),
        /// Con lo que solo sale con Mayús.
        more: bool,
        /// Se les puede cambiar el nombre.
        renames: bool,
    },
    /// Con quién se comparten, y cómo los llama la ventana.
    Share {
        paths: Vec<String>,
        title: String,
    },
    /// Que no salgan más entre los recientes de Windows, o entre sus favoritos.
    Forget {
        paths: Vec<String>,
        stars: bool,
    },
    /// Que se vacíe la Papelera, si se le dice que sí a Windows.
    Empty,
    /// Que esa unidad se pueda quitar del equipo.
    Eject(String),
}

/// En qué ha quedado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Said {
    /// Lo ha hecho Windows, o no se ha elegido nada.
    Done,
    /// Se ha elegido algo que hace el explorador.
    Chosen(Verb),
    Failed,
}

/// Se lo encarga a ese proceso, y no espera más que a que conteste. Si se cae antes, es que no ha podido.
pub fn ask(o: &Order) -> Said {
    answer(o).unwrap_or(Said::Failed)
}

/// Con qué se pueden abrir los que acaban así, si se puede saber.
pub fn apps(ext: String) -> Option<Vec<App>> {
    answer(&Order { from: 0, task: Task::Apps(ext) })
}

fn answer<T: DeserializeOwned>(o: &Order) -> Option<T> {
    let said = programs::question(&[ORDER.as_ref()], |to| Ok(serde_json::to_writer(to, o)?));
    serde_json::from_slice(&said).ok()
}

// ------------------------------------------------------------------ el proceso

/// Hace lo que le pidan.
pub fn serve() {
    let Ok(Order { from, task }) = serde_json::from_reader(std::io::stdin().lock()) else { return };
    if matches!(task, Task::Share { .. }) {
        // Si ya va como los demás, no cambia nada.
        let _ = lower();
    }
    let done = unsafe { OleInitialize(None) }.and_then(|()| match task {
        Task::Apps(ext) => apps::all(&ext).map(|all| _ = side::tell(&all)),
        Task::Forget { paths, stars } => forget(&paths, stars).map(|()| say(Said::Done)),
        Task::Empty => empty(win::hwnd(from)).map(|()| say(Said::Done)),
        task => show(win::hwnd(from), task),
    });
    if let Err(e) = done {
        log::line(&format!("explorador: Windows no ha podido: {}", e.code()));
        say(Said::Failed);
    }
    // Al salir como siempre podría esperar a las bibliotecas de otros.
    side::leave();
}

/// Lo que enseña alguna ventana.
fn show(from: HWND, task: Task) -> Result<()> {
    follow_theme();
    let owner = programs::owner()?;
    let s = Stage::new(owner, from);
    match task {
        Task::With { paths, app } => s.leaves(Shows::There, || with(owner, &paths, app.as_ref())),
        Task::Properties(paths) => {
            let menu = Open::new(owner, "", &paths, CMF_NORMAL)?;
            s.leaves(Shows::Here, || menu.run(SHEET, None, None, [false; 2]))
        }
        Task::Menu { folder, paths, at, more, renames } => {
            let how = [(CMF_EXTENDEDVERBS, more), (CMF_CANRENAME, renames), (CMF_ITEMMENU, !paths.is_empty())];
            let how = how.into_iter().filter(|h| h.1).fold(CMF_NORMAL, |all, h| all | h.0);
            Open::new(owner, &folder, &paths, how)?.choose(&s, at)
        }
        Task::Share { paths, title } => share(&s, &paths, title.into()),
        Task::Eject(path) => {
            let menu = Open::new(owner, "", &[path], CMF_NORMAL)?;
            s.leaves(Shows::Maybe, || menu.run(EJECT, None, None, [false; 2]))
        }
        Task::Apps(_) | Task::Forget { .. } | Task::Empty => Ok(()),
    }
}

/// Contesta, y quien ha hecho el encargo deja de esperar.
fn say(what: Said) {
    let _ = side::tell(&what);
    programs::answered();
}

/// Que lo que enseñe Windows vaya oscuro si lo van los programas, como en su Explorador. Es `SetPreferredAppMode`, que
/// no está en ninguna lista y que usan casi todos por su número.
pub fn follow_theme() {
    type Set = unsafe extern "system" fn(i32) -> i32;
    const ALLOW_DARK: i32 = 1;
    let set: Option<Set> = unsafe { win::optional(w!("uxtheme.dll"), PCSTR(135 as *const u8)) };
    if let Some(set) = set {
        unsafe { set(ALLOW_DARK) };
    }
}

/// Qué ventana sale con lo que se ha pedido.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    /// Una de este proceso.
    Here,
    /// Una de otro.
    There,
    /// No se sabe, y puede que ninguna.
    Maybe,
}

impl Shows {
    fn of(verb: &str) -> Self {
        match verb {
            SHEET => Self::Here,
            "openas" => Self::There,
            _ => Self::Maybe,
        }
    }

    /// Lo que se sigue delante, para cederle el sitio.
    fn hold(self) -> Duration {
        match self {
            Self::Here => BUILDS,
            Self::There => Duration::from_secs(5),
            Self::Maybe => Duration::from_millis(1500),
        }
    }
}

/// Lo que tienen en la mano, mientras trabajan, los hilos que empieza Windows en este proceso.
pub struct Held {
    count: *const i32,
    own: Option<IUnknown>,
}

impl Held {
    pub fn new() -> Result<Self> {
        // Alguno podría soltarlo después de que se haya ido este.
        let count: *mut i32 = Box::leak(Box::new(0));
        let mut own = None;
        unsafe {
            SHCreateThreadRef(count, &mut own)?;
            SHSetInstanceExplorer(own.as_ref());
        }
        Ok(Self { count, own })
    }

    pub fn is_busy(&self) -> bool {
        let own = i32::from(self.own.is_some());
        unsafe { self.count.read_volatile() > own }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { SHSetInstanceExplorer(None::<&IUnknown>) };
    }
}

/// La ventana desde la que se hace todo, que no se ve, y a la que se vuelve.
struct Stage {
    owner: HWND,
    from: HWND,
    /// Ha llegado a estar delante.
    was_front: bool,
}

impl Stage {
    fn new(owner: HWND, from: HWND) -> Self {
        let own = Self { owner, from, was_front: false };
        Self { was_front: own.is_front(), ..own }
    }

    fn is_front(&self) -> bool {
        unsafe { GetForegroundWindow() == self.owner }
    }

    /// Le devuelve el teclado a quien lo tenía, si nadie más lo ha cogido.
    fn back(&self) {
        if self.is_front() {
            win::to_front(self.from);
        }
    }

    /// Hace algo que puede seguir en otros hilos de este proceso, contesta y espera a que acaben.
    fn leaves(&self, shows: Shows, f: impl FnOnce() -> Result<()>) -> Result<()> {
        let held = Held::new()?;
        programs::notice();
        f()?;
        // Si tiene que salir aquí una ventana, no se contesta hasta que está.
        let mut owes = shows == Shows::Here;
        if !owes {
            say(Said::Done);
        }
        let start = Instant::now();
        // Cuándo se ha visto por última vez una ventana suya.
        let mut last = None;
        loop {
            if programs::has_come() || programs::is_open() {
                last = Some(Instant::now());
                if std::mem::take(&mut owes) {
                    say(Said::Done);
                }
            }
            let quiet = last.unwrap_or(start).elapsed();
            if owes && quiet > BUILDS {
                return Err(ERROR_TIMEOUT.into());
            }
            if !owes && quiet > if held.is_busy() { ALONE } else { AFTER } {
                break;
            }
            let typed = programs::attend(50);
            if self.is_front() {
                if typed || last.is_some() || start.elapsed() > shows.hold() {
                    self.back();
                } else {
                    // Cualquier tecla que se suelte retira el permiso: se renueva cada vez.
                    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                }
            }
        }
        // Lo que se haya copiado se queda copiado.
        let _ = unsafe { OleFlushClipboard() };
        self.back();
        Ok(())
    }
}

/// Decir que no, o cerrar sin elegir nada, no es un fallo.
fn may_cancel(done: Result<()>) -> Result<()> {
    let is_no =
        |e: &windows::core::Error| [ERROR_CANCELLED.to_hresult(), COPYENGINE_E_USER_CANCELLED].contains(&e.code());
    if done.as_ref().is_err_and(is_no) { Ok(()) } else { done }
}

/// Abre unos archivos con un programa o, si no se dice cuál, pregunta con qué abrir uno.
fn with(owner: HWND, paths: &[String], app: Option<&App>) -> Result<()> {
    let first = paths.first().ok_or(E_INVALIDARG)?;
    if let Some(app) = app {
        // Lo que se abra puede ponerse delante.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        return may_cancel(apps::open(owner, paths, app, || Ids::new(paths)?.together()));
    }
    let file = HSTRING::from(first);
    let done = Open::new(owner, "", paths, CMF_NORMAL)?.run("openas", None, None, [false; 2]);
    if done.as_ref().is_err_and(|e| e.code() == ERROR_NO_ASSOCIATION.to_hresult()) {
        // Para un programa o un acceso directo Windows no lo ofrece. Se deja, pero solo por esta vez.
        let what = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), oaifInFlags: OAIF_EXEC, ..Default::default() };
        return may_cancel(unsafe { SHOpenWithDialog(Some(owner), &what) });
    }
    done
}

/// Vacía la Papelera de todas las unidades y espera a que lo haya hecho. Windows lo pregunta delante de la ventana que lo
/// ha pedido.
fn empty(from: HWND) -> Result<()> {
    follow_theme();
    let from = Some(from).filter(|h| unsafe { IsWindow(Some(*h)) }.as_bool());
    let done = may_cancel(unsafe { SHEmptyRecycleBinW(from, None, 0) });
    // Es lo que contesta si no hay nada en ella.
    if done.as_ref().is_err_and(|e| e.code() == E_UNEXPECTED) { Ok(()) } else { done }
}

/// Hace algo que tiene que acabar pronto. Si no, se acaba con todo, y quien espera sabe que no ha podido ser.
fn in_time<T>(f: impl FnOnce() -> T) -> T {
    let (done, is_done) = channel::<()>();
    std::thread::spawn(move || {
        if is_done.recv_timeout(BUILDS) == Err(RecvTimeoutError::Timeout) {
            log::line("explorador: el menú de Windows no llega");
            side::leave();
        }
    });
    let out = f();
    drop(done);
    out
}

// ------------------------------------------------------------------ lo que recuerda Windows

/// Quita unos archivos de sus recientes, o de sus favoritos, y espera a que lo haya hecho. Los archivos siguen donde
/// están.
fn forget(paths: &[String], stars: bool) -> Result<()> {
    let verb = if stars { UNSTAR } else { FORGET };
    in_time(|| {
        for item in home()? {
            let own = unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }.map(win::taken)?;
            if !paths.iter().any(|p| route::is_same(p, &own)) {
                continue;
            }
            // El que es las dos cosas está dos veces, y cada una solo se quita de lo suyo.
            let menu = Open::of(&item)?;
            if menu.has(verb) {
                menu.run(verb, None, None, [false; 2])?;
            }
        }
        if recents::is_rid_of(paths, stars) { Ok(()) } else { Err(ERROR_TIMEOUT.into()) }
    })
}

/// Lo que hay en el inicio de su explorador.
fn home() -> Result<Vec<IShellItem>> {
    unsafe {
        let own: IShellItem = SHCreateItemFromParsingName(HOME, None)?;
        let all: IEnumShellItems = own.BindToHandler(None, &BHID_EnumItems)?;
        let next = || {
            let mut one = [None];
            all.Next(&mut one, None).ok().and(one[0].take())
        };
        Ok(std::iter::from_fn(next).collect())
    }
}

// ------------------------------------------------------------------ compartir

/// Se queda con la confianza de un programa corriente. Con la de administrador, la ventana de compartir no puede leer
/// de aquí lo que se comparte, y sale vacía.
fn lower() -> Result<()> {
    const INTEGRITY: u32 = 0x20;
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT | TOKEN_QUERY, &mut own)?;
        let own = Owned::new(own);
        let (mut sid, mut long) = ([0u32; 17], SECURITY_MAX_SID_SIZE);
        let sid = PSID(sid.as_mut_ptr().cast());
        CreateWellKnownSid(WinMediumLabelSid, None, Some(sid), &mut long)?;
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: INTEGRITY } };
        let long = size_of_val(&label) as u32 + long;
        SetTokenInformation(*own, TokenIntegrityLevel, (&raw const label).cast(), long)
    }
}

/// Lo que se comparte.
struct Shared(IDataObject);
// SAFETY: la ventana de compartir lo pide en el mismo hilo en el que se ha hecho.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// Enseña la ventana con la que se comparte. Quien reciba los archivos los lee de aquí: hay que quedarse hasta que acabe.
fn share(s: &Stage, paths: &[String], title: HSTRING) -> Result<()> {
    let own = Shared(Ids::new(paths)?.together()?);
    // Si ya ha acabado o, si no, es que ha salido.
    let (tell, told) = channel::<bool>();
    let shows = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let from: DataTransferManager = unsafe { shows.GetForWindow(s.owner) }?;
    from.DataRequested(&TypedEventHandler::new(move |_, asked: Ref<DataRequestedEventArgs>| {
        let (own, data) = (&own, asked.ok()?.Request()?.Data()?);
        data.Properties()?.SetTitle(&title)?;
        data.SetRequestedOperation(DataPackageOperation::Copy)?;
        unsafe { data.cast::<IDataObjectProvider>()?.SetDataObject(&own.0) }?;
        let ends = || {
            let tell = tell.clone();
            move || Ok(_ = tell.send(true))
        };
        let (done, gone) = (ends(), ends());
        data.ShareCompleted(&TypedEventHandler::new(move |_, _| done()))?;
        data.ShareCanceled(&TypedEventHandler::new(move |_, _| gone()))?;
        Ok(_ = tell.send(false))
    }))?;
    unsafe { shows.ShowShareUIForWindow(s.owner) }?;
    let start = Instant::now();
    let (mut is_shown, mut over) = (false, None);
    while over.is_none_or(|t: Instant| t.elapsed() < AFTER) && start.elapsed() < SHARES {
        let typed = programs::attend(50);
        for ends in told.try_iter() {
            if ends {
                over = over.or(Some(Instant::now()));
            } else if !std::mem::replace(&mut is_shown, true) {
                say(Said::Done);
            }
        }
        if !is_shown && start.elapsed() > ASKS {
            return Err(ERROR_TIMEOUT.into());
        }
        if typed || over.is_some() {
            s.back();
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ lo que hay en el disco, como lo llama Windows

pub struct Ids(pub Vec<*const ITEMIDLIST>);

impl Ids {
    pub fn new(paths: &[String]) -> Result<Self> {
        let (mut all, mut items) = (Self(vec![]), items::Items::new()?);
        for p in paths {
            let (item, _) = items.of(p)?;
            all.0.push(unsafe { SHGetIDListFromObject(&item) }?);
        }
        Ok(all)
    }

    /// Todo ello junto, para dárselo a otro.
    pub fn together(&self) -> Result<IDataObject> {
        unsafe { SHCreateShellItemArrayFromIDLists(&self.0)?.BindToHandler(None, &BHID_DataObject) }
    }
}

impl Drop for Ids {
    fn drop(&mut self) {
        self.0.iter().for_each(|id| unsafe { CoTaskMemFree(Some(id.cast())) });
    }
}

fn is_folder(path: &str) -> bool {
    items::bits(path).is_some_and(|b| b.contains(FILE_ATTRIBUTE_DIRECTORY))
}

// ------------------------------------------------------------------ el menú

thread_local! {
    /// El que está abierto. Algunos de sus submenús se llenan al abrirlos.
    static OPEN: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let is_its = matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR);
    if is_its && let Some(own) = OPEN.with_borrow(Clone::clone) {
        let mut out = LRESULT(0);
        let done = match own.cast::<IContextMenu3>() {
            Ok(own) => unsafe { own.HandleMenuMsg2(msg, wp, lp, Some(&mut out)) },
            Err(_) => unsafe { own.HandleMenuMsg(msg, wp, lp) },
        };
        if done.is_ok() {
            return out;
        }
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

struct Open {
    owner: HWND,
    all: IContextMenu,
    menu: HMENU,
    /// De cada cosa, si es una carpeta.
    folders: Vec<bool>,
    folder: HSTRING,
    /// Todas ellas, si no están en la misma carpeta.
    apart: Option<IDataObject>,
}

impl Open {
    /// El de esos archivos o, si no hay ninguno, el de la carpeta.
    fn new(owner: HWND, folder: &str, paths: &[String], how: u32) -> Result<Self> {
        in_time(|| {
            let (all, apart) = context(owner, folder, paths)?;
            let menu = unsafe { CreatePopupMenu() }?;
            let folders = paths.iter().map(|p| is_folder(p)).collect();
            Self { owner, all, menu, folders, folder: folder.into(), apart }.fill(how)
        })
    }

    /// El de algo que se tiene ya de Windows, que no se va a enseñar.
    fn of(item: &IShellItem) -> Result<Self> {
        let (all, menu) = unsafe { (item.BindToHandler(None, &BHID_SFUIObject)?, CreatePopupMenu()?) };
        let own = Self { owner: HWND::default(), all, menu, folders: vec![], folder: HSTRING::new(), apart: None };
        own.fill(CMF_NORMAL)
    }

    fn fill(self, how: u32) -> Result<Self> {
        unsafe { self.all.QueryContextMenu(self.menu, 0, FIRST, LAST, how) }.ok()?;
        Ok(self)
    }

    /// Tiene eso, por cómo lo llama Windows.
    fn has(&self, verb: &str) -> bool {
        self.numbers().any(|n| self.name(n).is_some_and(|own| own == verb))
    }

    /// El número de cada cosa que se puede elegir.
    fn numbers(&self) -> impl Iterator<Item = u32> {
        let many = unsafe { GetMenuItemCount(Some(self.menu)) };
        let all = (0..many).filter_map(|i| unsafe { GetMenuItemID(self.menu, i) }.checked_sub(FIRST));
        all.filter(|n| *n <= LAST)
    }

    /// Lo enseña y hace lo que se elija, o contesta si es de lo que hace el explorador.
    fn choose(&self, s: &Stage, at: (i32, i32)) -> Result<()> {
        if s.was_front && !s.is_front() {
            // Mientras llegaba se ha ido a otra cosa.
            say(Said::Done);
            return Ok(());
        }
        unsafe { SetWindowLongPtrW(self.owner, GWLP_WNDPROC, proc as *const () as isize) };
        OPEN.set(self.all.cast().ok());
        let how = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let n = unsafe { TrackPopupMenuEx(self.menu, how.0, at.0, at.1, self.owner, None) }.0;
        let held = [VK_CONTROL, VK_SHIFT].map(|VIRTUAL_KEY(k)| unsafe { GetKeyState(k.into()) } < 0);
        let n = (n as u32).checked_sub(FIRST);
        let name = n.and_then(|n| self.name(n)).unwrap_or_default();
        let own = Verb::of(&name, &self.folders, held[1]);
        match n {
            Some(n) if own.is_none() => s.leaves(Shows::of(&name), || self.run(&name, Some(n), Some(at), held)),
            _ => {
                s.back();
                say(own.map_or(Said::Done, Said::Chosen));
                Ok(())
            }
        }
    }

    /// Cómo llama Windows a un elemento, si lo dice.
    fn name(&self, n: u32) -> Option<String> {
        let mut name = [0u16; 128];
        let to = PSTR(name.as_mut_ptr().cast());
        unsafe { self.all.GetCommandString(n as usize, GCS_VERBW, None, to, name.len() as u32 - 1) }.ok()?;
        Some(String::from_utf16_lossy(name.split(|u| *u == 0).next()?))
    }

    /// Hace uno, por su número o, si no se sabe, por cómo lo llama Windows. `at` es dónde se ha elegido, y `held`, si
    /// estaban apretadas Ctrl y Mayús.
    fn run(&self, name: &str, n: Option<u32>, at: Option<(i32, i32)>, [ctrl, shift]: [bool; 2]) -> Result<()> {
        if name == SHEET
            && let Some(own) = &self.apart
        {
            // El menú también las tiene, pero luego dice que no las hay.
            return unsafe { SHMultiFileProperties(own, 0) };
        }
        let (narrow, wide) = (CString::new(name).unwrap_or_default(), HSTRING::from(name));
        let what = match n {
            // En lugar de un texto, el número.
            Some(n) => (PCSTR(n as usize as *const u8), PCWSTR(n as usize as *const u16)),
            None => (PCSTR(narrow.as_ptr().cast()), PCWSTR(wide.as_ptr())),
        };
        // Lo que se abra puede ponerse delante.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let how = [(CMIC_MASK_PTINVOKE, at.is_some()), (CMIC_MASK_CONTROL_DOWN, ctrl), (CMIC_MASK_SHIFT_DOWN, shift)];
        let (x, y) = at.unwrap_or_default();
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: how.into_iter().filter(|h| h.1).fold(SEE_MASK_UNICODE, |all, h| all | h.0),
            hwnd: self.owner,
            lpVerb: what.0,
            lpVerbW: what.1,
            lpDirectoryW: if self.folder.is_empty() { PCWSTR::null() } else { PCWSTR(self.folder.as_ptr()) },
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT { x, y },
            ..Default::default()
        };
        may_cancel(unsafe { self.all.InvokeCommand((&raw const info).cast()) })
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        OPEN.set(None);
        let _ = unsafe { DestroyMenu(self.menu) };
    }
}

/// El menú de Windows de unos archivos o, si no hay ninguno, el de una carpeta por dentro. Si son de varias carpetas,
/// también todos juntos.
fn context(owner: HWND, folder: &str, paths: &[String]) -> Result<(IContextMenu, Option<IDataObject>)> {
    unsafe {
        let Some(first) = paths.first() else {
            let own: IShellFolder = SHBindToObject(None, Ids::new(&[folder.into()])?.0[0], None)?;
            return Ok((own.CreateViewObject(owner)?, None));
        };
        let all = Ids::new(paths)?;
        let up = route::parent(first);
        let is_near = |p: &String| up.zip(route::parent(p)).is_some_and(|(a, b)| route::is_same(a, b));
        if paths.len() > 1 && !paths.iter().all(is_near) {
            return Ok((SHGetDesktopFolder()?.GetUIObjectOf(owner, &all.0, None)?, Some(all.together()?)));
        }
        let mut names = vec![];
        let mut own: Option<IShellFolder> = None;
        for id in &all.0 {
            let mut name = std::ptr::null_mut();
            own = Some(SHBindToParent(*id, Some(&mut name))?);
            names.push(name.cast_const());
        }
        Ok((own.ok_or(E_INVALIDARG)?.GetUIObjectOf(owner, &names, None)?, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::Drives;
    use crate::place::{Com, OPTIONS, Place, used};
    use std::sync::Arc;
    use std::time::Instant;

    /// Lo que hay en un menú: cómo lo llama Windows, y si lo haría el explorador.
    fn verbs(folder: &str, paths: &[String]) -> Vec<(String, Option<Verb>)> {
        let menu = Open::new(HWND::default(), folder, paths, CMF_CANRENAME).unwrap();
        let names = menu.numbers().filter_map(|n| menu.name(n)).filter(|n| !n.is_empty());
        names.map(|n| (n.clone(), Verb::of(&n, &menu.folders, false))).collect()
    }

    #[test]
    fn los_menus_de_windows() {
        let _com = Com::new();
        let dir = Place::new("menús");
        [r"uno\a.txt", r"uno\b.txt", r"dos\c.txt", r"dos\dentro\d.txt"]
            .iter()
            .for_each(|name| _ = dir.file(name, name));
        let own = |paths: &[&str]| {
            let all = verbs(&dir.at("uno"), &dir.all(paths));
            println!("de {paths:?}: {all:?}");
            let does: Vec<_> = all.iter().filter_map(|v| v.1).collect();
            (does, all.into_iter().map(|v| v.0).collect::<Vec<_>>())
        };
        let has = |names: &[String], name: &str| names.iter().any(|n| n == name);
        // Lo que hace también el explorador se llama como se espera, aunque sean de varias carpetas. Compartir, Windows
        // solo lo ofrece con las de una.
        let usual = [Verb::Cut, Verb::Copy, Verb::Bin, Verb::Rename];
        let shared = [&[Verb::Share][..], &usual].concat();
        for (paths, want) in [
            (&[r"uno\a.txt"][..], &shared[..]),
            (&[r"uno\a.txt", r"uno\b.txt"], &shared),
            (&[r"uno\a.txt", r"dos\c.txt"], &usual),
        ] {
            let (does, names) = own(paths);
            assert_eq!(does, want, "{paths:?}");
            assert!(has(&names, "properties") && has(&names, "open"), "{names:?}");
        }
        let (does, _) = own(&[r"dos\dentro"]);
        assert!(does.contains(&Verb::Open) && usual.iter().all(|v| does.contains(v)), "{does:?}");
        assert!(!does.contains(&Verb::Share), "{does:?}");
        // El de una carpeta por dentro, y el de una unidad entera.
        let (does, names) = own(&[]);
        assert!(does.is_empty() && has(&names, "properties"), "{does:?} {names:?}");
        let all = verbs("", &[r"C:\".into()]);
        println!("de C: {all:?}");
        assert!(all.iter().any(|v| v.0 == "properties"));
        // De lo que ya no está no hay ninguno.
        assert!(Open::new(HWND::default(), &dir.at("uno"), &dir.all(&["no está"]), CMF_NORMAL).is_err());
    }

    /// «Expulsar» sale en las unidades en las que lo ofrece Windows, y en ninguna más.
    #[test]
    fn las_que_se_pueden_expulsar() {
        let _com = Com::new();
        let (to, heard) = channel();
        Arc::new(Drives::default()).look(false, move |all| _ = to.send(all));
        for d in heard.recv_timeout(Duration::from_secs(5)).unwrap() {
            let menu = Open::new(HWND::default(), "", std::slice::from_ref(&d.path), CMF_NORMAL).unwrap();
            println!("se puede expulsar {} ({:?}): {}", d.path, d.disk, d.ejects);
            assert_eq!(d.ejects, menu.has(EJECT), "{d:?}");
        }
    }

    #[test]
    fn se_quitan_de_lo_que_recuerda_windows() {
        let (_alone, _com) = (OPTIONS.lock(), Com::new());
        let p = Place::new("quitar");
        ["a.txt", "b.txt", "c.txt", "d.txt"].iter().for_each(|name| used(&p.file(name, name)));
        p.remembers(&[], &["d.txt", "c.txt", "b.txt", "a.txt"]);
        let forgets = |names: &[&str], stars| {
            let start = Instant::now();
            forget(&p.all(names), stars).unwrap();
            println!("{names:?}, en {:?}", start.elapsed());
        };
        // Lo que ha contestado ya está hecho: no hay que esperar a nada.
        forgets(&["b.txt"], false);
        p.remembers(&[], &["d.txt", "c.txt", "a.txt"]);
        let stars = |name: &str| {
            let menu = Open::new(HWND::default(), "", &p.all(&[name]), CMF_NORMAL).unwrap();
            menu.run("pintohomefile", None, None, [false; 2]).unwrap();
        };
        ["a.txt", "c.txt"].into_iter().for_each(stars);
        p.remembers(&["a.txt", "c.txt"], &["d.txt"]);
        // Los de una lista no son los de la otra.
        forgets(&["c.txt"], true);
        p.remembers(&["a.txt"], &["d.txt", "c.txt"]);
        forgets(&["c.txt", "d.txt"], false);
        p.remembers(&["a.txt"], &[]);
        // Lo que ya no está en ella no es un fallo.
        forgets(&["c.txt", "nada.txt"], false);
        forgets(&["a.txt"], true);
        forgets(&["a.txt"], false);
        p.remembers(&[], &[]);
        assert_eq!(p.tree(), "a.txt=a.txt | b.txt=b.txt | c.txt=c.txt | d.txt=d.txt");
    }
}
