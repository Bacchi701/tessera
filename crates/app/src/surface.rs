//! Ventanas propias: barra, widgets y paneles. Se dibujan con Direct2D por CPU sobre un
//! mapa de bits y se entregan a DWM una sola vez por cambio. No se crea un
//! dispositivo de GPU, que por sí solo ocuparía decenas de MB, y en reposo el
//! coste es cero.

use crate::win::{self, wide};
use std::cell::RefCell;
use std::collections::HashMap;
use tessera_core::geom::Rect;
use tessera_core::ui::{Align, Color, Font, Measure, Op, RectF, Scene};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub const CLASS: PCWSTR = w!("TesseraSurface");

pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    formats: RefCell<HashMap<(String, u32, u16), IDWriteTextFormat>>,
    images: RefCell<HashMap<u64, ID2D1Bitmap>>,
}

/// Imagen cuadrada en BGRA con el color multiplicado por la opacidad.
pub struct Pixels {
    pub side: u32,
    pub data: Vec<u8>,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let target = Self::target(&d2d)?;
            Ok(Self { d2d, dwrite, target, formats: RefCell::default(), images: RefCell::default() })
        }
    }

    unsafe fn target(d2d: &ID2D1Factory) -> Result<ID2D1DCRenderTarget> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let t = d2d.CreateDCRenderTarget(&props)?;
        // ClearType necesita un fondo opaco; en ventanas translúcidas se usa gris.
        t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(t)
    }

    /// Descarta lo que dependa de una configuración anterior.
    pub fn clear_cache(&self) {
        self.formats.borrow_mut().clear();
    }

    pub fn has_image(&self, id: u64) -> bool {
        self.images.borrow().contains_key(&id)
    }

    pub fn add_image(&self, id: u64, p: &Pixels) {
        if p.side == 0 || p.data.len() != (p.side * p.side * 4) as usize {
            return;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U { width: p.side, height: p.side };
        let made = unsafe { self.target.CreateBitmap(size, Some(p.data.as_ptr() as _), p.side * 4, &props) };
        if let Ok(b) = made {
            self.images.borrow_mut().insert(id, b);
        }
    }

    pub fn keep_images(&self, keep: impl Fn(u64) -> bool) {
        self.images.borrow_mut().retain(|id, _| keep(*id));
    }

    fn format(&self, f: &Font) -> Result<IDWriteTextFormat> {
        let key = (f.family.clone(), f.size.to_bits(), f.weight);
        if let Some(t) = self.formats.borrow().get(&key) {
            return Ok(t.clone());
        }
        let family = wide(&f.family);
        let t = unsafe {
            let t = self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(f.weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                f.size,
                w!("es"),
            )?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&t)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            t.SetTrimming(&trim, &sign)?;
            t
        };
        self.formats.borrow_mut().insert(key, t.clone());
        Ok(t)
    }

    fn layout(&self, text: &str, f: &Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.dwrite.CreateTextLayout(&units, &self.format(f)?, w, h) }
    }

    unsafe fn draw(&self, scene: &Scene, scale: f32) -> Result<()> {
        let t = &self.target;
        t.BeginDraw();
        t.SetTransform(&Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: 0.0, m32: 0.0 });
        t.Clear(Some(&D2D1_COLOR_F::default()));
        let mut result = Ok(());
        for op in &scene.ops {
            result = self.op(op);
            if result.is_err() {
                break;
            }
        }
        // EndDraw debe llamarse siempre para dejar el destino utilizable.
        t.EndDraw(None, None).and(result)
    }

    unsafe fn op(&self, op: &Op) -> Result<()> {
        let t = &self.target;
        let brush = |c: &Color| t.CreateSolidColorBrush(&color(*c), None);
        match op {
            Op::Rect { rect, radius, color } => {
                let r = rectf(*rect);
                let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0);
                if radius > 0.0 {
                    let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
                    t.FillRoundedRectangle(&rr, &brush(color)?);
                } else {
                    t.FillRectangle(&r, &brush(color)?);
                }
            }
            Op::Text { rect, text, font, color, align } => {
                let l = self.layout(text, font, rect.w, rect.h)?;
                l.SetTextAlignment(match align {
                    Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                    Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                })?;
                let at = Vector2 { x: rect.x, y: rect.y };
                t.DrawTextLayout(at, &l, &brush(color)?, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
            Op::Ring { rect, thickness, fraction, color } => {
                let r = (rect.w.min(rect.h) - thickness) / 2.0;
                if r <= 0.0 {
                    return Ok(());
                }
                let c = Vector2 { x: rect.x + rect.w / 2.0, y: rect.y + rect.h / 2.0 };
                if *fraction >= 1.0 {
                    let e = D2D1_ELLIPSE { point: c, radiusX: r, radiusY: r };
                    t.DrawEllipse(&e, &brush(color)?, *thickness, None);
                    return Ok(());
                }
                let angle = fraction * std::f32::consts::TAU;
                let g = self.d2d.CreatePathGeometry()?;
                let s = g.Open()?;
                s.BeginFigure(Vector2 { x: c.x, y: c.y - r }, D2D1_FIGURE_BEGIN_HOLLOW);
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 { x: c.x + r * angle.sin(), y: c.y - r * angle.cos() },
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if *fraction > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                });
                s.EndFigure(D2D1_FIGURE_END_OPEN);
                s.Close()?;
                t.DrawGeometry(&g, &brush(color)?, *thickness, None);
            }
            Op::Image { rect, image } => {
                if let Some(b) = self.images.borrow().get(image) {
                    let mode = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
                    t.DrawBitmap(b, Some(&rectf(*rect)), 1.0, mode, None);
                }
            }
            Op::Graph { points, base, color } => {
                let (Some(first), Some(last)) = (points.first(), points.last()) else { return Ok(()) };
                let v = |p: &(f32, f32)| Vector2 { x: p.0, y: p.1 };
                let path = |fill: bool| -> Result<ID2D1PathGeometry> {
                    let g = self.d2d.CreatePathGeometry()?;
                    let s = g.Open()?;
                    s.BeginFigure(v(first), if fill { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                    points[1..].iter().for_each(|p| s.AddLine(v(p)));
                    if fill {
                        s.AddLine(Vector2 { x: last.0, y: *base });
                        s.AddLine(Vector2 { x: first.0, y: *base });
                    }
                    s.EndFigure(if fill { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                    s.Close()?;
                    Ok(g)
                };
                t.FillGeometry(&path(true)?, &brush(&color.faded(0.2))?, None);
                t.DrawGeometry(&path(false)?, &brush(color)?, 1.5, None);
            }
        }
        Ok(())
    }
}

impl Measure for Renderer {
    fn text(&self, text: &str, font: &Font) -> (f32, f32) {
        let measure = || -> Result<(f32, f32)> {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { self.layout(text, font, 1e5, 1e5)?.GetMetrics(&mut m)? };
            // Un píxel de margen evita que el redondeo active los puntos suspensivos.
            Ok((m.widthIncludingTrailingWhitespace.ceil() + 1.0, m.height.ceil()))
        };
        measure().unwrap_or((0.0, 0.0))
    }
}

fn color(c: Color) -> D2D1_COLOR_F {
    let f = |v: u8| v as f32 / 255.0;
    D2D1_COLOR_F { r: f(c.r), g: f(c.g), b: f(c.b), a: f(c.a) }
}

fn rectf(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

/// Mapa de bits del tamaño exacto de la superficie.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    size: (i32, i32),
}

impl Canvas {
    fn new(w: i32, h: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => Ok(Self { dc, bitmap, old: SelectObject(dc, bitmap.into()), size: (w, h) }),
                Err(e) => {
                    let _ = DeleteDC(dc);
                    Err(e)
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Surface {
    pub hwnd: HWND,
    pub monitor: isize,
    pub scale: f32,
    pub visible: bool,
    pub scene: Scene,
    pub rect: Rect,
    /// Color con el que se marca lo que hay bajo el puntero.
    pub hover: Color,
    /// Opacidad y desplazamiento vertical, para aparecer y desaparecer.
    pub alpha: u8,
    pub offset: i32,
    /// Dónde está el puntero y sobre qué elemento.
    pointer: Option<(f32, f32)>,
    lit: Option<usize>,
    canvas: Option<Canvas>,
}

impl Surface {
    pub fn new(monitor: isize, scale: f32, top: bool) -> Result<Self> {
        let top = if top { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
        Self::create(monitor, scale, WS_EX_NOACTIVATE | top)
    }

    /// Panel que recibe el teclado.
    pub fn panel(monitor: isize, scale: f32) -> Result<Self> {
        Self::create(monitor, scale, WS_EX_TOPMOST)
    }

    fn create(monitor: isize, scale: f32, ex: WINDOW_EX_STYLE) -> Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | ex,
                CLASS,
                w!("Tessera"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(win::instance()),
                None,
            )?
        };
        Ok(Self {
            hwnd,
            monitor,
            scale,
            visible: false,
            scene: Scene::default(),
            rect: Rect::default(),
            hover: Color::default(),
            alpha: 255,
            offset: 0,
            pointer: None,
            lit: None,
            canvas: None,
        })
    }

    /// Pinta solo si cambió algo. Devuelve si hubo trabajo.
    pub fn present(&mut self, r: &Renderer, rect: Rect, scene: Scene) -> Result<bool> {
        if self.canvas.is_some() && rect == self.rect && scene == self.scene {
            return Ok(false);
        }
        self.rect = rect;
        self.scene = scene;
        self.lit = self.under_pointer();
        self.render(r).map(|_| true)
    }

    fn under_pointer(&self) -> Option<usize> {
        let (x, y) = self.pointer?;
        self.scene.hits.iter().rposition(|h| h.rect.contains(x, y))
    }

    /// Sigue al puntero, en píxeles de la ventana. `None` cuando sale.
    pub fn point(&mut self, r: &Renderer, at: Option<(i32, i32)>) -> Result<bool> {
        self.pointer = at.map(|(x, y)| (x as f32 / self.scale, y as f32 / self.scale));
        let lit = self.under_pointer();
        if lit == self.lit || self.canvas.is_none() {
            return Ok(false);
        }
        self.lit = lit;
        self.render(r).map(|_| true)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&tessera_core::ui::Hit> {
        self.scene.hit(x as f32 / self.scale, y as f32 / self.scale)
    }

    fn render(&mut self, r: &Renderer) -> Result<()> {
        let size = (self.rect.w.clamp(1, 16384), self.rect.h.clamp(1, 16384));
        if self.canvas.as_ref().is_none_or(|c| c.size != size) {
            self.canvas = None;
            self.canvas = Some(Canvas::new(size.0, size.1)?);
        }
        let dc = self.canvas.as_ref().map(|c| c.dc).unwrap_or_default();
        let area = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
        let drawn = unsafe {
            r.target.BindDC(dc, &area).and_then(|_| match (self.lit, self.pointer) {
                (Some(_), Some((x, y))) => {
                    let mut lit = self.scene.clone();
                    lit.highlight(x, y, self.hover);
                    r.draw(&lit, self.scale)
                }
                _ => r.draw(&self.scene, self.scale),
            })
        };
        if let Err(e) = drawn {
            self.canvas = None;
            return Err(e);
        }
        self.update()
    }

    /// Entrega lo dibujado con la opacidad y el sitio actuales.
    pub fn update(&self) -> Result<()> {
        let Some(c) = &self.canvas else { return Ok(()) };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: self.alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT { x: self.rect.x, y: self.rect.y + self.offset }),
                Some(&SIZE { cx: c.size.0, cy: c.size.1 }),
                Some(c.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    pub fn show(&mut self, on: bool) {
        if self.visible != on {
            self.visible = on;
            let _ = unsafe { ShowWindow(self.hwnd, if on { SW_SHOWNA } else { SW_HIDE }) };
        }
    }

    pub fn stack(&self, after: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, flags) };
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
