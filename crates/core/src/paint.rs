//! Pintar por CPU las órdenes de [`ui`](crate::ui), sin nada de Windows: las imágenes y las letras
//! llegan de fuera, ya hechas puntos.
//!
//! Un punto son cuatro bytes, BGRA, con el color ya multiplicado por su opacidad. Lo que una forma
//! tapa de un punto depende solo de los dos, así que da igual pintarla entera que a trozos.

use crate::geom::Rect;
use crate::ui::{Color, Flow, Font, Op, RectF};
use std::rc::Rc;

pub type Dot = [u8; 4];

/// Por dónde caen los cuatro colores de un borde, y hacia dónde van: más hacia abajo que de lado.
const STOPS: [f32; 4] = [0.0, 0.35, 0.65, 1.0];
const SLANT: (f32, f32) = (0.42, 0.9);

/// Hasta dónde llega un punto desde su centro.
const CORNER: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Una imagen: lo que mide a lo ancho y sus puntos, por filas. Casi todas son cuadradas.
pub struct Pixels {
    pub side: u32,
    pub data: Vec<u8>,
}

impl Pixels {
    /// Una imagen de cualquier forma en medio de un cuadro de ese lado. Si no cabe se encoge, y cada punto es la media de
    /// lo que tapa.
    pub fn framed(from: &[u8], (w, h): (u32, u32), side: u32) -> Self {
        if (w, h) == (side, side) {
            return Self { side, data: from.to_vec() };
        }
        let big = w.max(h).max(side);
        let [tw, th] = [w, h].map(|long| (long * side / big).max(1));
        let mut data = vec![0; (side * side * 4) as usize];
        shrink(from, (w, h), (tw, th), |x, y, dot| {
            let at = (y + (side - th) / 2) * side + x + (side - tw) / 2;
            data[(at * 4) as usize..][..4].copy_from_slice(&dot);
        });
        Self { side, data }
    }

    /// Una imagen de cualquier forma, encogida hasta que quepa en un hueco. Si ya cabe, tal cual.
    pub fn fitted(from: Vec<u8>, (w, h): (u32, u32), (wide, high): (u32, u32)) -> Self {
        if w <= wide && h <= high {
            return Self { side: w, data: from };
        }
        let part = |long: u32, to: u32, of: u32| ((long * to + of / 2) / of).max(1);
        let (tw, th) = if w * high >= h * wide { (wide, part(h, wide, w)) } else { (part(w, high, h), high) };
        let mut data = Vec::with_capacity((tw * th * 4) as usize);
        shrink(&from, (w, h), (tw, th), |_, _, dot| data.extend(dot));
        Self { side: tw, data }
    }

    /// Lo que mide a lo alto.
    pub fn high(&self) -> u32 {
        (self.data.len() / 4) as u32 / self.side.max(1)
    }

    /// Un dibujo todo blanco o todo negro está hecho para un fondo del otro color. En gris se ve en los dos.
    pub fn on_any(mut self) -> Self {
        const NEAR: u8 = 40;
        let dots = self.data.as_chunks_mut::<4>().0;
        let is_all = |white: bool| {
            let is_near = |[b, g, r, a]: &[u8; 4]| [b, g, r].iter().all(|v| v.abs_diff(a * u8::from(white)) <= NEAR);
            dots.iter().all(is_near)
        };
        if is_all(true) || is_all(false) {
            dots.iter_mut().for_each(|d| *d = [d[3].div_ceil(2), d[3].div_ceil(2), d[3].div_ceil(2), d[3]]);
        }
        self
    }
}

/// Da los puntos de una imagen con otras medidas, que no pasan de las suyas. Cada uno es la media de lo que tapa.
fn shrink(from: &[u8], (w, h): (u32, u32), (tw, th): (u32, u32), mut put: impl FnMut(u32, u32, [u8; 4])) {
    /// Los de la imagen que tapa uno, y qué parte de él es cada uno.
    fn under(n: u32, long: u32, to: u32) -> impl Iterator<Item = (usize, f32)> {
        let (from, end) = (n * long, (n + 1) * long);
        let part = move |s| (end.min((s + 1) * to) - from.max(s * to)) as f32 / long as f32;
        (from / to..end.div_ceil(to)).map(move |s| (s as usize, part(s)))
    }
    let add = |to: &mut [f32; 4], v: [f32; 4], part: f32| to.iter_mut().zip(v).for_each(|(to, v)| *to += v * part);
    let columns: Vec<_> = (0..tw).flat_map(|x| under(x, w, tw).map(move |(sx, part)| (x as usize, sx, part))).collect();
    let (dots, none) = (from.as_chunks::<4>().0, vec![[0.0; 4]; tw as usize]);
    // Cada fila se encoge primero a lo ancho.
    let (mut at, mut row) = (usize::MAX, none.clone());
    for y in 0..th {
        let mut sums = none.clone();
        for (sy, part) in under(y, h, th) {
            if sy != at {
                (at, row) = (sy, none.clone());
                let own = &dots[sy * w as usize..][..w as usize];
                columns.iter().for_each(|(x, sx, part)| add(&mut row[*x], own[*sx].map(f32::from), *part));
            }
            sums.iter_mut().zip(&row).for_each(|(sum, v)| add(sum, *v, part));
        }
        (0..).zip(sums).for_each(|(x, sum)| put(x, y, sum.map(|v| (v + 0.5) as u8)));
    }
}

/// Una mancha ya hecha: una letra, o un texto con dibujos a color.
pub struct Stain {
    /// Dónde empieza, contando desde su origen.
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub ink: Ink,
}

pub enum Ink {
    /// Lo que tapa de cada punto; el color es el del texto.
    Cover(Vec<u8>),
    Dots(Vec<Dot>),
}

/// Un texto y dónde va.
pub struct Written<'a> {
    /// Su hueco, en puntos de la ventana.
    pub rect: RectF,
    pub text: &'a str,
    pub font: &'a Font,
    pub color: Color,
    pub flow: Flow,
    pub scale: f32,
    /// Lo que ha subido la lista en la que está, en píxeles.
    pub by: f32,
    /// Lo que se va a ver, en píxeles de la ventana. Las manchas que caen fuera se pueden callar.
    pub clip: Rect,
}

/// Los puntos que deja una letra de un color, según lo que tape de cada uno.
pub type Inks = [Dot; 256];

/// De dónde salen las imágenes y las letras.
pub trait Source {
    fn image(&self, id: u64) -> Option<Rc<Pixels>>;
    /// Da cada mancha de un texto y el píxel de la ventana en el que va su origen.
    fn letters(&self, text: &Written, put: &mut dyn FnMut(&Stain, i32, i32));
    /// Lo que da [`Tone::table`]. Hacerla cuesta más que pintar un texto: conviene guardarla.
    fn inks(&self, color: Color) -> Rc<Inks>;
}

/// Cómo se corrige lo que tapa una letra para que se lea igual en claro que en oscuro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub gamma: f32,
    pub contrast: f32,
}

/// Donde se pinta: un trozo de la ventana.
pub struct Paper<'a> {
    pub dots: &'a mut [Dot],
    /// Qué trozo es, en píxeles.
    pub area: Rect,
}

impl Paper<'_> {
    fn row(&mut self, y: i32, from: i32, to: i32) -> &mut [Dot] {
        let a = &self.area;
        let start = (y - a.y) as usize * a.w as usize;
        &mut self.dots[start + (from - a.x) as usize..start + (to - a.x) as usize]
    }

    /// Pone una mancha con su origen en `at`, sin salirse de `clip`, que está dentro del papel.
    pub fn stain(&mut self, s: &Stain, at: (i32, i32), inks: &Inks, clip: Rect) {
        let long = match &s.ink {
            Ink::Cover(v) => v.len(),
            Ink::Dots(v) => v.len(),
        };
        let all = Rect::new(at.0 + s.x, at.1 + s.y, s.w as i32, (long / s.w.max(1)) as i32);
        let Some(r) = all.overlap(&clip) else { return };
        for y in r.y..r.bottom() {
            let start = (y - all.y) as usize * s.w + (r.x - all.x) as usize;
            let row = self.row(y, r.x, r.right());
            match &s.ink {
                Ink::Cover(v) => row.iter_mut().zip(&v[start..]).for_each(|(to, c)| over(to, inks[*c as usize])),
                Ink::Dots(v) => row.iter_mut().zip(&v[start..]).for_each(|(to, dot)| over(to, *dot)),
            }
        }
    }
}

/// Vuelve a pintar una zona, en píxeles de la ventana.
pub fn paint(on: &mut Paper, ops: &[Op], scale: f32, zone: Rect, from: &dyn Source) {
    let Some(zone) = zone.overlap(&on.area) else { return };
    let mut b = Brush { on, clip: zone, scale, by: 0.0, ramp: None };
    for y in zone.y..zone.bottom() {
        b.on.row(y, zone.x, zone.right()).fill([0; 4]);
    }
    for op in ops {
        if let Op::Scroll(list) = op {
            b.by = 0.0;
            b.clip = list.map_or(zone, |s| b.cut(&s.clip, zone));
            b.by = list.map_or(0.0, |s| s.pixels(scale));
        } else if b.clip.w > 0 {
            b.op(op, from);
        }
    }
}

struct Brush<'a, 'b> {
    on: &'a mut Paper<'b>,
    /// Lo que se puede tocar. Sin ancho, nada.
    clip: Rect,
    scale: f32,
    /// Lo que ha subido la lista, en píxeles.
    by: f32,
    /// El degradado del último borde. Casi todos los de una ventana tienen los mismos colores.
    ramp: Option<([Color; 4], Inks)>,
}

impl Brush<'_, '_> {
    /// De la ventana a los píxeles.
    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x * self.scale, y * self.scale - self.by)
    }

    fn shape(&self, r: &RectF, radius: f32) -> Shape {
        let ((x0, y0), (x1, y1)) = (self.at((r.x, r.y)), self.at((r.right(), r.bottom())));
        Shape::new(x0, y0, x1, y1, radius * self.scale)
    }

    /// La parte de `within` que queda en un hueco: los puntos cuyo centro está dentro.
    fn cut(&self, r: &RectF, within: Rect) -> Rect {
        let ((x0, y0), (x1, y1)) = (self.at((r.x, r.y)), self.at((r.right(), r.bottom())));
        let near = |v: f32| ceil(v - 0.5);
        let r = Rect::new(near(x0), near(y0), near(x1) - near(x0), near(y1) - near(y0));
        r.overlap(&within).unwrap_or_default()
    }

    fn op(&mut self, op: &Op, from: &dyn Source) {
        match op {
            Op::Rect { rect, radius, color } => {
                let shape = self.shape(rect, *radius);
                self.fill(&shape, ink(*color));
            }
            Op::Edge { rect, radius, line, light } => self.edge(rect, *radius, *line, light),
            Op::Ring { rect, thickness, fraction, color } => self.ring(rect, *thickness, *fraction, ink(*color)),
            Op::Image { rect, image, alpha } => {
                if let Some(p) = from.image(*image) {
                    self.image(rect, &p, *alpha);
                }
            }
            Op::Graph { points, base, color } => self.graph(points, *base, *color),
            Op::Line { runs, width, color, clip } => {
                let clip = self.cut(clip, self.clip);
                self.line(runs, *width, ink(*color), clip);
            }
            Op::Text { rect, text, font, color, flow } => {
                let clip = self.cut(&op.bounds(), self.clip);
                if clip.w == 0 || text.is_empty() || color.a == 0 {
                    return;
                }
                let inks = from.inks(*color);
                let (scale, by) = (self.scale, self.by);
                let text = Written { rect: *rect, text, font, color: *color, flow: *flow, scale, by, clip };
                from.letters(&text, &mut |s, x, y| self.on.stain(s, (x, y), &inks, clip));
            }
            Op::Wave { rect, color } => self.wave(rect, ink(*color)),
            Op::Scroll(_) => {}
        }
    }

    fn fill(&mut self, s: &Shape, ink: Dot) {
        let Some(all) = s.span().overlap(&self.clip).filter(|_| ink[3] > 0) else { return };
        let (mut y, mut sides) = (all.y, vec![]);
        while y < all.bottom() {
            let (a, b) = s.calm(y, &all);
            let inked = |x: i32| tint(ink, part(s.cover(x, y)));
            sides.clear();
            sides.extend((all.x..a).chain(b..all.right()).map(inked));
            let same = inked(a);
            let end = s.alike(y).min(all.bottom());
            for y in y..end {
                let (left, rest) = self.on.row(y, all.x, all.right()).split_at_mut((a - all.x) as usize);
                let (middle, right) = rest.split_at_mut((b - a) as usize);
                left.iter_mut().chain(right).zip(&sides).for_each(|(to, ink)| over(to, *ink));
                spread(middle, same);
            }
            y = end;
        }
    }

    fn edge(&mut self, rect: &RectF, radius: f32, line: f32, light: &[Color; 4]) {
        // La línea se traza por su centro: hasta ahí se redondea, y luego engorda hacia los dos lados.
        let half = line / 2.0;
        let mid = (radius - half).min(rect.w.min(rect.h) / 2.0 - half).max(0.0);
        let out = self.shape(rect, if mid > 0.0 { mid + half } else { 0.0 });
        let within = self.shape(&rect.inset(line), (mid - half).max(0.0));
        // Un cambio suele estar en medio de una caja grande, sin llegar a su borde.
        let Some(all) = out.span().overlap(&self.clip).filter(|r| !within.holds(r)) else { return };
        let ramp = self.ramp.take().filter(|r| r.0 == *light).unwrap_or_else(|| (*light, ramp(light)));
        // Empieza justo en una esquina y acaba en la otra, venga la caja como venga.
        let (dx, dy) = SLANT;
        let long = (out.x1 - out.x0) * dx + (out.y1 - out.y0) * dy;
        let (dx, dy) = (dx / long * 255.0, dy / long * 255.0);
        let ink = |x: i32, y: i32| {
            let t = (x as f32 + 0.5 - out.x0) * dx + (y as f32 + 0.5 - out.y0) * dy;
            ramp.1[(t + 0.5) as u8 as usize]
        };
        let (mut y, mut sides) = (all.y, vec![]);
        while y < all.bottom() {
            let (a, b) = out.calm(y, &all);
            let (c, d) = within.calm(y, &all);
            let (a, b) = (a.max(c), b.min(d).max(a.max(c)));
            let cover = |x: i32| part(out.cover(x, y) - within.cover(x, y));
            sides.clear();
            sides.extend((all.x..a).chain(b..all.right()).map(|x| (x, cover(x))).filter(|(_, c)| *c > 0));
            // Por dentro no hay nada que pintar.
            let same = if a < b { cover(a) } else { 0 };
            let end = out.alike(y).min(within.alike(y)).min(all.bottom());
            for y in y..end {
                let row = self.on.row(y, all.x, all.right());
                let mut dot = |x: i32, cover: u8| put(&mut row[(x - all.x) as usize], ink(x, y), cover);
                sides.iter().for_each(|(x, cover)| dot(*x, *cover));
                if same > 0 {
                    (a..b).for_each(|x| dot(x, same));
                }
            }
            y = end;
        }
        self.ramp = Some(ramp);
    }

    /// Un arco que empieza arriba y va con el reloj.
    fn ring(&mut self, rect: &RectF, thickness: f32, fraction: f32, ink: Dot) {
        let r = (rect.w.min(rect.h) - thickness) / 2.0 * self.scale;
        if r.is_nan() || r <= 0.0 || fraction <= 0.0 {
            return;
        }
        let (cx, cy) = self.at((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        let half = thickness * self.scale / 2.0;
        let (out, within) = (Disc::new(r + half), Disc::new((r - half).max(0.0)));
        let far = r + half;
        let Some(all) = Shape::new(cx - far, cy - far, cx + far, cy + far, 0.0).span().overlap(&self.clip) else {
            return;
        };
        let (s, c) = (fraction * std::f32::consts::TAU).sin_cos();
        // Lo que va después de empezar y antes de acabar; pasada la media vuelta, lo uno o lo otro.
        // Cerca de empezar y de acabar, los dos cortes miran a lados contrarios y sus partes se suman.
        let turn = |x: f32, y: f32| {
            if fraction >= 1.0 {
                return 1.0;
            }
            let (a, b) = (side(x, 1.0, 0.0), side(-x * c - y * s, c, s));
            match fraction {
                ..=0.25 => (a + b - 1.0).max(0.0),
                ..=0.5 => a.min(b),
                ..0.75 => a.max(b),
                _ => (a + b).min(1.0),
            }
        };
        for y in all.y..all.bottom() {
            let py = y as f32 + 0.5 - cy;
            let hole = within.calm(py.abs());
            let row = self.on.row(y, all.x, all.right());
            for (x, dot) in (all.x..).zip(row) {
                let px = x as f32 + 0.5 - cx;
                if px.abs() >= hole {
                    put(dot, ink, part((out.cover(px, py) - within.cover(px, py)) * turn(px, py)));
                }
            }
        }
    }

    fn image(&mut self, rect: &RectF, p: &Pixels, alpha: f32) {
        let s = self.shape(rect, 0.0);
        let Some(all) = s.span().overlap(&self.clip) else { return };
        let (dots, side, high) = (p.data.as_chunks::<4>().0, p.side as usize, p.high() as usize);
        if high == 0 {
            return;
        }
        let alpha = part(alpha);
        if let Some((left, top)) = s.sits(side, high) {
            let all = Rect::new(left, top, side as i32, high as i32).overlap(&self.clip).unwrap_or_default();
            for y in all.y..all.bottom() {
                let start = (y - top) as usize * side + (all.x - left) as usize;
                for (to, dot) in self.on.row(y, all.x, all.right()).iter_mut().zip(&dots[start..]) {
                    put(to, *dot, alpha);
                }
            }
            return;
        }
        // Entre qué dos puntos de la imagen cae el centro de cada uno, y a cuánto del primero.
        let between = |at: i32, from: f32, to: f32, many: usize| {
            let v = (at as f32 + 0.5 - from) / (to - from) * many as f32 - 0.5;
            let v = v.clamp(0.0, many as f32 - 1.0);
            (v as usize, (v as usize + 1).min(many - 1), v.fract())
        };
        // Cada fila de la imagen se mezcla a lo ancho una sola vez, y valen para varias de la ventana.
        let columns: Vec<_> = (all.x..all.right()).map(|x| between(x, s.x0, s.x1, side)).collect();
        let mix = |row: usize, to: &mut Vec<[f32; 4]>| {
            let own = &dots[row * side..][..side];
            to.clear();
            to.extend(columns.iter().map(|(left, right, u)| -> [f32; 4] {
                let (a, b) = (own[*left], own[*right]);
                std::array::from_fn(|i| a[i] as f32 + (b[i] as f32 - a[i] as f32) * u)
            }));
        };
        let mut rows = [(usize::MAX, vec![]), (usize::MAX, vec![])];
        for y in all.y..all.bottom() {
            let (up, down, v) = between(y, s.y0, s.y1, high);
            if rows[0].0 != up {
                rows.swap(0, 1);
            }
            for (own, row) in rows.iter_mut().zip([up, down]) {
                if own.0 != row {
                    own.0 = row;
                    mix(row, &mut own.1);
                }
            }
            let [above, below] = &rows;
            let row = self.on.row(y, all.x, all.right());
            for ((x, to), (a, b)) in (all.x..).zip(row).zip(above.1.iter().zip(&below.1)) {
                let dot = std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * v + 0.5) as u8);
                put(to, dot, times(alpha, part(s.cover(x, y))));
            }
        }
    }

    /// Los puntos van de izquierda a derecha.
    fn graph(&mut self, points: &[(f32, f32)], base: f32, color: Color) {
        let [first, .., last] = points else { return };
        let (x0, x1) = (self.at(*first).0, self.at(*last).0);
        let base = self.at((0.0, base)).1;
        // Ni el relleno ni la línea se salen por los lados.
        let (left, right) = (floor(x0), ceil(x1));
        let Some(all) = Rect { x: left, w: right - left, ..self.clip }.overlap(&self.clip) else { return };
        let faint = ink(color.faded(0.2));
        let mut i = 0;
        for x in all.x..all.right() {
            // Cada columna se mira en cuatro sitios.
            let tops: [f32; 4] = std::array::from_fn(|k| {
                let at = (x as f32 + (k as f32 + 0.5) / 4.0).max(x0).min(x1);
                while i + 2 < points.len() && self.at(points[i + 1]).0 < at {
                    i += 1;
                }
                let (a, b) = (self.at(points[i]), self.at(points[i + 1]));
                a.1 + (b.1 - a.1) * ((at - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0)
            });
            let wide = lap(x, x0, x1) / 4.0;
            let highest = tops.iter().fold(base, |a, b| a.min(*b));
            for y in floor(highest).max(all.y)..all.bottom() {
                let cover = part(tops.iter().map(|t| lap(y, *t, base)).sum::<f32>() * wide);
                put(&mut self.on.row(y, x, x + 1)[0], faint, cover);
            }
        }
        self.line(&[points.to_vec()], 1.5, ink(color), all);
    }

    /// Un tercio de lo alto es el grueso, y cada vuelta mide dos veces lo alto.
    fn wave(&mut self, rect: &RectF, ink: Dot) {
        let s = self.shape(rect, 0.0);
        let Some(all) = s.span().overlap(&self.clip).filter(|_| ink[3] > 0) else { return };
        let high = s.y1 - s.y0;
        let (middle, thick) = ((s.y0 + s.y1) / 2.0, (high / 3.0).max(1.0));
        let (far, pace) = ((high - thick) / 2.0, std::f32::consts::PI / high);
        for x in all.x..all.right() {
            let (sin, cos) = ((x as f32 + 0.5 - s.x0) * pace).sin_cos();
            // En una cuesta, una columna corta la línea al sesgo.
            let (at, half) = (middle - far * cos, thick / 2.0 * (far * pace * sin).hypot(1.0));
            let wide = lap(x, s.x0, s.x1);
            for y in all.y..all.bottom() {
                put(&mut self.on.row(y, x, x + 1)[0], ink, part(lap(y, at - half, at + half) * wide));
            }
        }
    }

    /// Cada punto toma lo que tape el tramo que le quede más cerca: así no se marca dónde acaba
    /// uno y empieza otro. Se va por columnas, que de una curva tocan pocos tramos.
    fn line(&mut self, runs: &[Vec<(f32, f32)>], width: f32, ink: Dot, clip: Rect) {
        let width = width * self.scale;
        let reach = width / 2.0 + 0.5;
        let near = |l: &Leg| l.x0 - reach < clip.right() as f32 && l.x0 + l.dx + reach > clip.x as f32;
        let pairs = runs.iter().flat_map(|r| r.windows(2));
        let mut legs: Vec<Leg> = pairs.map(|p| Leg::new(self.at(p[0]), self.at(p[1]))).filter(near).collect();
        if legs.is_empty() || clip.w == 0 || ink[3] == 0 {
            return;
        }
        if !legs.is_sorted_by(|a, b| a.x0 <= b.x0) {
            legs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        }
        // El color según a cuánto quede, al cuadrado: ahorra una raíz por punto.
        let steps = 256.0 / (reach * reach);
        let inks: Inks =
            std::array::from_fn(|i| tint(ink, part((reach - ((i as f32 + 0.5) / steps).sqrt()).min(width))));
        // A cuánto queda el tramo más cercano de cada punto de la columna.
        let mut far = vec![f32::MAX; clip.h as usize];
        let (mut first, mut next) = (0, 0);
        for x in clip.x..clip.right() {
            let cx = x as f32 + 0.5;
            while next < legs.len() && legs[next].x0 - reach < cx {
                next += 1;
            }
            let ended = |l: &Leg| l.x0 + l.dx + reach <= cx;
            while first < next && ended(&legs[first]) {
                first += 1;
            }
            let (mut top, mut bottom) = (clip.h, 0);
            for l in legs[first..next].iter().filter(|l| !ended(l)) {
                let (a, b) = l.span(cx, reach);
                let (a, b) = ((floor(a - reach) - clip.y).max(0), (floor(b + reach) + 1 - clip.y).min(clip.h));
                if a < b {
                    l.measure(cx, (clip.y + a) as f32 + 0.5, &mut far[a as usize..b as usize]);
                    (top, bottom) = (top.min(a), bottom.max(b));
                }
            }
            if top < bottom {
                let area = self.on.area;
                let mut at = ((clip.y + top - area.y) * area.w + x - area.x) as usize;
                for away in &mut far[top as usize..bottom as usize] {
                    let step = (std::mem::replace(away, f32::MAX) * steps) as u32;
                    if let Some(ink) = inks.get(step as usize) {
                        over(&mut self.on.dots[at], *ink);
                    }
                    at += area.w as usize;
                }
            }
        }
    }
}

/// Caja de esquinas redondas, en píxeles.
struct Shape {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    disc: Disc,
}

impl Shape {
    fn new(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Self {
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        Self { x0, y0, x1, y1, r, disc: Disc::new(r) }
    }

    /// Su esquina, si cae en píxeles enteros y mide justo eso. Al pasar de puntos a píxeles siempre falta un poco.
    fn sits(&self, wide: usize, high: usize) -> Option<(i32, i32)> {
        let is = |a: f32, b: f32| (a - b).abs() < 0.01;
        let (x, y) = (self.x0.round(), self.y0.round());
        let is_first = is(self.x0, x) && is(self.y0, y);
        (is_first && is(self.x1, x + wide as f32) && is(self.y1, y + high as f32)).then_some((x as i32, y as i32))
    }

    /// Los puntos que toca, aunque sea en parte.
    fn span(&self) -> Rect {
        let (x, y) = (floor(self.x0), floor(self.y0));
        Rect::new(x, y, ceil(self.x1) - x, ceil(self.y1) - y)
    }

    /// Lo que el centro de un punto se mete en la zona de una esquina.
    fn past(&self, x: i32, y: i32) -> (f32, f32) {
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        ((self.x0 + self.r - cx).max(cx - self.x1 + self.r), (self.y0 + self.r - cy).max(cy - self.y1 + self.r))
    }

    fn cover(&self, x: i32, y: i32) -> f32 {
        let plain = lap(x, self.x0, self.x1) * lap(y, self.y0, self.y1);
        let (dx, dy) = self.past(x, y);
        if self.r > 0.0 && dx > 0.0 && dy > 0.0 { plain.min(self.disc.cover(dx, dy)) } else { plain }
    }

    /// Si tapa entera una zona. Es una forma convexa: basta con mirar las cuatro esquinas.
    fn holds(&self, r: &Rect) -> bool {
        let whole = |x: i32, y: i32| self.cover(x, y) >= 1.0;
        [r.x, r.right() - 1].iter().all(|x| whole(*x, r.y) && whole(*x, r.bottom() - 1))
    }

    /// Hasta qué fila, sin contarla, son todas iguales que esta.
    fn alike(&self, y: i32) -> i32 {
        let room = (self.r - 0.5).max(0.0);
        if y >= ceil(self.y0 + room) { floor(self.y1 - room).max(y + 1) } else { y + 1 }
    }

    /// Desde qué columna y hasta cuál, dentro de `all`, una fila está tapada por igual.
    fn calm(&self, y: i32, all: &Rect) -> (i32, i32) {
        let (_, dy) = self.past(0, y);
        // En una esquina, desde el primer punto cuyo centro ya no está en lo redondo.
        let room = if self.r > 0.0 && dy > 0.0 { self.r - self.disc.calm(dy) - 0.5 } else { 0.0 }.max(0.0);
        let from = ceil(self.x0 + room).clamp(all.x, all.right());
        (from, floor(self.x1 - room).clamp(from, all.right()))
    }
}

struct Disc {
    r: f32,
}

impl Disc {
    /// Un borde curvo tapa algo menos que uno recto que lo toque: se descuenta del radio.
    fn new(r: f32) -> Self {
        Self { r: r - (1.0 / (24.0 * r)).min(r / 4.0) }
    }

    /// Lo que tapa de un punto cuyo centro está a `dx`, `dy` del suyo.
    fn cover(&self, dx: f32, dy: f32) -> f32 {
        let far = (dx * dx + dy * dy).sqrt();
        let left = self.r - far;
        if left >= CORNER {
            1.0
        } else if left <= -CORNER {
            0.0
        } else {
            side(left, dx / far, dy / far)
        }
    }

    /// Hasta qué distancia, a los lados de su centro, tapa enteros los puntos de la fila que pasa a `dy`.
    fn calm(&self, dy: f32) -> f32 {
        let r = self.r - CORNER;
        if dy < r { (r * r - dy * dy).sqrt() } else { 0.0 }
    }
}

/// Lo que tapa de un punto un borde recto que pasa a `depth` de su centro. `x` e `y` dicen hacia
/// dónde mira el borde.
fn side(depth: f32, x: f32, y: f32) -> f32 {
    let (x, y) = (x.abs(), y.abs());
    let (long, short) = (x.max(y), x.min(y));
    // Lo que falta para que el borde salga del todo del punto por la esquina más lejana.
    let left = (long + short) / 2.0 - depth.abs();
    let out = if left <= 0.0 {
        0.0
    } else if left < short {
        left * left / (2.0 * long * short)
    } else {
        (left - short / 2.0) / long
    };
    if depth > 0.0 { 1.0 - out } else { out }
}

/// Un tramo de una línea, de izquierda a derecha.
struct Leg {
    x0: f32,
    y0: f32,
    dx: f32,
    dy: f32,
    /// Uno entre lo que avanza, y entre el cuadrado de lo que mide.
    pace: f32,
    short: f32,
}

impl Leg {
    fn new(a: (f32, f32), b: (f32, f32)) -> Self {
        let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        Self { x0: a.0, y0: a.1, dx, dy, pace: 1.0 / dx.max(1e-6), short: 1.0 / (dx * dx + dy * dy).max(1e-12) }
    }

    /// Entre qué alturas va lo que tiene a menos de `reach` de una columna.
    fn span(&self, x: f32, reach: f32) -> (f32, f32) {
        let at = |x: f32| self.y0 + self.dy * ((x - self.x0) * self.pace).clamp(0.0, 1.0);
        let (a, b) = (at(x - reach), at(x + reach));
        (a.min(b), a.max(b))
    }

    /// Apunta a cuánto queda cada punto de una columna, al cuadrado, si es menos que lo que había.
    fn measure(&self, x: f32, top: f32, far: &mut [f32]) {
        let px = x - self.x0;
        for (i, best) in far.iter_mut().enumerate() {
            let py = top + i as i32 as f32 - self.y0;
            let t = (px * self.dx + py * self.dy) * self.short;
            let t = if t > 0.0 { t } else { 0.0 };
            let t = if t < 1.0 { t } else { 1.0 };
            let (ex, ey) = (px - self.dx * t, py - self.dy * t);
            let away = ex * ex + ey * ey;
            *best = if away < *best { away } else { *best };
        }
    }
}

impl Tone {
    /// Lo que deja una letra de este color según lo que tape de cada punto.
    ///
    /// Es lo que hace Windows con las letras en gris. La fórmula y los números son los que usa
    /// Windows Terminal (`dwrite_helpers`, MIT, © Microsoft Corporation; aviso en LICENCIAS.txt).
    pub fn table(&self, color: Color) -> Inks {
        const RATIOS: [[f32; 4]; 13] = [
            [0.0, 0.0, 0.0, 0.0],
            [0.0166, -0.0807, 0.2227, -0.0751],
            [0.0350, -0.1760, 0.4325, -0.1370],
            [0.0543, -0.2821, 0.6302, -0.1876],
            [0.0739, -0.3963, 0.8167, -0.2287],
            [0.0933, -0.5161, 0.9926, -0.2616],
            [0.1121, -0.6395, 1.1588, -0.2877],
            [0.1300, -0.7649, 1.3159, -0.3080],
            [0.1469, -0.8911, 1.4644, -0.3234],
            [0.1627, -1.0170, 1.6051, -0.3347],
            [0.1773, -1.1420, 1.7385, -0.3426],
            [0.1908, -1.2652, 1.8650, -0.3476],
            [0.2031, -1.3864, 1.9851, -0.3501],
        ];
        let row = RATIOS[((self.gamma * 10.0).round() - 10.0).clamp(0.0, 12.0) as usize];
        let (odd, even) = (65536.0 / (255.0 * 255.0), 256.0 / 255.0);
        let g = [row[0] * odd, row[1] * even, row[2] * odd, row[3] * even];
        let [r, g_, b] = [color.r, color.g, color.b].map(|v| v as f32 / 255.0);
        let light = 0.30 * r + 0.59 * g_ + 0.11 * b;
        let k = self.contrast * (3.0 - 4.0 * light).clamp(0.0, 1.0);
        let f = 0.25 * r + 0.5 * g_ + 0.25 * b;
        std::array::from_fn(|i| {
            let a = i as f32 / 255.0;
            let a = a * (k + 1.0) / (a * k + 1.0);
            let a = a + a * (1.0 - a) * ((g[0] * f + g[1]) * a + (g[2] * f + g[3]));
            let a = a * color.a as f32 / 255.0;
            [b, g_, r, 1.0].map(|v| part(v * a))
        })
    }
}

/// El color de un borde en 256 sitios de su camino.
fn ramp(light: &[Color; 4]) -> Inks {
    let light = light.map(|c| [c.b, c.g, c.r, 255].map(|v| v as f32 * c.a as f32 / 255.0));
    std::array::from_fn(|n| {
        let t = n as f32 / 255.0;
        let i = if t < STOPS[1] { 0 } else { 1 + (t >= STOPS[2]) as usize };
        let f = (t - STOPS[i]) / (STOPS[i + 1] - STOPS[i]);
        std::array::from_fn(|k| (light[i][k] + (light[i + 1][k] - light[i][k]) * f + 0.5) as u8)
    })
}

fn ink(c: Color) -> Dot {
    [times(c.b, c.a), times(c.g, c.a), times(c.r, c.a), c.a]
}

/// Lo que un punto, en fila o en columna, comparte con un tramo.
fn lap(at: i32, from: f32, to: f32) -> f32 {
    (to.min(at as f32 + 1.0) - from.max(at as f32)).clamp(0.0, 1.0)
}

/// El píxel en el que cae un sitio. Se queda en números que caben de sobra en cualquier pantalla.
fn floor(v: f32) -> i32 {
    let v = v.clamp(-1e6, 1e6);
    // Más barato que `f32::floor`, que sin SSE 4.1 es una llamada.
    let i = v as i32;
    i - (v < i as f32) as i32
}

fn ceil(v: f32) -> i32 {
    -floor(-v)
}

/// De 0 a 1, en 256 pasos.
fn part(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

/// El producto de dos partes, redondeado.
fn times(a: u8, b: u8) -> u8 {
    let v = a as u16 * b as u16 + 128;
    ((v + (v >> 8)) >> 8) as u8
}

/// Una parte de un punto, en 255 pasos.
fn tint(dot: Dot, part: u8) -> Dot {
    // Como `times`, de dos en dos valores: cada producto cabe en 16 bits.
    let two = |v: u32| {
        let v = (v & 0x00FF_00FF) * part as u32 + 0x0080_0080;
        ((v + ((v >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF
    };
    let v = u32::from_le_bytes(dot);
    (two(v) | (two(v >> 8) << 8)).to_le_bytes()
}

/// Los cuatro valores a la vez. Ninguno se pasa: ningún punto tiene más color que opacidad.
fn add(a: Dot, b: Dot) -> Dot {
    u32::from_le_bytes(a).wrapping_add(u32::from_le_bytes(b)).to_le_bytes()
}

/// Pone un punto encima de otro. Sin preguntar si se ve algo: adivinarlo cuesta más que hacerlo.
fn over(to: &mut Dot, ink: Dot) {
    *to = add(ink, tint(*to, 255 - ink[3]));
}

fn put(to: &mut Dot, ink: Dot, cover: u8) {
    over(to, tint(ink, cover));
}

/// Lo mismo en toda una fila.
fn spread(row: &mut [Dot], ink: Dot) {
    match ink[3] {
        0 => {}
        255 => row.fill(ink),
        _ if row.len() < 8 => row.iter_mut().for_each(|to| over(to, ink)),
        // Son dos vueltas a propósito: cada una la hace el procesador de dieciséis en dieciséis.
        a => {
            row.as_flattened_mut().iter_mut().for_each(|to| *to = times(*to, 255 - a));
            row.iter_mut().for_each(|to| *to = add(*to, ink));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ui::{Align, Scroll};

    const WHITE: Color = Color { r: 255, g: 255, b: 255, a: 255 };
    const HALF: Color = Color { r: 200, g: 100, b: 50, a: 128 };

    /// Letras de mentira: cada una es una caja de 6 x 8. La primera imagen es un tablero, y la tercera mide 4 x 2 y va de
    /// menos a más.
    pub struct Toys;

    impl Source for Toys {
        fn image(&self, id: u64) -> Option<Rc<Pixels>> {
            let dot = |x: u32, y: u32| if (x + y).is_multiple_of(2) { [10, 20, 30, 255] } else { [100, 50, 0, 100] };
            let data = match id {
                1 => (0..16).flat_map(|i| dot(i % 4, i / 4)).collect(),
                3 => (0..8).flat_map(|i| [i * 10, 0, 0, 255]).collect(),
                _ => return None,
            };
            Some(Rc::new(Pixels { side: 4, data }))
        }
        fn letters(&self, t: &Written, put: &mut dyn FnMut(&Stain, i32, i32)) {
            let (x, y) = ((t.rect.x * t.scale) as i32, (t.rect.y * t.scale - t.by) as i32);
            for (i, c) in t.text.chars().enumerate() {
                let ink = match c {
                    '!' => Ink::Dots(vec![[1, 2, 3, 128]; 48]),
                    _ => Ink::Cover((0..48).map(|i| (i * 5) as u8).collect()),
                };
                put(&Stain { x: 1, y: -2, w: 6, ink }, x + 8 * i as i32, y);
            }
        }
        fn inks(&self, color: Color) -> Rc<Inks> {
            Rc::new(Tone { gamma: 1.8, contrast: 1.0 }.table(color))
        }
    }

    /// Lo pintado en una hoja que ya estaba sucia.
    fn painted(ops: &[Op], size: (i32, i32), scale: f32) -> Vec<Dot> {
        let all = Rect::new(0, 0, size.0, size.1);
        let mut dots = vec![[9, 8, 7, 200]; (size.0 * size.1) as usize];
        paint(&mut Paper { dots: &mut dots, area: all }, ops, scale, all, &Toys);
        dots
    }

    fn one(op: Op, size: (i32, i32)) -> Vec<Dot> {
        painted(&[op], size, 1.0)
    }

    fn rect(x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) -> Op {
        Op::Rect { rect: RectF::new(x, y, w, h), radius, color }
    }

    /// Lo que hay tapado en total, en puntos.
    fn ink(dots: &[Dot]) -> f32 {
        dots.iter().map(|d| d[3] as f32 / 255.0).sum()
    }

    #[test]
    fn sin_nada_que_pintar_queda_vacio() {
        assert!(painted(&[], (5, 3), 1.0).iter().all(|d| *d == [0; 4]));
    }

    #[test]
    fn una_caja_tapa_sus_puntos_y_ninguno_mas() {
        let got = one(rect(2.0, 1.0, 3.0, 2.0, 0.0, HALF), (7, 4));
        // El color, multiplicado por su opacidad: 200, 100 y 50 por 128 entre 255.
        for (i, d) in got.iter().enumerate() {
            let (x, y) = (i % 7, i / 7);
            let within = (2..5).contains(&x) && (1..3).contains(&y);
            assert_eq!(*d, if within { [25, 50, 100, 128] } else { [0; 4] }, "{x}, {y}");
        }
    }

    #[test]
    fn un_borde_en_medio_de_un_punto_lo_tapa_a_medias() {
        let got = one(rect(1.25, 0.5, 2.5, 1.0, 0.0, WHITE), (5, 2));
        let alpha: Vec<u8> = got.iter().map(|d| d[3]).collect();
        assert_eq!(alpha, [0, 96, 128, 96, 0, 0, 96, 128, 96, 0]);
        assert!(got.iter().all(|d| d[0] == d[3] && d[1] == d[3] && d[2] == d[3]));
        // Más estrecha que un punto y dentro de uno solo.
        assert_eq!(
            one(rect(1.2, 0.0, 0.5, 1.0, 0.0, WHITE), (3, 1)).iter().map(|d| d[3]).collect::<Vec<_>>(),
            [0, 128, 0]
        );
    }

    #[test]
    fn lo_de_encima_se_mezcla_con_lo_de_debajo() {
        let below = rect(0.0, 0.0, 2.0, 1.0, 0.0, Color { r: 0, g: 200, b: 100, a: 255 });
        let got = painted(&[below, rect(1.0, 0.0, 2.0, 1.0, 0.0, HALF)], (3, 1), 1.0);
        // 100 x 127 / 255 + 25; 200 x 127 / 255 + 50; 0 + 100.
        assert_eq!(got, [[100, 200, 0, 255], [75, 150, 100, 255], [25, 50, 100, 128]]);
    }

    #[test]
    fn solo_cambia_la_zona_pedida() {
        let mut dots = vec![[7; 4]; 40];
        let mut on = Paper { dots: &mut dots, area: Rect::new(100, 50, 8, 5) };
        // Se sale de la hoja: se queda en lo que haya.
        paint(&mut on, &[rect(0.0, 0.0, 500.0, 51.0, 0.0, WHITE)], 1.0, Rect::new(104, 49, 90, 3), &Toys);
        for (i, d) in dots.iter().enumerate() {
            let want = match (i % 8, i / 8) {
                (0..4, _) | (_, 2..) => [7; 4],
                (_, 0) => [255; 4],
                _ => [0; 4],
            };
            assert_eq!(*d, want, "{i}");
        }
        paint(&mut Paper { dots: &mut dots, area: Rect::new(100, 50, 8, 5) }, &[], 1.0, Rect::new(0, 0, 9, 9), &Toys);
        assert_eq!(dots[0], [7; 4]);
    }

    #[test]
    fn se_amplia_con_la_escala() {
        let op = rect(2.0, 1.0, 2.0, 1.0, 0.0, WHITE);
        let got = painted(&[op], (8, 4), 1.5);
        let alpha: Vec<u8> = got.iter().map(|d| d[3]).collect();
        assert_eq!(alpha[8..16], [0, 0, 0, 128, 128, 128, 0, 0]);
        assert_eq!(alpha[16..24], [0, 0, 0, 255, 255, 255, 0, 0]);
    }

    #[test]
    fn las_esquinas_se_redondean() {
        for (r, x, w) in [(4.0, 1.0, 12.0), (3.0, 1.0, 12.0), (6.0, 1.0, 12.0), (4.0, 1.4, 11.3), (1.5, 1.0, 12.0)] {
            let got = one(rect(x, 1.0, w, 12.0, r, WHITE), (14, 14));
            let at = |x: usize, y: usize| got[y * 14 + x][3];
            let area = w * 12.0 - (4.0 - std::f32::consts::PI) * r * r;
            assert!((ink(&got) - area).abs() < 0.3, "radio {r}: {} y no {area}", ink(&got));
            assert!(at(1, 1) < 200 && at(7, 1) >= 247 && at(7, 7) == 255 && at(0, 7) == 0, "radio {r}");
            if x == 1.0 {
                for y in 0..14 {
                    for x in 0..14 {
                        assert_eq!((at(x, y), at(x, y)), (at(13 - x, y), at(y, x)), "radio {r} en {x}, {y}");
                    }
                }
            }
        }
        // El radio no pasa de la mitad: queda un círculo.
        let disc = one(rect(1.0, 1.0, 10.0, 10.0, 99.0, WHITE), (12, 12));
        assert!((ink(&disc) - 25.0 * std::f32::consts::PI).abs() < 0.3, "{}", ink(&disc));
    }

    #[test]
    fn un_borde_va_por_dentro_y_cambia_de_color() {
        let light = [1.0, 0.5, 0.25, 0.75].map(|a| WHITE.faded(a));
        let edge = |radius, line| Op::Edge { rect: RectF::new(2.0, 1.0, 40.0, 20.0), radius, line, light };
        let got = one(edge(0.0, 1.0), (44, 22));
        let at = |x: usize, y: usize| got[y * 44 + x][3];
        assert_eq!(got.iter().filter(|d| d[3] > 0).count(), 2 * 40 + 2 * 18);
        // Medio punto hacia dentro de cada esquina, que es donde está el centro de cada punto.
        assert_eq!((at(2, 1), at(41, 20)), (248, 184));
        // Cambia hacia la otra esquina: más hacia abajo que de lado.
        assert!(at(12, 1) < at(2, 1) && at(2, 11) < at(12, 1) && at(1, 1) == 0 && at(3, 2) == 0);
        // Con esquinas: lo que ocupa la raya es su largo por su grueso.
        for (radius, line) in [(8.0, 1.0), (8.0, 1.5), (3.0, 2.0)] {
            let plain = Op::Edge { rect: RectF::new(2.0, 1.0, 40.0, 20.0), radius, line, light: [WHITE; 4] };
            let r = radius - line / 2.0;
            let long = 2.0 * (40.0 + 20.0 - 2.0 * line) - 8.0 * r + std::f32::consts::TAU * r;
            let got = ink(&one(plain, (44, 22)));
            assert!((got - long * line).abs() < 0.02 * long, "{radius}, {line}: {got} y no {}", long * line);
        }
    }

    #[test]
    fn un_anillo_empieza_arriba_y_va_con_el_reloj() {
        let ring =
            |fraction| Op::Ring { rect: RectF::new(1.0, 1.0, 20.0, 20.0), thickness: 4.0, fraction, color: WHITE };
        let whole = std::f32::consts::TAU * 8.0 * 4.0;
        for fraction in [1.0, 0.75, 0.5, 0.3, 0.1] {
            let got = one(ring(fraction), (22, 22));
            assert!((ink(&got) - whole * fraction).abs() < 0.01 * whole, "{fraction}: {}", ink(&got));
            assert_eq!(got[11 * 22 + 11][3], 0, "el centro queda libre");
        }
        let quarter = one(ring(0.25), (22, 22));
        let at = |x: usize, y: usize| quarter[y * 22 + x][3];
        assert_eq!((at(11, 2), at(19, 10), at(10, 2), at(19, 11), at(2, 10)), (255, 255, 0, 0, 0));
        let most = one(ring(0.75), (22, 22));
        let at = |x: usize, y: usize| most[y * 22 + x][3];
        assert_eq!((at(11, 2), at(19, 11), at(2, 11), at(10, 2), at(2, 10)), (255, 255, 255, 0, 0));
        // Con el centro en medio de un punto, empieza a la mitad de ese punto sea cual sea su parte.
        for fraction in [0.1, 0.25, 0.4, 0.5, 0.51, 0.6, 0.75, 0.9] {
            let rect = RectF::new(1.5, 1.5, 20.0, 20.0);
            let got = one(Op::Ring { rect, thickness: 4.0, fraction, color: WHITE }, (24, 24));
            let at = |x: usize, y: usize| got[y * 24 + x][3];
            assert!(at(10, 3) == 0 && at(11, 3).abs_diff(128) <= 1 && at(12, 3) == 255, "{fraction}: {}", at(11, 3));
            assert!((ink(&got) - whole * fraction).abs() < 0.01 * whole, "{fraction}: {}", ink(&got));
        }
        // Uno más grueso que él mismo no pinta nada.
        let thick = Op::Ring { rect: RectF::new(1.0, 1.0, 6.0, 6.0), thickness: 6.0, fraction: 1.0, color: WHITE };
        assert_eq!(ink(&one(thick, (8, 8))), 0.0);
    }

    #[test]
    fn una_linea_va_por_donde_se_le_dice() {
        let color = Color { r: 200, g: 100, b: 50, a: 255 };
        let runs = vec![
            vec![(5.0, 10.0), (30.0, 10.0)],
            vec![(50.0, 10.0), (95.0, 10.0)],
            vec![(20.0, 60.0), (22.0, 30.0), (24.0, 60.0)],
        ];
        let got = one(Op::Line { runs, width: 2.0, color, clip: RectF::new(10.0, 0.0, 80.0, 70.0) }, (100, 80));
        let at = |x: usize, y: usize| got[y * 100 + x];
        for (x, y) in [(12, 9), (12, 10), (29, 9), (50, 10), (89, 9)] {
            assert_eq!(at(x, y), [50, 100, 200, 255], "{x}, {y}");
        }
        // Ni une sus trozos, ni se sale de su hueco, ni deja un pico largo donde se dobla.
        for (x, y) in [(7, 9), (40, 9), (40, 10), (92, 9), (12, 7), (12, 12), (22, 26)] {
            assert_eq!(at(x, y), [0; 4], "{x}, {y}");
        }
        assert!(at(21, 50)[3] > 0 && at(23, 50)[3] > 0 && at(21, 31)[3] > 0);
    }

    #[test]
    fn una_linea_ocupa_su_largo_por_su_grueso_y_acaba_redonda() {
        for width in [1.0f32, 1.5, 2.0, 3.0] {
            for i in 0..12 {
                let (s, c) = (i as f32 / 12.0 * std::f32::consts::TAU + 0.1).sin_cos();
                let runs =
                    vec![vec![(50.0, 50.0), (50.0 + 20.0 * c, 50.0 + 20.0 * s), (50.0 + 40.0 * c, 50.0 + 40.0 * s)]];
                let got =
                    one(Op::Line { runs, width, color: WHITE, clip: RectF::new(0.0, 0.0, 100.0, 100.0) }, (100, 100));
                let want = 40.0 * width + std::f32::consts::PI * width * width / 4.0;
                assert!(
                    (ink(&got) - want).abs() < 0.04 * want + 0.2 * width,
                    "{width} hacia {i}: {} y no {want}",
                    ink(&got)
                );
            }
        }
    }

    #[test]
    fn una_linea_translucida_no_se_marca_donde_se_dobla() {
        let runs = vec![vec![(2.0, 10.0), (10.0, 10.0), (18.0, 10.0), (18.0, 2.0)]];
        let got = one(Op::Line { runs, width: 2.0, color: HALF, clip: RectF::new(0.0, 0.0, 20.0, 20.0) }, (20, 20));
        assert!(got.iter().all(|d| d[3] <= 128), "{:?}", got.iter().map(|d| d[3]).max());
        assert_eq!(got[9 * 20 + 10], [25, 50, 100, 128]);
    }

    #[test]
    fn una_onda_sube_y_baja_por_toda_su_caja() {
        for (scale, h) in [(1.0, 3), (2.0, 3), (1.0, 5)] {
            let (wide, high, thick) = (12.0 * h as f32, h as f32 * scale, (h as f32 * scale / 3.0).max(1.0));
            let size = (((wide + 6.0) * scale) as i32, ((h as f32 + 4.0) * scale) as i32);
            let op = Op::Wave { rect: RectF::new(3.0, 2.0, wide, h as f32), color: WHITE };
            let got = painted(&[op], size, scale);
            // Lo que hay en cada columna, y a qué altura de su caja.
            let column = |x: i32| {
                let own = (0..size.1).map(|y| (y as f32 + 0.5 - 2.0 * scale, got[(y * size.0 + x) as usize][3]));
                let own: Vec<_> = own.map(|(y, a)| (y, a as f32 / 255.0)).collect();
                assert!(own.iter().all(|(y, a)| (0.0..high).contains(y) || *a == 0.0), "se sale en {x}: {own:?}");
                let all = own.iter().map(|o| o.1).sum::<f32>();
                (all, own.iter().map(|(y, a)| y * a).sum::<f32>() / all)
            };
            let (from, to) = ((3.0 * scale) as i32, ((3.0 + wide) * scale) as i32);
            assert_eq!((column(from - 1).0, column(to).0), (0.0, 0.0));
            let columns: Vec<_> = (from..to).map(column).collect();
            // Igual de gruesa en todas partes: en las cuestas, una columna corta más.
            assert!(columns.iter().all(|(all, _)| (0.9 * thick..1.6 * thick).contains(all)), "{columns:?}");
            let far = |pick: fn(f32, f32) -> f32| columns.iter().map(|c| c.1).reduce(pick).unwrap();
            let (top, bottom) = (far(f32::min), far(f32::max));
            assert!(top < 0.6 * thick + 0.1 && bottom > high - 0.6 * thick - 0.1, "{scale}, {h}: de {top} a {bottom}");
            // Una vuelta entera cada dos veces su altura.
            let turn = 2 * high as usize;
            assert!(columns.windows(turn + 1).all(|w| (w[0].1 - w[turn].1).abs() < 0.02), "{columns:?}");
        }
    }

    #[test]
    fn una_grafica_se_rellena_hasta_su_base() {
        let op = Op::Graph { points: vec![(2.0, 4.0), (10.0, 12.0), (18.0, 4.0)], base: 16.0, color: WHITE };
        let got = one(op, (20, 18));
        let at = |x: usize, y: usize| got[y * 20 + x][3];
        // Debajo, a un quinto; encima, nada; en la línea, entera.
        assert_eq!((at(3, 14), at(10, 14), at(17, 14), at(10, 6), at(3, 2)), (51, 51, 51, 0, 0));
        assert_eq!((at(10, 17), at(0, 14), at(19, 14)), (0, 0, 0));
        assert!(at(6, 8) > 200 && at(13, 8) > 200, "{} {}", at(6, 8), at(13, 8));
        for points in [vec![], vec![(3.0, 3.0)]] {
            assert_eq!(ink(&one(Op::Graph { points, base: 9.0, color: WHITE }, (10, 10))), 0.0);
        }
    }

    #[test]
    fn una_imagen_a_su_tamano_se_copia() {
        let draw = |x, y, side, alpha| one(Op::Image { rect: RectF::new(x, y, side, side), image: 1, alpha }, (8, 8));
        let got = draw(2.0, 1.0, 4.0, 1.0);
        for (i, d) in got.iter().enumerate() {
            let (x, y) = (i % 8, i / 8);
            let within = (2..6).contains(&x) && (1..5).contains(&y);
            let want = if (x + y) % 2 == 1 { [10, 20, 30, 255] } else { [100, 50, 0, 100] };
            assert_eq!(*d, if within { want } else { [0; 4] }, "{x}, {y}");
        }
        assert_eq!(draw(2.0, 1.0, 4.0, 0.5)[8 + 2..8 + 4], [[5, 10, 15, 128], [50, 25, 0, 50]]);
        assert_eq!(ink(&one(Op::Image { rect: RectF::new(0.0, 0.0, 8.0, 8.0), image: 2, alpha: 1.0 }, (8, 8))), 0.0);
    }

    /// Con el texto a 125 %, un píxel entero contado en puntos no siempre vuelve a salir entero.
    #[test]
    fn una_imagen_casi_en_su_sitio_tambien_se_copia() {
        let whole = painted(&[Op::Image { rect: RectF::new(0.0, 1.0, 4.0, 4.0), image: 1, alpha: 1.0 }], (4, 6), 1.0);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.25, 3.0] {
            for x in 0..300 {
                let rect = RectF::new(x as f32 / scale, 700.0 / scale, 4.0 / scale, 4.0 / scale);
                let by = 699.0 / scale;
                let clip = RectF::new(0.0, 0.0, 900.0, 900.0);
                let list = Op::Scroll(Some(Scroll { clip, by, long: 0.0 }));
                let got = painted(&[list, Op::Image { rect, image: 1, alpha: 1.0 }], (304, 6), scale);
                let row = |y: usize| &got[y * 304 + x as usize..][..4];
                assert!((0..6).all(|y| row(y) == &whole[y * 4..][..4]), "{x} a {scale}");
            }
        }
    }

    /// Copiarla cuesta mucho menos que mezclar sus puntos, y en las grandes se nota.
    #[test]
    fn una_grande_casi_en_su_sitio_no_se_mezcla() {
        let mut d = crate::text::tests::Dice::new(3);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.25, 3.0] {
            for _ in 0..500 {
                let [x, y] = [0; 2].map(|_| d.below(900) as i32);
                let [w, h] = [0; 2].map(|_| 200 + d.below(1800));
                let put = |far: f32| {
                    let r = RectF::new((x as f32 + far) / scale, y as f32 / scale, w as f32 / scale, h as f32 / scale);
                    let shape = Shape::new(r.x * scale, r.y * scale, r.right() * scale, r.bottom() * scale, 0.0);
                    (shape.sits(w, h), shape.sits(w + 1, h), shape.sits(w, h - 1))
                };
                assert_eq!(put(0.0), (Some((x, y)), None, None), "{w}×{h} a {scale}");
                assert_eq!(put(0.1).0, None, "{w}×{h} a {scale}");
            }
        }
    }

    #[test]
    fn una_imagen_que_no_es_cuadrada() {
        let draw = |w, h| {
            let got = one(Op::Image { rect: RectF::new(1.0, 1.0, w, h), image: 3, alpha: 1.0 }, (10, 6));
            // El azul de cada fila, donde haya algo.
            let row = |row: &[Dot]| row.iter().filter(|d| d[3] > 0).map(|d| d[0]).collect::<Vec<_>>();
            got.chunks(10).map(row).filter(|row| !row.is_empty()).collect::<Vec<_>>()
        };
        let (up, down) = (vec![0, 10, 20, 30], vec![40, 50, 60, 70]);
        assert_eq!(draw(4.0, 2.0), [up.clone(), down.clone()]);
        // Estirada, los de las orillas siguen siendo los suyos.
        let tall = draw(4.0, 4.0);
        assert_eq!((tall.len(), &tall[0], &tall[3]), (4, &up, &down));
        let wide = draw(8.0, 2.0);
        assert_eq!((wide.len(), wide[0].len(), wide[0][0], wide[1][7]), (2, 8, 0, 70));
        assert!(wide.iter().all(|row| row.is_sorted()), "{wide:?}");
    }

    #[test]
    fn lo_que_no_cabe_se_encoge_sin_perder_nada() {
        // Tres en dos: cada uno es uno entero y medio del de en medio.
        let row: Vec<u8> = [0, 90, 180].into_iter().flat_map(|v| [v, v, v, 255]).collect();
        let two = Pixels::framed(&row.repeat(3), (3, 3), 2);
        assert_eq!(two.data[..8], [30, 30, 30, 255, 150, 150, 150, 255]);
        // Una raya de un punto no desaparece, esté donde esté.
        for at in 0..48 {
            let dots: Vec<u8> = (0..48 * 48).flat_map(|i| if i % 48 == at { [255; 4] } else { [0; 4] }).collect();
            let all: u32 =
                Pixels::framed(&dots, (48, 48), 40).data[..160].iter().step_by(4).map(|v| u32::from(*v)).sum();
            assert!(all.abs_diff(255 * 40 / 48) <= 1, "{at}: {all}");
        }
        // Lo de un solo color sigue igual, y lo que cabe se queda como está, en medio.
        let flat = Pixels::framed(&[10, 20, 30, 40].repeat(31 * 31), (31, 31), 20);
        assert_eq!(flat.data, [10, 20, 30, 40].repeat(20 * 20));
        let small = Pixels::framed(&[1, 2, 3, 4, 5, 6, 7, 8], (2, 1), 4);
        assert_eq!(small.data[16..32], [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]);
        assert_eq!(small.data.iter().filter(|v| **v > 0).count(), 8);
    }

    /// Lo mismo, partiendo cada punto en tantos como mide lo que sale.
    #[test]
    fn encogido_al_azar_es_la_media_exacta() {
        let mut d = crate::text::tests::Dice::new(7);
        for _ in 0..300 {
            let (w, h, side) = (1 + d.below(40) as u32, 1 + d.below(40) as u32, 1 + d.below(30) as u32);
            let from: Vec<u8> = (0..w * h * 4).map(|_| d.below(256) as u8).collect();
            let big = w.max(h).max(side);
            let [tw, th] = [w, h].map(|long| (long * side / big).max(1));
            let mut want = vec![0.0; (side * side * 4) as usize];
            for i in 0..tw * th * 4 {
                let (x, y, c) = (i / 4 % tw, i / 4 / tw, i % 4);
                let part = |n: u32| {
                    let (sx, sy) = ((x * w + n % w) / tw, (y * h + n / w) / th);
                    u32::from(from[((sy * w + sx) * 4 + c) as usize])
                };
                let mean = f64::from((0..w * h).map(part).sum::<u32>()) / f64::from(w * h);
                want[((((side - th) / 2 + y) * side + (side - tw) / 2 + x) * 4 + c) as usize] = mean;
            }
            let got = Pixels::framed(&from, (w, h), side).data;
            let is_near = |(got, want): (&u8, &f64)| (f64::from(*got) - want).abs() <= 0.501;
            assert!(got.len() == want.len() && got.iter().zip(&want).all(is_near), "{w}×{h} en {side}");
        }
    }

    /// Para verla entera en un hueco: con su forma, y sin agrandarla.
    #[test]
    fn encogida_hasta_que_cabe() {
        let mut d = crate::text::tests::Dice::new(8);
        for _ in 0..300 {
            let [w, h, wide, high] = [40, 40, 30, 30].map(|most| 1 + d.below(most) as u32);
            let from: Vec<u8> = (0..w * h * 4).map(|_| d.below(256) as u8).collect();
            let got = Pixels::fitted(from.clone(), (w, h), (wide, high));
            let (tw, th) = (got.side, got.high());
            assert_eq!(got.data.len() as u32, tw * th * 4);
            if w <= wide && h <= high {
                assert!((tw, th) == (w, h) && got.data == from);
                continue;
            }
            // Llega justo a una de las dos orillas, y en la otra se redondea.
            assert!(tw <= wide && th <= high && (tw == wide || th == high), "{w}×{h} en {wide}×{high}: {tw}×{th}");
            let gap = (h * tw).abs_diff(th * w) * 2;
            let is_like = tw == wide && gap <= w || th == high && gap <= h;
            assert!(is_like || tw == 1 || th == 1, "{w}×{h} en {wide}×{high}: {tw}×{th}");
            // Los mismos puntos que en un cuadro, si sale igual de grande.
            if tw == th && w == h {
                assert_eq!(got.data, Pixels::framed(&from, (w, h), tw).data);
            }
            let mean = |all: &[u8]| all.iter().map(|v| f64::from(*v)).sum::<f64>() / all.len() as f64;
            assert!((mean(&got.data) - mean(&from)).abs() < 1.0, "{w}×{h} en {wide}×{high}");
        }
    }

    #[test]
    fn lo_blanco_o_negro_se_ve_en_cualquier_fondo() {
        let seen = |dots: &[[u8; 4]]| Pixels { side: 2, data: dots.concat() }.on_any().data;
        let grey = [[128, 128, 128, 255], [64, 64, 64, 128], [0; 4], [128, 128, 128, 255]].concat();
        // Cada uno con su borde suave, y casi blanco o casi negro.
        assert_eq!(seen(&[[255; 4], [128; 4], [0; 4], [240, 240, 235, 255]]), grey);
        assert_eq!(seen(&[[0, 0, 0, 255], [0, 0, 0, 128], [0; 4], [32, 28, 28, 255]]), grey);
        // Lo que lleva algún color, o los dos, ya se ve.
        for other in [[200, 90, 0, 255], [0, 0, 0, 255], [60, 60, 60, 255]] {
            let dots = [[255; 4], [128; 4], [0; 4], other];
            assert_eq!(seen(&dots), dots.concat(), "{other:?}");
        }
        let yellow = [[0, 255, 255, 255], [0, 128, 128, 128], [0; 4], [0, 255, 255, 255]];
        assert_eq!(seen(&yellow), yellow.concat());
    }

    #[test]
    fn una_imagen_movida_o_encogida_se_suaviza() {
        let draw = |x, side| one(Op::Image { rect: RectF::new(x, 1.0, side, 4.0), image: 1, alpha: 1.0 }, (8, 8));
        // Medio punto a la derecha: cada uno es la media de dos.
        let half = draw(2.5, 4.0);
        assert_eq!(half[8 + 3], [55, 35, 15, 178]);
        assert_eq!(half[8 + 1], [0; 4]);
        // A la mitad de ancho, la media de cada pareja.
        assert_eq!(draw(2.0, 2.0)[8 + 2], [55, 35, 15, 178]);
        // Al doble, los de los extremos se quedan como estaban.
        assert_eq!(draw(0.0, 8.0)[8], [10, 20, 30, 255]);
    }

    /// Cada punto, de los cuatro de la imagen que tiene más cerca. Se mida lo que se mida y se pinte la parte que se
    /// pinte.
    #[test]
    fn estirada_al_azar_es_la_mezcla_de_cuatro() {
        let mut d = crate::text::tests::Dice::new(9);
        let from: Vec<Dot> = (0..8).map(|i| [i * 10, 0, 0, 255]).collect();
        for n in 0..300 {
            let (w, h) = (1 + d.below(12) as i32, 1 + d.below(9) as i32);
            let (x, y) = (d.below(12) as i32 - 4, d.below(12) as i32 - 4);
            let rect = RectF::new(x as f32, y as f32, w as f32, h as f32);
            let zone = Rect::new(d.below(5) as i32, d.below(5) as i32, 1 + d.below(5) as i32, 1 + d.below(5) as i32);
            let mut dots = vec![[0; 4]; 100];
            let mut on = Paper { dots: &mut dots, area: Rect::new(0, 0, 10, 10) };
            paint(&mut on, &[Op::Image { rect, image: 3, alpha: 1.0 }], 1.0, zone, &Toys);
            for (i, got) in dots.iter().enumerate() {
                let (at_x, at_y) = (i as i32 % 10, i as i32 / 10);
                if !zone.contains(at_x, at_y) || !Rect::new(x, y, w, h).contains(at_x, at_y) {
                    assert_eq!(got[3], 0, "{n}: {at_x}, {at_y}");
                    continue;
                }
                let near = |at: i32, long: i32, many: usize| {
                    let v = ((at as f32 + 0.5) / long as f32 * many as f32 - 0.5).clamp(0.0, many as f32 - 1.0);
                    (v as usize, (v as usize + 1).min(many - 1), v.fract())
                };
                let ((left, right, u), (up, down, v)) = (near(at_x - x, w, 4), near(at_y - y, h, 2));
                let blue = |x: usize, y: usize| from[y * 4 + x][0] as f32;
                let row = |y: usize| blue(left, y) * (1.0 - u) + blue(right, y) * u;
                let want = row(up) * (1.0 - v) + row(down) * v;
                assert!((got[0] as f32 - want).abs() <= 0.51 && got[3] == 255, "{n}: {got:?} y no {want}");
            }
        }
    }

    #[test]
    fn una_lista_se_mueve_dentro_de_su_hueco() {
        let list = |by| {
            let clip = RectF::new(1.0, 2.0, 4.0, 3.0);
            vec![
                Op::Scroll(Some(Scroll { clip, by, long: 20.0 })),
                rect(0.0, 3.0, 9.0, 1.0, 0.0, WHITE),
                rect(0.0, 6.0, 9.0, 1.0, 0.0, HALF),
                Op::Scroll(None),
                rect(7.0, 0.0, 1.0, 1.0, 0.0, WHITE),
            ]
        };
        let rows = |by| {
            let got = painted(&list(by), (8, 6), 1.0);
            assert!((0..6).all(|y| got[y * 8][3] == 0 && got[y * 8 + 5][3] == 0));
            assert_eq!(got[7][3], 255);
            (0..6).map(|y| got[y * 8 + 2][3]).collect::<Vec<_>>()
        };
        assert_eq!(rows(0.0), [0, 0, 0, 255, 0, 0]);
        assert_eq!(rows(1.0), [0, 0, 255, 0, 0, 0]);
        assert_eq!(rows(2.0), [0, 0, 0, 0, 128, 0]);
    }

    #[test]
    fn las_letras_se_ponen_en_su_sitio_y_con_su_color() {
        let text = |text: &str, color| Op::Text {
            rect: RectF::new(3.0, 4.0, 40.0, 20.0),
            text: text.into(),
            font: Font::new("", 13.0, 400),
            color,
            flow: Flow::Line(Align::Left),
        };
        let got = one(text("ab", WHITE), (30, 16));
        let at = |x: usize, y: usize| got[y * 30 + x];
        // La mancha empieza un punto a la derecha de su origen y dos por encima, y no tapa nada.
        assert_eq!((at(4, 2), at(3, 5), at(10, 5)), ([0; 4], [0; 4], [0; 4]));
        assert!(at(5, 2)[3] > 0 && at(9, 9)[3] > 230 && at(17, 9) == at(9, 9));
        // Lo que ya viene a color se queda con el suyo.
        assert_eq!(one(text("!", WHITE), (30, 16))[2 * 30 + 4], [1, 2, 3, 128]);
        // Translúcido, llega como mucho a su opacidad.
        assert!(one(text("a", HALF), (30, 16)).iter().all(|d| d[3] <= 128));
    }

    /// Lo que pinta Windows con las mismas letras, medido punto a punto.
    #[test]
    fn el_tono_de_las_letras_es_el_de_windows() {
        let tone = Tone { gamma: 1.8, contrast: 1.0 };
        let c = |r, g, b| Color { r, g, b, a: 255 };
        let known: [(Color, &[(u8, u8)]); 4] = [
            (c(255, 255, 255), &[(16, 31), (64, 110), (96, 147), (128, 177), (191, 218), (239, 245)]),
            (c(0, 0, 0), &[(16, 19), (64, 60), (96, 88), (128, 118), (191, 184), (239, 238)]),
            (c(120, 124, 153), &[(16, 39), (64, 107), (96, 137), (128, 163), (191, 209), (239, 244)]),
            (c(247, 118, 142), &[(16, 33), (64, 102), (96, 132), (128, 158), (191, 205), (239, 242)]),
        ];
        for (color, list) in known {
            let table = tone.table(color);
            assert_eq!((table[0], table[255][3]), ([0; 4], 255));
            for (cover, want) in list {
                let got = table[*cover as usize][3];
                assert!(got.abs_diff(*want) <= 2, "{color:?}: de {cover} sale {got}, y no {want}");
            }
        }
        // Sin corrección, lo que tapa.
        let plain = Tone { gamma: 1.0, contrast: 0.0 }.table(WHITE);
        assert!((0..256).all(|i| plain[i][3] as usize == i));
    }

    /// Un poco de todo, siempre lo mismo para el mismo número.
    fn jumble(seed: u64) -> Vec<Op> {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut up = |to: f32| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 10_000) as f32 / 10_000.0 * to
        };
        let mut ops = vec![];
        for i in 0..27 {
            let r = RectF::new(up(70.0) - 5.0, up(50.0) - 5.0, up(40.0), up(30.0));
            let color = Color { r: up(255.0) as u8, g: up(255.0) as u8, b: up(255.0) as u8, a: 40 + up(215.0) as u8 };
            ops.push(match i % 9 {
                0 => Op::Rect { rect: r, radius: 0.0, color },
                1 | 2 => Op::Rect { rect: r, radius: up(12.0), color },
                3 => Op::Edge {
                    rect: r,
                    radius: up(12.0),
                    line: 1.0 + up(1.0),
                    light: color.shades([1.0, 0.4, 0.3, 0.8]),
                },
                4 => Op::Ring { rect: r, thickness: 1.0 + up(4.0), fraction: up(1.2), color },
                5 => Op::Image { rect: r, image: 1, alpha: 0.5 + up(0.5) },
                6 => {
                    let points = (0..9).map(|k| (r.x + k as f32 * 4.3, r.y + up(20.0))).collect();
                    Op::Graph { points, base: r.y + 22.0, color }
                }
                7 => Op::Wave { rect: RectF { h: 1.0 + up(9.0), ..r }, color },
                _ => {
                    let runs = vec![(0..7).map(|_| (up(80.0), up(60.0))).collect()];
                    Op::Line { runs, width: 1.0 + up(2.0), color, clip: r }
                }
            });
            if i % 9 == 8 {
                let clip = RectF::new(up(20.0), up(20.0), 30.0 + up(20.0), 20.0 + up(20.0));
                ops.push(Op::Scroll((i == 8).then_some(Scroll { clip, by: up(20.0), long: 99.0 })));
            }
        }
        ops
    }

    #[test]
    fn por_zonas_queda_igual_que_entero() {
        for seed in 0..60 {
            let ops = jumble(seed);
            for scale in [1.0, 1.25, 1.5] {
                let (w, h) = ((80.0 * scale) as i32, (60.0 * scale) as i32);
                let whole = painted(&ops, (w, h), scale);
                assert!(ink(&whole) > 100.0, "se pintó algo");
                let mut dots = vec![[3; 4]; (w * h) as usize];
                let mut on = Paper { dots: &mut dots, area: Rect::new(0, 0, w, h) };
                let (dx, dy) = (7 + seed as i32 % 13, 5 + seed as i32 % 9);
                for y in (0..h).step_by(dy as usize) {
                    for x in (0..w).step_by(dx as usize) {
                        paint(&mut on, &ops, scale, Rect::new(x, y, dx, dy), &Toys);
                    }
                }
                let wrong = whole.iter().zip(&dots).position(|(a, b)| a != b);
                let at = wrong.map(|i| (i as i32 % w, i as i32 / w, whole[i], dots[i]));
                assert_eq!(at, None, "número {seed} a {scale}");
            }
        }
    }

    /// Una hoja que solo cubre un trozo de la ventana tiene lo mismo que ese trozo de la entera.
    #[test]
    fn un_trozo_suelto_queda_igual_que_en_el_entero() {
        for seed in 0..20 {
            let (ops, part) = (jumble(seed), Rect::new(17, 9, 60, 41));
            let whole = painted(&ops, (100, 75), 1.25);
            let mut dots = vec![[3; 4]; (part.w * part.h) as usize];
            paint(&mut Paper { dots: &mut dots, area: part }, &ops, 1.25, part, &Toys);
            for (i, d) in dots.iter().enumerate() {
                let (x, y) = (part.x + i as i32 % part.w, part.y + i as i32 / part.w);
                assert_eq!(*d, whole[(y * 100 + x) as usize], "número {seed} en {x}, {y}");
            }
        }
    }

    /// Ningún punto con más color que opacidad: Windows lo sumaría de más.
    #[test]
    fn el_color_nunca_pasa_de_la_opacidad() {
        for seed in 0..60 {
            for d in painted(&jumble(seed), (100, 75), 1.25) {
                assert!(d[0] <= d[3] && d[1] <= d[3] && d[2] <= d[3], "número {seed}: {d:?}");
            }
        }
    }

    #[test]
    fn nada_se_rompe_con_medidas_absurdas() {
        let odd = [f32::NAN, f32::INFINITY, -f32::INFINITY, 1e30, -1e30, 0.0, -5.0, 1e-30];
        for a in odd {
            for b in odd {
                let r = RectF { x: a, y: b, w: b, h: a };
                let ops = vec![
                    Op::Rect { rect: r, radius: a, color: HALF },
                    Op::Rect { rect: RectF { x: 1.0, y: 1.0, w: a, h: b }, radius: b, color: HALF },
                    Op::Edge { rect: r, radius: a, line: b, light: [HALF; 4] },
                    Op::Ring { rect: r, thickness: a, fraction: b, color: HALF },
                    Op::Image { rect: r, image: 1, alpha: a },
                    Op::Graph { points: vec![(a, b), (b, a), (3.0, a)], base: b, color: HALF },
                    Op::Line { runs: vec![vec![(a, b), (3.0, 3.0), (b, a)], vec![]], width: a, color: HALF, clip: r },
                    Op::Line {
                        runs: vec![vec![(a, b), (3.0, 3.0), (b, a)]],
                        width: 2.0,
                        color: HALF,
                        clip: RectF::new(0.0, 0.0, 9.0, 9.0),
                    },
                    Op::Wave { rect: r, color: HALF },
                    Op::Wave { rect: RectF { x: 1.0, y: 1.0, w: a, h: b }, color: HALF },
                    Op::Scroll(Some(Scroll { clip: r, by: a, long: b })),
                    Op::Rect { rect: r, radius: a, color: HALF },
                    Op::Scroll(None),
                ];
                painted(&ops, (12, 9), 1.25);
            }
        }
    }
}
