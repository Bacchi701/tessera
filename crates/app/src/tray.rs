use crate::app::WM_TRAY;
use tessera_core::ui::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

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
