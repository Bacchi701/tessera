//! Las letras. DirectWrite coloca cada texto y saca lo que tapa cada letra, y aquí se guardan las
//! dos cosas: volver a pintar un texto es poner manchas ya hechas.
//!
//! Tiene que quedar como lo deja Direct2D, que es lo que se ve en el resto de Windows. Las pruebas
//! lo comparan con él punto por punto.

use crate::win::{self, wide};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::ManuallyDrop;
use std::ops::Range;
use std::rc::Rc;
use tessera_core::geom::Rect;
use tessera_core::page::{Letter, Paragraph, Typist};
use tessera_core::paint::{Ink, Inks, Paper, Stain, Tone, Written};
use tessera_core::shelf::Shelf;
use tessera_core::ui::{Align, Color, Flow, Font, RectF};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, ComObject, Error, IUnknown, IUnknownImpl, Interface, PCWSTR, Ref, Result, implement, w};

/// Archivos de las letras de serie. Con ellos basta para casi todo, y así no se
/// carga el catálogo de Windows, que ocupa medio mega.
const FONTS: &[&str] = &["SegUIVar.ttf", "SegoeIcons.ttf"];

/// Lo que se guarda de cada cosa: medidas, textos, colores y, en bytes, letras y párrafos.
const SIZES: usize = 512;
const LINES: usize = 512;
const INKS: usize = 64;
const STAINS: usize = 1 << 19;
const BLOCKS: usize = 1 << 20;

/// Lo que marca DirectWrite en las letras que se leen de derecha a izquierda.
const BACK: u16 = 1 << 4;

/// Un hueco en el que cabe cualquier cosa, en puntos, y las letras corrientes que salta un tabulador.
const ENDLESS: f32 = 1e5;
const TAB: f32 = 8.0;

pub struct Letters {
    dwrite: IDWriteFactory3,
    fonts: Option<IDWriteFontCollection>,
    params: IDWriteRenderingParams,
    tone: Tone,
    writer: ComObject<Writer>,
    formats: RefCell<HashMap<u64, IDWriteTextFormat>>,
    grids: RefCell<HashMap<u64, Grid>>,
    sizes: RefCell<Shelf<u64, (f32, f32)>>,
    lines: RefCell<Shelf<u64, Rc<[Run]>>>,
    blocks: RefCell<Shelf<u64, Block>>,
    stains: RefCell<Shelf<Key, Rc<Stain>>>,
    inks: RefCell<Shelf<[u8; 4], Rc<Inks>>>,
}

/// Lo que distingue una letra de otra.
fn kind(f: &Font) -> impl Hash {
    (&f.family, f.size.to_bits(), f.weight, f.italic)
}

/// Con qué se guarda algo que ya está hecho.
fn mark(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

/// Cómo va un texto en renglones con una letra, a un tamaño de píxel.
#[derive(Clone)]
struct Grid {
    format: IDWriteTextFormat,
    /// Lo que mide un renglón, en píxeles, y lo que ocupa una letra corriente, en puntos.
    row: i32,
    letter: f32,
}

/// Un texto en renglones ya colocado: dónde está cada letra y cómo se pintan.
#[derive(Clone)]
struct Block {
    laid: Rc<Paragraph>,
    runs: Rc<[Run]>,
}

/// Quien coloca un texto en renglones, siempre con la misma letra y a ese tamaño de píxel.
pub struct Setter<'a> {
    letters: &'a Letters,
    font: &'a Font,
    scale: f32,
    /// Lo que mide un renglón, en píxeles, y lo que ocupa una letra corriente, en puntos.
    pub row: i32,
    pub letter: f32,
}

/// Quien recibe unas letras: de qué tipo y a qué tamaño son y, de cada una, cuál es y dónde va su origen.
type Put<'a> = &'a mut dyn FnMut(&IDWriteFontFace, f32, &[(u16, i32, i32)]);

impl Setter<'_> {
    /// Da las letras de unos renglones a quien no las pinta con manchas, como una impresora. Todo en píxeles,
    /// desde la esquina del texto.
    pub fn spell(&self, text: &str, wide: Option<f32>, rows: Range<usize>, put: Put) {
        let px = |v: f32| (v * self.scale).round() as i32;
        for run in self.letters.block(text, self.font, wide, self.scale).runs.iter() {
            let y = px(run.y);
            // Las letras se apoyan dentro de su renglón, nunca en su orilla de arriba.
            if rows.contains(&((y - 1).max(0) as usize / self.row.max(1) as usize)) {
                let all: Vec<_> = run.glyphs.iter().map(|(glyph, x, up)| (*glyph, px(*x), y - px(*up))).collect();
                put(&run.face, run.size * self.scale, &all);
            }
        }
    }
}

impl Typist for Setter<'_> {
    fn lay(&self, text: &str, wide: Option<f32>) -> Rc<Paragraph> {
        self.letters.block(text, self.font, wide, self.scale).laid
    }
    fn size(&self) -> (i32, f32) {
        (self.row, self.letter)
    }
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
    /// Lo que ocupa la más ancha.
    wide: f32,
    /// Cada letra, por dónde empieza y lo que sube.
    glyphs: Vec<(u16, f32, f32)>,
}

impl Letters {
    pub fn new() -> Result<Self> {
        Self::with(|dwrite| unsafe { Self::fonts(dwrite) }.ok())
    }

    /// Con el catálogo de Windows. Es lo que hace falta para darle las letras a otro, que las busca en él.
    pub fn whole() -> Result<Self> {
        Self::with(|_| None)
    }

    fn with(fonts: impl FnOnce(&IDWriteFactory3) -> Option<IDWriteFontCollection>) -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory3 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = fonts(&dwrite);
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
                grids: RefCell::default(),
                sizes: RefCell::new(Shelf::new(SIZES)),
                lines: RefCell::new(Shelf::new(LINES)),
                blocks: RefCell::new(Shelf::new(BLOCKS)),
                stains: RefCell::new(Shelf::new(STAINS)),
                inks: RefCell::new(Shelf::new(INKS)),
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
        self.grids.borrow_mut().clear();
        self.sizes.borrow_mut().clear();
        self.lines.borrow_mut().clear();
        self.blocks.borrow_mut().clear();
        self.stains.borrow_mut().clear();
        self.inks.borrow_mut().clear();
    }

    /// Empieza otro dibujo. Al llenarse, se olvida lo que no salía en este ni en el anterior.
    pub fn turn(&self) {
        self.sizes.borrow_mut().turn();
        self.lines.borrow_mut().turn();
        self.blocks.borrow_mut().turn();
        self.stains.borrow_mut().turn();
        self.inks.borrow_mut().turn();
    }

    fn format(&self, f: &Font) -> Result<IDWriteTextFormat> {
        let key = mark(kind(f));
        if let Some(t) = self.formats.borrow().get(&key) {
            return Ok(t.clone());
        }
        let t = self.plain(f)?;
        unsafe {
            t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&t)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            t.SetTrimming(&trim, &sign)?;
        }
        self.formats.borrow_mut().insert(key, t.clone());
        Ok(t)
    }

    /// Un formato sin nada más que la letra.
    fn plain(&self, f: &Font) -> Result<IDWriteTextFormat> {
        let family = wide(&f.family);
        unsafe {
            let family = PCWSTR(family.as_ptr());
            let t = self.dwrite.CreateTextFormat(
                family,
                self.collection(family),
                DWRITE_FONT_WEIGHT(f.weight as i32),
                if f.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                DWRITE_FONT_STRETCH_NORMAL,
                f.size,
                w!("es"),
            )?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).map(|_| t)
        }
    }

    /// Cómo van los renglones con esa letra. A lo alto, en píxeles enteros: así todos se pintan igual.
    fn grid(&self, f: &Font, scale: f32) -> Result<Grid> {
        let key = mark((kind(f), scale.to_bits()));
        if let Some(known) = self.grids.borrow().get(&key) {
            return Ok(known.clone());
        }
        let format = self.plain(f)?;
        let (mut line, mut all) = ([DWRITE_LINE_METRICS::default()], DWRITE_TEXT_METRICS::default());
        let l = self.lay("0", &format, ENDLESS, ENDLESS)?;
        let (row, letter) = unsafe {
            l.GetLineMetrics(Some(&mut line), &mut 0)?;
            l.GetMetrics(&mut all)?;
            let row = (line[0].height * scale).round().max(1.0);
            let base = (line[0].baseline * scale).round();
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, row / scale, base / scale)?;
            format.SetIncrementalTabStop(TAB * all.width)?;
            (row as i32, all.width)
        };
        let new = Grid { format, row, letter };
        self.grids.borrow_mut().insert(key, new.clone());
        Ok(new)
    }

    fn lay(&self, text: &str, format: &IDWriteTextFormat, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.dwrite.CreateTextLayout(&units, format, w, h) }
    }

    fn layout(&self, text: &str, f: &Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        self.lay(text, &self.format(f)?, w, h)
    }

    /// Un texto en su hueco.
    fn placed(&self, t: &Written) -> Result<IDWriteTextLayout> {
        let side = match t.flow {
            Flow::Rows(wide) => return self.rows(t.text, t.font, wide, t.scale),
            Flow::Line(Align::Left) => DWRITE_TEXT_ALIGNMENT_LEADING,
            Flow::Line(Align::Center) => DWRITE_TEXT_ALIGNMENT_CENTER,
            Flow::Line(Align::Right) => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let l = self.layout(t.text, t.font, t.rect.w, t.rect.h)?;
        unsafe { l.SetTextAlignment(side) }.map(|_| l)
    }

    /// Un texto en renglones, desde la esquina de su hueco.
    fn rows(&self, text: &str, f: &Font, wide: Option<f32>, scale: f32) -> Result<IDWriteTextLayout> {
        let l = self.lay(text, &self.grid(f, scale)?.format, wide.unwrap_or(ENDLESS), ENDLESS)?;
        if wide.is_some() {
            unsafe { l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)? };
        }
        Ok(l)
    }

    /// Quien coloca un texto en renglones con esa letra.
    pub fn setter<'a>(&'a self, font: &'a Font, scale: f32) -> Setter<'a> {
        let known = self.grid(font, scale).map(|g| (g.row, g.letter));
        let (row, letter) = known.unwrap_or(((font.size * scale).ceil() as i32, font.size));
        Setter { letters: self, font, scale, row, letter }
    }

    /// Un texto en renglones ya colocado.
    fn block(&self, text: &str, f: &Font, wide: Option<f32>, scale: f32) -> Block {
        let key = mark((text, kind(f), scale.to_bits(), wide.map(f32::to_bits)));
        if let Some(known) = self.blocks.borrow().get(&key) {
            return known;
        }
        let place = || {
            let l = self.rows(text, f, wide, scale)?;
            Ok((places(&l, text, wide.unwrap_or(f32::MAX))?, self.runs(&l, scale)?))
        };
        // Si Windows no puede con él, un renglón sin letras.
        let failed = |_: Error| (Paragraph::new(vec![], vec![0], text.len()), vec![]);
        let (laid, runs) = place().unwrap_or_else(failed);
        let size = 300 + runs.iter().map(|r| 100 + 24 * r.glyphs.len()).sum::<usize>();
        self.blocks.borrow_mut().put(key, Block { laid: laid.into(), runs: runs.into() }, size)
    }

    /// Lo que mide un texto en una sola línea.
    pub fn measure(&self, text: &str, font: &Font) -> (f32, f32) {
        // Mientras algo se mueve se pregunta lo mismo en cada cuadro.
        let key = mark((text, kind(font)));
        if let Some(known) = self.sizes.borrow().get(&key) {
            return known;
        }
        let measure = || -> Result<(f32, f32)> {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { self.layout(text, font, ENDLESS, ENDLESS)?.GetMetrics(&mut m)? };
            // Un píxel de margen evita que el redondeo active los puntos suspensivos.
            Ok((m.widthIncludingTrailingWhitespace.ceil() + 1.0, m.height.ceil()))
        };
        let size = measure().unwrap_or((0.0, 0.0));
        self.sizes.borrow_mut().put(key, size, 1)
    }

    /// Da la mancha de cada letra de un texto y el píxel en el que va su origen.
    pub fn put(&self, t: &Written, put: &mut dyn FnMut(&Stain, i32, i32)) {
        let runs = match t.flow {
            Flow::Line(align) => self.line(t, align),
            Flow::Rows(wide) => self.block(t.text, t.font, wide, t.scale).runs,
        };
        for run in runs.iter() {
            // Cada línea va a un píxel entero, y cada letra, a la parte de píxel que le toque.
            let base = ((t.rect.y + run.y) * t.scale - t.by + 0.5).floor();
            let near = run.reach(t.clip, t.scale);
            for (glyph, x, up) in &run.glyphs {
                let x = ((t.rect.x + x) * t.scale * run.parts).round() / run.parts;
                let (whole, y) = (x.floor(), base - (up * t.scale).round());
                if near.contains(whole, y)
                    && let Some(s) = self.stain(run, *glyph, x - whole, t)
                {
                    put(&s, whole as i32, y as i32);
                }
            }
        }
    }

    /// Un texto en una línea ya colocado, con todo contado desde la esquina de su hueco.
    fn line(&self, t: &Written, align: Align) -> Rc<[Run]> {
        let key = mark((t.text, kind(t.font), [t.rect.w, t.rect.h, t.scale].map(f32::to_bits), align as u8));
        if let Some(known) = self.lines.borrow().get(&key) {
            return known;
        }
        let runs = self.placed(t).and_then(|l| self.runs(&l, t.scale));
        self.lines.borrow_mut().put(key, runs.unwrap_or_default().into(), 1)
    }

    /// Las letras de un texto ya colocado.
    fn runs(&self, l: &IDWriteTextLayout, scale: f32) -> Result<Vec<Run>> {
        let to: IDWriteTextRenderer = self.writer.to_interface();
        let done = unsafe { l.Draw(None, &to, 0.0, 0.0) };
        let mut runs = self.writer.0.take();
        for r in &mut runs {
            if self.is_fitted(r, scale) {
                (r.mode, r.parts) = (DWRITE_RENDERING_MODE1_NATURAL, 8.0);
            }
        }
        done.map(|_| runs)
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
            return Some(known);
        }
        let made = r.alone(glyph, |g| {
            if r.colored
                && let Ok(s) = self.layers(r, g, part, t)
            {
                return Ok(s);
            }
            self.cover(r, g, t.scale, part, 0.0)
        });
        let new = made.ok()?;
        let size = weight(&new);
        Some(self.stains.borrow_mut().put(key, Rc::new(new), size))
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
            return known;
        }
        self.inks.borrow_mut().put(key, Rc::new(self.tone.table(c)), 1)
    }
}

impl Run {
    /// Dónde puede estar el origen de una de sus letras para que se vea algo de ella. Una letra se sale
    /// de su hueco, pero no más de dos veces su altura.
    fn reach(&self, clip: Rect, scale: f32) -> RectF {
        let (more, wide) = (2.0 * self.size * scale, self.wide * scale);
        let [x, y, w, h] = [clip.x, clip.y, clip.w, clip.h].map(|v| v as f32);
        RectF::new(x - wide - more, y - more, w + wide + 2.0 * more, h + 2.0 * more)
    }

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

/// Dónde ha quedado cada letra de un texto en renglones. Los espacios que ya no caben se quedan en la
/// orilla, y con ellos el cursor.
fn places(l: &IDWriteTextLayout, text: &str, most: f32) -> Result<Paragraph> {
    let (mut lines, mut groups) = (vec![], vec![]);
    unsafe {
        let (mut n, mut m) = (0, 0);
        // Sin sitio donde dejarlos, dice cuántos son y que no caben.
        let _ = l.GetLineMetrics(None, &mut n);
        let _ = l.GetClusterMetrics(None, &mut m);
        lines.resize(n as usize, DWRITE_LINE_METRICS::default());
        groups.resize(m as usize, DWRITE_CLUSTER_METRICS::default());
        l.GetLineMetrics(Some(&mut lines), &mut n)?;
        l.GetClusterMetrics(Some(&mut groups), &mut m)?;
    }
    let is_mixed = groups.iter().any(|g| g._bitfield & BACK != 0);
    let (mut letters, mut rows) = (Vec::with_capacity(groups.len()), Vec::with_capacity(lines.len()));
    let (mut groups, mut chars) = (groups.iter(), text.char_indices());
    let mut unit = 0;
    for line in &lines {
        rows.push(letters.len() as u32);
        let end = unit + line.length;
        let mut pen = 0.0;
        while unit < end
            && let Some(g) = groups.next()
        {
            let (mut x, mut w) = (pen, g.width);
            if is_mixed {
                let (mut y, mut m) = (0.0, DWRITE_HIT_TEST_METRICS::default());
                unsafe { l.HitTestTextPosition(unit, false, &mut x, &mut y, &mut m)? };
                w = if m.bidiLevel % 2 == 1 { -g.width } else { g.width };
            }
            let next = unit + g.length as u32;
            let first = letters.len();
            let mut parts = 0;
            let mut plain = true;
            while unit < next
                && let Some((at, c)) = chars.next()
            {
                unit += c.len_utf16() as u32;
                plain &= c.is_ascii();
                letters.push(Letter { at: at as u32, x, w });
                parts += 1;
            }
            // Varias letras en un mismo dibujo son una sola, salvo las que solo se han unido por adorno.
            if parts > 1 && plain {
                w /= parts as f32;
                letters[first..].iter_mut().enumerate().for_each(|(i, l)| (l.x, l.w) = (x + w * i as f32, w));
            } else {
                letters.truncate(first + 1);
            }
            pen += g.width;
        }
    }
    for l in &mut letters {
        let end = (l.x + l.w).min(most);
        l.x = l.x.min(most);
        l.w = end - l.x;
    }
    Ok(Paragraph::new(letters, rows, text.len()))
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
        // Lo que se lee de derecha a izquierda empieza por la derecha, y en ella se apoya cada letra:
        // si la siguiente se le arrima, no se mueve.
        let (mut pen, back) = (x, r.bidiLevel % 2 == 1);
        let own = if back { widths(face, glyphs, r)? } else { vec![] };
        let place = |(i, glyph): (usize, &u16)| {
            let by = moved.get(i).copied().unwrap_or_default();
            let at = if back { pen - own[i] - by.advanceOffset } else { pen + by.advanceOffset };
            pen += if back { -wide[i] } else { wide[i] };
            (*glyph, at, by.ascenderOffset)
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
            wide: wide.iter().fold(0.0, |most, w| w.max(most)),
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

/// Lo que ocupa cada letra por sí sola, en puntos.
fn widths(face: &IDWriteFontFace, glyphs: &[u16], r: &DWRITE_GLYPH_RUN) -> Result<Vec<f32>> {
    let mut font = DWRITE_FONT_METRICS::default();
    let mut all = vec![DWRITE_GLYPH_METRICS::default(); glyphs.len()];
    unsafe {
        face.GetMetrics(&mut font);
        let n = glyphs.len() as u32;
        face.GetDesignGlyphMetrics(glyphs.as_ptr(), n, all.as_mut_ptr(), r.isSideways.as_bool())?;
    }
    let size = r.fontEmSize / font.designUnitsPerEm as f32;
    Ok(all.iter().map(|g| g.advanceWidth as f32 * size).collect())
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
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::*;
    use windows_numerics::{Matrix3x2, Vector2};

    const LIGHT: Color = Color { r: 235, g: 238, b: 245, a: 255 };
    const SIZE: (i32, i32) = (460, 76);
    const CLIP: Rect = Rect { x: 0, y: 0, w: SIZE.0, h: SIZE.1 };

    /// Textos que van en renglones: palabras, tabuladores, letras de varias piezas, de derecha a
    /// izquierda, una palabra que no cabe, espacios al final, saltos dentro y letras que se unen.
    const ROWS: &[&str] = &[
        "",
        "El veloz murciélago hindú comía feliz cardillo y kiwi.",
        "\tuna\tdos\t\ttres y algo más\tcuatro",
        "e\u{301}rase 日本語の文章です。",
        "👩‍👩‍👧 y 🇨🇱",
        "a שלום עולם b عربي c (1) ",
        "palabrapalabrapalabrapalabrapalabrapalabrapalabrapalabrapalabrapalabrapalabra",
        "espacios          al final                                                      ",
        "antes\u{2028}después\u{2028}",
        "oficina eficaz, fin; office affluent",
    ];

    fn font(family: &str, size: f32, weight: u16) -> Font {
        Font::new(family, size, weight)
    }

    fn ours(l: &Letters, t: &Written) -> Vec<Dot> {
        let mut dots = vec![[0; 4]; (SIZE.0 * SIZE.1) as usize];
        let mut on = Paper { dots: &mut dots, area: CLIP };
        let inks = l.inks(t.color);
        l.turn();
        l.put(t, &mut |s, x, y| on.stain(s, (x, y), &inks, CLIP));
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
            ("fn main() {}", Font { italic: true, ..font("Consolas", 14.0, 400) }),
            ("Nota al margen", Font { italic: true, ..font("Segoe UI Variable Text", 15.0, 400) }),
            ("a שלום عربي b", font("Segoe UI Variable Text", 15.0, 400)),
        ];
        let mut wrong = vec![];
        for (text, font) in &texts {
            for (scale, by) in [(1.0, 0.0), (1.25, 0.0), (1.5, 3.3), (2.0, 0.0)] {
                for (align, w) in [(Align::Left, 200.0), (Align::Center, 200.3), (Align::Right, 61.3)] {
                    for color in [LIGHT, Color { r: 30, g: 34, b: 50, a: 255 }, Color { a: 128, ..LIGHT }] {
                        let rect = RectF::new(4.3, 3.6, w, 28.7);
                        let t = Written { rect, text, font, color, flow: Flow::Line(align), scale, by, clip: CLIP };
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

    /// Renglones de altura entera, cortados donde los corta él, con tabuladores y con lo que se lee de
    /// derecha a izquierda.
    #[test]
    fn los_renglones_quedan_como_los_de_direct2d() {
        let (l, mut other) = (Letters::new().unwrap(), Other::new());
        let mut wrong = vec![];
        // Los emojis quedan más planos: van aparte.
        for text in ROWS.iter().filter(|t| !t.is_empty() && !t.contains('👩')) {
            for font in [font("Consolas", 44.0 / 3.0, 400), font("Segoe UI Variable Text", 13.0, 400)] {
                for (scale, by) in [(1.0, 0.0), (1.25, 5.0), (1.5, 0.0), (2.0, 34.0)] {
                    for wide in [None, Some(120.0), Some(200.3)] {
                        let (rect, flow) = (RectF::new(4.0, 4.0, 400.0, 400.0), Flow::Rows(wide));
                        let t = Written { rect, text, font: &font, color: LIGHT, flow, scale, by, clip: CLIP };
                        let (own, want) = (ours(&l, &t), other.paint(&l, &t));
                        assert!(want.iter().any(|d| d[3] > 60), "{text:?}: Direct2D no pintó nada");
                        let off = apart(&own, &want);
                        if off.1 > 8 {
                            wrong.push(format!("{text:?} a {scale}, {wide:?}, {}: {off:?}", font.family));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} distintos:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// El renglón y el hueco de cada letra, comparados con lo que contesta Windows si se le pregunta por
    /// cada una, y las paradas del cursor.
    #[test]
    fn cada_letra_esta_donde_dice_windows() {
        let l = Letters::new().unwrap();
        for family in ["Consolas", "Segoe UI Variable Text"] {
            let f = font(family, 44.0 / 3.0, 400);
            for (text, scale, wide) in ROWS.iter().flat_map(|t| {
                let wides = [None, Some(120.0), Some(333.3)];
                wides.into_iter().flat_map(move |w| [1.0, 1.25, 1.5].map(|s| (*t, s, w)))
            }) {
                let what = format!("{text:?} en {family} a {scale}, {wide:?}");
                let s = l.setter(&f, scale);
                let (p, truth) = (s.lay(text, wide), l.rows(text, &f, wide, scale).unwrap());
                let (mut unit, mut stops) = (0, vec![]);
                for (at, c) in text.char_indices() {
                    let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
                    unsafe { truth.HitTestTextPosition(unit, false, &mut x, &mut y, &mut m) }.unwrap();
                    if m.textPosition == unit {
                        let row = (m.top * scale / s.row as f32).round() as usize;
                        // Los espacios que ya no caben se quedan en la orilla.
                        let (got, x) = (p.place(at, false), x.min(wide.unwrap_or(f32::MAX)));
                        assert!(got.0 == row && (got.1 - x).abs() < 0.02, "{what}, en {at}: {got:?} y no {row}, {x}");
                    }
                    // Dos letras que se dibujan como una siguen siendo dos.
                    if m.textPosition == unit || c.is_ascii() {
                        stops.push(at);
                    }
                    unit += c.len_utf16() as u32;
                }
                let own: Vec<usize> =
                    std::iter::successors(Some(0), |at| Some(p.next(*at))).take_while(|at| *at < text.len()).collect();
                assert_eq!(own, stops, "{what}");
                let mut metrics = DWRITE_TEXT_METRICS::default();
                unsafe { truth.GetMetrics(&mut metrics) }.unwrap();
                assert_eq!(p.rows(), metrics.lineCount as usize, "{what}");
            }
        }
    }

    #[test]
    fn un_renglon_mide_pixeles_enteros() {
        let l = Letters::new().unwrap();
        let f = font("Consolas", 44.0 / 3.0, 400);
        for (scale, row) in [(1.0, 17), (1.25, 21), (1.5, 26), (2.0, 34)] {
            let s = l.setter(&f, scale);
            assert_eq!(s.row, row, "a {scale}");
            assert!((s.letter - 8.06).abs() < 0.01, "{}", s.letter);
            let p = s.lay("\t0", None);
            assert!((p.place(1, false).1 - 8.0 * s.letter).abs() < 0.01, "el tabulador, {:?}", p.place(1, false));
        }
    }

    /// De un texto largo se dan solo las letras que se van a ver, y quedan igual.
    /// En el papel va cada letra donde dice su renglón, y solo las de los renglones que se piden.
    #[test]
    fn deletrea_los_renglones_que_se_piden() {
        let (l, font) = (Letters::whole().unwrap(), font("Consolas", 14.0, 400));
        let (text, scale) = ("uno dos tres cuatro\tcinco", 6.25);
        let s = l.setter(&font, scale);
        let wide = Some(s.letter * 9.5);
        let laid = s.lay(text, wide);
        assert!(laid.rows() > 2, "{laid:?}");
        for rows in [0..1, 1..3, 0..laid.rows(), 1..1] {
            let mut out = vec![];
            s.spell(text, wide, rows.clone(), &mut |_, size, glyphs| {
                assert_eq!(size, 14.0 * scale);
                out.extend_from_slice(glyphs);
            });
            let signs = |r: usize| laid.row(r).filter(|at| text.as_bytes()[*at] != b'\t').map(move |at| (r, at));
            let want: Vec<_> = rows.flat_map(signs).collect();
            out.retain(|g| g.0 != 0);
            assert_eq!(out.len(), want.len(), "{out:?}");
            for ((_, x, y), (r, at)) in out.iter().zip(&want) {
                let near = laid.place(*at, false).1 * scale;
                assert!((*x as f32 - near).abs() <= 1.0, "{at}: {x} y {near}");
                assert_eq!(*y / s.row, *r as i32, "{at}");
            }
        }
    }

    #[test]
    fn se_dan_solo_las_que_se_ven() {
        let l = Letters::new().unwrap();
        let f = font("Consolas", 44.0 / 3.0, 400);
        let words = "murciélago \u{4e2d}\u{6587} ".repeat(300);
        for (wide, by) in [(None, 0.0), (Some(400.0), 0.0), (Some(400.0), 700.0)] {
            let (rect, flow) = (RectF::new(4.0 - by, 4.0, 400.0, 9000.0), Flow::Rows(wide));
            let show = |clip| {
                let t = Written { rect, text: &words, font: &f, color: LIGHT, flow, scale: 1.0, by, clip };
                let mut n = 0;
                l.put(&t, &mut |_, _, _| n += 1);
                (n, ours(&l, &t))
            };
            let (seen, all) = (show(CLIP), show(Rect::new(-50_000, -50_000, 100_000, 100_000)));
            assert!(seen.1 == all.1, "{wide:?}, {by}: cambia lo que se ve");
            assert!(seen.0 < 500 && all.0 > 3_000, "{wide:?}, {by}: da {} de {}", seen.0, all.0);
        }
    }

    /// Con sus colores, sea el que sea el del texto. Más planos que los de Direct2D, que les pone
    /// brillos: para eso hay que cargarlo entero.
    #[test]
    fn los_emojis_salen_a_color() {
        let l = Letters::new().unwrap();
        let f = font("Segoe UI Variable Text", 24.0, 400);
        let show = |color| {
            let (rect, flow) = (RectF::new(4.0, 4.0, 60.0, 40.0), Flow::Line(Align::Left));
            ours(&l, &Written { rect, text: "😀", font: &f, color, flow, scale: 1.0, by: 0.0, clip: CLIP })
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

    /// Aunque se pinten una detrás de otra con todo lo demás igual.
    #[test]
    fn la_cursiva_no_se_confunde_con_la_que_no_lo_es() {
        let l = Letters::new().unwrap();
        for family in ["Consolas", "Segoe UI Variable Text"] {
            for flow in [Flow::Line(Align::Left), Flow::Rows(None)] {
                let show = |italic| {
                    let font = &Font { italic, ..font(family, 22.0, 400) };
                    let rect = RectF::new(4.0, 4.0, 400.0, 50.0);
                    ours(&l, &Written { rect, text: "nota", font, color: LIGHT, flow, scale: 1.0, by: 0.0, clip: CLIP })
                };
                let (plain, italic) = (show(false), show(true));
                assert!(apart(&plain, &italic).1 > 50, "{family}, {flow:?}: sale igual");
                assert!(plain == show(false));
            }
        }
    }

    /// Una letra que se repite se saca una vez por cada sitio del píxel, y lo guardado tiene tope.
    #[test]
    fn se_guardan_sin_pasarse() {
        let l = Letters::new().unwrap();
        let f = font("Segoe UI Variable Text", 13.0, 400);
        let show = |text: &str, font: &Font, x: f32, flow| {
            let rect = RectF::new(x % 400.0, 3.0, 400.0, 50.0);
            let color = Color { r: x as u8, ..LIGHT };
            ours(&l, &Written { rect, text, font, color, flow, scale: 1.0, by: 0.0, clip: CLIP });
        };
        let line = Flow::Line(Align::Left);
        for i in 0..100 {
            show("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &f, i as f32 / 7.0, line);
        }
        let kept = l.stains.borrow().size();
        assert!(kept < 8 * weight(&Stain { x: 0, y: 0, w: 9, ink: Ink::Cover(vec![0; 81]) }), "{kept} bytes de aes");
        assert_eq!(l.lines.borrow().size(), 1);
        for i in 0..2000 {
            let f = font("Segoe UI Variable Text", 8.0 + (i % 60) as f32, 400);
            show(&format!("{i} archivos"), &f, i as f32, line);
            show(&format!("{i} renglones ").repeat(20), &f, i as f32, Flow::Rows(Some(400.0)));
        }
        let kept = (l.stains.borrow().size(), l.blocks.borrow().size());
        assert!(kept.0 <= STAINS && kept.1 <= BLOCKS && kept.1 > 1000, "{kept:?} bytes");
        assert!(l.lines.borrow().size() <= LINES && l.inks.borrow().size() <= INKS);
        l.clear();
        assert_eq!((l.stains.borrow().size(), l.blocks.borrow().size(), l.lines.borrow().size()), (0, 0, 0));
    }
}
