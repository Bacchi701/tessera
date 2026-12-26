//! Ventanas propias: barra, widgets y paneles. Se dibujan con Direct2D por CPU sobre un
//! mapa de bits y se entregan a DWM solo cuando algo cambia, y solo la zona que
//! cambió. No se crea un dispositivo de GPU, que por sí solo ocuparía decenas de
//! MB, y en reposo el coste es cero.

use crate::glass::{Glass, Pane, Piece};
use crate::log;
use crate::win::{self, wide};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use tessera_core::anim::{Track, steps};
use tessera_core::command::Command;
use tessera_core::geom::Rect;
use tessera_core::ui::{self, Align, Color, Font, Glow, Measure, Op, RectF, Scene, Scroll};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub const CLASS: PCWSTR = w!("TesseraSurface");

/// Archivos de las letras de serie. Con ellos basta para casi todo, y así no se
/// carga el catálogo de Windows, que ocupa medio mega.
const FONTS: &[&str] = &["SegUIVar.ttf", "SegoeIcons.ttf"];

/// Medidas de texto que se recuerdan antes de empezar de nuevo.
const SIZES: usize = 512;

/// Quien dibuja y mide. Con él se va todo lo que hizo falta cargar: la barra
/// tiene el suyo y cada panel, otro mientras está abierto.
pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    fonts: Option<IDWriteFontCollection>,
    target: ID2D1DCRenderTarget,
    formats: RefCell<HashMap<(String, u32, u16), IDWriteTextFormat>>,
    images: RefCell<HashMap<u64, ID2D1Bitmap>>,
    sizes: RefCell<HashMap<u64, (f32, f32)>>,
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
            let fonts = Self::fonts(&dwrite).ok();
            let target = Self::target(&d2d)?;
            Ok(Self {
                d2d,
                dwrite,
                fonts,
                target,
                formats: RefCell::default(),
                images: RefCell::default(),
                sizes: RefCell::default(),
            })
        }
    }

    /// Colección con solo las letras de [`FONTS`].
    unsafe fn fonts(dwrite: &IDWriteFactory) -> Result<IDWriteFontCollection> {
        let f: IDWriteFactory5 = dwrite.cast()?;
        let set = f.CreateFontSetBuilder()?;
        let dir = win::windows_dir().join("Fonts");
        for name in FONTS {
            let path = wide(&dir.join(name).display().to_string());
            set.AddFontFile(&f.CreateFontFileReference(PCWSTR(path.as_ptr()), None)?)?;
        }
        f.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()
    }

    /// La colección en la que buscar una letra; ninguna es la de Windows.
    fn collection(&self, family: PCWSTR) -> Option<&IDWriteFontCollection> {
        let (mut at, mut exists) = (0, Default::default());
        let own = self.fonts.as_ref()?;
        unsafe { own.FindFamilyName(family, &mut at, &mut exists) }.ok()?;
        exists.as_bool().then_some(own)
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
        self.sizes.borrow_mut().clear();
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
            let family = PCWSTR(family.as_ptr());
            let t = self.dwrite.CreateTextFormat(
                family,
                self.collection(family),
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

    /// Vuelve a pintar una zona del mapa de bits, en píxeles.
    unsafe fn draw(&self, dc: HDC, ops: &[Op], scale: f32, zone: Rect) -> Result<()> {
        let t = &self.target;
        t.BindDC(dc, &win::to_rect(zone))?;
        t.BeginDraw();
        let (x, y) = (zone.x as f32, zone.y as f32);
        let place = |by: f32| {
            t.SetTransform(&Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: -x, m32: -y - by * scale });
        };
        place(0.0);
        t.Clear(Some(&D2D1_COLOR_F::default()));
        let zone = RectF::new(x / scale, y / scale, zone.w as f32 / scale, zone.h as f32 / scale);
        let mut result = Ok(());
        let mut within: Option<Scroll> = None;
        for op in ops {
            if let Op::Scroll(next) = op {
                if within.is_some() {
                    t.PopAxisAlignedClip();
                    place(0.0);
                }
                if let Some(s) = next {
                    t.PushAxisAlignedClip(&rectf(s.clip), D2D1_ANTIALIAS_MODE_ALIASED);
                    place(s.by);
                }
                within = *next;
                continue;
            }
            let all = op.bounds();
            if within.map_or(Some(all), |s| s.seen(&all)).is_some_and(|r| r.meets(&zone)) {
                result = self.op(op);
                if result.is_err() {
                    break;
                }
            }
        }
        if within.is_some() {
            t.PopAxisAlignedClip();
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
            Op::Edge { rect, radius, line, top, bottom } => {
                let stop = |position, c: &Color| D2D1_GRADIENT_STOP { position, color: color(*c) };
                let stops = [stop(0.0, top), stop(1.0, bottom)];
                let stops = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                let down = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { x: rect.x, y: rect.y },
                    endPoint: Vector2 { x: rect.x, y: rect.bottom() },
                };
                let light = t.CreateLinearGradientBrush(&down, None, &stops)?;
                // Se traza por el centro de la línea, que va entera por dentro.
                let r = rect.inset(line / 2.0);
                let radius = (radius - line / 2.0).clamp(0.0, r.w.min(r.h) / 2.0);
                let shape = D2D1_ROUNDED_RECT { rect: rectf(r), radiusX: radius, radiusY: radius };
                t.DrawRoundedRectangle(&shape, &light, *line, None);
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
            Op::Image { rect, image, alpha } => {
                if let Some(b) = self.images.borrow().get(image) {
                    let mode = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
                    t.DrawBitmap(b, Some(&rectf(*rect)), *alpha, mode, None);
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
            Op::Scroll(_) => {}
        }
        Ok(())
    }
}

impl Measure for Renderer {
    fn text(&self, text: &str, font: &Font) -> (f32, f32) {
        // Mientras algo se mueve se pregunta lo mismo en cada cuadro.
        let mut h = DefaultHasher::new();
        (text, &font.family, font.size.to_bits(), font.weight).hash(&mut h);
        let key = h.finish();
        if let Some(known) = self.sizes.borrow().get(&key) {
            return *known;
        }
        let measure = || -> Result<(f32, f32)> {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { self.layout(text, font, 1e5, 1e5)?.GetMetrics(&mut m)? };
            // Un píxel de margen evita que el redondeo active los puntos suspensivos.
            Ok((m.widthIncludingTrailingWhitespace.ceil() + 1.0, m.height.ceil()))
        };
        let size = measure().unwrap_or((0.0, 0.0));
        let mut sizes = self.sizes.borrow_mut();
        if sizes.len() >= SIZES {
            sizes.clear();
        }
        sizes.insert(key, size);
        size
    }
}

/// Devuelve a Windows la memoria que los montones guardan por si vuelve a hacer
/// falta. Se llama después de soltar algo grande.
pub fn give_back() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    use windows::Win32::System::SystemServices::*;
    let what = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    let size = size_of_val(&what);
    let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&what as *const _ as _), size) };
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

/// Lo que tarda en encenderse y en apagarse lo que hay bajo el puntero, en segundos.
const GLOW_IN: f32 = 0.16;
const GLOW_OUT: f32 = 0.32;

/// Un elemento que está respondiendo al ratón.
struct Touched {
    /// Su orden y cuál es entre los que la comparten.
    key: (Command, usize),
    hover: Track,
    press: Track,
}

impl Touched {
    fn moves(&self, now: f64) -> bool {
        self.hover.moves(now) || self.press.moves(now)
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
    /// Responde al ratón poco a poco en vez de golpe.
    pub animated: bool,
    /// Opacidad y desplazamiento vertical, para aparecer y desaparecer.
    pub alpha: u8,
    pub offset: i32,
    /// Con qué se hace el vidrio de detrás, si se puede.
    pub glass: Option<Rc<Glass>>,
    /// Está pegada al borde de la pantalla: lo que falta en las puntas hasta sus botones.
    pub reach: Option<f32>,
    /// Lo que enseña está cambiando poco a poco: enseguida habrá otro dibujo.
    pub lively: bool,
    /// Está encima de las ventanas y les da sombra.
    floats: bool,
    pane: Option<Pane>,
    /// Un panel cambia a menudo y dura poco: conserva su mapa de bits. La barra
    /// solo lo tiene mientras se mueve algo; Windows guarda lo último entregado.
    lasting: bool,
    /// Dónde está el puntero, sobre qué elemento y cuáles siguen respondiendo.
    pointer: Option<(f32, f32)>,
    /// La lista se está moviendo: hasta que pare no se enciende nada.
    sliding: bool,
    lit: Option<(Command, usize)>,
    touched: Vec<Touched>,
    /// Queda algo por dibujar.
    stale: bool,
    /// Lo que hay pintado en `canvas`.
    drawn: Vec<Op>,
    canvas: Option<Canvas>,
}

impl Surface {
    pub fn new(monitor: isize, scale: f32, top: bool) -> Result<Self> {
        let top = if top { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
        Self::create(monitor, scale, WS_EX_NOACTIVATE | top)
    }

    /// Panel o menú, encima de todo. `keyboard` si recibe el teclado.
    pub fn panel(monitor: isize, scale: f32, keyboard: bool) -> Result<Self> {
        let quiet = if keyboard { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
        let mut s = Self::create(monitor, scale, WS_EX_TOPMOST | quiet)?;
        (s.lasting, s.floats) = (true, true);
        Ok(s)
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
            animated: true,
            alpha: 255,
            offset: 0,
            glass: None,
            reach: None,
            floats: false,
            pane: None,
            lasting: false,
            lively: false,
            pointer: None,
            sliding: false,
            lit: None,
            touched: vec![],
            stale: false,
            drawn: vec![],
            canvas: None,
        })
    }

    /// Cambia lo que se enseña y pinta solo lo distinto. Devuelve si hubo trabajo.
    pub fn present(&mut self, r: &Renderer, rect: Rect, scene: Scene, now: f64) -> Result<bool> {
        let (moved, resized) = (rect != self.rect, (rect.w, rect.h) != (self.rect.w, self.rect.h));
        self.rect = rect;
        if scene != self.scene {
            self.scene = scene;
            self.stale = true;
            self.aim(now);
        }
        self.stale |= resized;
        self.glaze();
        let drawn = self.draw(r, now)?;
        if moved && !drawn {
            self.place()?;
        }
        Ok(drawn)
    }

    /// Pone vidrio donde lo pide el dibujo.
    fn glaze(&mut self) {
        let Some(glass) = self.glass.as_ref().filter(|_| !self.scene.glass.is_empty()) else {
            self.pane = None;
            return;
        };
        let (scale, front) = (self.scale, self.hwnd);
        let piece = |(r, radius): &(RectF, f32)| Piece {
            rect: RectF::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale),
            radius: radius * scale,
        };
        let pieces: Vec<Piece> = self.scene.glass.iter().map(piece).collect();
        let shaped = match self.pane.take().filter(|p| p.is_from(glass)) {
            Some(p) => Ok(p),
            None => Pane::new(glass, front, self.floats.then_some(scale)).inspect(|p| p.show(self.visible)),
        };
        match shaped.and_then(|mut p| p.shape(&pieces).map(|_| p)) {
            Ok(p) => self.pane = Some(p),
            Err(e) => log::line(&format!("vidrio: {}", e.message())),
        }
    }

    /// Orden de un elemento y cuál es entre los que la comparten.
    fn key(&self, i: usize) -> (Command, usize) {
        let c = &self.scene.hits[i].command;
        (c.clone(), self.scene.hits[..i].iter().filter(|h| h.command == *c).count())
    }

    /// Enciende lo que hay bajo el puntero y va apagando lo demás.
    fn aim(&mut self, now: f64) {
        let on = self.pointer.filter(|_| !self.sliding).and_then(|(x, y)| self.over(x, y));
        let lit = on.map(|i| self.key(i));
        if lit == self.lit {
            return;
        }
        self.lit = lit;
        self.stale = true;
        let (quick, slow) = if self.animated { (GLOW_IN, GLOW_OUT) } else { (0.0, 0.0) };
        if let Some(key) = &self.lit
            && !self.touched.iter().any(|t| t.key == *key)
        {
            self.touched.push(Touched { key: key.clone(), hover: Track::new(0.0), press: Track::new(0.0) });
        }
        for t in &mut self.touched {
            if Some(&t.key) == self.lit.as_ref() {
                t.hover.go(1.0, now, quick);
            } else {
                t.hover.go(0.0, now, slow);
                t.press.go(0.0, now, slow);
            }
        }
    }

    /// Sigue al puntero, en píxeles de la ventana. `None` cuando sale.
    pub fn point(&mut self, at: Option<(i32, i32)>, now: f64) {
        self.pointer = at.map(|(x, y)| (x as f32 / self.scale, y as f32 / self.scale));
        self.aim(now);
    }

    /// Desplaza la lista que haya en la superficie.
    pub fn scroll(&mut self, by: f32, moving: bool, now: f64) {
        self.stale |= self.scene.scroll(by);
        self.sliding = moving;
        self.aim(now);
    }

    /// Se pulsa o se suelta el botón sobre lo que hay bajo el puntero.
    pub fn press(&mut self, down: bool, now: f64) {
        let seconds = match (self.animated, down) {
            (true, true) => GLOW_IN * 0.7,
            (true, false) => GLOW_OUT,
            _ => 0.0,
        };
        for t in self.touched.iter_mut().filter(|t| Some(&t.key) == self.lit.as_ref()) {
            t.press.go(f32::from(u8::from(down)), now, seconds);
            self.stale = true;
        }
    }

    /// Lo que está bajo el puntero, si se puede pulsar.
    pub fn under(&self) -> Option<&Command> {
        self.lit.as_ref().map(|(c, _)| c)
    }

    /// De puntos de la ventana a píxeles de la pantalla.
    pub fn on_screen(&self, r: RectF) -> Rect {
        let px = |v: f32| (v * self.scale).round() as i32;
        Rect::new(self.rect.x + px(r.x), self.rect.y + px(r.y), px(r.w), px(r.h))
    }

    /// Dónde está en la pantalla el botón que da una orden.
    pub fn place_of(&self, c: &Command) -> Option<Rect> {
        self.scene.hits.iter().find(|h| h.command == *c).and_then(|h| Some(self.on_screen(h.seen()?)))
    }

    /// Cuál de los elementos pulsables hay en un punto.
    fn over(&self, x: f32, y: f32) -> Option<usize> {
        let width = self.rect.w as f32 / self.scale;
        self.scene.at(x, y).or_else(|| self.scene.along(x, width, self.reach?))
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&ui::Hit> {
        self.over(x as f32 / self.scale, y as f32 / self.scale).map(|i| &self.scene.hits[i])
    }

    /// Algo sigue moviéndose: hay que dibujar también el próximo cuadro.
    pub fn busy(&self) -> bool {
        self.stale
    }

    /// Dibuja lo que haya cambiado hasta este instante. Devuelve si hubo trabajo.
    pub fn draw(&mut self, r: &Renderer, now: f64) -> Result<bool> {
        if !self.stale {
            self.rest();
            return Ok(false);
        }
        // Si algo falla no se insiste en cada cuadro: se espera al próximo cambio.
        self.stale = false;
        let ops = if self.touched.is_empty() {
            self.scene.ops.clone()
        } else {
            self.scene.lit(self.hover, |i| {
                let key = self.key(i);
                let t = self.touched.iter().find(|t| t.key == key)?;
                Some(Glow { hover: steps(t.hover.at(now)), press: steps(t.press.at(now)) })
            })
        };
        let moving = self.touched.iter().any(|t| t.moves(now));
        self.touched.retain(|t| t.moves(now) || t.hover.goal() > 0.0);

        let all = Rect::new(0, 0, self.rect.w.clamp(1, 16384), self.rect.h.clamp(1, 16384));
        let whole = self.canvas.as_ref().is_none_or(|c| c.size != (all.w, all.h));
        // Lo que hay que pintar y lo que hay que entregar, que incluye lo que solo se movió.
        let (zones, given) = if whole {
            self.canvas = None;
            self.canvas = Some(Canvas::new(all.w, all.h)?);
            (vec![all], Some(all))
        } else {
            let (list, mut parts) = self.shift(&ops);
            ui::changed(&self.drawn, &ops).into_iter().for_each(|z| ui::add_zone(&mut parts, z));
            let given = parts.iter().copied().chain(list).reduce(|a, b| a.union(&b));
            let px = |z: RectF| self.pixels(z, all);
            (parts.into_iter().filter_map(px).collect(), given.and_then(px))
        };
        let dc = self.canvas.as_ref().map(|c| c.dc).unwrap_or_default();
        for zone in zones {
            if let Err(e) = unsafe { r.draw(dc, &ops, self.scale, zone) } {
                self.canvas = None;
                return Err(e);
            }
        }
        if let Some(given) = given {
            self.deliver(Some((!whole).then_some(given)))?;
        }
        self.drawn = ops;
        self.stale = moving;
        self.rest();
        Ok(given.is_some())
    }

    /// Suelta lo pintado si no va a hacer falta enseguida para pintar solo lo que cambie.
    fn rest(&mut self) {
        if !self.stale && !self.lasting && !self.lively {
            self.canvas = None;
            self.drawn = vec![];
        }
    }

    /// Si una lista se ha desplazado, mueve lo que ya estaba pintado en vez de volver
    /// a pintarlo. Devuelve su hueco y las franjas que asoman y faltan por pintar.
    fn shift(&mut self, ops: &[Op]) -> (Option<RectF>, Vec<RectF>) {
        let list = |l: &[Op]| l.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None });
        let (Some(old), Some(new), Some(canvas)) = (list(&self.drawn), list(ops), &self.canvas) else {
            return (None, vec![]);
        };
        let (clip, by) = (new.clip, (new.by - old.by) * self.scale);
        // Solo píxeles que están enteros dentro del hueco.
        let (x, right) = ((clip.x * self.scale).ceil() as i32, (clip.right() * self.scale).floor() as i32);
        let (y, bottom) = ((clip.y * self.scale).ceil() as i32, (clip.bottom() * self.scale).floor() as i32);
        let (w, h, dy) = (right - x, bottom - y, by.round() as i32);
        if old.clip != clip || dy == 0 || (by - dy as f32).abs() > 0.02 || dy.abs() >= h || w <= 0 {
            return (None, vec![]);
        }
        let (from, to) = (y + dy.max(0), y + (-dy).max(0));
        if unsafe { BitBlt(canvas.dc, x, to, w, h - dy.abs(), Some(canvas.dc), x, from, SRCCOPY) }.is_err() {
            return (None, vec![]);
        }
        for op in &mut self.drawn {
            if let Op::Scroll(Some(s)) = op {
                s.by = new.by;
            }
        }
        // Los bordes pueden caer en medio de un píxel: se repasan con la franja.
        let one = 1.0 / self.scale;
        let row = |y: f32, h: f32| RectF::new(clip.x - one, y - one, clip.w + 2.0 * one, h + 2.0 * one);
        let long = dy.abs() as f32 / self.scale;
        let fresh = if dy > 0 { row(clip.bottom() - long, long) } else { row(clip.y, long) };
        let other = if dy > 0 { clip.y } else { clip.bottom() };
        let whole = |v: f32| (v * self.scale).fract() == 0.0;
        let exact = [clip.x, clip.y, clip.right(), clip.bottom()].into_iter().all(whole);
        let mut parts = vec![fresh];
        if !exact {
            parts.push(row(other, 0.0));
        }
        (Some(clip), parts)
    }

    /// Pasa una zona de puntos a píxeles enteros, sin salirse de `all`.
    fn pixels(&self, z: RectF, all: Rect) -> Option<Rect> {
        let (x, y) = (((z.x * self.scale).floor() as i32).max(0), ((z.y * self.scale).floor() as i32).max(0));
        let right = ((z.right() * self.scale).ceil() as i32).min(all.w);
        let bottom = ((z.bottom() * self.scale).ceil() as i32).min(all.h);
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    /// Aplica la opacidad y el sitio actuales sin volver a copiar el dibujo.
    pub fn place(&self) -> Result<()> {
        self.deliver(None)
    }

    /// Entrega a Windows el dibujo, entero o solo una zona, o nada más que su
    /// sitio y su opacidad.
    fn deliver(&self, picture: Option<Option<Rect>>) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: self.alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let at = POINT { x: self.rect.x, y: self.rect.y + self.offset };
        let mut info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            pptDst: &at,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            ..Default::default()
        };
        let (mut size, zero, mut dirty) = (SIZE::default(), POINT::default(), RECT::default());
        if let (Some(zone), Some(c)) = (picture, &self.canvas) {
            size = SIZE { cx: c.size.0, cy: c.size.1 };
            info.hdcSrc = c.dc;
            info.pptSrc = &zero;
            info.psize = &size;
            if let Some(z) = zone {
                dirty = win::to_rect(z);
                info.prcDirty = &dirty;
            }
        }
        let done = unsafe { UpdateLayeredWindowIndirect(self.hwnd, &info) }.ok();
        let _ = (size, dirty);
        if let Some(p) = &self.pane {
            p.place(Rect { x: at.x, y: at.y, ..self.rect }, self.alpha as f32 / 255.0)?;
        }
        done
    }

    pub fn show(&mut self, on: bool) {
        if self.visible != on {
            self.visible = on;
            // Lo que flota sale por encima de todo, también de una transición en marcha.
            if on && self.floats {
                self.stack(HWND_TOPMOST);
            } else if let Some(p) = &self.pane {
                p.under(self.hwnd);
            }
            if let Some(p) = &self.pane {
                p.show(on);
            }
            let _ = unsafe { ShowWindow(self.hwnd, if on { SW_SHOWNA } else { SW_HIDE }) };
        }
    }

    /// La más baja de sus ventanas: la del vidrio, si lo tiene.
    pub fn lowest(&self) -> HWND {
        self.pane.as_ref().map_or(self.hwnd, Pane::window)
    }

    pub fn stack(&self, after: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, flags) };
        if let Some(p) = &self.pane {
            p.under(self.hwnd);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_letras_propias_miden_como_las_de_windows() {
        let own = Renderer::new().unwrap();
        let mut windows = Renderer::new().unwrap();
        windows.fonts = None;
        for family in ["Segoe UI Variable Text", "Segoe UI Variable Display", "Segoe Fluent Icons", "Consolas"] {
            for (weight, size) in [(300, 40.0), (400, 13.0), (500, 13.0), (600, 13.0), (700, 12.0)] {
                let f = Font { family: family.into(), size, weight };
                let text = "Administración de equipos 日本 😀 Ω \u{E767}";
                assert_eq!(own.text(text, &f), windows.text(text, &f), "{f:?}");
            }
        }
    }
}
