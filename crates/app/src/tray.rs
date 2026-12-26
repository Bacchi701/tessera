use crate::app::WM_TRAY;
use crate::win;
use tessera_core::ui::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCSTR, PCWSTR, w};

pub const RELOAD: usize = 1;
pub const EDIT: usize = 2;
pub const PAUSE: usize = 3;
pub const AUTOSTART: usize = 4;
pub const QUIT: usize = 5;
pub const HELPER: usize = 6;

pub struct Tray {
    owner: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(owner: HWND, color: Color) -> Self {
        let t = Self { owner, icon: icon(color).unwrap_or_default() };
        t.add();
        t
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        copy(&mut d.szTip, "Tessera");
        d
    }

    /// También tras reiniciarse el Explorador, que olvida los iconos.
    pub fn add(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data()) };
    }

    pub fn notify(&self, title: &str, text: &str) {
        let mut d = self.data();
        d.uFlags |= NIF_INFO;
        d.dwInfoFlags = NIIF_WARNING;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, text);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    pub fn menu(&self, paused: bool, autostart: bool, helper: bool) -> usize {
        let entries = [
            Entry::Item(EDIT, "Editar configuración"),
            Entry::Item(RELOAD, "Recargar"),
            Entry::Check(PAUSE, "Pausar mosaico", paused),
            Entry::Check(AUTOSTART, "Iniciar con Windows", autostart),
            Entry::Check(HELPER, "Colocar también los programas de administrador", helper),
            Entry::Line,
            Entry::Item(QUIT, "Salir"),
        ];
        popup(self.owner, &entries, None)
    }
}

/// Un renglón de un menú: su número, lo que dice y, en los que se activan, si lo está.
pub enum Entry<'a> {
    Item(usize, &'a str),
    Check(usize, &'a str, bool),
    Line,
    More(&'a str, Vec<Entry<'a>>),
}

fn build(entries: &[Entry]) -> windows::core::Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for e in entries {
            let (flags, id, text) = match e {
                Entry::Item(id, text) | Entry::Check(id, text, false) => (MF_STRING, *id, *text),
                Entry::Check(id, text, true) => (MF_CHECKED, *id, *text),
                Entry::Line => (MF_SEPARATOR, 0, ""),
                Entry::More(text, inner) => (MF_POPUP, build(inner)?.0 as usize, *text),
            };
            // El signo & marcaría una tecla en lugar de verse.
            let text = win::wide(&text.replace('&', "&&"));
            let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
        }
        Ok(menu)
    }
}

/// Los menús solo siguen el modo oscuro de Windows si el programa lo pide, y no hay
/// función pública para pedirlo. Estas solo tienen número; son las que usan el
/// Explorador y los navegadores.
fn follow_dark_mode() {
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let find = |n: usize| GetProcAddress(lib, PCSTR(n as _));
        // RefreshImmersiveColorPolicyState, SetPreferredAppMode y FlushMenuThemes.
        if let (Some(refresh), Some(mode), Some(flush)) = (find(104), find(135), find(136)) {
            const ALLOW_DARK: i32 = 1;
            let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            refresh();
            mode(ALLOW_DARK);
            flush();
        }
    }
}

/// Enseña un menú, junto al puntero si no se dice otro sitio, y espera a que se elija
/// algo. Devuelve 0 si se cierra sin elegir.
pub fn popup(owner: HWND, entries: &[Entry], at: Option<(i32, i32)>) -> usize {
    unsafe {
        follow_dark_mode();
        let Ok(menu) = build(entries) else { return 0 };
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let (x, y) = at.unwrap_or((p.x, p.y));
        // Necesario para que el menú se cierre al hacer clic fuera.
        let _ = SetForegroundWindow(owner);
        let r = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, x, y, None, owner, None);
        let _ = DestroyMenu(menu);
        r.0 as usize
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

fn copy(dst: &mut [u16], s: &str) {
    let max = dst.len() - 1;
    let mut n = 0;
    // Por caracteres completos, para no partir un par sustituto.
    for c in s.chars() {
        let mut b = [0; 2];
        let e = c.encode_utf16(&mut b);
        if n + e.len() > max {
            break;
        }
        dst[n..n + e.len()].copy_from_slice(e);
        n += e.len();
    }
    dst[n] = 0;
}

/// Dibuja el icono (un mosaico) en memoria en vez de cargar un archivo.
fn icon(c: Color) -> windows::core::Result<HICON> {
    const N: i32 = 32;
    let tiles = [(2, 2, 15, 30), (17, 2, 30, 15), (17, 17, 30, 30)];
    let mut px = [0u32; (N * N) as usize];
    let argb = 0xFF00_0000 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
    for (l, t, r, b) in tiles {
        for y in t..b {
            for x in l..r {
                px[(y * N + x) as usize] = argb;
            }
        }
    }
    unsafe {
        let color = CreateBitmap(N, N, 1, 32, Some(px.as_ptr() as _));
        let mask = CreateBitmap(N, N, 1, 1, Some([0u8; (N * N / 8) as usize].as_ptr() as _));
        let r = CreateIconIndirect(&ICONINFO { fIcon: TRUE, hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        r
    }
}
