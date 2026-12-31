//! Las letras. DirectWrite coloca cada texto y saca lo que tapa cada letra, y aquí se guardan las
//! dos cosas: volver a pintar un texto es poner manchas ya hechas.
//!
//! Tiene que quedar como lo deja Direct2D, que es lo que se ve en el resto de Windows. Las pruebas
//! lo comparan con él punto por punto.

use crate::win::{self, wide};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use tessera_core::geom::Rect;
use tessera_core::paint::{Ink, Inks, Paper, Stain, Tone, Written};
use tessera_core::ui::{Align, Color, Font};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, ComObject, IUnknown, IUnknownImpl, Interface, PCWSTR, Ref, Result, implement, w};

/// Archivos de las letras de serie. Con ellos basta para casi todo, y así no se
/// carga el catálogo de Windows, que ocupa medio mega.
const FONTS: &[&str] = &["SegUIVar.ttf", "SegoeIcons.ttf"];

/// Lo que se guarda antes de empezar de nuevo: medidas, textos, colores y, en bytes, letras.
const SIZES: usize = 512;
const LINES: usize = 512;
const INKS: usize = 64;
const STAINS: usize = 1 << 19;

pub struct Letters {
    dwrite: IDWriteFactory3,
    fonts: Option<IDWriteFontCollection>,
    params: IDWriteRenderingParams,
    tone: Tone,
    writer: ComObject<Writer>,
    formats: RefCell<HashMap<(String, u32, u16), IDWriteTextFormat>>,
    sizes: RefCell<HashMap<u64, (f32, f32)>>,
    lines: RefCell<HashMap<u64, Rc<[Run]>>>,
    stains: RefCell<HashMap<Key, Rc<Stain>>>,
    /// Lo que ocupan las letras guardadas.
    kept: Cell<usize>,
    inks: RefCell<HashMap<[u8; 4], Rc<Inks>>>,
}

/// Una letra ya sacada: de qué tipo, a qué tamaño, cuál y en qué parte del píxel. Las de color
/// llevan además el del texto.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    face: usize,
    size: u32,
    glyph: u16,
    part: u8,
    color: Option<[u8; 4]>,
}

/// Letras seguidas de un texto, del mismo tipo y tamaño.
struct Run {
    face: IDWriteFontFace,
    size: f32,
    measuring: DWRITE_MEASURING_MODE,
    sideways: BOOL,
    /// Cómo se sacan, y en cuántas partes de píxel se coloca cada una.
    mode: DWRITE_RENDERING_MODE1,
    parts: f32,
    colored: bool,
    /// La altura de su línea, contando desde el hueco del texto.
    y: f32,
    /// Cada letra, por dónde empieza y lo que sube.
    glyphs: Vec<(u16, f32, f32)>,
}

impl Letters {
    pub fn new() -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory3 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = Self::fonts(&dwrite).ok();
            let params = dwrite.CreateRenderingParams()?;
            let gray: IDWriteRenderingParams1 = params.cast()?;
            let tone = Tone { gamma: gray.GetGamma(), contrast: gray.GetGrayscaleEnhancedContrast() };
            Ok(Self {
                dwrite,
                fonts,
                params,
                tone,
                writer: ComObject::new(Writer(RefCell::default())),
                formats: RefCell::default(),
                sizes: RefCell::default(),
                lines: RefCell::default(),
                stains: RefCell::default(),
                kept: Cell::new(0),
                inks: RefCell::default(),
            })
        }
    }

    /// Colección con solo las letras de [`FONTS`].
    unsafe fn fonts(dwrite: &IDWriteFactory3) -> Result<IDWriteFontCollection> {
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

    /// Olvida todo lo guardado.
    pub fn clear(&self) {
        self.formats.borrow_mut().clear();
        self.sizes.borrow_mut().clear();
        self.lines.borrow_mut().clear();
        self.stains.borrow_mut().clear();
        self.kept.set(0);
        self.inks.borrow_mut().clear();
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

    fn placed(&self, t: &Written) -> Result<IDWriteTextLayout> {
        let l = self.layout(t.text, t.font, t.rect.w, t.rect.h)?;
        let side = match t.align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe { l.SetTextAlignment(side) }.map(|_| l)
    }

    /// Lo que mide un texto en una sola línea.
    pub fn measure(&self, text: &str, font: &Font) -> (f32, f32) {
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
        keep(&mut self.sizes.borrow_mut(), SIZES, key, size)
    }

    /// Da la mancha de cada letra de un texto y el píxel en el que va su origen.
    pub fn put(&self, t: &Written, put: &mut dyn FnMut(&Stain, i32, i32)) {
        for run in self.line(t).iter() {
            // Cada línea va a un píxel entero, y cada letra, a la parte de píxel que le toque.
            let base = ((t.rect.y + run.y) * t.scale - t.by + 0.5).floor();
            for (glyph, x, up) in &run.glyphs {
                let x = ((t.rect.x + x) * t.scale * run.parts).round() / run.parts;
                let whole = x.floor();
                if let Some(s) = self.stain(run, *glyph, x - whole, t) {
                    put(&s, whole as i32, (base - (up * t.scale).round()) as i32);
                }
            }
        }
    }

    /// Un texto ya colocado, con todo contado desde la esquina de su hueco.
    fn line(&self, t: &Written) -> Rc<[Run]> {
        let mut h = DefaultHasher::new();
        let numbers = [t.font.size, t.rect.w, t.rect.h, t.scale].map(f32::to_bits);
        (t.text, &t.font.family, t.font.weight, numbers, t.align as u8).hash(&mut h);
        let key = h.finish();
        if let Some(known) = self.lines.borrow().get(&key) {
            return known.clone();
        }
        let place = || -> Result<()> {
            let to: IDWriteTextRenderer = self.writer.to_interface();
            unsafe { self.placed(t)?.Draw(None, &to, 0.0, 0.0) }
        };
        let done = place();
        let mut runs = self.writer.0.take();
        if done.is_err() {
            runs.clear();
        }
        for r in &mut runs {
            if self.is_fitted(r, t.scale) {
                (r.mode, r.parts) = (DWRITE_RENDERING_MODE1_NATURAL, 8.0);
            }
        }
        keep(&mut self.lines.borrow_mut(), LINES, key, runs.into())
    }

    /// Si esas letras, a ese tamaño, se ajustan a las filas de píxeles. Lo dice cada tipo.
    fn is_fitted(&self, r: &Run, scale: f32) -> bool {
        let ask = || -> Result<DWRITE_RENDERING_MODE1> {
            let (mut mode, mut fit) = Default::default();
            unsafe {
                r.face.cast::<IDWriteFontFace3>()?.GetRecommendedRenderingMode(
                    r.size,
                    96.0,
                    96.0,
                    Some(&grow(scale)),
                    r.sideways.as_bool(),
                    DWRITE_OUTLINE_THRESHOLD_ANTIALIASED,
                    r.measuring,
                    &self.params,
                    &mut mode,
                    &mut fit,
                )?;
            }
            Ok(mode)
        };
        ask().is_ok_and(|m| m == DWRITE_RENDERING_MODE1_NATURAL)
    }

    /// La mancha de una letra que empieza en esa parte de un píxel.
    fn stain(&self, r: &Run, glyph: u16, part: f32, t: &Written) -> Option<Rc<Stain>> {
        let color = r.colored.then_some([t.color.r, t.color.g, t.color.b, t.color.a]);
        let (face, size) = (r.face.as_raw() as usize, (r.size * t.scale).to_bits());
        let key = Key { face, size, glyph, part: (part * r.parts) as u8, color };
        if let Some(known) = self.stains.borrow().get(&key) {
            return Some(known.clone());
        }
        let made = r.alone(glyph, |g| {
            if r.colored
                && let Ok(s) = self.layers(r, g, part, t)
            {
                return Ok(s);
            }
            self.cover(r, g, t.scale, part, 0.0)
        });
        let new = Rc::new(made.ok()?);
        let mut all = self.stains.borrow_mut();
        if self.kept.get() > STAINS {
            all.clear();
            self.kept.set(0);
        }
        self.kept.set(self.kept.get() + weight(&new));
        all.insert(key, new.clone());
        Some(new)
    }

    /// Lo que tapan unas letras de cada punto. El sitio de su origen, en píxeles.
    fn cover(&self, r: &Run, g: &DWRITE_GLYPH_RUN, scale: f32, x: f32, y: f32) -> Result<Stain> {
        unsafe {
            let made = self.dwrite.CreateGlyphRunAnalysis(
                g,
                Some(&grow(scale)),
                r.mode,
                r.measuring,
                DWRITE_GRID_FIT_MODE_DEFAULT,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                x / scale,
                y / scale,
            )?;
            let b = made.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let (w, h) = ((b.right - b.left).max(0) as usize, (b.bottom - b.top).max(0) as usize);
            let mut ink = vec![0; w * h];
            if !ink.is_empty() {
                made.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &b, &mut ink)?;
            }
            Ok(Stain { x: b.left, y: b.top, w, ink: Ink::Cover(ink) })
        }
    }

    /// Una letra a color: sus capas, cada una con el suyo.
    fn layers(&self, r: &Run, g: &DWRITE_GLYPH_RUN, part: f32, t: &Written) -> Result<Stain> {
        let mut layers = vec![];
        unsafe {
            let m = grow(t.scale);
            let all = self.dwrite.TranslateColorGlyphRun(part / t.scale, 0.0, g, None, r.measuring, Some(&m), 0)?;
            while all.MoveNext()?.as_bool() {
                let l = &*all.GetCurrentRun()?;
                let [red, green, blue, a] = [l.runColor.r, l.runColor.g, l.runColor.b, l.runColor.a];
                let color = match l.paletteIndex {
                    0xFFFF => t.color,
                    _ => {
                        let [r, g, b, a] = [red, green, blue, a].map(|v| (v * 255.0).round() as u8);
                        Color { r, g, b, a }
                    }
                };
                let (x, y) = (l.baselineOriginX * t.scale, l.baselineOriginY * t.scale);
                layers.push((self.cover(r, &l.glyphRun, t.scale, x, y)?, self.inks(color)));
            }
        }
        let place = |s: &Stain| {
            let Ink::Cover(v) = &s.ink else { return Rect::default() };
            Rect::new(s.x, s.y, s.w as i32, (v.len() / s.w.max(1)) as i32)
        };
        let places = layers.iter().map(|(s, _)| place(s)).filter(|r| r.w > 0);
        let both = |a: Rect, b: Rect| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
        };
        let area = places.reduce(both).unwrap_or_default();
        let mut dots = vec![[0; 4]; (area.w * area.h) as usize];
        let mut on = Paper { dots: &mut dots, area };
        layers.iter().for_each(|(s, inks)| on.stain(s, (0, 0), inks, area));
        Ok(Stain { x: area.x, y: area.y, w: area.w as usize, ink: Ink::Dots(dots) })
    }

    /// Lo que deja cada letra de un color.
    pub fn inks(&self, c: Color) -> Rc<Inks> {
        let key = [c.r, c.g, c.b, c.a];
        if let Some(known) = self.inks.borrow().get(&key) {
            return known.clone();
        }
        keep(&mut self.inks.borrow_mut(), INKS, key, Rc::new(self.tone.table(c)))
    }
}

impl Run {
    /// Una sola de sus letras, con el origen donde empieza.
    fn alone<T>(&self, glyph: u16, f: impl FnOnce(&DWRITE_GLYPH_RUN) -> T) -> T {
        let mut g = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(self.face.clone())),
            fontEmSize: self.size,
            glyphCount: 1,
            glyphIndices: &glyph,
            glyphAdvances: &0.0,
            glyphOffsets: std::ptr::null(),
            isSideways: self.sideways,
            bidiLevel: 0,
        };
        let done = f(&g);
        // SAFETY: es la que se acaba de poner, y ya no se usa más.
        unsafe { ManuallyDrop::drop(&mut g.fontFace) };
        done
    }
}

/// Lo que ocupa una mancha guardada, en bytes.
fn weight(s: &Stain) -> usize {
    let ink = match &s.ink {
        Ink::Cover(v) => v.len(),
        Ink::Dots(v) => v.len() * 4,
    };
    // Y lo que cuesta guardarla, que en una letra pequeña es más que ella.
    ink + 100
}

/// Guarda algo; si ya hay demasiado, tira antes lo anterior.
fn keep<K: Eq + Hash, V: Clone>(all: &mut HashMap<K, V>, most: usize, key: K, new: V) -> V {
    if all.len() >= most {
        all.clear();
    }
    all.insert(key, new.clone());
    new
}

/// Quien recibe de DirectWrite un texto ya colocado.
#[implement(IDWriteTextRenderer)]
struct Writer(RefCell<Vec<Run>>);

// SAFETY: no sale nunca del hilo de sus letras; lo piden las reglas de COM.
unsafe impl Send for Writer {}
unsafe impl Sync for Writer {}

/// Lo que entra con cada llamada y aquí no hace falta.
type Any = *const std::ffi::c_void;

impl IDWritePixelSnapping_Impl for Writer_Impl {
    /// Las líneas se ajustan al píxel al pintarlas: así un texto guardado vale en cualquier sitio.
    fn IsPixelSnappingDisabled(&self, _: Any) -> Result<BOOL> {
        Ok(true.into())
    }

    fn GetCurrentTransform(&self, _: Any, m: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY: DirectWrite da dónde dejarla.
        unsafe { *m = grow(1.0) };
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: Any) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Writer_Impl {
    fn DrawGlyphRun(
        &self,
        _: Any,
        x: f32,
        y: f32,
        measuring: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: el tramo y sus listas valen mientras dura la llamada, y de cada una hay
        // `glyphCount`. La de los desplazamientos puede faltar.
        let (r, glyphs, wide, moved) = unsafe {
            let r = &*run;
            let n = r.glyphCount as usize;
            let list = |p: *const DWRITE_GLYPH_OFFSET| if p.is_null() { &[] } else { std::slice::from_raw_parts(p, n) };
            let glyphs = std::slice::from_raw_parts(r.glyphIndices, n);
            (r, glyphs, std::slice::from_raw_parts(r.glyphAdvances, n), list(r.glyphOffsets))
        };
        let Some(face) = r.fontFace.as_ref() else { return Ok(()) };
        // Lo que se lee de derecha a izquierda empieza por la derecha.
        let (mut pen, back) = (x, r.bidiLevel % 2 == 1);
        let place = |(i, glyph): (usize, &u16)| {
            let by = moved.get(i).copied().unwrap_or_default();
            let start = if back { pen - wide[i] } else { pen };
            pen = if back { start } else { pen + wide[i] };
            (*glyph, if back { start - by.advanceOffset } else { start + by.advanceOffset }, by.ascenderOffset)
        };
        let glyphs = glyphs.iter().enumerate().map(place).collect();
        let colored = face.cast::<IDWriteFontFace2>().is_ok_and(|f| unsafe { f.IsColorFont() }.as_bool());
        self.0.borrow_mut().push(Run {
            face: face.clone(),
            size: r.fontEmSize,
            measuring,
            sideways: r.isSideways,
            mode: DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
            parts: 4.0,
            colored,
            y,
            glyphs,
        });
        Ok(())
    }

    fn DrawUnderline(&self, _: Any, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: Any,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    /// Los puntos suspensivos, que se pintan solos con quien se les diga.
    fn DrawInlineObject(
        &self,
        with: Any,
        x: f32,
        y: f32,
        object: Ref<IDWriteInlineObject>,
        sideways: BOOL,
        back: BOOL,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        let me: IDWriteTextRenderer = self.to_interface();
        unsafe { object.ok()?.Draw(Some(with), &me, x, y, sideways.as_bool(), back.as_bool(), effect.as_ref()) }
    }
}

/// Lo que se amplía todo.
fn grow(scale: f32) -> DWRITE_MATRIX {
    DWRITE_MATRIX { m11: scale, m22: scale, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Picture;
    use tessera_core::paint::Dot;
    use tessera_core::ui::RectF;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::*;
    use windows_numerics::{Matrix3x2, Vector2};

    const LIGHT: Color = Color { r: 235, g: 238, b: 245, a: 255 };
    const SIZE: (i32, i32) = (460, 76);

    fn font(family: &str, size: f32, weight: u16) -> Font {
        Font { family: family.into(), size, weight }
    }

    fn ours(l: &Letters, t: &Written) -> Vec<Dot> {
        let mut dots = vec![[0; 4]; (SIZE.0 * SIZE.1) as usize];
        let area = Rect::new(0, 0, SIZE.0, SIZE.1);
        let mut on = Paper { dots: &mut dots, area };
        let inks = l.inks(t.color);
        l.put(t, &mut |s, x, y| on.stain(s, (x, y), &inks, area));
        dots
    }

    /// Direct2D pintando en una imagen.
    struct Other {
        on: ID2D1DCRenderTarget,
        dc: HDC,
        picture: Picture,
    }

    impl Other {
        fn new() -> Self {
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
            let picture = Picture::new(SIZE.0, SIZE.1).unwrap();
            unsafe {
                let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
                let on = d2d.CreateDCRenderTarget(&props).unwrap();
                on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let dc = CreateCompatibleDC(None);
                SelectObject(dc, picture.bitmap.into());
                on.BindDC(dc, &RECT { right: SIZE.0, bottom: SIZE.1, ..Default::default() }).unwrap();
                Self { on, dc, picture }
            }
        }

        fn paint(&mut self, l: &Letters, t: &Written) -> Vec<Dot> {
            let on = &self.on;
            unsafe {
                on.BeginDraw();
                on.Clear(Some(&D2D1_COLOR_F::default()));
                on.SetTransform(&Matrix3x2 { m11: t.scale, m12: 0.0, m21: 0.0, m22: t.scale, m31: 0.0, m32: -t.by });
                let [r, g, b, a] = [t.color.r, t.color.g, t.color.b, t.color.a].map(|v| v as f32 / 255.0);
                let brush = on.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None).unwrap();
                let at = Vector2 { x: t.rect.x, y: t.rect.y };
                on.DrawTextLayout(at, &l.placed(t).unwrap(), &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                on.EndDraw(None, None).unwrap();
            }
            self.picture.pixels().as_chunks::<4>().0.to_vec()
        }
    }

    impl Drop for Other {
        fn drop(&mut self) {
            let _ = unsafe { DeleteDC(self.dc) };
        }
    }

    /// Lo más que se separan dos dibujos y cuántos puntos se separan más de 4.
    fn apart(a: &[Dot], b: &[Dot]) -> (u8, usize) {
        let each = |(p, q): (&Dot, &Dot)| p.iter().zip(q).map(|(p, q)| p.abs_diff(*q)).max().unwrap_or(0);
        let all: Vec<u8> = a.iter().zip(b).map(each).collect();
        (all.iter().copied().max().unwrap_or(0), all.iter().filter(|v| **v > 4).count())
    }

    #[test]
    fn quedan_como_las_de_direct2d() {
        let (l, mut other) = (Letters::new().unwrap(), Other::new());
        let texts = [
            ("Administración de equipos", font("Segoe UI Variable Text", 13.0, 400)),
            ("1.234.567,89 = 0xFF", font("Segoe UI Variable Display", 40.0, 300)),
            ("CPU 12 % · 3,4 GB fi ffl", font("Segoe UI Variable Text", 11.0, 600)),
            ("\u{E767}\u{E712}\u{E8BB}", font("Segoe Fluent Icons", 16.0, 400)),
            ("Ωmega 日本 Привет", font("Segoe UI Variable Text", 15.0, 500)),
            ("fn main() {}", font("Consolas", 14.0, 400)),
            ("a שלום عربي b", font("Segoe UI Variable Text", 15.0, 400)),
        ];
        let mut wrong = vec![];
        for (text, font) in &texts {
            for (scale, by) in [(1.0, 0.0), (1.25, 0.0), (1.5, 3.3), (2.0, 0.0)] {
                for (align, w) in [(Align::Left, 200.0), (Align::Center, 200.3), (Align::Right, 61.3)] {
                    for color in [LIGHT, Color { r: 30, g: 34, b: 50, a: 255 }, Color { a: 128, ..LIGHT }] {
                        let rect = RectF::new(4.3, 3.6, w, 28.7);
                        let t = Written { rect, text, font, color, align, scale, by };
                        let (own, want) = (ours(&l, &t), other.paint(&l, &t));
                        assert!(want.iter().any(|d| d[3] > 60), "{text:?}: Direct2D no pintó nada");
                        // Donde dos letras se tocan, él no tapa el mismo punto dos veces.
                        let off = apart(&own, &want);
                        if off.1 > 8 {
                            wrong.push(format!("{text:?} a {scale}, {align:?}, {color:?}: {off:?}"));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} distintos:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Con sus colores, sea el que sea el del texto. Más planos que los de Direct2D, que les pone
    /// brillos: para eso hay que cargarlo entero.
    #[test]
    fn los_emojis_salen_a_color() {
        let l = Letters::new().unwrap();
        let f = font("Segoe UI Variable Text", 24.0, 400);
        let show = |color| {
            let rect = RectF::new(4.0, 4.0, 60.0, 40.0);
            ours(&l, &Written { rect, text: "😀", font: &f, color, align: Align::Left, scale: 1.0, by: 0.0 })
        };
        let face = show(LIGHT);
        let yellow = |d: &&Dot| d[3] == 255 && d[2] > 200 && d[1] > 120 && d[0] < 90;
        assert!(face.iter().filter(yellow).count() > 100, "no sale amarilla");
        assert!(face.iter().all(|d| d[..3].iter().all(|v| *v <= d[3])), "más color que opacidad");
        assert!(show(Color { r: 30, g: 34, b: 50, a: 128 }) == face, "cambia con el color del texto");
    }

    #[test]
    fn las_propias_miden_como_las_de_windows() {
        let own = Letters::new().unwrap();
        let windows = Letters { fonts: None, ..Letters::new().unwrap() };
        for family in ["Segoe UI Variable Text", "Segoe UI Variable Display", "Segoe Fluent Icons", "Consolas"] {
            for (weight, size) in [(300, 40.0), (400, 13.0), (500, 13.0), (600, 13.0), (700, 12.0)] {
                let f = font(family, size, weight);
                let text = "Administración de equipos 日本 😀 Ω \u{E767}";
                assert_eq!(own.measure(text, &f), windows.measure(text, &f), "{f:?}");
            }
        }
    }

    /// Una letra que se repite se saca una vez por cada sitio del píxel, y lo guardado tiene tope.
    #[test]
    fn se_guardan_sin_pasarse() {
        let l = Letters::new().unwrap();
        let f = font("Segoe UI Variable Text", 13.0, 400);
        let show = |text: &str, font: &Font, x: f32| {
            let rect = RectF::new(x, 3.0, 400.0, 50.0);
            let color = Color { r: x as u8, ..LIGHT };
            ours(&l, &Written { rect, text, font, color, align: Align::Left, scale: 1.0, by: 0.0 });
        };
        for i in 0..100 {
            show("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &f, i as f32 / 7.0);
        }
        assert!(l.stains.borrow().len() <= 8, "{} aes", l.stains.borrow().len());
        assert_eq!(l.lines.borrow().len(), 1);
        for i in 0..2000 {
            show(&format!("{i} archivos"), &font("Segoe UI Variable Text", 8.0 + (i % 60) as f32, 400), i as f32);
        }
        let kept: usize = l.stains.borrow().values().map(|s| weight(s)).sum();
        assert!(kept == l.kept.get() && kept < STAINS + 20_000, "{kept} bytes, y no {}", l.kept.get());
        assert!(l.lines.borrow().len() <= LINES && l.inks.borrow().len() <= INKS);
        l.clear();
        assert!(l.stains.borrow().is_empty() && l.lines.borrow().is_empty() && l.kept.get() == 0);
    }
}
