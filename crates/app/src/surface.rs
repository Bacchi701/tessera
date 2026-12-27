//! Ventanas propias: barra, widgets y paneles. Se dibujan con Direct2D por CPU sobre un
//! mapa de bits y se entregan a DWM solo cuando algo cambia, y solo la zona que
//! cambió. No se crea un dispositivo de GPU, que por sí solo ocuparía decenas de
//! MB, y en reposo el coste es cero.

use crate::board::{self, Board, Picture, Place};
use crate::glass::{Glass, Pane, Piece};
use crate::log;
use crate::win::{self, wide};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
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
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// Lo que el vidrio de una ventana corriente se mete bajo su barra de título, en puntos.
const EAVES: f32 = 16.0;

pub const CLASS: PCWSTR = w!("TesseraSurface");

/// Archivos de las letras de serie. Con ellos basta para casi todo, y así no se
/// carga el catálogo de Windows, que ocupa medio mega.
const FONTS: &[&str] = &["SegUIVar.ttf", "SegoeIcons.ttf"];

/// Por dónde caen los cuatro colores de un borde, y hacia dónde van: más hacia abajo que de lado.
const STOPS: [f32; 4] = [0.0, 0.35, 0.65, 1.0];
const SLANT: (f32, f32) = (0.42, 0.9);

/// Medidas de texto que se recuerdan antes de empezar de nuevo.
const SIZES: usize = 512;

/// Quien dibuja y mide. Con él se va todo lo que hizo falta cargar: la barra
/// tiene el suyo y cada panel, otro mientras está abierto.
pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    fonts: Option<IDWriteFontCollection>,
    target: ID2D1DCRenderTarget,
    /// El lienzo al que sigue atado el destino; cero si a ninguno entero.
    bound: Cell<u64>,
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
                bound: Cell::new(0),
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

    /// Una imagen suelta, para una hoja del tablero.
    pub fn picture(&self, ops: &[Op], size: (i32, i32), scale: f32) -> Result<Picture> {
        let mut c = Canvas::new(Rect::new(0, 0, size.0, size.1))?;
        unsafe { self.draw(&c, ops, scale, &[c.area], false) }?;
        Ok(std::mem::replace(&mut c.picture, Picture::new(1, 1)?))
    }

    /// Vuelve a pintar unas zonas del lienzo, en píxeles de la ventana.
    ///
    /// Atar el destino a un lienzo cuesta más que casi todo lo que se pinta. Con `stay` se
    /// ata entero y ahí sigue para los próximos cuadros, a cambio de otro tanto de memoria.
    unsafe fn draw(&self, canvas: &Canvas, ops: &[Op], scale: f32, zones: &[Rect], stay: bool) -> Result<()> {
        let t = &self.target;
        let pass = |zones: &[Rect], from: Rect| {
            t.BeginDraw();
            let painted = zones.iter().try_for_each(|z| self.zone(ops, scale, *z, from));
            // EndDraw debe llamarse siempre para dejar el destino utilizable.
            t.EndDraw(None, None).and(painted)
        };
        if !stay {
            self.bound.set(0);
            return zones.iter().try_for_each(|z| {
                t.BindDC(canvas.dc, &win::to_rect(canvas.own(*z)))?;
                pass(&[*z], *z)
            });
        }
        if self.bound.replace(0) != canvas.id {
            t.BindDC(canvas.dc, &win::to_rect(canvas.own(canvas.area)))?;
        }
        pass(zones, canvas.area)?;
        self.bound.set(canvas.id);
        Ok(())
    }

    /// Suelta la memoria del destino antes que el lienzo al que siga atado.
    fn leave(&self, canvas: &Canvas) {
        if self.bound.get() == canvas.id {
            self.bound.set(0);
            let _ = unsafe { self.draw(canvas, &[], 1.0, &[Rect { w: 1, h: 1, ..canvas.area }], false) };
        }
    }

    /// Pinta una zona en un destino que empieza en `from`.
    unsafe fn zone(&self, ops: &[Op], scale: f32, zone: Rect, from: Rect) -> Result<()> {
        let t = &self.target;
        let place = |scale: f32, by: f32| {
            let (x, y) = (-from.x as f32, -from.y as f32 - by * scale);
            t.SetTransform(&Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: x, m32: y });
        };
        place(1.0, 0.0);
        let (x, y, w, h) = (zone.x as f32, zone.y as f32, zone.w as f32, zone.h as f32);
        t.PushAxisAlignedClip(&rectf(RectF::new(x, y, w, h)), D2D1_ANTIALIAS_MODE_ALIASED);
        t.Clear(Some(&D2D1_COLOR_F::default()));
        place(scale, 0.0);
        let zone = RectF::new(x / scale, y / scale, w / scale, h / scale);
        let mut result = Ok(());
        let mut within: Option<Scroll> = None;
        for op in ops {
            if let Op::Scroll(next) = op {
                if within.is_some() {
                    t.PopAxisAlignedClip();
                    place(scale, 0.0);
                }
                if let Some(s) = next {
                    t.PushAxisAlignedClip(&rectf(s.clip), D2D1_ANTIALIAS_MODE_ALIASED);
                    place(scale, s.by);
                }
                within = *next;
                continue;
            }
            let all = op.bounds();
            if within.map_or(Some(all), |s| s.seen(&all)).is_some_and(|r| r.meets(&zone)) {
                result = self.op(op, &RectF { y: zone.y + within.map_or(0.0, |s| s.by), ..zone });
                if result.is_err() {
                    break;
                }
            }
        }
        if within.is_some() {
            t.PopAxisAlignedClip();
        }
        t.PopAxisAlignedClip();
        result
    }

    /// `zone` es lo que se está pintando. Un cambio suele estar en medio de un fondo grande: si
    /// no llega a su borde, trazarlo o redondearlo no pondría nada y es casi todo el gasto.
    unsafe fn op(&self, op: &Op, zone: &RectF) -> Result<()> {
        let t = &self.target;
        let brush = |c: &Color| t.CreateSolidColorBrush(&color(*c), None);
        match op {
            Op::Edge { rect, radius, line, .. } if zone.inside(&rect.inset(*line), radius - line) => {}
            // Las tablas dibujan siempre las mismas piezas, aunque no haya nada que enseñar.
            Op::Rect { color, .. } if color.a == 0 => {}
            Op::Text { text, .. } if text.is_empty() => {}
            Op::Rect { rect, radius, color } => {
                let r = rectf(*rect);
                let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0);
                if radius > 0.0 && !zone.inside(rect, radius) {
                    let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
                    t.FillRoundedRectangle(&rr, &brush(color)?);
                } else {
                    t.FillRectangle(&r, &brush(color)?);
                }
            }
            Op::Edge { rect, radius, line, light } => {
                let stop = |i: usize| D2D1_GRADIENT_STOP { position: STOPS[i], color: color(light[i]) };
                let stops: [_; 4] = std::array::from_fn(stop);
                let stops = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                // Empieza justo en una esquina y acaba en la otra, venga la caja como venga.
                let (dx, dy) = SLANT;
                let far = (rect.w * dx + rect.h * dy) / (dx * dx + dy * dy);
                let across = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { x: rect.x, y: rect.y },
                    endPoint: Vector2 { x: rect.x + dx * far, y: rect.y + dy * far },
                };
                let light = t.CreateLinearGradientBrush(&across, None, &stops)?;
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
            Op::Line { runs, width, color, clip } => {
                let dot = |p: (f32, f32)| Vector2 { x: p.0, y: p.1 };
                let g = self.d2d.CreatePathGeometry()?;
                let s = g.Open()?;
                // De una curva larga se traza solo lo que cae cerca de lo que se está pintando.
                let near = zone.inset(-width - 1.0);
                let seen = |pair: &[(f32, f32)]| {
                    let ends = [pair[0], pair[1]].map(|p| RectF::new(p.0, p.1, 0.0, 0.0));
                    let r = ends[0].union(&ends[1]);
                    r.x <= near.right() && r.right() >= near.x && r.y <= near.bottom() && r.bottom() >= near.y
                };
                for run in runs {
                    for part in run.windows(2).collect::<Vec<_>>().split(|pair| !seen(pair)) {
                        let Some(first) = part.first() else { continue };
                        s.BeginFigure(dot(first[0]), D2D1_FIGURE_BEGIN_HOLLOW);
                        part.iter().for_each(|pair| s.AddLine(dot(pair[1])));
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                }
                s.Close()?;
                // Donde se dobla mucho, sin pico: llegaría más lejos que la curva.
                let join = D2D1_STROKE_STYLE_PROPERTIES {
                    lineJoin: D2D1_LINE_JOIN_MITER_OR_BEVEL,
                    miterLimit: 2.0,
                    ..Default::default()
                };
                let join = self.d2d.CreateStrokeStyle(&join, None)?;
                t.PushAxisAlignedClip(&rectf(*clip), D2D1_ANTIALIAS_MODE_ALIASED);
                t.DrawGeometry(&g, &brush(color)?, *width, &join);
                t.PopAxisAlignedClip();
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

/// Imagen en la que se pinta la superficie, o un trozo de ella.
struct Canvas {
    /// Distinto en cada uno, aunque Windows vuelva a dar el mismo `dc`.
    id: u64,
    dc: HDC,
    picture: Picture,
    old: HGDIOBJ,
    /// Lo que cubre de la ventana, en píxeles.
    area: Rect,
}

impl Canvas {
    fn new(area: Rect) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let picture = Picture::new(area.w, area.h)?;
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            let old = SelectObject(dc, picture.bitmap.into());
            Ok(Self { id, dc, picture, old, area })
        }
    }

    /// Dónde cae en él una zona de la ventana.
    fn own(&self, z: Rect) -> Rect {
        Rect { x: z.x - self.area.x, y: z.y - self.area.y, ..z }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            // La imagen se borra después, ya sin nadie que la tenga elegida.
            SelectObject(self.dc, self.old);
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
    /// solo lo tiene mientras se mueve algo.
    lasting: bool,
    /// Dónde está el puntero, sobre qué elemento y cuáles siguen respondiendo.
    pointer: Option<(f32, f32)>,
    /// La lista se está moviendo: hasta que pare no se enciende nada.
    sliding: bool,
    lit: Option<(Command, usize)>,
    touched: Vec<Touched>,
    /// Queda algo por dibujar.
    stale: bool,
    /// Lo que tiene Windows, que lo conserva, y qué trozo de la ventana es. Aún nada si es cero.
    drawn: Vec<Op>,
    given: Rect,
    canvas: Option<Canvas>,
    /// Es una ventana corriente, con el marco de Windows, y no una capa.
    framed: bool,
    host: Option<Host>,
}

/// El dibujo no va en la ventana, sino en una hoja de un tablero que está en ella, y ocupa solo
/// el trozo en el que hay algo.
struct Host {
    board: Rc<RefCell<Board>>,
    layer: u8,
    /// La hoja y dónde empieza.
    sheet: Cell<Option<(board::Id, i32, i32)>>,
}

impl Host {
    /// Lo nuevo va siempre en otra hoja si cambia de sitio o de tamaño: así no se ve nunca lo
    /// viejo donde va lo nuevo.
    fn deliver(&self, canvas: Option<&Canvas>, zone: Option<Rect>, alpha: u8) -> Result<()> {
        let mut b = self.board.borrow_mut();
        let old = self.sheet.get();
        let Some(c) = canvas else {
            return old.map_or(Ok(()), |(id, x, y)| b.place(id, Place::at(x, y, alpha as f32 / 255.0)));
        };
        let (Rect { x, y, w, h }, opacity) = (c.area, alpha as f32 / 255.0);
        if let (Some(z), Some(to)) = (zone, old.and_then(|(id, ..)| b.window(id))) {
            return board::give(to, c.dc, (w, h), Some(c.own(z)));
        }
        let new = b.add(self.layer)?;
        let given = b.window(new).map_or(Ok(()), |to| board::give(to, c.dc, (w, h), None));
        let done = given.and_then(|_| b.filled(new, (w, h))).and_then(|_| b.place(new, Place::at(x, y, opacity)));
        if done.is_err() {
            b.remove(new);
            return done;
        }
        if let Some((id, ..)) = self.sheet.replace(Some((new, x, y))) {
            b.retire(id);
        }
        Ok(())
    }

    fn clear(&self) {
        if let Some((id, ..)) = self.sheet.take() {
            self.board.borrow_mut().remove(id);
        }
    }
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

    /// Ventana corriente, con el marco de Windows. `at` es su zona de dibujo en la
    /// pantalla. Se crea oculta. Con `bare` no guarda dibujo propio: es para [`Surface::host`].
    pub fn framed(class: PCWSTR, title: &str, at: Rect, scale: f32, bare: bool) -> Result<Self> {
        let title = wide(title);
        let mut all = win::to_rect(at);
        let hwnd = unsafe {
            let (style, dpi) = (WS_OVERLAPPEDWINDOW, (scale * 96.0).round() as u32);
            AdjustWindowRectExForDpi(&mut all, style, false, WINDOW_EX_STYLE(0), dpi)?;
            let r = win::from_rect(all);
            let (title, me) = (PCWSTR(title.as_ptr()), Some(win::instance()));
            let ex = if bare { WS_EX_NOREDIRECTIONBITMAP } else { WINDOW_EX_STYLE(0) };
            CreateWindowExW(ex, class, title, style, r.x, r.y, r.w, r.h, None, None, me, None)?
        };
        let mut s = Self::around(hwnd, win::monitor_of(hwnd), scale);
        (s.lasting, s.framed, s.rect) = (true, true, at);
        Ok(s)
    }

    /// Desde ahora el dibujo va en una capa de ese tablero, que está en esta misma ventana.
    pub fn host(&mut self, board: Rc<RefCell<Board>>, layer: u8) {
        self.host = Some(Host { board, layer, sheet: Cell::new(None) });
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
        Ok(Self::around(hwnd, monitor, scale))
    }

    fn around(hwnd: HWND, monitor: isize, scale: f32) -> Self {
        Self {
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
            given: Rect::default(),
            canvas: None,
            framed: false,
            host: None,
        }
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
        let fresh = self.glaze();
        let drawn = self.draw(r, now)?;
        if (moved || fresh) && !drawn {
            self.place()?;
        }
        Ok(drawn)
    }

    /// Pone vidrio donde lo pide el dibujo. Devuelve si es otro y aún no está en su sitio.
    fn glaze(&mut self) -> bool {
        let Some(glass) = self.glass.as_ref().filter(|_| self.framed || !self.scene.glass.is_empty()) else {
            self.pane = None;
            return false;
        };
        let (scale, front) = (self.scale, self.hwnd);
        let whole = self.framed.then(|| {
            // Las esquinas de abajo, como las redondea Windows. Las de arriba quedan tapadas.
            let square = unsafe { IsZoomed(front) }.as_bool();
            (
                RectF::new(0.0, 0.0, self.rect.w as f32 / scale, self.rect.h as f32 / scale + EAVES),
                if square { 0.0 } else { 8.0 },
            )
        });
        let piece = |(r, radius): &(RectF, f32)| Piece {
            rect: RectF::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale),
            radius: radius * scale,
        };
        let pieces: Vec<Piece> = self.scene.glass.iter().chain(&whole).map(piece).collect();
        let old = self.pane.take().filter(|p| p.is_from(glass));
        let fresh = old.is_none();
        let shaped = match old {
            Some(p) => Ok(p),
            None => Pane::new(glass, front, scale, self.floats).inspect(|p| p.show(self.visible)),
        };
        match shaped.and_then(|mut p| p.shape(&pieces).map(|_| p)) {
            Ok(p) => self.pane = Some(p),
            Err(e) => log::line(&format!("vidrio: {}", e.message())),
        }
        fresh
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
            self.rest(r);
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

        let whole = Rect::new(0, 0, self.rect.w.clamp(1, 16384), self.rect.h.clamp(1, 16384));
        let all = match &self.host {
            None => whole,
            Some(host) => match ui::extent(&ops).and_then(|z| self.pixels(z, whole)) {
                Some(used) => used,
                // Nada que enseñar: ni hoja ni lienzo.
                None => {
                    host.clear();
                    self.drop_canvas(r);
                    self.drawn = ops;
                    return Ok(std::mem::take(&mut self.given) != Rect::default());
                }
            },
        };
        let kept = self.canvas.as_ref().is_some_and(|c| c.area == all);
        // Lo que hay que pintar y lo que hay que entregar, que incluye lo que solo se movió;
        // ninguna zona es entero. En un lienzo recién hecho solo vale lo que se pinte ahora,
        // así que cada parte se entrega por su cuenta.
        let (zones, give) = if self.given != all {
            (vec![all], vec![None])
        } else {
            // Solo los paneles tienen pintado el lienzo entero, que es lo que se puede mover.
            let shifts = kept && self.lasting && self.host.is_none();
            let (list, mut parts) = if shifts { self.shift(&ops) } else { (None, vec![]) };
            ui::changed(&self.drawn, &ops).into_iter().for_each(|z| ui::add_zone(&mut parts, z));
            let px = |z: RectF| self.pixels(z, all);
            let zones: Vec<Rect> = parts.iter().copied().filter_map(px).collect();
            let give = match list {
                Some(list) => vec![px(parts.into_iter().fold(list, |a, b| a.union(&b)))],
                None => zones.iter().copied().map(Some).collect(),
            };
            (zones, give)
        };
        if !kept && !zones.is_empty() {
            self.drop_canvas(r);
            self.canvas = Some(Canvas::new(all)?);
        }
        if let Some(c) = self.canvas.as_ref().filter(|_| !zones.is_empty()) {
            // La barra solo conserva el lienzo mientras se mueve: si ya lo tenía, va a pintar
            // más veces. Un panel lo tiene siempre, y ahí importa más la memoria.
            if let Err(e) = unsafe { r.draw(c, &ops, self.scale, &zones, kept && !self.lasting) } {
                self.drop_canvas(r);
                self.given = Rect::default();
                return Err(e);
            }
        }
        let drawn = !give.is_empty();
        self.given = all;
        for zone in give {
            self.deliver(Some(zone)).inspect_err(|_| self.given = Rect::default())?;
        }
        self.drawn = ops;
        self.stale = moving;
        self.rest(r);
        Ok(drawn)
    }

    /// La próxima vez se entrega entera, por si Windows ha perdido lo que tenía.
    pub fn renew(&mut self) {
        (self.given, self.stale) = (Rect::default(), true);
    }

    /// Suelta el lienzo si no va a hacer falta enseguida.
    fn rest(&mut self, r: &Renderer) {
        if !self.stale && !self.lasting && !self.lively {
            self.drop_canvas(r);
        }
    }

    fn drop_canvas(&mut self, r: &Renderer) {
        if let Some(c) = self.canvas.take() {
            r.leave(&c);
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
        let (x, y) = ((z.x * self.scale).floor() as i32, (z.y * self.scale).floor() as i32);
        let (right, bottom) = ((z.right() * self.scale).ceil() as i32, (z.bottom() * self.scale).ceil() as i32);
        Rect::new(x, y, right - x, bottom - y).overlap(&all)
    }

    /// Aplica la opacidad y el sitio actuales sin volver a copiar el dibujo.
    pub fn place(&self) -> Result<()> {
        self.deliver(None)
    }

    /// Entrega a Windows el dibujo, entero o solo una zona, o nada más que su
    /// sitio y su opacidad.
    fn deliver(&self, picture: Option<Option<Rect>>) -> Result<()> {
        if let Some(host) = &self.host {
            let canvas = self.canvas.as_ref().filter(|_| picture.is_some());
            host.deliver(canvas, picture.flatten(), self.alpha)?;
        }
        if self.framed {
            if let (Some(zone), Some(c), None) = (picture, &self.canvas, &self.host) {
                let zone = zone.unwrap_or(c.area);
                let dc = unsafe { GetDC(Some(self.hwnd)) };
                self.expose(dc, zone);
                unsafe { ReleaseDC(Some(self.hwnd), dc) };
            }
            let up = (EAVES * self.scale).round() as i32;
            let at = Rect::new(self.rect.x, self.rect.y - up, self.rect.w, self.rect.h + up);
            return self.pane.as_ref().map_or(Ok(()), |p| p.place(at, 1.0));
        }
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
            size = SIZE { cx: c.area.w, cy: c.area.h };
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

    /// Repone una zona desde el lienzo. Lo pide `WM_PAINT`. Devuelve si había de dónde.
    pub fn expose(&self, dc: HDC, zone: Rect) -> bool {
        if self.host.is_some() {
            return true;
        }
        let Some(c) = &self.canvas else { return false };
        let (from, at) = (Some(c.dc), (zone.x, zone.y));
        unsafe { BitBlt(dc, at.0, at.1, zone.w, zone.h, from, at.0, at.1, SRCCOPY) }.is_ok()
    }

    /// Con marco: si se ve, para que su vidrio la acompañe.
    pub fn follow(&mut self, seen: bool) {
        if std::mem::replace(&mut self.visible, seen) != seen
            && let Some(p) = &self.pane
        {
            p.show(seen);
        }
        if let Some(p) = &self.pane {
            p.under(self.hwnd);
        }
    }

    /// Suelta el lienzo mientras no se ve.
    pub fn sleep(&mut self, r: &Renderer) {
        self.drop_canvas(r);
        self.renew();
    }

    pub fn show(&mut self, on: bool) {
        if self.visible != on {
            self.visible = on;
            // Lo que va por encima de las ventanas sale delante de todo, también de una
            // transición en marcha. Lo que va detrás sale donde estaba.
            if on && win::style(self.hwnd).1.contains(WS_EX_TOPMOST) {
                self.stack(HWND_TOPMOST);
            }
            if let Some(p) = &self.pane {
                p.show(on);
            }
            win::set_visible(self.hwnd, on);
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

    fn pixels(c: &Canvas) -> Vec<[u8; 4]> {
        let mut d = DIBSECTION::default();
        unsafe {
            let _ = GdiFlush();
            GetObjectW(c.picture.bitmap.into(), size_of::<DIBSECTION>() as i32, Some(&mut d as *mut _ as _));
            std::slice::from_raw_parts(d.dsBm.bmBits as *const [u8; 4], (c.area.w * c.area.h) as usize).to_vec()
        }
    }

    /// Una isla de la barra con un poco de todo.
    fn island(r: &Renderer) -> Scene {
        r.add_image(7, &Pixels { side: 24, data: (0..24 * 24 * 4).map(|i| (i % 97) as u8).collect() });
        let c = |r, g, b, a| Color { r, g, b, a };
        let (tint, light) = (c(16, 20, 30, 77), c(235, 238, 245, 255));
        let mut s = Scene::default();
        s.solid(RectF::new(0.0, 0.0, 300.0, 56.0));
        s.glass(RectF::new(8.0, 0.0, 284.0, 48.0), 14.0, tint, light);
        s.rect(RectF::new(20.5, 6.0, 38.0, 36.0), 8.0, light.faded(0.2));
        s.ops.push(Op::Image { rect: RectF::new(27.0, 12.0, 24.0, 24.0), image: 7, alpha: 0.8 });
        s.rect(RectF::new(32.3, 39.5, 14.0, 3.0), 1.5, light);
        let f = Font { family: "Segoe UI Variable Text".into(), size: 13.0, weight: 500 };
        s.text(RectF::new(80.0, 14.0, 200.0, 20.0), "sáb 26 dic, 04:19", &f, light, Align::Right);
        let runs = vec![vec![(60.0, 40.0), (90.0, 6.0), (120.0, 44.0)], vec![(130.0, 20.0), (300.0, 24.5)]];
        s.ops.push(Op::Line { runs, width: 2.0, color: light, clip: RectF::new(70.0, 8.0, 200.0, 36.0) });
        s
    }

    /// Pintar por trozos lo que cambia tiene que dar lo mismo que pintarlo todo.
    #[test]
    fn por_zonas_queda_igual_que_entero() {
        let r = Renderer::new().unwrap();
        let s = island(&r);
        for scale in [1.0, 1.25, 1.5] {
            let (w, h) = ((300.0 * scale) as i32, (56.0 * scale) as i32);
            let whole = Canvas::new(Rect::new(0, 0, w, h)).unwrap();
            unsafe { r.draw(&whole, &s.ops, scale, &[Rect::new(0, 0, w, h)], false) }.unwrap();
            let a = pixels(&whole);
            assert!(a.iter().any(|p| p[3] > 200), "se pintó algo");
            let cell = |x, y| Rect::new(x, y, 37.min(w - x), 11.min(h - y));
            let row = |y| (0..w).step_by(37).map(|x| cell(x, y)).collect::<Vec<_>>();
            for stay in [false, true] {
                let parts = Canvas::new(Rect::new(0, 0, w, h)).unwrap();
                for y in (0..h).step_by(11) {
                    unsafe { r.draw(&parts, &s.ops, scale, &row(y), stay) }.unwrap();
                }
                r.leave(&parts);
                let b = pixels(&parts);
                let off = |i: &usize| a[*i].iter().zip(b[*i]).any(|(p, q)| p.abs_diff(q) > 1);
                let show = |i: usize| (i as i32 % w, i as i32 / w, a[i], b[i]);
                let wrong: Vec<_> = (0..a.len()).filter(off).map(show).collect();
                let some = &wrong[..wrong.len().min(8)];
                assert!(wrong.is_empty(), "a {scale}, {stay}: {} puntos, {some:?}", wrong.len());
            }
        }
    }

    /// Va por donde se le dice, y ni une sus trozos, ni se sale de su hueco, ni deja un pico largo
    /// donde se dobla mucho.
    #[test]
    fn una_linea_a_trozos() {
        let r = Renderer::new().unwrap();
        let color = Color { r: 200, g: 100, b: 50, a: 255 };
        let runs = vec![
            vec![(5.0, 10.0), (30.0, 10.0)],
            vec![(50.0, 10.0), (95.0, 10.0)],
            vec![(20.0, 60.0), (22.0, 30.0), (24.0, 60.0)],
        ];
        let line = Op::Line { runs, width: 2.0, color, clip: RectF::new(10.0, 0.0, 80.0, 70.0) };
        let c = Canvas::new(Rect::new(0, 0, 100, 80)).unwrap();
        unsafe { r.draw(&c, &[line], 1.0, &[Rect::new(0, 0, 100, 80)], false) }.unwrap();
        let all = pixels(&c);
        let at = |x: usize, y: usize| all[y * 100 + x];
        for (x, y) in [(12, 9), (12, 10), (29, 9), (50, 10), (89, 9)] {
            assert_eq!(at(x, y), [50, 100, 200, 255], "{x}, {y}");
        }
        for (x, y) in [(7, 9), (40, 9), (40, 10), (92, 9), (12, 7), (12, 12), (22, 26)] {
            assert_eq!(at(x, y), [0; 4], "{x}, {y}");
        }
        assert!(at(21, 50)[3] > 0 && at(23, 50)[3] > 0 && at(21, 31)[3] > 0);
    }

    /// Un lienzo que solo cubre un trozo de la ventana tiene lo mismo que ese trozo del entero.
    #[test]
    fn un_trozo_suelto_queda_igual_que_en_el_entero() {
        let r = Renderer::new().unwrap();
        let s = island(&r);
        let (all, part) = (Rect::new(0, 0, 450, 84), Rect::new(17, 9, 260, 61));
        let whole = Canvas::new(all).unwrap();
        // Con el mismo corte, para comparar solo el sitio.
        unsafe { r.draw(&whole, &s.ops, 1.5, &[part], false) }.unwrap();
        let a = pixels(&whole);
        for stay in [false, true] {
            let alone = Canvas::new(part).unwrap();
            unsafe { r.draw(&alone, &s.ops, 1.5, &[part], stay) }.unwrap();
            let b = pixels(&alone);
            r.leave(&alone);
            assert!(b.iter().any(|p| p[3] > 200), "se pintó algo");
            for (i, now) in b.iter().enumerate() {
                let (x, y) = (part.x + i as i32 % part.w, part.y + i as i32 / part.w);
                let want = a[(y * all.w + x) as usize];
                assert!(want.iter().zip(now).all(|(p, q)| p.abs_diff(*q) <= 1), "({x}, {y}): {want:?} y {now:?}");
            }
        }
    }

    /// Una imagen suelta se dibuja igual, en cualquier hilo con su propio `Renderer`.
    #[test]
    fn una_imagen_suelta_queda_igual_que_en_un_lienzo() {
        let s = island(&Renderer::new().unwrap());
        let all = Rect::new(0, 0, 450, 84);
        let ops = s.ops.clone();
        let mut p = std::thread::spawn(move || {
            let r = Renderer::new().unwrap();
            let _ = r.picture(&ops, (30, 30), 1.0).unwrap();
            r.picture(&ops, (all.w, all.h), 1.5).unwrap()
        })
        .join()
        .unwrap();
        let (r, canvas) = (Renderer::new().unwrap(), Canvas::new(all).unwrap());
        unsafe { r.draw(&canvas, &s.ops, 1.5, &[all], false) }.unwrap();
        assert_eq!(p.size, (450, 84));
        let own = p.pixels().as_chunks::<4>().0.to_vec();
        assert!(own.iter().any(|p| p[3] > 200) && own == pixels(&canvas), "no es lo mismo");
    }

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
