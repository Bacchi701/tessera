//! Iconos de ventanas y programas convertidos a píxeles.

use crate::surface::Pixels;
use crate::win::{self, wide};
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result};

/// Icono del ejecutable o, si no tiene, el que declara la ventana.
pub fn of_window(h: HWND, path: &str, side: u32) -> Option<Pixels> {
    of_file(path, side).or_else(|| from_icon(declared(h)?, side))
}

/// El primer icono de un ejecutable.
pub fn of_file(path: &str, side: u32) -> Option<Pixels> {
    let units = wide(path);
    let mut name = [0u16; 260];
    if path.is_empty() || units.len() > name.len() {
        return None;
    }
    name[..units.len()].copy_from_slice(&units);
    let mut icon = [HICON::default()];
    let n = unsafe { PrivateExtractIconsW(&name, 0, side as i32, side as i32, Some(&mut icon), None, 0) };
    if n == 0 || n == u32::MAX || icon[0].is_invalid() {
        return None;
    }
    let out = from_icon(icon[0], side);
    let _ = unsafe { DestroyIcon(icon[0]) };
    out
}

/// El icono es del otro programa: no se destruye.
fn declared(h: HWND) -> Option<HICON> {
    unsafe {
        for which in [ICON_BIG, ICON_SMALL2] {
            let mut out = 0usize;
            let ask = (WPARAM(which as usize), LPARAM(0));
            SendMessageTimeoutW(h, WM_GETICON, ask.0, ask.1, SMTO_ABORTIFHUNG, 50, Some(&mut out));
            if out != 0 {
                return Some(HICON(out as _));
            }
        }
        let c = GetClassLongPtrW(h, GCLP_HICON);
        (c != 0).then_some(HICON(c as _))
    }
}

fn header(side: u32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Un icono a su tamaño de verdad, sin agrandarlo: solo se reduce si pasa de `max`.
pub fn natural(icon: HICON, max: u32) -> Option<Pixels> {
    let side = unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let mut b = BITMAP::default();
        // Uno de un solo color trae las dos mitades en la misma máscara.
        let from = if i.hbmColor.is_invalid() { i.hbmMask } else { i.hbmColor };
        GetObjectW(from.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        b.bmWidth.clamp(1, 256) as u32
    };
    let p = from_icon(icon, side)?;
    Some(if side > max { framed(p, max) } else { p })
}

/// En medio de un cuadro de ese lado, si mide menos. Si mide más, encogido.
pub fn framed(p: Pixels, side: u32) -> Pixels {
    if p.side == side { p } else { Pixels { side, data: fit(&p.data, p.side, p.side, side) } }
}

fn from_icon(icon: HICON, side: u32) -> Option<Pixels> {
    // Se dibuja sobre negro y sobre blanco: la diferencia da la opacidad también
    // en los iconos antiguos, que solo traen una máscara.
    let paint = |back: u8| unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &header(side), DIB_RGB_COLORS, &mut bits, None, 0);
        let len = (side * side * 4) as usize;
        let out = bmp.ok().and_then(|bmp| {
            let old = SelectObject(dc, bmp.into());
            std::ptr::write_bytes(bits as *mut u8, back, len);
            let drawn = DrawIconEx(dc, 0, 0, icon, side as i32, side as i32, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            let v = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            drawn.ok().map(|_| v)
        });
        let _ = DeleteDC(dc);
        out
    };
    let (mut black, white) = (paint(0)?, paint(255)?);
    for (b, w) in black.as_chunks_mut::<4>().0.iter_mut().zip(white.as_chunks::<4>().0) {
        let gap = (0..3).map(|i| w[i].saturating_sub(b[i])).max().unwrap_or(0);
        b[3] = 255 - gap;
        (0..3).for_each(|i| b[i] = b[i].min(b[3]));
    }
    Some(Pixels { side, data: black })
}

/// Convierte un mapa de bits de Windows y lo destruye.
pub fn from_bitmap(bmp: HBITMAP, side: u32) -> Option<Pixels> {
    let out = unsafe {
        let mut b = BITMAP::default();
        GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            None
        } else {
            let mut info = header(w as u32);
            info.bmiHeader.biHeight = -h;
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let n = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            (n == h).then_some((px, w as u32, h as u32))
        }
    };
    let _ = unsafe { DeleteObject(bmp.into()) };
    let (mut px, w, h) = out?;
    if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    } else if px.as_chunks::<4>().0.iter().any(|p| p[..3].iter().any(|c| *c > p[3])) {
        for p in px.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = (*c as u32 * a / 255) as u8);
        }
    }
    Some(Pixels { side, data: fit(&px, w, h, side) })
}

/// Una imagen guardada en un archivo, estirada o encogida hasta llenar el cuadro. Hace
/// falta COM en el hilo.
pub fn of_picture(path: &Path, side: u32) -> Option<Pixels> {
    let name = wide(&path.display().to_string());
    squared(side, |wic| unsafe {
        wic.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
    })
}

/// Lo mismo con una que da otro programa.
pub fn of_stream(from: &IStream, side: u32) -> Option<Pixels> {
    squared(side, |wic| unsafe { wic.CreateDecoderFromStream(from, std::ptr::null(), WICDecodeMetadataCacheOnDemand) })
}

/// De las que no son cuadradas, el centro.
fn squared(side: u32, open: impl Fn(&IWICImagingFactory) -> Result<IWICBitmapDecoder>) -> Option<Pixels> {
    let read = || unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut picture: IWICBitmapSource = open(&wic)?.GetFrame(0)?.cast()?;
        let (mut w, mut h) = (0, 0);
        picture.GetSize(&mut w, &mut h)?;
        if w != h {
            let (cut, least) = (wic.CreateBitmapClipper()?, w.min(h));
            let [x, y] = [w, h].map(|long| ((long - least) / 2) as i32);
            cut.Initialize(&picture, &WICRect { X: x, Y: y, Width: least as i32, Height: least as i32 })?;
            picture = cut.cast()?;
        }
        let sized = wic.CreateBitmapScaler()?;
        sized.Initialize(&picture, side, side, WICBitmapInterpolationModeHighQualityCubic)?;
        let out = wic.CreateFormatConverter()?;
        let (format, colors) = (&GUID_WICPixelFormat32bppPBGRA, WICBitmapPaletteTypeCustom);
        out.Initialize(&sized, format, WICBitmapDitherTypeNone, None, 0.0, colors)?;
        let mut data = vec![0u8; (side * side * 4) as usize];
        out.CopyPixels(std::ptr::null(), side * 4, &mut data)?;
        Result::Ok(data)
    };
    read().ok().map(|data| Pixels { side, data })
}

/// Reduce promediando y centra lo que sea menor que el hueco.
fn fit(px: &[u8], w: u32, h: u32, side: u32) -> Vec<u8> {
    if (w, h) == (side, side) {
        return px.to_vec();
    }
    let mut out = vec![0u8; (side * side * 4) as usize];
    let big = w.max(h);
    let (tw, th) = if big > side { (w * side / big, h * side / big) } else { (w, h) };
    let (ox, oy) = ((side - tw) / 2, (side - th) / 2);
    for y in 0..th {
        for x in 0..tw {
            let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1));
            let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1));
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 4) as usize;
                    (0..4).for_each(|c| sum[c] += px[i + c] as u32);
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            let i = (((y + oy) * side + x + ox) * 4) as usize;
            (0..4).for_each(|c| out[i + c] = (sum[c] / n) as u8);
        }
    }
    out
}

/// Icono de una ventana para el almacén de imágenes; nunca falla por completo.
pub fn or_blank(h: isize, path: &str, side: u32) -> Pixels {
    of_window(win::hwnd(h), path, side).unwrap_or_else(|| {
        // Un cuadro discreto en lugar de un hueco vacío.
        let mut data = vec![0u8; (side * side * 4) as usize];
        let (a, b) = (side / 6, side - side / 6);
        for y in a..b {
            for x in a..b {
                let i = ((y * side + x) * 4) as usize;
                data[i..i + 4].copy_from_slice(&[110, 104, 100, 255]);
            }
        }
        Pixels { side, data }
    })
}
