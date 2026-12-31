//! Lo que se ve de un texto: qué renglones caben, desplazarse, a dónde va el cursor y dónde cae una
//! pulsación.
//!
//! Solo se coloca lo que se ve. Por eso no se sabe cuántos renglones hay en total, y la barra va con
//! una cuenta aproximada que es exacta en las dos puntas. Las letras las coloca quien dibuja
//! ([`Typist`]); a lo alto todo va en píxeles enteros y a lo ancho, en puntos.

use crate::text::{Text, is_word};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// Una letra colocada en su renglón.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    /// Dónde empieza en su trozo, en bytes.
    pub at: u32,
    /// Por dónde se entra en ella y lo que ocupa. Negativo si se lee de derecha a izquierda.
    pub x: f32,
    pub w: f32,
}

impl Letter {
    /// La orilla izquierda y la derecha.
    fn sides(&self) -> (f32, f32) {
        (self.x.min(self.x + self.w), self.x.max(self.x + self.w))
    }
}

/// Un trozo de línea colocado. Las letras van en el orden en que se escriben, y un renglón acaba donde
/// empieza el siguiente.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paragraph {
    letters: Vec<Letter>,
    /// La primera letra de cada renglón.
    rows: Vec<u32>,
    len: usize,
}

impl Paragraph {
    pub fn new(letters: Vec<Letter>, rows: Vec<u32>, len: usize) -> Self {
        Self { letters, rows, len }
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    /// Las letras de un renglón.
    fn own(&self, row: usize) -> Range<usize> {
        self.rows[row] as usize..self.rows.get(row + 1).map_or(self.letters.len(), |i| *i as usize)
    }

    /// Dónde empieza una letra. La que sigue a la última, al final.
    fn start(&self, i: usize) -> usize {
        self.letters.get(i).map_or(self.len, |l| l.at as usize)
    }

    /// La letra en la que está un sitio.
    fn over(&self, at: usize) -> usize {
        let last = if at < self.len { 1 } else { 0 };
        self.letters.partition_point(|l| l.at as usize <= at).saturating_sub(last)
    }

    /// Los bytes de un renglón.
    pub fn row(&self, n: usize) -> Range<usize> {
        let own = self.own(n);
        self.start(own.start)..self.start(own.end)
    }

    /// En qué renglón está el cursor y a qué distancia. Entre dos renglones, `late` es al final del de
    /// arriba.
    pub fn place(&self, at: usize, late: bool) -> (usize, f32) {
        let i = self.over(at);
        let mut row = self.rows.partition_point(|first| *first as usize <= i).saturating_sub(1);
        row -= (late && row > 0 && self.own(row).start == i) as usize;
        let own = self.own(row);
        let end = || self.letters[own.clone()].last().map_or(0.0, |l| l.x + l.w);
        (row, if i < own.end { self.letters[i].x } else { end() })
    }

    /// La letra de un renglón más cercana a esa distancia y lo que se aparta de ella.
    fn nearest(&self, row: usize, x: f32) -> Option<(usize, f32)> {
        let apart = |i: usize| {
            let (a, b) = self.letters[i].sides();
            (i, (a - x).max(x - b).max(0.0))
        };
        self.own(row).map(apart).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// El sitio de un renglón más cercano a esa distancia, y si está al final de uno que sigue abajo.
    pub fn hit(&self, row: usize, x: f32) -> (usize, bool) {
        let own = self.own(row);
        let Some((i, _)) = self.nearest(row, x) else { return (self.start(own.start), false) };
        let l = self.letters[i];
        let i = i + ((x - l.x).abs() >= (x - l.x - l.w).abs()) as usize;
        (self.start(i), i == own.end && row + 1 < self.rows())
    }

    /// Dónde empieza la letra de un renglón más cercana a esa distancia, y si la distancia cae en ella.
    pub fn touch(&self, row: usize, x: f32) -> (usize, bool) {
        let nearest = self.nearest(row, x);
        nearest.map_or((self.start(self.own(row).start), false), |(i, apart)| (self.start(i), apart == 0.0))
    }

    /// Lo que ocupa una parte: en qué renglón, desde dónde y cuánto.
    pub fn boxes(&self, r: Range<usize>) -> Vec<(usize, f32, f32)> {
        let mut out: Vec<(usize, f32, f32)> = vec![];
        if r.is_empty() {
            return out;
        }
        let picked = self.over(r.start)..self.letters.partition_point(|l| (l.at as usize) < r.end);
        for row in 0..self.rows() {
            let own = self.own(row);
            let letters = self.letters.get(own.start.max(picked.start)..own.end.min(picked.end)).unwrap_or_default();
            let mut sides: Vec<_> = letters.iter().map(Letter::sides).collect();
            sides.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (a, b) in sides {
                match out.last_mut().filter(|o| o.0 == row && a <= o.1 + o.2 + 0.01) {
                    Some(o) => o.2 = o.2.max(b - o.1),
                    None => out.push((row, a, b - a)),
                }
            }
        }
        out
    }

    /// Dónde empieza la letra que sigue y la de antes.
    pub fn next(&self, at: usize) -> usize {
        self.start(self.letters.partition_point(|l| l.at as usize <= at))
    }

    pub fn prev(&self, at: usize) -> usize {
        self.letters[..self.letters.partition_point(|l| (l.at as usize) < at)].last().map_or(0, |l| l.at as usize)
    }

    /// Hasta dónde llega el renglón más largo.
    pub fn wide(&self) -> f32 {
        self.letters.iter().fold(0.0, |most, l| l.sides().1.max(most))
    }
}

/// Quien coloca las letras. Se le pide lo mismo muchas veces seguidas: le toca guardarlo.
pub trait Typist {
    /// Coloca un trozo de línea, en renglones que quepan en `wide` puntos si se le da.
    fn lay(&self, text: &str, wide: Option<f32>) -> Rc<Paragraph>;
    /// Lo que mide un renglón a lo alto, en píxeles, y una letra a lo ancho, en puntos.
    fn size(&self) -> (i32, f32);
}

/// Lo más que se coloca de una vez, en bytes. Una línea más larga va a trozos, y cada uno empieza
/// renglón.
const LONG: usize = if cfg!(test) { 64 } else { 4096 };
/// Un trozo se corta tras el último espacio de sus últimos bytes, si lo hay.
const LOOK: usize = LONG / 16;

/// Un trozo de línea. Casi siempre es la línea entera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub at: Range<usize>,
    /// De dónde a dónde va su línea.
    line: Range<usize>,
}

impl Piece {
    /// El trozo en el que está un sitio. El final de una línea es del último.
    pub(crate) fn over(t: &Text, at: usize) -> Self {
        Self::of(t, t.start(at)..t.end(at), at)
    }

    /// Lo mismo, sabiendo ya cuál es la línea.
    fn of(t: &Text, line: Range<usize>, at: usize) -> Self {
        let edge = |k: usize| {
            let to = line.start + k * LONG;
            if k == 0 || to >= line.end {
                return to.min(line.end);
            }
            let (a, b) = (t.near(to - LOOK), t.near(to));
            let last = t.read(a..b);
            let space = last.char_indices().rfind(|(_, c)| c.is_whitespace());
            space.map_or(b, |(i, c)| a + i + c.len_utf8())
        };
        // Un corte nunca va después de donde tocaría: es este trozo o el que sigue.
        let k = (at - line.start) / LONG;
        let (a, b) = (edge(k), edge(k + 1));
        let own = if k > 0 && a == line.end {
            edge(k - 1)..a
        } else if b <= at && b < line.end {
            b..edge(k + 2)
        } else {
            a..b
        };
        Self { at: own, line }
    }

    pub(crate) fn below(&self, t: &Text) -> Option<Self> {
        if !self.is_last() {
            return Some(Self::of(t, self.line.clone(), self.at.end));
        }
        let start = t.below(self.line.end)?;
        Some(Self::of(t, start..t.end(start), start))
    }

    fn above(&self, t: &Text) -> Option<Self> {
        if self.at.start > self.line.start {
            return Some(Self::of(t, self.line.clone(), self.at.start - 1));
        }
        let end = t.above(self.line.start)?;
        Some(Self::of(t, t.start(end)..end, end))
    }

    /// Si con él acaba su línea.
    pub fn is_last(&self) -> bool {
        self.at.end == self.line.end
    }
}

/// Lo que cabe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Lo que hay a lo ancho y lo que ocupa una letra corriente, en puntos.
    pub wide: f32,
    pub letter: f32,
    /// Lo que hay a lo alto y lo que mide un renglón, en píxeles.
    pub high: i32,
    pub row: i32,
    /// Cuántos píxeles hay en un punto.
    pub scale: f32,
    /// Lo que no cabe a lo ancho sigue en otro renglón.
    pub wrap: bool,
    /// Un número distinto para cada letra: con otra, los renglones no son los mismos aunque midan igual.
    pub font: u64,
}

impl Default for Shape {
    /// Sin medidas todavía. Con cero píxeles en un punto no se sabría ni dónde se está.
    fn default() -> Self {
        Self { wide: 0.0, letter: 0.0, high: 0, row: 0, scale: 1.0, wrap: false, font: 0 }
    }
}

/// Dónde está el cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub at: usize,
    /// Entre dos renglones de la misma línea, al final del de arriba y no al principio del de abajo.
    pub late: bool,
}

impl From<usize> for Spot {
    fn from(at: usize) -> Self {
        Self { at, late: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    /// Tantos renglones hacia abajo, o hacia arriba si es negativo.
    Rows(i32),
    /// Al principio de esta línea o, si ya se está en él, de la de antes.
    Above,
    /// Al principio de la línea siguiente.
    Below,
    Top,
    Bottom,
}

/// Por dónde se empieza a ver: el trozo de arriba y cuántos píxeles suyos han subido ya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Top {
    at: usize,
    up: i32,
}

/// Qué parte de un texto se ve.
#[derive(Default)]
pub struct Page {
    top: Top,
    /// Dónde empieza el renglón de arriba y cuánto de él ha subido. No cambia al estirar la ventana: así,
    /// al dejarla como estaba, se ve lo mismo.
    hold: (usize, i32),
    /// Lo que se ha desplazado a lo ancho.
    left: f32,
    /// El renglón más largo que se ha visto.
    widest: Cell<f32>,
    shape: Shape,
    /// De qué texto es todo esto.
    stamp: u64,
    /// La última página, con el final abajo del todo.
    last: Cell<Option<Top>>,
}

/// Una página con su texto y con quien lo coloca.
pub struct View<'a> {
    page: &'a mut Page,
    text: &'a Text,
    typist: &'a dyn Typist,
}

/// Un trozo que se ve, colocado.
pub struct Seen {
    pub piece: Piece,
    pub laid: Rc<Paragraph>,
    /// A qué altura empieza, en píxeles. Negativa si parte de él ha subido ya.
    pub y: i32,
}

impl Page {
    /// La página de un texto. Si él o lo que cabe han cambiado, lo de arriba sigue arriba.
    pub fn on<'a>(&'a mut self, text: &'a Text, typist: &'a dyn Typist, shape: Shape) -> View<'a> {
        let (is_same, fits) = (self.stamp == text.stamp(), self.shape == shape);
        (self.stamp, self.shape) = (text.stamp(), shape);
        let mut v = View { page: self, text, typist };
        if !is_same || !fits {
            v.page.last.take();
            if fits { v.keep() } else { v.settle() }
        }
        if !is_same {
            v.hold();
        }
        if !fits {
            v.page.widest.take();
            v.seen();
            v.slide(0.0);
        }
        v
    }
}

impl View<'_> {
    fn piece(&self, at: usize) -> Piece {
        Piece::over(self.text, at)
    }

    /// El trozo en el que se pinta el cursor.
    fn under(&self, s: Spot) -> Piece {
        let p = self.piece(s.at);
        let is_above = s.late && s.at == p.at.start && s.at > p.line.start;
        if is_above { p.above(self.text).unwrap_or(p) } else { p }
    }

    fn lay(&self, p: &Piece) -> Rc<Paragraph> {
        let Shape { wide, wrap, .. } = self.page.shape;
        self.typist.lay(&self.text.read(p.at.clone()), wrap.then_some(wide))
    }

    fn row(&self) -> i32 {
        self.page.shape.row.max(1)
    }

    /// Lo que mide un trozo a lo alto.
    fn tall(&self, p: &Piece) -> i32 {
        self.lay(p).rows() as i32 * self.row()
    }

    /// Empieza a ver por el renglón en el que está un sitio, y por debajo de su borde.
    fn start(&mut self, at: usize, up: i32) {
        let at = self.text.near(at);
        let p = self.piece(at);
        let n = self.lay(&p).place(at - p.at.start, false).0 as i32;
        self.page.top = Top { at: p.at.start, up: n * self.row() + up };
    }

    /// Tras cambiar el texto: lo que no ha cambiado se queda a la misma altura.
    fn keep(&mut self) {
        let Top { at, up } = self.page.top;
        self.start(at, up);
        self.roll(0);
    }

    /// Tras cambiar lo que cabe: vuelve a poner arriba el renglón que lo estaba.
    fn settle(&mut self) {
        let (at, up) = self.page.hold;
        self.start(at, up.min(self.row() - 1));
        self.page.top = self.page.top.min(self.last());
    }

    /// Recuerda cuál es el renglón de arriba.
    fn hold(&mut self) {
        let Top { at, up } = self.page.top;
        let n = (up / self.row()) as usize;
        self.page.hold = (at + self.lay(&self.piece(at)).row(n).start, up % self.row());
    }

    /// Por dónde se empieza a ver al llegar al final.
    fn last(&self) -> Top {
        if let Some(known) = self.page.last.get() {
            return known;
        }
        let high = self.page.shape.high.max(self.row());
        let mut p = self.piece(self.text.len());
        let mut long = self.tall(&p);
        let mut top = Top::default();
        while long < high
            && let Some(q) = p.above(self.text)
        {
            long += self.tall(&q);
            p = q;
        }
        if long >= high {
            top = Top { at: p.at.start, up: long - high };
        }
        self.page.last.set(Some(top));
        top
    }

    /// Lo que se ve, de arriba abajo.
    pub fn seen(&self) -> Vec<Seen> {
        let mut out: Vec<Seen> = vec![];
        let (mut next, mut y) = (Some(self.piece(self.page.top.at)), -self.page.top.up);
        while let Some(piece) = next.filter(|_| out.is_empty() || y < self.page.shape.high) {
            next = piece.below(self.text);
            let laid = self.lay(&piece);
            let tall = laid.rows() as i32 * self.row();
            out.push(Seen { piece, laid, y });
            y += tall;
        }
        if !self.page.shape.wrap {
            self.widen(out.iter().fold(0.0, |most, s| s.laid.wide().max(most)));
        }
        out
    }

    /// Baja, o sube si es negativo. Devuelve lo que se ha podido, en píxeles.
    pub fn roll(&mut self, by: i32) -> i32 {
        let (last, mut p) = (self.last(), self.piece(self.page.top.at));
        let (mut up, mut done) = (self.page.top.up + by, by);
        while up < 0 {
            let Some(q) = p.above(self.text) else {
                (up, done) = (0, done - up);
                break;
            };
            up += self.tall(&q);
            p = q;
        }
        while p.at.start < last.at {
            let tall = self.tall(&p);
            let Some(q) = p.below(self.text).filter(|_| up >= tall) else { break };
            up -= tall;
            p = q;
        }
        let mut top = Top { at: p.at.start, up };
        if top > last {
            (top, done) = (last, done - (up - last.up));
        }
        if top != self.page.top {
            self.page.top = top;
            self.hold();
        }
        done
    }

    /// Los renglones que hay, más o menos, por encima de un sitio. Saberlo de verdad sería colocarlos
    /// todos: se cuenta uno por línea y los que harían falta para sus bytes.
    fn rank(&self, at: usize) -> f64 {
        let Shape { wide, letter, wrap, .. } = self.page.shape;
        let fits = if wrap { (wide / letter.max(1.0)).max(1.0) as f64 } else { LONG as f64 };
        self.text.line_at(at) as f64 + at as f64 / fits
    }

    /// Lo mismo para el principio de un trozo y para el del siguiente.
    fn ranks(&self, p: &Piece) -> (f64, f64) {
        let next = p.below(self.text).map(|q| self.rank(q.at.start));
        (self.rank(p.at.start), next.unwrap_or_else(|| self.rank(self.text.len()) + 1.0))
    }

    fn above(&self, t: Top) -> f64 {
        let p = self.piece(t.at);
        let (from, to) = self.ranks(&p);
        from + (to - from) * t.up as f64 / self.tall(&p) as f64
    }

    /// Por dónde va y cuánto se ve, de 0 a 1. Nada si cabe todo.
    pub fn bar(&self) -> Option<(f32, f32)> {
        let (last, fits) = (self.last(), self.page.shape.high as f64 / self.row() as f64);
        let most = self.above(last);
        (last > Top::default()).then(|| ((self.above(self.page.top) / most) as f32, (fits / (fits + most)) as f32))
    }

    /// Lleva la barra a un sitio, de 0 a 1.
    pub fn drag(&mut self, to: f32) {
        let last = self.last();
        let goal = self.above(last) * to.clamp(0.0, 1.0) as f64;
        // La última línea que empieza antes, y en ella, el trozo.
        let (mut a, mut b) = (0, self.text.lines());
        while b - a > 1 {
            let half = a.midpoint(b);
            if self.rank(self.text.line(half).start) <= goal { a = half } else { b = half }
        }
        let line = self.text.line(a);
        let more = (goal - self.rank(line.start)) / (self.rank(line.end) - self.rank(line.start)).max(f64::EPSILON);
        let at = line.start + (more.clamp(0.0, 1.0) * line.len() as f64) as usize;
        let p = Piece::of(self.text, line, at);
        let ((from, next), tall) = (self.ranks(&p), self.tall(&p));
        let up = (goal - from) / (next - from) * tall as f64;
        let top = Top { at: p.at.start, up: (up.round() as i32).clamp(0, tall - 1) };
        self.page.top = if to < 1.0 { top.min(last) } else { last };
        self.hold();
    }

    /// A qué altura está un renglón, si no queda mucho más lejos que `far` de lo que se ve.
    fn height(&self, s: Spot, far: i32) -> Option<i32> {
        let goal = self.under(s);
        let n = self.lay(&goal).place(s.at - goal.at.start, s.late).0 as i32;
        let (mut p, mut y) = (self.piece(self.page.top.at), -self.page.top.up);
        while p.at.start < goal.at.start {
            y += self.tall(&p);
            p = p.below(self.text).filter(|_| y < self.page.shape.high + far)?;
        }
        while p.at.start > goal.at.start {
            p = p.above(self.text).filter(|_| y > -far)?;
            y -= self.tall(&p);
        }
        Some(y + n * self.row())
    }

    /// Dónde se pinta el cursor: a qué distancia y a qué altura. Nada si su renglón no se ve ni entero ni
    /// en parte.
    pub fn place(&self, s: Spot) -> Option<(f32, i32)> {
        let y = self.height(s, 0).filter(|y| (1 - self.row()..self.page.shape.high).contains(y))?;
        Some((self.x(s) - self.page.left, y))
    }

    /// El renglón más cercano a una altura, y si la altura cae en él.
    fn at(&self, y: i32) -> (Seen, usize, bool) {
        let near = y.min(self.page.shape.high - 1).max(0);
        let mut seen = self.seen();
        let i = seen.iter().rposition(|s| s.y <= near).unwrap_or(0);
        let s = seen.swap_remove(i);
        let (n, last) = (((near - s.y) / self.row()) as usize, s.laid.rows() - 1);
        (s, n.min(last), n <= last && near == y)
    }

    /// El sitio más cercano a un punto.
    pub fn hit(&self, x: f32, y: i32) -> Spot {
        let (s, row, _) = self.at(y);
        self.near(&s.piece, &s.laid, row, x + self.page.left)
    }

    /// Dónde empieza la letra más cercana a un punto, y si el punto está en ella.
    pub fn touch(&self, x: f32, y: i32) -> (usize, bool) {
        let (s, row, is_there) = self.at(y);
        let (at, is_on) = s.laid.touch(row, x + self.page.left);
        (s.piece.at.start + at, is_on && is_there)
    }

    /// El sitio de un renglón más cercano a una distancia.
    fn near(&self, p: &Piece, laid: &Paragraph, row: usize, x: f32) -> Spot {
        let (at, late) = laid.hit(row, x);
        Spot { at: p.at.start + at, late: late || at == p.at.len() && !p.is_last() }
    }

    /// Se desplaza lo justo para que se vea el cursor, y devuelve cuánto, en píxeles. Si está lejos, lo
    /// deja hacia el centro y devuelve cero; y a los lados deja siempre sitio para seguir escribiendo.
    pub fn reveal(&mut self, s: Spot) -> i32 {
        let (high, row) = (self.page.shape.high.max(self.row()), self.row());
        let done = match self.height(s, high) {
            Some(y) => self.roll(if y < 0 { y } else { (y + row - high).max(0) }),
            None => {
                self.show(s, (high / 3).min(high - row));
                0
            }
        };
        let Shape { wide, letter, wrap, .. } = self.page.shape;
        let (x, left, room) = (self.x(s), self.page.left, wide - letter.min(wide / 2.0));
        if !wrap && !(left..=left + room).contains(&x) {
            self.widen(x);
            self.slide(x - left - room * if x < left { 0.25 } else { 0.75 });
        }
        done
    }

    /// Se desplaza hasta que ese renglón quede a esa altura.
    pub fn show(&mut self, s: Spot, y: i32) {
        let p = self.under(s);
        let n = self.lay(&p).place(s.at - p.at.start, s.late).0 as i32;
        self.page.top = Top { at: p.at.start, up: 0 };
        self.roll(n * self.row() - y);
        self.hold();
    }

    /// Lo que se ha movido hacia la derecha, en puntos.
    pub fn left(&self) -> f32 {
        self.page.left
    }

    /// Hay un renglón que llega hasta ahí.
    fn widen(&self, x: f32) {
        self.page.widest.set(self.page.widest.get().max(x));
    }

    /// Lo que mide todo a lo ancho, con sitio para el cursor al final.
    fn long(&self) -> f32 {
        self.page.widest.get() + self.page.shape.letter
    }

    /// Mueve a los lados.
    pub fn slide(&mut self, by: f32) {
        let Shape { wide, wrap, scale, .. } = self.page.shape;
        let most = if wrap { 0.0 } else { (self.long() - wide).max(0.0) };
        self.page.left = ((self.page.left + by).clamp(0.0, most) * scale).round() / scale;
    }

    /// Lleva la barra de los lados a un sitio, de 0 a 1.
    pub fn slide_to(&mut self, to: f32) {
        self.slide(to.clamp(0.0, 1.0) * (self.long() - self.page.shape.wide).max(0.0) - self.page.left);
    }

    /// Lo mismo que [`View::bar`], a los lados.
    pub fn across(&self) -> Option<(f32, f32)> {
        let Shape { wide, wrap, .. } = self.page.shape;
        let long = self.long();
        (!wrap && long > wide).then(|| ((self.page.left / (long - wide)).min(1.0), wide / long))
    }

    /// A dónde lleva una tecla. `x` es la distancia que se quiere conservar al subir o bajar.
    pub fn go(&self, from: Spot, m: Move, x: f32) -> Spot {
        let (t, at) = (self.text, from.at);
        match m {
            Move::Left => {
                let p = self.piece(at);
                if at > p.at.start {
                    return (p.at.start + self.lay(&p).prev(at - p.at.start)).into();
                }
                let Some(q) = p.above(t) else { return at.into() };
                // De una línea se pasa al final de la otra; de un trozo, a la última letra del otro.
                if q.is_last() { q.at.end } else { q.at.start + self.lay(&q).prev(q.at.len()) }.into()
            }
            Move::Right => {
                let p = self.piece(at);
                if at == p.at.end { t.below(at).unwrap_or(at) } else { p.at.start + self.lay(&p).next(at - p.at.start) }
                    .into()
            }
            Move::WordLeft => {
                let p = self.piece(at);
                let p = if at == p.at.start && at > p.line.start { p.above(t).unwrap_or(p) } else { p };
                if at == p.at.start {
                    return t.above(at).unwrap_or(at).into();
                }
                let before = t.read(p.at.start..at);
                let word = before.trim_end();
                let kind = word.chars().next_back().map(kind);
                (p.at.start + word.trim_end_matches(|c| Some(self::kind(c)) == kind).len()).into()
            }
            Move::WordRight => {
                let p = self.piece(at);
                if at == p.at.end {
                    return t.below(at).unwrap_or(at).into();
                }
                let after = t.read(at..p.at.end);
                let kind = after.chars().next().map(kind);
                let rest = after.trim_start_matches(|c| Some(self::kind(c)) == kind).trim_start();
                (p.at.end - rest.len()).into()
            }
            Move::Home | Move::End => {
                let p = self.under(from);
                let laid = self.lay(&p);
                let n = laid.place(at - p.at.start, from.late).0;
                let row = laid.row(n);
                if m == Move::Home {
                    return (p.at.start + row.start).into();
                }
                Spot { at: p.at.start + row.end, late: !(p.is_last() && n + 1 == laid.rows()) }
            }
            Move::Rows(by) => {
                let mut p = self.under(from);
                let mut laid = self.lay(&p);
                let mut n = laid.place(at - p.at.start, from.late).0 as i32 + by;
                while n < 0
                    && let Some(q) = p.above(t)
                {
                    (laid, p) = (self.lay(&q), q);
                    n += laid.rows() as i32;
                }
                while n >= laid.rows() as i32
                    && let Some(q) = p.below(t)
                {
                    n -= laid.rows() as i32;
                    (laid, p) = (self.lay(&q), q);
                }
                self.near(&p, &laid, n.clamp(0, laid.rows() as i32 - 1) as usize, x)
            }
            Move::Above => {
                let start = t.start(at);
                if at > start { start } else { t.above(at).map_or(0, |end| t.start(end)) }.into()
            }
            Move::Below => t.below(t.end(at)).unwrap_or(t.len()).into(),
            Move::Top => 0.into(),
            Move::Bottom => t.len().into(),
        }
    }

    /// A qué distancia está un sitio en su renglón.
    pub fn x(&self, s: Spot) -> f32 {
        let p = self.under(s);
        self.lay(&p).place(s.at - p.at.start, s.late).1
    }

    /// La palabra que hay en un sitio, o los espacios o los signos.
    pub fn word(&self, at: usize) -> Range<usize> {
        let p = self.piece(at);
        let own = self.text.read(p.at.clone());
        let (left, right) = own.split_at(at - p.at.start);
        let Some(one) = right.chars().next().or(left.chars().next_back()).map(kind) else { return at..at };
        let is_other = |c: char| kind(c) != one;
        let from = left.char_indices().rfind(|(_, c)| is_other(*c)).map_or(0, |(i, c)| i + c.len_utf8());
        p.at.start + from..at + right.find(is_other).unwrap_or(right.len())
    }
}

/// Espacios, letras o signos: lo que va seguido es una palabra.
fn kind(c: char) -> u8 {
    if c.is_whitespace() { 0 } else { 1 + is_word(c) as u8 }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Todas las letras miden diez, salvo «中», que mide veinte, y el tabulador, que llega al siguiente
    /// múltiplo de ochenta. Un acento suelto va con su letra. Un renglón se corta tras un espacio y, si
    /// no lo hay, donde haga falta.
    pub struct Tens;

    /// Lo mismo, con letras de ocho y renglones de dieciséis.
    pub struct Eights;

    fn lay(text: &str, wide: Option<f32>) -> Paragraph {
        lay_with(10.0, text, wide)
    }

    fn lay_with(letter: f32, text: &str, wide: Option<f32>) -> Paragraph {
        let (mut letters, mut rows, mut x, mut word) = (vec![], vec![0u32], 0.0, 0);
        for (at, c) in text.char_indices() {
            if c == '\u{301}' && !letters.is_empty() {
                continue;
            }
            let w = match c {
                '\t' => 8.0 * letter - x % (8.0 * letter),
                '中' => 2.0 * letter,
                _ => letter,
            };
            let first = *rows.last().unwrap() as usize;
            if wide.is_some_and(|wide| x + w > wide) && !c.is_whitespace() && letters.len() > first {
                let from = if word > first { word } else { letters.len() };
                let by = letters.get(from).map_or(x, |l: &Letter| l.x);
                letters[from..].iter_mut().for_each(|l| l.x -= by);
                rows.push(from as u32);
                x -= by;
            }
            letters.push(Letter { at: at as u32, x, w });
            x += w;
            if c.is_whitespace() {
                word = letters.len();
            }
        }
        Paragraph::new(letters, rows, text.len())
    }

    impl Typist for Tens {
        fn lay(&self, text: &str, wide: Option<f32>) -> Rc<Paragraph> {
            assert!(text.len() <= LONG + LOOK && !text.contains(['\r', '\n']), "{text:?}");
            Rc::new(lay(text, wide))
        }
        fn size(&self) -> (i32, f32) {
            (20, 10.0)
        }
    }

    impl Typist for Eights {
        fn lay(&self, text: &str, wide: Option<f32>) -> Rc<Paragraph> {
            Rc::new(lay_with(8.0, text, wide))
        }
        fn size(&self) -> (i32, f32) {
            (16, 8.0)
        }
    }

    /// Un renglón, de los de todo el texto.
    #[derive(Clone, Debug, PartialEq)]
    struct Row {
        at: Range<usize>,
        /// El trozo en el que está y cuál es de los suyos.
        piece: Range<usize>,
        n: usize,
        /// Con él acaba la línea.
        ends: bool,
    }

    /// Todos los renglones de un texto, colocados de la manera más tonta.
    fn rows(t: &str, s: &Shape) -> Vec<Row> {
        let (mut out, mut from) = (vec![], 0);
        loop {
            let end = t[from..].find(['\r', '\n']).map_or(t.len(), |i| from + i);
            let floor = |mut at: usize| {
                while !t.is_char_boundary(at) {
                    at -= 1;
                }
                at
            };
            let mut edges = vec![from];
            for to in (from + LONG..end).step_by(LONG) {
                let (a, b) = (floor(to - LOOK), floor(to));
                let space = t[a..b].char_indices().rfind(|(_, c)| c.is_whitespace());
                edges.push(space.map_or(b, |(i, c)| a + i + c.len_utf8()));
            }
            edges.push(end);
            for piece in edges.windows(2).map(|e| e[0]..e[1]) {
                let p = lay(&t[piece.clone()], s.wrap.then_some(s.wide));
                out.extend((0..p.rows()).map(|n| Row {
                    at: piece.start + p.row(n).start..piece.start + p.row(n).end,
                    piece: piece.clone(),
                    n,
                    ends: piece.end == end && n + 1 == p.rows(),
                }));
            }
            if end == t.len() {
                return out;
            }
            from = end + if t[end..].starts_with("\r\n") { 2 } else { 1 };
        }
    }

    struct Desk {
        plain: String,
        text: Text,
        page: Page,
        shape: Shape,
        rows: Vec<Row>,
    }

    impl Desk {
        fn new(plain: String, shape: Shape) -> Self {
            let (text, rows) = (Text::new(plain.clone()), rows(&plain, &shape));
            Self { plain, text, page: Page::default(), shape, rows }
        }

        fn view(&mut self) -> View<'_> {
            self.page.on(&self.text, &Tens, self.shape)
        }

        fn replace(&mut self, r: Range<usize>, new: &str) {
            self.text.replace(r.clone(), new);
            self.plain.replace_range(r, new);
            self.rows = rows(&self.plain, &self.shape);
        }

        fn fit(&mut self, shape: Shape) {
            self.shape = shape;
            self.rows = rows(&self.plain, &shape);
        }

        /// Lo más que se puede bajar.
        fn most(&self) -> i32 {
            let Shape { high, row, .. } = self.shape;
            (self.rows.len() as i32 * row - high.max(row)).max(0)
        }

        /// Cuánto se ha bajado, comprobando que se ven los renglones que tocan y donde tocan.
        fn down(&mut self) -> i32 {
            let Shape { high, row, .. } = self.shape;
            let seen = self.view().seen();
            let all = seen.iter().flat_map(|s| (0..s.laid.rows()).map(move |n| (s, n)));
            let first = self.rows.iter().position(|r| r.at.start == seen[0].piece.at.start).unwrap();
            let down = first as i32 * row - seen[0].y;
            assert!((0..=self.most()).contains(&down), "{down} de {}", self.most());
            let mut last = 0;
            for (i, (s, n)) in all.enumerate() {
                let r = &self.rows[first + i];
                assert_eq!((&s.piece.at, n, s.piece.is_last()), (&r.piece, r.n, self.rows_end(first + i)));
                assert_eq!(s.y + n as i32 * row, (first + i) as i32 * row - down);
                last = first + i;
            }
            let (above, below) = (first as i32 * row - down, (last + 1) as i32 * row - down);
            assert!(above <= 0 && seen[0].y + seen[0].laid.rows() as i32 * row > 0, "sobra por arriba");
            assert!(below >= high || last + 1 == self.rows.len(), "falta por abajo");
            assert!(seen.last().unwrap().y < high.max(1), "sobra por abajo");
            down
        }

        /// Si con el trozo de ese renglón acaba la línea.
        fn rows_end(&self, i: usize) -> bool {
            self.rows[i..].iter().take_while(|r| r.piece == self.rows[i].piece).any(|r| r.ends)
        }

        /// En qué renglón está un sitio.
        fn row(&self, s: Spot) -> usize {
            let i = self.rows.iter().rposition(|r| r.at.start <= s.at).unwrap();
            let is_late = s.late && i > 0 && self.rows[i].at.start == s.at && !self.rows[i - 1].ends;
            i - is_late as usize
        }

        fn laid(&self, i: usize) -> Paragraph {
            let r = &self.rows[i];
            lay(&self.plain[r.piece.clone()], self.shape.wrap.then_some(self.shape.wide))
        }

        /// El sitio de un renglón más cercano a una distancia.
        fn near(&self, i: usize, x: f32) -> Spot {
            let r = &self.rows[i];
            let (at, _) = self.laid(i).hit(r.n, x);
            let at = r.piece.start + at;
            Spot { at, late: at == r.at.end && !r.ends }
        }

        fn x(&self, s: Spot) -> f32 {
            let r = &self.rows[self.row(s)];
            self.laid(self.row(s)).place(s.at - r.piece.start, s.at == r.at.end && !r.ends).1
        }
    }

    pub fn some_text(d: &mut Dice, most: usize) -> String {
        const PARTS: &[&str] =
            &["a", "ñe", "n\u{301}", "中文", " ", "\t", "\r\n", "\n", "\r\n\r\n", "una frase corta "];
        let mut t: String = (0..d.below(most + 1)).map(|_| PARTS[d.below(PARTS.len())]).collect();
        // De vez en cuando, una línea larguísima, con espacios o sin ellos.
        for _ in 0..d.below(3) {
            let at = t.char_indices().map(|(i, _)| i).nth(d.below(most)).unwrap_or(t.len());
            t.insert_str(at, &["palabra€ ", "sinespacios中"][d.below(2)].repeat(d.below(30)));
        }
        t
    }

    pub fn some_shape(d: &mut Dice) -> Shape {
        let (wide, high) = ((10 + d.below(300)) as f32, d.below(260) as i32);
        Shape { wide, high, row: 15 + d.below(10) as i32, letter: 10.0, scale: 1.0, wrap: d.below(3) > 0, font: 0 }
    }

    /// Un sitio cualquiera en el que puede estar el cursor.
    fn some_spot(d: &mut Dice, k: &Desk) -> Spot {
        let i = d.below(k.rows.len());
        k.near(i, d.below(400) as f32)
    }

    #[test]
    fn se_ve_lo_que_toca_al_desplazarse_escribir_y_cambiar_de_ancho() {
        for seed in 1..=400 {
            let mut d = Dice::new(seed);
            let t = some_text(&mut d, 60);
            let shape = some_shape(&mut d);
            let mut k = Desk::new(t, shape);
            assert_eq!(k.down(), 0);
            // Lo que había arriba antes de cambiar de forma la ventana.
            let mut hold = None;
            for _ in 0..40 {
                let was = k.down();
                match d.below(6) {
                    0..3 => {
                        let by = d.below(700) as i32 - 350;
                        let done = k.view().roll(by);
                        let to = (was + by).clamp(0, k.most());
                        assert_eq!((k.down(), done), (to, to - was), "bajar {by} desde {was}");
                    }
                    3 => {
                        let s = some_spot(&mut d, &k);
                        let done = k.view().reveal(s);
                        let (row, high) = (k.shape.row, k.shape.high.max(k.shape.row));
                        let (now, y) = (k.down(), k.row(s) as i32 * row);
                        assert!(
                            done == now - was || done == 0 && (now - was).abs() > high / 2,
                            "{done}: de {was} a {now}"
                        );
                        assert!(y >= now && y + row <= now + high, "se ve: {y} desde {now}, y caben {high}");
                        let nearest = was.clamp(y + row - high, y);
                        assert!(
                            now == nearest || (nearest - was).abs() > k.shape.high / 2,
                            "de {was} a {now}, para ver {y}"
                        );
                    }
                    4 => {
                        let first = *hold.get_or_insert(k.rows[(was / k.shape.row) as usize].at.start);
                        k.fit(some_shape(&mut d));
                        let now = k.down();
                        let wanted = k.row(first.into()) as i32;
                        assert!(now / k.shape.row == wanted || now == k.most(), "sigue arriba el de {first}");
                        continue;
                    }
                    _ => {
                        let mut at = [0; 2].map(|_| k.text.near(d.below(k.plain.len() + 1)));
                        at.sort();
                        at[1] = k.text.near(at[1].min(at[0] + d.below(12))).max(at[0]);
                        let new = some_text(&mut d, 2);
                        let below = k.rows[(was / k.shape.row) as usize].at.end < at[0];
                        k.replace(at[0]..at[1], &new);
                        let now = k.down();
                        assert!(!below || now == was.min(k.most()), "de {was} a {now} al cambiar algo de más abajo");
                        hold = None;
                    }
                }
                hold = hold.filter(|_| k.down() == was);
            }
        }
    }

    #[test]
    fn estirar_y_encoger_la_ventana_no_mueve_el_texto() {
        let shape = Shape { wide: 200.0, high: 200, row: 20, letter: 10.0, scale: 1.0, wrap: true, font: 0 };
        let mut k = Desk::new("una frase corta que da para varios renglones\r\n".repeat(30), shape);
        k.view().roll(1230);
        assert_eq!(k.down(), 1230);
        for wide in (40..200).rev().chain(40..=200) {
            k.fit(Shape { wide: wide as f32, ..shape });
            k.down();
        }
        assert_eq!(k.down(), 1230);
        // Si al crecer se queda sin texto por abajo, baja lo de arriba; al encoger vuelve.
        k.view().roll(9999);
        k.view().roll(-95);
        let was = k.down();
        k.fit(Shape { high: 700, ..shape });
        assert_eq!(k.down(), k.most());
        k.fit(shape);
        assert_eq!(k.down(), was);
    }

    #[test]
    fn la_barra_va_de_punta_a_punta() {
        let shape = Shape { wide: 200.0, high: 200, row: 20, letter: 10.0, scale: 1.0, wrap: true, font: 0 };
        assert_eq!(Desk::new("cabe\nentero".into(), shape).view().bar(), None);
        for seed in 1..=100 {
            let mut d = Dice::new(seed);
            let (t, shape) = (some_text(&mut d, 200), some_shape(&mut d));
            let mut k = Desk::new(t, shape);
            if k.most() == 0 {
                assert_eq!(k.view().bar(), None);
                continue;
            }
            let (at, size) = k.view().bar().unwrap();
            assert!(at == 0.0 && (0.0..1.0).contains(&size), "{at} {size}");
            // Al bajar, la barra baja; y si se la deja donde estaba, se ve lo mismo.
            let (mut before, mut first) = (at, true);
            while k.view().roll(37) > 0 || first {
                first = false;
                let (down, (at, _)) = (k.down(), k.view().bar().unwrap());
                assert!(at > before && at <= 1.0, "de {before} a {at}");
                k.view().drag(at);
                assert!((k.down() - down).abs() <= 1, "de {down} a {}", k.down());
                before = at;
            }
            assert_eq!((k.down(), before), (k.most(), 1.0));
            for to in [0.0, 1.0, 0.0, 0.4, 1.3, -2.0] {
                k.view().drag(to);
                let there = k.view().bar().unwrap().0;
                let one = 2.0 / k.most() as f32;
                assert!((there - to.clamp(0.0, 1.0)).abs() <= 0.02 + one, "a {to}: {there}");
                assert!(to > 0.0 && to < 1.0 || k.down() == if to > 0.0 { k.most() } else { 0 });
            }
        }
    }

    #[test]
    fn donde_se_pinta_el_cursor_y_donde_cae_una_pulsacion() {
        for seed in 1..=400 {
            let mut d = Dice::new(seed);
            let (t, shape) = (some_text(&mut d, 80), some_shape(&mut d));
            let mut k = Desk::new(t, shape);
            k.view().roll(d.below(600) as i32);
            k.view().slide(d.below(300) as f32);
            let (down, left, row, high) = (k.down(), k.view().left(), shape.row, shape.high);
            for _ in 0..20 {
                let s = some_spot(&mut d, &k);
                let y = k.row(s) as i32 * row - down;
                let wanted = (y > -row && y < high).then(|| (k.x(s) - left, y));
                assert_eq!(k.view().place(s), wanted, "{s:?} de {:?}", k.plain);
                assert_eq!(k.view().x(s), k.x(s));
                let (x, y) = (d.below(400) as f32 - 50.0, d.below(400) as i32 - 60);
                let i = (y.clamp(0, (high - 1).max(0)) + down) / row;
                let wanted = k.near((i as usize).min(k.rows.len() - 1), x + left);
                assert_eq!(k.view().hit(x, y), wanted, "en ({x}, {y}) de {:?}", k.plain);
                let r = &k.rows[(i as usize).min(k.rows.len() - 1)];
                let (at, is_on) = k.laid(i.min(k.rows.len() as i32 - 1) as usize).touch(r.n, x + left);
                let is_on = is_on && (0..high).contains(&y) && i < k.rows.len() as i32;
                let at = r.piece.start + at;
                assert_eq!(k.view().touch(x, y), (at, is_on), "en ({x}, {y}) de {:?}", k.plain);
            }
        }
    }

    #[test]
    fn lo_que_no_cabe_a_lo_ancho() {
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let t = some_text(&mut d, 60);
            let shape = Shape { wrap: false, scale: [1.0, 1.25, 1.5][d.below(3)], ..some_shape(&mut d) };
            let mut k = Desk::new(t, shape);
            let seen = |k: &mut Desk| k.view().seen().iter().fold(0.0, |most, s| s.laid.wide().max(most));
            let mut widest: f32 = seen(&mut k);
            for _ in 0..30 {
                match d.below(3) {
                    0 => drop(k.view().roll(d.below(300) as i32 - 150)),
                    1 => {
                        let (was, by) = (k.view().left(), d.below(900) as f32 - 450.0);
                        k.view().slide(by);
                        let now = k.view().left();
                        let px = now * shape.scale;
                        assert!((px - px.round()).abs() < 0.001, "en píxeles enteros: {px}");
                        assert!((now - was) * by >= 0.0 && (now - was).abs() <= by.abs() + 1.0);
                    }
                    _ => {
                        let (s, was) = (some_spot(&mut d, &k), k.view().left());
                        k.view().reveal(s);
                        let (x, now) = (k.x(s), k.view().left());
                        widest = widest.max(x);
                        let room = shape.wide - shape.letter.min(shape.wide / 2.0);
                        assert!((-0.01..=room + 1.0).contains(&(x - now)), "se ve: {x} desde {now}, y caben {room}");
                        assert!(now == was || !(0.0..=room).contains(&(x - was)), "de {was} a {now}, para ver {x}");
                    }
                }
                widest = widest.max(seen(&mut k));
                let (left, across) = (k.view().left(), k.view().across());
                let long = widest + shape.letter;
                assert!(left <= (long - shape.wide).max(0.0) + 1.0, "{left}, y lo más largo es {long}");
                match across {
                    None => assert!(left == 0.0 && long <= shape.wide, "{left} {long}"),
                    Some((at, size)) => {
                        let hidden = long - shape.wide;
                        assert!((at * hidden - left).abs() <= 1.0 && at <= 1.0, "{at} y {left} de {hidden}");
                        assert!((size - shape.wide / long).abs() < 0.001);
                        let to = d.below(140) as f32 / 100.0 - 0.2;
                        k.view().slide_to(to);
                        let there = k.view().left();
                        assert!((there - to.clamp(0.0, 1.0) * hidden).abs() <= 1.0, "a {to} de {hidden}: {there}");
                    }
                }
            }
            // Con el ajuste de línea no hay nada a los lados.
            k.fit(Shape { wrap: true, ..shape });
            k.view().slide(99.0);
            assert_eq!((k.view().left(), k.view().across()), (0.0, None));
        }
    }

    #[test]
    fn a_donde_lleva_cada_tecla() {
        for seed in 1..=400 {
            let mut d = Dice::new(seed);
            let (t, shape) = (some_text(&mut d, 60), some_shape(&mut d));
            let mut k = Desk::new(t, shape);
            // Cada sitio en el que puede pararse, en orden.
            let mut stops: Vec<usize> = vec![];
            for i in 0..k.rows.len() {
                let (r, p) = (k.rows[i].clone(), k.laid(i));
                let mut at = r.at.start - r.piece.start;
                while r.piece.start + at < r.at.end {
                    stops.push(r.piece.start + at);
                    at = p.next(at);
                }
                stops.extend(r.ends.then_some(r.at.end));
            }
            assert!(stops.is_sorted_by(|a, b| a < b));
            for _ in 0..20 {
                let s = some_spot(&mut d, &k);
                let (i, x, n) = (k.row(s), d.below(400) as f32, stops.binary_search(&s.at).unwrap());
                let r = k.rows[i].clone();
                let from = k.view();
                assert_eq!(from.go(s, Move::Left, x), stops[n.saturating_sub(1)].into());
                assert_eq!(from.go(s, Move::Right, x), stops[(n + 1).min(stops.len() - 1)].into());
                assert_eq!(from.go(s, Move::Home, x), r.at.start.into());
                assert_eq!(from.go(s, Move::End, x), Spot { at: r.at.end, late: !r.ends });
                assert_eq!(from.go(s, Move::Top, x), 0.into());
                assert_eq!(from.go(s, Move::Bottom, x), k.plain.len().into());
                let by = d.below(40) as i32 - 20;
                let to = (i as i32 + by).clamp(0, k.rows.len() as i32 - 1);
                let there = k.view().go(s, Move::Rows(by), x);
                assert_eq!(there, k.near(to as usize, x), "{by} desde {s:?}");
                // Por líneas, sin contar los renglones.
                let lines: Vec<_> = (0..k.text.lines()).map(|n| k.text.line(n).start).collect();
                let above = lines.iter().rev().find(|l| **l < s.at).copied().unwrap_or(0);
                let below = lines.iter().find(|l| **l > s.at).copied().unwrap_or(k.plain.len());
                assert_eq!(k.view().go(s, Move::Above, x), above.into());
                assert_eq!(k.view().go(s, Move::Below, x), below.into());
            }
        }
    }

    #[test]
    fn de_palabra_en_palabra() {
        let shape = Shape { wide: 200.0, high: 200, row: 20, letter: 10.0, scale: 1.0, wrap: true, font: 0 };
        let t = "¿Qué  tal, año_2? \t\r\n\r\nfin";
        let mut k = Desk::new(t.into(), shape);
        let mut path = |m: Move, mut at: usize| {
            let mut out = vec![];
            loop {
                let to = k.view().go(at.into(), m, 0.0).at;
                if to == at {
                    return out;
                }
                out.push(to);
                at = to;
            }
        };
        let place = |w: &str| t.find(w).unwrap();
        let end = place("\r\n");
        let right = ["Q", "tal", ",", "año", "?"].map(place).to_vec();
        assert_eq!(path(Move::WordRight, 0), [right.clone(), vec![end, end + 2, end + 4, t.len()]].concat());
        let left = [vec![end + 4, end + 2, end], right.into_iter().rev().collect(), vec![0]].concat();
        assert_eq!(path(Move::WordLeft, t.len()), left);
        let mut word = |w: &str, by: usize| t[k.view().word(place(w) + by)].to_owned();
        assert_eq!([word("Q", 0), word("Q", 2), word("tal", 0), word("año", 1)], ["Qué", "Qué", "tal", "año_2"]);
        assert_eq!([word("tal", 3), word("  ", 1), word("?", 0)], [",", "  ", "?"]);
        // En el final de una línea, lo que hay antes.
        assert_eq!([word("\r\n", 0), word("fin", 3)], [" \t", "fin"]);
        assert_eq!(k.view().word(end + 2), end + 2..end + 2);
    }

    #[test]
    fn donde_va_el_cursor_en_un_renglon() {
        // «una casa» en renglones de cinco: «una » y «casa».
        let p = lay("una casa", Some(50.0));
        assert_eq!((p.rows(), p.row(0), p.row(1)), (2, 0..4, 4..8));
        assert_eq!(p.place(0, false), (0, 0.0));
        assert_eq!(p.place(2, true), (0, 20.0));
        assert_eq!([p.place(4, false), p.place(4, true)], [(1, 0.0), (0, 40.0)]);
        assert_eq!([p.place(8, false), p.place(8, true)], [(1, 40.0); 2]);
        // Un acento suelto no se separa de su letra.
        let p = lay("ne\u{301}t", None);
        assert_eq!([1, 2, 4, 5].map(|at| p.place(at, false).1), [10.0, 10.0, 20.0, 30.0]);
        assert_eq!([0, 1, 4, 5].map(|at| p.next(at)), [1, 4, 5, 5]);
        assert_eq!([5, 4, 1, 0].map(|at| p.prev(at)), [4, 1, 0, 0]);
        // Sin nada escrito.
        let p = lay("", Some(50.0));
        assert_eq!((p.rows(), p.row(0), p.place(0, false), p.wide()), (1, 0..0, (0, 0.0), 0.0));
        assert_eq!((p.hit(0, 33.0), p.next(0), p.prev(0)), ((0, false), 0, 0));
    }

    #[test]
    fn donde_cae_una_pulsacion() {
        let p = lay("una casa", Some(50.0));
        let near = [-9.0, 4.0, 6.0, 15.0, 39.0, 99.0].map(|x| p.hit(0, x));
        assert_eq!(near, [(0, false), (0, false), (1, false), (2, false), (4, true), (4, true)]);
        assert_eq!([p.hit(1, 0.0), p.hit(1, 99.0)], [(4, false), (8, false)]);
        assert_eq!(lay("a中", None).hit(0, 19.0), (1, false));
        assert_eq!(lay("a中", None).hit(0, 21.0), (4, false));
        // La letra que se toca es la de encima, y no la que sigue; pasado el final, la última.
        let touched = [-9.0, 4.0, 6.0, 39.0, 41.0].map(|x| p.touch(0, x));
        assert_eq!(touched, [(0, false), (0, true), (0, true), (3, true), (3, false)]);
        assert_eq!((p.touch(1, 1.0), lay("", None).touch(0, 5.0)), ((4, true), (0, false)));
    }

    #[test]
    fn de_derecha_a_izquierda() {
        // «ab», dos letras hebreas y «c». Las hebreas se leen al revés: la primera es la de la derecha.
        let one = |at, x, w| Letter { at, x, w };
        let letters =
            vec![one(0, 0.0, 10.0), one(1, 10.0, 10.0), one(2, 40.0, -10.0), one(4, 30.0, -10.0), one(6, 40.0, 10.0)];
        let p = Paragraph::new(letters, vec![0], 7);
        assert_eq!([1, 2, 4, 6, 7].map(|at| p.place(at, false).1), [10.0, 40.0, 30.0, 40.0, 50.0]);
        assert_eq!([38.0, 32.0, 28.0, 22.0].map(|x| p.hit(0, x).0), [2, 4, 4, 6]);
        // Elegir de «b» a la primera hebrea deja un hueco en medio.
        assert_eq!(p.boxes(1..4), [(0, 10.0, 10.0), (0, 30.0, 10.0)]);
        assert_eq!(p.boxes(1..7), [(0, 10.0, 40.0)]);
        assert_eq!(p.wide(), 50.0);
    }

    #[test]
    fn lo_que_ocupa_lo_elegido() {
        let p = lay("una casa grande", Some(50.0));
        assert_eq!(p.boxes(0..0), []);
        assert_eq!(p.boxes(1..3), [(0, 10.0, 20.0)]);
        assert_eq!(p.boxes(2..11), [(0, 20.0, 20.0), (1, 0.0, 50.0), (2, 0.0, 20.0)]);
        assert_eq!([p.wide(), lay("casa y", Some(40.0)).wide()], [50.0; 2], "también lo que asoma un espacio");
        // Un trozo de letra vale por la letra.
        assert_eq!(lay("ne\u{301}t", None).boxes(2..4), [(0, 10.0, 10.0)]);
    }
}
