//! Dos cosas que se hacen con las ventanas del Explorador de Windows, y que tienen que seguir valiendo cuando las
//! carpetas se abren con el de Tessera. Las hace el puente ([`crate::bridge`]), que es a quien llama Windows.
//!
//! Dentro de una de esas ventanas, un doble clic en una carpeta entra en ella ahí mismo: [`follow`].
//!
//! Otro programa puede enseñar un archivo elegido en su carpeta, como un navegador lo que acaba de bajar. Abre la
//! carpeta y espera a que haya una ventana que la enseñe para decirle qué elegir; si no hay ninguna, se queda parado
//! veinte segundos. Aquí esa ventana es una que no se ve, y lo que le dicen se le cuenta a Tessera: [`listen`].

use crate::win;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use tessera_core::route;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, BSTR, GUID, HRESULT, HSTRING, Interface, PCWSTR, Ref, Result, implement, w};

/// Lo más que se espera a que el Explorador conteste.
const PATIENCE: Duration = Duration::from_secs(1);
/// Y a que alguien diga qué hay que elegir.
const LONG: Duration = Duration::from_secs(2);
/// Lo dicen de uno en uno: cuando pasa esto sin que digan otro, son todos.
const REST: Duration = Duration::from_millis(50);

/// Algo del disco, como lo nombra Windows.
struct Id(*mut ITEMIDLIST);

impl Id {
    fn of(path: &str) -> Result<Self> {
        let mut id = std::ptr::null_mut();
        unsafe { SHParseDisplayName(&HSTRING::from(path), None, &mut id, 0, None) }?;
        Ok(Self(id))
    }

    /// Todos los nombres que puede tener: por la carpeta del usuario o la unidad en la que está, que Windows cuelga
    /// del escritorio, y por «Este equipo».
    fn all(path: &str) -> Vec<Self> {
        const PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
        let mut all: Vec<_> = [path, &format!(r"{PC}\{path}")].into_iter().flat_map(Self::of).collect();
        all.dedup_by(|a, b| unsafe { ILIsEqual(a.0, b.0) }.as_bool());
        all
    }

    /// Lo que hay dentro de esto con ese otro nombre.
    fn inside(&self, name: *const ITEMIDLIST) -> Self {
        Self(unsafe { ILCombine(Some(self.0), Some(name)) })
    }

    fn path(&self) -> Option<String> {
        unsafe { SHGetNameFromIDList(self.0, SIGDN_FILESYSPATH) }.ok().map(win::taken)
    }

    fn value(&self) -> Result<VARIANT> {
        unsafe { InitVariantFromBuffer(self.0 as *const c_void, ILGetSize(Some(self.0))) }
    }
}

impl Drop for Id {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

// ------------------------------------------------- entrar en la misma ventana

/// Si lo que se abre es lo que hay elegido en la ventana del Explorador de Windows que está delante, que entre ella.
/// Devuelve si lo ha hecho. Con Ctrl no: así se pide otra ventana.
pub fn follow(folder: &str) -> bool {
    let front = unsafe { GetForegroundWindow() };
    if win::class(front) != "CabinetWClass" || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0 {
        return false;
    }
    let (say, hear) = channel();
    let (front, folder) = (win::id(front), folder.to_string());
    // Si no contesta, ese hilo se va con el programa.
    std::thread::spawn(move || {
        let _ = say.send(enter(win::hwnd(front), &folder));
    });
    matches!(hear.recv_timeout(PATIENCE), Ok(Ok(true)))
}

fn enter(front: HWND, folder: &str) -> Result<bool> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        // Cada pestaña cuenta como una ventana, y la primera es la que se ve.
        let tab = FindWindowExW(Some(front), None, w!("ShellTabWindowClass"), None)?;
        for i in 0..windows.Count()? {
            let Ok(one) = windows.Item(&VARIANT::from(i)).and_then(|w| w.cast::<IWebBrowser2>()) else { continue };
            if one.HWND().is_ok_and(|h| h.0 != front.0 as isize) {
                continue;
            }
            let browser: IShellBrowser = one.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            if browser.GetWindow()? != tab {
                continue;
            }
            let view: IFolderView = browser.QueryActiveShellView()?.cast()?;
            if view.ItemCount(SVGIO_SELECTION)? != 1 {
                return Ok(false);
            }
            let picked: IShellItemArray = view.Items(SVGIO_SELECTION)?;
            if !leads(&picked.GetItemAt(0)?, folder) {
                return Ok(false);
            }
            // Está en otro programa, y Windows no pasa a otro lo que no está: lo que no se dice va vacío.
            let empty = VARIANT::default();
            let no = Some(&raw const empty);
            return one.Navigate2(&Id::of(folder)?.value()?, no, no, no, no).map(|()| true);
        }
    }
    Ok(false)
}

/// Es esa carpeta, o un acceso directo a ella.
fn leads(item: &IShellItem, folder: &str) -> bool {
    let is = |i: &IShellItem| {
        let path = unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) };
        path.is_ok_and(|p| route::is_same(&win::taken(p), folder))
    };
    is(item) || unsafe { item.BindToHandler::<_, IShellItem>(None, &BHID_LinkTargetItem) }.is_ok_and(|to| is(&to))
}

// ------------------------------------------------- enseñar un archivo elegido

/// Lo que le han dicho a la ventana que no se ve.
struct Asked {
    window: isize,
    folder: Id,
    /// Las rutas de lo que hay que elegir, y cuándo se dijo la última. Nada si ya se han contado.
    paths: Vec<String>,
    last: Option<Instant>,
}

thread_local! {
    /// Windows llama a esa ventana desde el mismo hilo que la ha hecho.
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// Hace como que enseña esa carpeta y espera a que alguien le diga qué hay que elegir en ella. Se lo cuenta a `tell`,
/// entero cada vez.
pub fn listen(folder: &str, mut tell: impl FnMut(&[String])) -> Result<()> {
    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let names = Id::all(folder);
        let (class, me) = (w!("TesseraCarpeta"), win::instance());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: me,
            lpszClassName: class,
            ..Default::default()
        });
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, class, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None)?;
        ASKED.set(Some(Asked { window: win::id(h), folder: Id::of(folder)?, paths: vec![], last: None }));
        let window: IDispatch = IWebBrowser2::from(Window).cast()?;
        // Quien espera la busca por uno solo de los nombres, y no se sabe por cuál.
        let signed: Vec<_> = names.iter().map(|name| sign(&windows, &window, h, name)).collect();
        if signed.iter().any(Result::is_ok) {
            wait(&mut tell);
        }
        for number in signed.iter().flatten() {
            let _ = windows.Revoke(*number);
        }
        let _ = DestroyWindow(h);
        ASKED.set(None);
        signed.into_iter().collect::<Result<Vec<_>>>().map(drop)
    }
}

/// Apunta esa ventana en la lista de Windows como la que enseña eso. Devuelve su número.
fn sign(windows: &IShellWindows, window: &IDispatch, h: HWND, name: &Id) -> Result<i32> {
    let (at, root) = (name.value()?, VARIANT::default());
    unsafe {
        // Sin decir antes que viene, los que ya esperan no se enteran.
        let coming = windows.RegisterPending(GetCurrentThreadId() as i32, &at, &root, SWC_BROWSER)?;
        // Es el mismo número.
        let done = windows.Register(window, win::id(h) as i32, SWC_BROWSER).and_then(|n| windows.OnNavigate(n, &at));
        // Si se quedara apuntada sin venir, los siguientes la esperarían.
        done.inspect_err(|_| drop(windows.Revoke(coming))).map(|()| coming)
    }
}

fn wait(tell: &mut impl FnMut(&[String])) {
    let (start, mut m) = (Instant::now(), MSG::default());
    let mut latest = start;
    while latest.elapsed() < LONG {
        let last = ASKED.with_borrow(|a| a.as_ref().and_then(|a| a.last));
        latest = last.unwrap_or(latest);
        let left = match last {
            Some(at) if at.elapsed() >= REST => {
                let paths = ASKED.with_borrow_mut(|a| {
                    let a = a.as_mut()?;
                    a.last = None;
                    Some(a.paths.clone())
                });
                tell(&paths.unwrap_or_default());
                continue;
            }
            Some(at) => REST.saturating_sub(at.elapsed()),
            None => LONG.saturating_sub(latest.elapsed()),
        };
        unsafe {
            MsgWaitForMultipleObjectsEx(None, left.as_millis() as u32 + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
}

/// Lo que Windows ve de esa ventana: que es de las que enseñan carpetas, y a quién decirle qué elegir. Sin lo de
/// `Agile`, llamaría desde otros hilos.
#[implement(IWebBrowser2, IServiceProvider, Agile = false)]
struct Window;
/// Lo que hay dentro.
#[implement(IDispatch, IServiceProvider, Agile = false)]
struct Document;
#[implement(IShellView, Agile = false)]
struct View;

/// Lo que se puede pedir y aquí no hace falta.
macro_rules! no {
    ($($name:ident($($arg:ty),*) $(-> $out:ty)?;)*) => {$(
        fn $name(&self $(, _: $arg)*) -> Result<no!(= $($out)?)> { Err(E_NOTIMPL.into()) }
    )*};
    (=) => { () };
    (= $out:ty) => { $out };
}

macro_rules! dispatch {
    ($name:ident) => {
        impl IDispatch_Impl for $name {
            fn GetTypeInfoCount(&self) -> Result<u32> {
                Ok(0)
            }
            no! {
                GetTypeInfo(u32, u32) -> ITypeInfo;
                GetIDsOfNames(*const GUID, *const PCWSTR, u32, u32, *mut i32);
                Invoke(
                    i32, *const GUID, u32, DISPATCH_FLAGS, *const DISPPARAMS, *mut VARIANT, *mut EXCEPINFO, *mut u32
                );
            }
        }
        impl IServiceProvider_Impl for $name {
            fn QueryService(&self, _: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
                unsafe { IShellView::from(View).query(iid, out).ok() }
            }
        }
    };
}
dispatch!(Window_Impl);
dispatch!(Document_Impl);

fn window() -> isize {
    ASKED.with_borrow(|a| a.as_ref().map_or(0, |a| a.window))
}

impl IWebBrowser_Impl for Window_Impl {
    fn Document(&self) -> Result<IDispatch> {
        Ok(Document.into())
    }
    no! {
        GoBack(); GoForward(); GoHome(); GoSearch(); Refresh(); Refresh2(*const VARIANT); Stop();
        Navigate(&BSTR, *const VARIANT, *const VARIANT, *const VARIANT, *const VARIANT);
        Application() -> IDispatch; Parent() -> IDispatch; Container() -> IDispatch;
        TopLevelContainer() -> VARIANT_BOOL; Type() -> BSTR; Busy() -> VARIANT_BOOL;
        Left() -> i32; SetLeft(i32); Top() -> i32; SetTop(i32);
        Width() -> i32; SetWidth(i32); Height() -> i32; SetHeight(i32);
        LocationName() -> BSTR; LocationURL() -> BSTR;
    }
}

impl IWebBrowserApp_Impl for Window_Impl {
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        // Windows pondría delante la que se le dijera. La que hay que ver ya la pone Tessera.
        Err(E_FAIL.into())
    }
    no! {
        Quit(); ClientToWindow(*mut i32, *mut i32); PutProperty(&BSTR, &VARIANT); GetProperty(&BSTR) -> VARIANT;
        Name() -> BSTR; FullName() -> BSTR; Path() -> BSTR; Visible() -> VARIANT_BOOL; SetVisible(VARIANT_BOOL);
        StatusBar() -> VARIANT_BOOL; SetStatusBar(VARIANT_BOOL); StatusText() -> BSTR; SetStatusText(&BSTR);
        ToolBar() -> i32; SetToolBar(i32); MenuBar() -> VARIANT_BOOL; SetMenuBar(VARIANT_BOOL);
        FullScreen() -> VARIANT_BOOL; SetFullScreen(VARIANT_BOOL);
    }
}

impl IWebBrowser2_Impl for Window_Impl {
    no! {
        Navigate2(*const VARIANT, *const VARIANT, *const VARIANT, *const VARIANT, *const VARIANT);
        QueryStatusWB(OLECMDID) -> OLECMDF; ExecWB(OLECMDID, OLECMDEXECOPT, *const VARIANT, *mut VARIANT);
        ShowBrowserBar(*const VARIANT, *const VARIANT, *const VARIANT); ReadyState() -> READYSTATE;
        Offline() -> VARIANT_BOOL; SetOffline(VARIANT_BOOL); Silent() -> VARIANT_BOOL; SetSilent(VARIANT_BOOL);
        RegisterAsBrowser() -> VARIANT_BOOL; SetRegisterAsBrowser(VARIANT_BOOL);
        RegisterAsDropTarget() -> VARIANT_BOOL; SetRegisterAsDropTarget(VARIANT_BOOL);
        TheaterMode() -> VARIANT_BOOL; SetTheaterMode(VARIANT_BOOL);
        AddressBar() -> VARIANT_BOOL; SetAddressBar(VARIANT_BOOL); Resizable() -> VARIANT_BOOL;
        SetResizable(VARIANT_BOOL);
    }
}

impl IOleWindow_Impl for View_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(win::hwnd(window()))
    }
    no! { ContextSensitiveHelp(BOOL); }
}

impl IShellView_Impl for View_Impl {
    fn SelectItem(&self, name: *const ITEMIDLIST, how: u32) -> Result<()> {
        let has = |flag: _SVSIF| how & flag.0 as u32 != 0;
        ASKED.with_borrow_mut(|a| {
            let Some(a) = a else { return };
            if has(SVSI_DESELECTOTHERS) {
                a.paths.clear();
            }
            if has(SVSI_SELECT) && !name.is_null() {
                a.paths.extend(a.folder.inside(name).path());
                a.last = Some(Instant::now());
            }
        });
        Ok(())
    }
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        E_NOTIMPL
    }
    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }
    no! {
        EnableModeless(BOOL); Refresh(); DestroyViewWindow(); SaveViewState();
        CreateViewWindow(Ref<IShellView>, *const FOLDERSETTINGS, Ref<IShellBrowser>, *const RECT) -> HWND;
        GetCurrentInfo() -> FOLDERSETTINGS; AddPropertySheetPages(u32, LPFNSVADDPROPSHEETPAGE, LPARAM);
        GetItemObject(&_SVGIO, *const GUID, *mut *mut c_void);
    }
}
