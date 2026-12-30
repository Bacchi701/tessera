//! Envoltorios pequeños sobre Win32 y clasificación de ventanas.

use std::ffi::c_void;
use tessera_core::geom::Rect;
use tessera_core::ui::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, PCSTR, PCWSTR, PWSTR, w};

pub fn hwnd(id: isize) -> HWND {
    HWND(id as *mut _)
}

pub fn id(h: HWND) -> isize {
    h.0 as isize
}

/// Un texto que ha dado Windows, y que hay que devolverle.
pub fn taken(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _)) };
    s
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn to_rect(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// Una señal de Windows, que se apaga sola al verla: a diferencia de las de Rust, se puede esperar junto con
/// un reloj o con lo que avise Windows.
pub struct Signal(pub HANDLE);

// SAFETY: los manejadores de Windows son del proceso, no de un hilo.
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}

impl Default for Signal {
    fn default() -> Self {
        Self::new()
    }
}

impl Signal {
    pub fn new() -> Self {
        Self(unsafe { CreateEventW(None, false, false, None) }.unwrap_or_default())
    }

    pub fn raise(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Carpeta de Windows, preguntada al sistema y no a las variables de entorno.
pub fn windows_dir() -> std::path::PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())]).into()
}

/// Un texto del registro; vacío si no está. Lo que no se sabe leer sale como «?».
pub fn registry_text(root: HKEY, key: &str, name: PCWSTR) -> String {
    let key = wide(key);
    let mut buf = vec![0u16; 1024];
    let mut n = size_of_val(&buf[..]) as u32;
    let r = unsafe {
        let to = Some(buf.as_mut_ptr() as _);
        RegGetValueW(root, PCWSTR(key.as_ptr()), name, RRF_RT_REG_SZ, None, to, Some(&mut n))
    };
    match r {
        ERROR_SUCCESS => String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').into(),
        ERROR_FILE_NOT_FOUND => String::new(),
        _ => "?".into(),
    }
}

/// La clave existe y no tiene nada dentro.
pub fn is_hollow(root: HKEY, key: PCWSTR) -> bool {
    unsafe {
        let (mut k, mut keys, mut values) = (HKEY::default(), 1u32, 1u32);
        if RegOpenKeyExW(root, key, None, KEY_READ, &mut k) != ERROR_SUCCESS {
            return false;
        }
        let (a, b) = (Some(&raw mut keys), Some(&raw mut values));
        let r = RegQueryInfoKeyW(k, None, None, None, a, None, None, b, None, None, None, None);
        let _ = RegCloseKey(k);
        r == ERROR_SUCCESS && keys == 0 && values == 0
    }
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(|m| HINSTANCE(m.0)).unwrap_or_default()
}

/// Las bibliotecas que se pidan solo por su nombre, también las que pide Windows al abrir
/// un programa, salen de System32 y nunca de la carpeta del ejecutable.
pub fn system_libraries_only() {
    use windows::Win32::System::LibraryLoader::*;
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

/// En los programas que leen lo que puede venir de cualquiera no entran las bibliotecas que otros
/// meten en todos, ni las que no están en el equipo o las dejó algo sin permisos.
pub fn nothing_of_others() {
    // Los valores son los de `PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY` y
    // `PROCESS_MITIGATION_IMAGE_LOAD_POLICY`: nada de otros programas; ni remotas ni de poca
    // confianza, y antes las de Windows.
    for (policy, value) in [(ProcessExtensionPointDisablePolicy, 1u32), (ProcessImageLoadPolicy, 0b111)] {
        let _ = unsafe { SetProcessMitigationPolicy(policy, (&raw const value).cast(), 4) };
    }
}

/// Busca una función que puede faltar en versiones antiguas de Windows.
///
/// # Safety
/// `T` debe ser un puntero a función con la firma exacta de la exportada.
pub unsafe fn optional<T: Copy>(module: PCWSTR, name: PCSTR) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    let module = unsafe {
        windows::Win32::System::LibraryLoader::LoadLibraryExW(
            module,
            None,
            windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .ok()?;
    let f = unsafe { GetProcAddress(module, name) }?;
    Some(unsafe { std::mem::transmute_copy(&f) })
}

/// Una función de `dwmapi.dll` que solo tiene número: las usa Windows para su propio Alt+Tab
/// y no está documentada, así que puede faltar.
///
/// # Safety
/// `T` debe ser un puntero a función con la firma exacta de la que lleva ese número.
pub unsafe fn dwm_numbered<T: Copy>(number: u16) -> Option<T> {
    unsafe { optional(w!("dwmapi.dll"), PCSTR(number as usize as _)) }
}

pub type SharedThumbnail = unsafe extern "system" fn(
    HWND,
    HWND,
    u32,
    *const DWM_THUMBNAIL_PROPERTIES,
    *mut c_void,
    *mut *mut c_void,
    *mut isize,
) -> HRESULT;

/// `DwmpCreateSharedThumbnailVisual`: la imagen viva de una ventana, para DirectComposition.
pub fn shared_thumbnail() -> Option<SharedThumbnail> {
    unsafe { dwm_numbered(147) }
}

/// Un dato de los permisos de este proceso.
fn token<T: Default>(what: TOKEN_INFORMATION_CLASS) -> Option<T> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let (mut v, mut n) = (T::default(), 0);
        let r = GetTokenInformation(token, what, Some(&mut v as *mut T as _), size_of::<T>() as u32, &mut n);
        let _ = CloseHandle(token);
        r.is_ok().then_some(v)
    }
}

/// Se abrió como administrador. Hacen falta las dos cosas: con el control de cuentas apagado
/// todo está elevado, y hay permisos recortados que dicen ser completos.
pub fn elevated() -> bool {
    let full = token::<TOKEN_ELEVATION_TYPE>(TokenElevationType) == Some(TokenElevationTypeFull);
    full && token::<TOKEN_ELEVATION>(TokenElevation).is_some_and(|e| e.TokenIsElevated != 0)
}

/// La cuenta es de administrador, y este proceso va con los permisos corrientes.
pub fn split() -> bool {
    token::<TOKEN_ELEVATION_TYPE>(TokenElevationType) == Some(TokenElevationTypeLimited)
}

/// Identificador del usuario en Windows.
pub fn user_sid() -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut len = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        // u64 para garantizar la alineación de TOKEN_USER.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let r = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len);
        let _ = CloseHandle(token);
        r?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        Authorization::ConvertSidToStringSidW(user.User.Sid, &mut s)?;
        let out = s.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(s.0 as _)));
        Ok(out)
    }
}

pub fn class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn pid(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// Una ventana de su mismo hilo, o ella, se está moviendo o estirando con el ratón o el teclado.
pub fn is_held(h: HWND) -> bool {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let thread = unsafe { GetWindowThreadProcessId(h, None) };
    thread != 0 && unsafe { GetGUIThreadInfo(thread, &mut info) }.is_ok() && info.flags.contains(GUI_INMOVESIZE)
}

/// Ruta completa del ejecutable de una ventana.
pub fn exe_path(h: HWND) -> String {
    path_of(pid(h))
}

/// Ruta completa del ejecutable de un proceso.
pub fn path_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() }
    }
}

pub fn exe(h: HWND) -> String {
    exe_path(h).rsplit('\\').next().unwrap_or_default().to_string()
}

/// Proceso del programa de una ventana, si terminarlo no se lleva por delante el
/// escritorio. Las aplicaciones de la Tienda viven dentro de una ventana ajena.
pub fn app_pid(h: HWND) -> Option<u32> {
    match exe(h).to_lowercase().as_str() {
        "" | "explorer.exe" => None,
        "applicationframehost.exe" => {
            let inner = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) };
            inner.ok().map(pid)
        }
        _ => Some(pid(h)),
    }
}

/// Identificador con el que Windows agrupa la ventana en su barra, si lo declara.
pub fn app_id(h: HWND) -> String {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToString;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    let mut buf = [0u16; 512];
    let read = unsafe {
        SHGetPropertyStoreForWindow::<IPropertyStore>(h)
            .and_then(|s| s.GetValue(&PKEY_AppUserModel_ID))
            .and_then(|v| PropVariantToString(&v, &mut buf))
    };
    if read.is_ok() {
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n]);
        }
    }
    store_id(pid(h))
}

/// Con qué identificador está un proceso en la lista de instalados, si viene en un paquete.
pub fn store_id(pid: u32) -> String {
    let mut buf = [0u16; 512];
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut n = buf.len() as u32;
        let r = windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(
            p,
            &mut n,
            Some(PWSTR(buf.as_mut_ptr())),
        );
        let _ = CloseHandle(p);
        if r == ERROR_SUCCESS {
            String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
        } else {
            String::new()
        }
    }
}

/// Le corresponde un botón en la barra. `hidden` si la ocultó Tessera.
pub fn in_taskbar(h: HWND, hidden: bool) -> bool {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !(hidden || IsWindowVisible(h).as_bool()) {
            return false;
        }
        let (st, ex) = style(h);
        if st.contains(WS_CHILD) || pid(h) == GetCurrentProcessId() || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let app = ex.contains(WS_EX_APPWINDOW);
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        let quiet = ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || owned;
        (app || !quiet) && !is_shell(h) && !is_cloaked(h)
    }
}

pub fn style(h: HWND) -> (WINDOW_STYLE, WINDOW_EX_STYLE) {
    unsafe {
        (
            WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32),
            WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32),
        )
    }
}

fn dwm<T: Default>(h: HWND, attr: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut v = T::default();
    unsafe { DwmGetWindowAttribute(h, attr, &mut v as *mut T as *mut _, size_of::<T>() as u32) }.ok().map(|_| v)
}

pub fn set_dwm(h: HWND, attr: DWMWINDOWATTRIBUTE, value: u32) {
    // Falla sin consecuencias si la ventana es de un proceso elevado.
    let _ = unsafe { DwmSetWindowAttribute(h, attr, &value as *const u32 as *const _, 4) };
}

pub fn is_cloaked(h: HWND) -> bool {
    dwm::<u32>(h, DWMWA_CLOAKED).is_some_and(|c| c != 0)
}

pub fn window_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok().map(|_| from_rect(r))
}

/// Bordes invisibles que Windows añade alrededor del marco visible:
/// izquierda, arriba, derecha, abajo.
pub fn shadow(h: HWND) -> Option<[i32; 4]> {
    let outer = window_rect(h)?;
    let vis = from_rect(dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS)?);
    let m = [vis.x - outer.x, vis.y - outer.y, outer.right() - vis.right(), outer.bottom() - vis.bottom()];
    // Durante una animación de Windows los valores no tienen sentido.
    m.iter().all(|v| (0..=40).contains(v)).then_some(m)
}

/// Un tamaño de ventana sin sus bordes invisibles.
pub fn without_shadow(h: HWND, size: (i32, i32)) -> (i32, i32) {
    let [l, t, r, b] = shadow(h).unwrap_or_default();
    ((size.0 - l - r).max(0), (size.1 - t - b).max(0))
}

pub fn visible_rect(h: HWND) -> Option<Rect> {
    dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS).map(from_rect).or_else(|| window_rect(h))
}

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "ForegroundStaging",
    "MultitaskingViewFrame",
    "TaskListThumbnailWnd",
    "NotifyIconOverflowWindow",
    // Lo que Windows enseña en lugar de un programa que no responde. La de verdad
    // sigue debajo, con su hueco y su botón.
    "Ghost",
];

/// La barra principal del Explorador. Otros programas, y también Tessera, tienen una
/// ventana con su mismo nombre.
pub fn taskbar() -> Option<HWND> {
    let shell = pid(unsafe { GetShellWindow() });
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), None) } {
        // Recién abierto, el Explorador tiene su barra antes que su escritorio.
        if pid(h) == shell || (shell == 0 && exe(h).eq_ignore_ascii_case("explorer.exe")) {
            return Some(h);
        }
        after = Some(h);
    }
    None
}

pub fn is_desktop(h: HWND) -> bool {
    matches!(class(h).as_str(), "Progman" | "WorkerW")
}

pub fn is_shell(h: HWND) -> bool {
    SHELL_CLASSES.contains(&class(h).as_str())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Tile,
    /// Ventana principal de tamaño invariable: ocupa un hueco, centrada en él.
    Fixed,
    Float,
    /// Podría ser gestionable en cuanto tenga título.
    Untitled,
    Skip,
}

pub fn classify(h: HWND) -> Kind {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return Kind::Skip;
        }
        let (st, ex) = style(h);
        if GetAncestor(h, GA_ROOT) != h || st.contains(WS_CHILD) || pid(h) == GetCurrentProcessId() {
            return Kind::Skip;
        }
        let app = ex.contains(WS_EX_APPWINDOW);
        if (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE)) && !app {
            return Kind::Skip;
        }
        if is_shell(h) || is_cloaked(h) {
            return Kind::Skip;
        }
        if window_rect(h).is_none_or(|r| r.w < 2 || r.h < 2) {
            return Kind::Skip;
        }
        if GetWindowTextLengthW(h) == 0 {
            return Kind::Untitled;
        }
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        // Algunos programas usan un diálogo como ventana principal; se reconocen
        // porque se pueden minimizar.
        let dialog = ex.contains(WS_EX_DLGMODALFRAME) && !st.contains(WS_MINIMIZEBOX);
        if owned || dialog || ex.contains(WS_EX_TOPMOST) {
            Kind::Float
        } else if st.contains(WS_THICKFRAME) {
            Kind::Tile
        } else if st.contains(WS_MINIMIZEBOX) {
            // Los diálogos y las pantallas de carga no se pueden minimizar; las
            // ventanas principales, sí.
            Kind::Fixed
        } else {
            Kind::Float
        }
    }
}

/// Tamaño de una ventana, con sus bordes invisibles, cuando no está minimizada. Al
/// recuperarla, Windows avisa antes de devolvérselo, así que no vale con medirla.
pub fn normal_size(h: HWND) -> (i32, i32) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let _ = unsafe { GetWindowPlacement(h, &mut p) };
    let r = from_rect(p.rcNormalPosition);
    (r.w, r.h)
}

/// Tamaño mínimo que declara una ventana, con sus bordes invisibles. Es la misma
/// pregunta que le hace Windows cuando se arrastra su borde, y solo la contesta cuando
/// atiende: `None` si no lo hizo a tiempo.
pub fn min_size(h: HWND, patience_ms: u32) -> Option<(i32, i32)> {
    let mut m = MINMAXINFO::default();
    let lp = LPARAM(&mut m as *mut _ as isize);
    unsafe {
        if SendMessageTimeoutW(h, WM_GETMINMAXINFO, WPARAM(0), lp, SMTO_NORMAL, patience_ms, None).0 == 0 {
            // A un programa de administrador Windows no deja preguntarle.
            return (GetLastError() == ERROR_ACCESS_DENIED).then_some((0, 0));
        }
    }
    let of = |v: i32| v.clamp(0, 16384);
    Some((of(m.ptMinTrackSize.x), of(m.ptMinTrackSize.y)))
}

/// Pone una ventana delante y le da el teclado.
pub fn to_front(h: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        if !SetForegroundWindow(h).as_bool() {
            // Windows solo cede el primer plano a quien recibió la última entrada; un
            // movimiento de ratón nulo cumple ese requisito.
            SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Un aviso de pulsar o de soltar. Lleva dicho dónde, y Windows lo da a menudo antes que el del
/// movimiento que llevó hasta allí: quien solo siguiera los movimientos soltaría lo que arrastra en el
/// sitio anterior. Por eso cada ventana se da, delante de estos, el del movimiento que falta.
pub fn presses(msg: u32) -> bool {
    let down = matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
    down || matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP)
}

/// Si una ventana tiene cogido el ratón. Windows avisa con `WM_CAPTURECHANGED` de que ya no lo tiene
/// también cuando es ella quien lo suelta. Los avisos se atienden después, y para entonces puede
/// haberlo cogido otra vez con la pulsación siguiente, que no hay que dar por acabada.
pub fn has_mouse(h: HWND) -> bool {
    unsafe { GetCapture() == h }
}

/// Un aviso o una pregunta de Tessera, encima de todo. Se ve también si se está usando otro programa:
/// entonces Windows no deja que nadie más se ponga delante, y a `MB_TOPMOST` tampoco le hace caso. Con
/// `MB_SYSTEMMODAL`, la ventana nace ya encima.
pub fn say(text: &str, how: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let how = how | MB_SYSTEMMODAL | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, PCWSTR(wide(text).as_ptr()), w!("Tessera"), how) }
}

/// Enseña u oculta una ventana propia sin cambiar cuál tapa a cuál. `ShowWindow`, además de
/// enseñarla, la pone delante de las demás.
pub fn set_visible(h: HWND, on: bool) {
    let what = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | what;
    let _ = unsafe { SetWindowPos(h, None, 0, 0, 0, 0, flags) };
}

unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
    TRUE
}

/// De arriba abajo en el orden de apilado.
pub fn top_level() -> Vec<HWND> {
    let mut out: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// Las que solo reciben mensajes. Se piden todas de una vez: buscándolas de una en una, si se cierra
/// la última encontrada ya no se puede seguir, y mientras arranca el Explorador se abren y se cierran
/// muchas.
pub fn silent() -> Vec<HWND> {
    // Cuelgan de una que no tiene nombre, y cualquiera de ellas dice cuál es.
    let find = || unsafe {
        let one = FindWindowExW(Some(HWND_MESSAGE), None, None, None).ok()?;
        Some(GetAncestor(one, GA_PARENT)).filter(|h| !h.is_invalid())
    };
    let Some(root) = (0..10).find_map(|_| find()) else { return vec![] };
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(Some(root), Some(each), LPARAM(&mut out as *mut _ as isize));
        out.retain(|h| GetAncestor(*h, GA_PARENT) == root);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub id: isize,
    pub full: Rect,
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(m) };
        TRUE
    }
    let mut out: Vec<HMONITOR> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

pub fn screens() -> Vec<Screen> {
    let mut all: Vec<Screen> = monitors().into_iter().filter_map(screen).collect();
    all.sort_by_key(|s| (s.full.x, s.full.y));
    all
}

fn info(m: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) }.as_bool().then_some(mi)
}

/// La salida a la que está conectada una pantalla, como «\\.\DISPLAY1». Con ese nombre la encuentra otro
/// proceso.
pub fn output_of(id: isize) -> Option<String> {
    let m = monitors().into_iter().find(|m| screen(*m).is_some_and(|s| s.id == id))?;
    output(m)
}

/// La pantalla conectada a esa salida.
pub fn monitor_at(name: &str) -> Option<HMONITOR> {
    monitors().into_iter().find(|m| output(*m).as_deref() == Some(name))
}

fn output(m: HMONITOR) -> Option<String> {
    let name = info(m)?.szDevice;
    Some(String::from_utf16_lossy(name.split(|c| *c == 0).next().unwrap_or_default()))
}

fn screen(m: HMONITOR) -> Option<Screen> {
    let mi = info(m)?;
    let (mut dx, mut dy) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
    // Se identifica por nombre de salida: el manejador cambia al desconectar y
    // volver a conectar un monitor, y sus escritorios no volverían a él.
    let id = mi.szDevice.iter().take_while(|c| **c != 0).fold(5381i32, |h, c| h.wrapping_mul(33) ^ *c as i32);
    Some(Screen {
        id: id as isize,
        full: from_rect(mi.monitorInfo.rcMonitor),
        work: from_rect(mi.monitorInfo.rcWork),
        primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        scale: dx as f32 / 96.0,
    })
}

/// La pantalla en la que cae un sitio, entera.
pub fn screen_at(r: Rect) -> Option<Rect> {
    let r = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let known = unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut mi) };
    known.as_bool().then(|| from_rect(mi.rcMonitor))
}

pub fn monitor_of(h: HWND) -> isize {
    screen(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }).map_or(0, |s| s.id)
}

/// Una ventana que ocupa el monitor entero sin ser una maximizada normal: juego,
/// vídeo o presentación.
pub fn is_fullscreen(h: HWND) -> bool {
    unsafe {
        if h.is_invalid() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || is_shell(h) || is_cloaked(h) {
            return false;
        }
        if pid(h) == GetCurrentProcessId() {
            return false;
        }
        let (st, ex) = style(h);
        if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_TRANSPARENT) {
            return false;
        }
        let zoomed = IsZoomed(h).as_bool();
        if zoomed && st.contains(WS_CAPTION) {
            return false;
        }
        let Some(s) = screen(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) else { return false };
        // Sin nada reservado en los bordes, cualquier maximizada lo ocupa todo.
        if zoomed && s.work == s.full && st.contains(WS_THICKFRAME) {
            return false;
        }
        window_rect(h).is_some_and(|r| r.covers(&s.full))
    }
}

/// Dónde está el puntero.
pub fn pointer() -> (i32, i32) {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// Renglones que avanza la rueda, según la Configuración de Windows.
pub fn wheel_lines() -> f32 {
    let mut n = 3u32;
    let to = Some(&mut n as *mut u32 as _);
    let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, to, Default::default()) };
    n.clamp(1, 30) as f32
}

pub fn colorref(c: Color) -> u32 {
    (c.b as u32) << 16 | (c.g as u32) << 8 | c.r as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    #[test]
    fn cada_pantalla_se_encuentra_por_su_salida() {
        let all = screens();
        assert!(!all.is_empty());
        for s in all {
            let name = output_of(s.id).unwrap();
            assert!(name.starts_with(r"\\.\DISPLAY"), "{name}");
            assert_eq!(monitor_at(&name).and_then(screen), Some(s));
        }
        assert_eq!((output_of(0), monitor_at(r"\\.\DISPLAY99")), (None, None));
    }

    /// Mientras otros programas abren y cierran las suyas, no falta ninguna.
    #[test]
    fn las_de_solo_mensajes_salen_todas() {
        let new = || {
            let (none, at) = (WINDOW_EX_STYLE(0), Some(HWND_MESSAGE));
            unsafe { CreateWindowExW(none, w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, at, None, None, None) }
                .unwrap()
        };
        let ours: Vec<HWND> = (0..3).map(|_| new()).collect();
        let busy = AtomicBool::new(true);
        let missed = std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while busy.load(Relaxed) {
                        let some: Vec<HWND> = (0..20).map(|_| new()).collect();
                        some.into_iter().for_each(|h| drop(unsafe { DestroyWindow(h) }));
                    }
                });
            }
            let missed = (0..500).map(|_| silent()).filter(|all| !ours.iter().all(|h| all.contains(h))).count();
            busy.store(false, Relaxed);
            missed
        });
        assert_eq!(missed, 0, "de 500 veces");
    }
}
