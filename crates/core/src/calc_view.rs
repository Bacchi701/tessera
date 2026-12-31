//! Cómo se ve la calculadora y qué se puede pulsar en ella, en puntos. Lo que hace cada cosa está en
//! [`crate::calculator`].

use crate::almanac::{self, Field};
use crate::bits::{Base, Bits};
use crate::calc::{Format, Func, Key, Op, Piece, Post, Trig};
use crate::calculator::{Act, Calculator, Menu, Page, Stored, Tab};
use crate::command::Command;
use crate::dates::{Date, days_in};
use crate::graph::{self, Kind, Map, Mark, Spot};
use crate::math::Angle;
use crate::number::{Num, Style};
use crate::panels::{Look, glyph};
use crate::ui::{Align, Color, Measure, RectF, Scene, Scroll};
use std::collections::BTreeMap;
use std::ops::Range;

/// Lo que mide la ventana, como mínimo y la primera vez.
pub const MIN: (f32, f32) = (320.0, 500.0);
pub const SIZE: (f32, f32) = (400.0, 620.0);
/// Con este ancho, la lista va al lado; con menos, en el sitio de las teclas.
const WIDE: f32 = 620.0;
/// La página de fechas no necesita más.
const DATES: f32 = 480.0;

const HEAD: f32 = 44.0;
const GAP: f32 = 8.0;
/// Entre un botón y otro.
const SLIT: f32 = 3.0;
const ROUND: f32 = 6.0;
/// Las pestañas de la lista, y sus filas.
const TABS: f32 = 40.0;
const ENTRY: f32 = 58.0;
const STORED: f32 = 68.0;
const UNIT: f32 = 48.0;
const POINT: f32 = 40.0;
/// En la página de gráficas, lo que ocupa cada función y lo más que miden las teclas.
const CURVE: f32 = 34.0;
const KEYS: f32 = 6.0 * 56.0;
/// Los botones de encima de la gráfica, y a qué distancia van de su borde.
const TOOL: f32 = 28.0;
const EDGE: f32 = 4.0;

/// Los colores de las curvas, en el orden en que se dan, sobre fondo oscuro y sobre fondo claro. Los que
/// van seguidos se distinguen también con daltonismo, y además cada curva lleva su número.
const ON_DARK: [u32; graph::MOST] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263];
const ON_LIGHT: [u32; graph::MOST] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647];

/// La letra de la operación y del resultado: la primera con la que caben.
const LETTERS: [f32; 8] = [44.0, 36.0, 30.0, 25.0, 21.0, 18.0, 15.5, SMALLEST];
const SMALLEST: f32 = 14.0;
/// Lo que ocupa un renglón de alto, por cada punto de la letra.
const LINE: f32 = 1.3;

/// Un botón.
struct Cap {
    text: String,
    act: Act,
    tone: Tone,
    /// Está puesto.
    on: bool,
    /// Ahora no sirve.
    off: bool,
    /// Abre un menú o una lista.
    more: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Figure,
    /// Las cuatro operaciones y lo que se lee mejor en grande.
    Sign,
    Other,
    Equals,
    /// Sin fondo.
    Bare,
    /// El texto es el nombre de un símbolo.
    Symbol,
    /// Un símbolo pequeño, y el de pasar a lo siguiente.
    Small,
    Enter,
}

impl Cap {
    fn new(text: impl Into<String>, act: Act) -> Cap {
        Cap { text: text.into(), act, tone: Tone::Other, on: false, off: false, more: false }
    }
    fn key(text: impl Into<String>, key: Key) -> Cap {
        Cap::new(text, Act::Key(key))
    }
    fn tone(self, tone: Tone) -> Cap {
        Cap { tone, ..self }
    }
    fn on(self, on: bool) -> Cap {
        Cap { on, ..self }
    }
    fn off(self, off: bool) -> Cap {
        Cap { off, ..self }
    }
    fn more(self) -> Cap {
        Cap { more: true, ..self }
    }
}

/// Un texto puesto en renglones.
struct Laid {
    size: f32,
    rows: Vec<Range<usize>>,
    /// Los que se ven.
    seen: Range<usize>,
}

struct View<'a> {
    c: &'a Calculator,
    k: &'a Look,
    m: &'a dyn Measure,
    s: Scene,
    acts: Vec<Act>,
    /// Lo que avanza cada letra, por cada punto de su tamaño.
    ems: BTreeMap<char, f32>,
}

/// Quita un trozo de arriba y lo devuelve.
fn cut(r: &mut RectF, h: f32) -> RectF {
    let h = h.min(r.h);
    let top = RectF { h, ..*r };
    *r = RectF::new(r.x, r.y + h, r.w, r.h - h);
    top
}

/// Uno de los `n` trozos iguales de una fila, en puntos enteros.
fn part(r: RectF, n: usize, i: usize) -> RectF {
    let at = |i: usize| (r.x + (r.w + SLIT) * i as f32 / n as f32).round();
    RectF::new(at(i), r.y, at(i + 1) - SLIT - at(i), r.h)
}

/// Dónde va cada cosa en la página de gráficas. No depende de lo que haya escrito: así nada salta.
struct Parts {
    head: RectF,
    plane: RectF,
    /// Las funciones, y cuántas caben.
    curves: RectF,
    rows: usize,
    keys: RectF,
}

/// Lo que mide la columna de la derecha, si hay sitio para ella.
fn side(w: f32) -> Option<f32> {
    (w >= WIDE).then(|| (w * 0.38).clamp(250.0, 400.0).round())
}

fn parts(room: (f32, f32)) -> Parts {
    let mut plane = RectF::new(GAP, 0.0, room.0 - 2.0 * GAP, room.1 - GAP);
    let Some(w) = side(room.0) else {
        let head = cut(&mut plane, HEAD);
        let keys = (plane.h * 0.45).min(KEYS).round();
        let rows = if room.1 < 600.0 { 2 } else { 3 };
        let high = plane.h - keys - CURVE * rows as f32 - 2.0 * GAP;
        let mut keys = plane;
        let plane = cut(&mut keys, high);
        cut(&mut keys, GAP);
        let curves = cut(&mut keys, CURVE * rows as f32);
        cut(&mut keys, GAP);
        return Parts { head, plane, curves, rows, keys };
    };
    let mut keys = RectF::new(plane.right() - w, GAP, w, plane.h - GAP);
    plane.w = keys.x - GAP - plane.x;
    let head = cut(&mut plane, HEAD);
    let high = keys.h - (keys.h * 0.6).min(KEYS).round();
    let curves = cut(&mut keys, high);
    let rows = (((curves.h - GAP) / CURVE) as usize).min(graph::MOST);
    Parts { head, plane, curves, rows, keys }
}

/// Si en ese sitio de la ventana, en la página de gráficas, está la lista de funciones.
pub fn is_list(room: (f32, f32), at: (f32, f32)) -> bool {
    parts(room).curves.contains(at.0, at.1)
}

pub fn draw(c: &mut Calculator, room: (f32, f32), by: f32, k: &Look, m: &dyn Measure) -> (Scene, Vec<Act>) {
    let parts = (c.page == Page::Graph).then(|| parts(room));
    if let Some(p) = &parts {
        c.graph.place(p.plane, p.rows);
    }
    let mut v = View { c, k, m, s: Scene::default(), acts: vec![], ems: BTreeMap::new() };
    v.s.rect(RectF::new(0.0, 0.0, room.0, room.1), 0.0, k.background);
    if let Some(p) = parts {
        v.graph(&p, by);
        return (v.s, v.acts);
    }
    let c = v.c;
    let mut main = RectF::new(GAP, 0.0, room.0 - 2.0 * GAP, room.1 - GAP);
    if c.page == Page::Dates {
        let w = main.w.min(DATES);
        main = RectF::new((room.0 - w) / 2.0, 0.0, w, main.h);
        v.head(cut(&mut main, HEAD), true);
        v.dates(main);
        return (v.s, v.acts);
    }
    let side = side(room.0).map(|w| RectF::new(main.right() - w, GAP, w, main.h - GAP));
    if let Some(side) = side {
        main.w = side.x - GAP - main.x;
    }
    v.head(cut(&mut main, HEAD), side.is_some());
    let over = c.open && side.is_none();
    match c.page {
        Page::Units(_) => v.units(main, over.then_some(by)),
        _ => v.keys(main, over.then_some(by)),
    }
    if let Some(side) = side {
        v.list(side, by, false);
    }
    (v.s, v.acts)
}

/// Hasta dónde se baja la lista al abrirla, para que la medida elegida se vea en medio.
pub fn start(c: &Calculator, drawn: &Scene) -> f32 {
    let list = drawn.ops.iter().find_map(|o| if let crate::ui::Op::Scroll(s) = o { *s } else { None });
    let (Some(list), Some((family, (from, to)))) = (list, c.family()) else { return 0.0 };
    let high = list.long / family.units.len() as f32;
    let middle = high * (if c.from { from } else { to } as f32 + 0.5);
    (middle - list.clip.h / 2.0).min(list.long - list.clip.h).max(0.0)
}

impl View<'_> {
    fn say(&self, es: &'static str, en: &'static str) -> &'static str {
        self.c.say((es, en))
    }

    fn click(&mut self, r: RectF, act: Act) {
        self.s.click(r, ROUND, Command::Pick(self.acts.len()));
        self.acts.push(act);
    }

    fn area(&mut self, r: RectF, act: Act) {
        self.s.area(r, Command::Pick(self.acts.len()));
        self.acts.push(act);
    }

    fn text(&mut self, r: RectF, text: impl Into<String>, size: f32, weight: u16, color: Color, align: Align) {
        self.s.text(r, text, &self.k.font(size, weight), color, align);
    }

    /// La letra con la que cabe en ese ancho, si no puede ser la que se pide.
    fn shrunk(&self, text: &str, size: f32, weight: u16, w: f32) -> f32 {
        let all = self.m.text(text, &self.k.font(size, weight)).0;
        if all <= w { size } else { (size * w / all * 4.0).floor() / 4.0 }
    }

    fn cap(&mut self, r: RectF, cap: Cap) {
        let k = self.k;
        let back = match cap.tone {
            _ if cap.on => k.accent.faded(0.28),
            Tone::Equals | Tone::Enter => Color { a: 255, ..k.accent },
            Tone::Figure => k.text.faded(0.12),
            Tone::Bare | Tone::Symbol | Tone::Small => Color::default(),
            _ => k.text.faded(0.055),
        };
        if back.a > 0 {
            self.s.rect(r, ROUND, back);
        }
        if !cap.off {
            self.click(r, cap.act);
        }
        let color = match cap.tone {
            _ if cap.off => k.dim.faded(0.45),
            _ if cap.on => k.ink(),
            Tone::Equals | Tone::Enter => Color { a: 255, ..k.background },
            Tone::Small => k.dim,
            _ => k.text,
        };
        let symbol = match cap.tone {
            Tone::Symbol => Some(14.0),
            Tone::Small => Some(10.0),
            Tone::Enter => Some((r.h * 0.4).clamp(14.0, 20.0)),
            _ => None,
        };
        if let Some(size) = symbol {
            return self.s.text(r, glyph(&cap.text), &k.symbols(size), color, Align::Center);
        }
        let (size, weight) = match cap.tone {
            Tone::Figure => ((r.h * 0.4).clamp(15.0, 26.0), 500),
            Tone::Sign | Tone::Equals => ((r.h * 0.45).clamp(17.0, 28.0), 400),
            _ => ((r.h * 0.33).clamp(12.5, 18.0), if cap.on { 600 } else { 400 }),
        };
        let mark = if cap.more { 14.0 } else { 0.0 };
        let size = self.shrunk(&cap.text, size, weight, r.w - 6.0 - mark);
        if !cap.more {
            return self.text(r, cap.text, size, weight, color, Align::Center);
        }
        let w = self.m.text(&cap.text, &k.font(size, weight)).0;
        let x = r.x + (r.w - w - mark) / 2.0;
        self.text(RectF::new(x, r.y, w, r.h), cap.text, size, weight, color, Align::Left);
        let down = RectF::new(x + w + 3.0, r.y + 1.0, mark - 3.0, r.h);
        self.s.text(down, glyph("down"), &k.symbols(8.0), color, Align::Center);
    }

    fn row(&mut self, r: RectF, caps: Vec<Cap>) {
        let n = caps.len();
        for (i, cap) in caps.into_iter().enumerate() {
            self.cap(part(r, n, i), cap);
        }
    }

    fn grid(&mut self, r: RectF, rows: Vec<Vec<Cap>>) {
        let at = |i: usize| (r.y + (r.h + SLIT) * i as f32 / rows.len() as f32).round();
        let lines: Vec<RectF> =
            (0..rows.len()).map(|i| RectF::new(r.x, at(i), r.w, at(i + 1) - SLIT - at(i))).collect();
        for (r, row) in lines.into_iter().zip(rows) {
            self.row(r, row);
        }
    }

    /// El nombre de la página, que abre el menú con todas, y sus botones.
    fn head(&mut self, r: RectF, side: bool) {
        let c = self.c;
        let mut right = r.right();
        let mut put = |v: &mut Self, w: f32, cap: Cap| {
            right -= w;
            v.cap(RectF::new(right, r.y + 6.0, w - 2.0, 32.0), cap);
        };
        let whole = matches!(c.page, Page::Standard | Page::Scientific | Page::Programmer);
        if whole && !side {
            let on = c.open && c.tab == Tab::History;
            let act = if on { Act::Open(false) } else { Act::Tab(Tab::History) };
            put(self, 36.0, Cap::new("history", act).tone(Tone::Symbol).on(on));
        }
        if c.page == Page::Graph {
            put(self, 36.0, Cap::new("list", Act::Open(!c.open)).tone(Tone::Symbol).on(c.open));
        }
        let pin = Cap::new(if c.top { "unpin" } else { "pin" }, Act::Top(!c.top));
        put(self, 36.0, pin.tone(Tone::Symbol).on(c.top));
        match c.page {
            Page::Dates => {
                put(self, 48.0, Cap::new(self.say("Hoy", "Today"), Act::Dates(almanac::Act::Today)).tone(Tone::Bare))
            }
            Page::Scientific | Page::Graph => {
                let calc = c.calc();
                if c.page == Page::Scientific {
                    put(self, 40.0, Cap::new("F-E", Act::Style).tone(Tone::Bare).on(calc.style == Style::Always));
                }
                let (name, next) = match calc.angle {
                    Angle::Degrees => ("DEG", Angle::Radians),
                    Angle::Radians => ("RAD", Angle::Gradians),
                    Angle::Gradians => ("GRAD", Angle::Degrees),
                };
                put(self, 46.0, Cap::new(name, Act::Angle(next)).tone(Tone::Bare));
            }
            _ => {}
        }
        let title = c.page.title(c.spanish);
        let size = self.shrunk(title, 17.0, 600, right - r.x - 36.0);
        let w = self.m.text(title, &self.k.font(size, 600)).0;
        let button = RectF::new(r.x, r.y + 6.0, w + 32.0, 32.0);
        self.click(button, Act::Menu(Menu::Pages));
        self.text(RectF::new(r.x + 8.0, button.y, w, 32.0), title, size, 600, self.k.text, Align::Left);
        let down = RectF::new(r.x + 8.0 + w, button.y + 1.0, 20.0, 32.0);
        self.s.text(down, glyph("down"), &self.k.symbols(9.0), self.k.dim, Align::Center);
    }

    fn em(&mut self, c: char) -> f32 {
        // Lo que mide un texto se redondea: midiendo muchas letras grandes, el error se reparte.
        const MANY: usize = 8;
        const BIG: f32 = 64.0;
        let (m, k) = (self.m, self.k);
        *self
            .ems
            .entry(c)
            .or_insert_with(|| m.text(&String::from_iter([c; MANY]), &k.font(BIG, 400)).0 / (MANY as f32 * BIG))
    }

    fn ems(&mut self, text: &str) -> Vec<f32> {
        text.chars().map(|c| self.em(c)).collect()
    }

    /// En un renglón con la letra más grande que se pueda, o si tendría que ser pequeña, en los que
    /// quepan. No se parte fuera de los sitios de `breaks` mientras haya otra manera. Si no cabe todo, se
    /// ve lo de alrededor de `keep`.
    fn lay(&mut self, text: &str, breaks: &[usize], (w, h): (f32, f32), biggest: f32, keep: usize) -> Laid {
        const ALONE: f32 = 25.0;
        let ems = self.ems(text);
        for (many, rough) in [(false, false), (true, false), (true, true)] {
            for size in LETTERS.into_iter().filter(|s| *s <= biggest && if many { *s <= ALONE } else { *s >= ALONE }) {
                let (rows, broken) = wrap(text, &ems, breaks, w / size);
                if rows.len() as f32 * size * LINE <= h && (many || rows.len() == 1) && (rough || !broken) {
                    return Laid { size, seen: 0..rows.len(), rows };
                }
            }
        }
        let (rows, _) = wrap(text, &ems, breaks, w / SMALLEST);
        let most = ((h / (SMALLEST * LINE)) as usize).clamp(1, rows.len());
        let at = rows.iter().position(|r| keep <= r.end).unwrap_or(rows.len() - 1);
        let first = at.saturating_sub(most / 2).min(rows.len() - most);
        Laid { size: SMALLEST, seen: first..first + most, rows }
    }

    /// Pone los renglones que se ven, pegados a la derecha y abajo. Devuelve dónde ha quedado cada uno.
    fn lines(&mut self, r: RectF, text: &str, laid: &Laid, weight: u16, color: Color) -> Vec<(Range<usize>, RectF)> {
        let high = laid.size * LINE;
        let top = r.bottom() - high * laid.seen.len() as f32;
        let font = self.k.font(laid.size, weight);
        let mut out = vec![];
        for (i, row) in laid.rows[laid.seen.clone()].iter().enumerate() {
            let w = self.m.text(&text[row.clone()], &font).0;
            let at = RectF::new(r.right() - w, top + high * i as f32, w, high);
            self.s.text(at, &text[row.clone()], &font, color, Align::Left);
            out.push((row.clone(), at));
        }
        // Lo que hay más arriba o más abajo no se ve: que se sepa.
        let ends = [("up", laid.seen.start > 0, out.first()), ("down", laid.seen.end < laid.rows.len(), out.last())];
        for (name, there, row) in ends {
            if let Some((_, row)) = row.filter(|_| there) {
                let mark = RectF::new(r.x - 9.0, row.y, 9.0, row.h);
                self.s.text(mark, glyph(name), &self.k.symbols(8.0), self.k.dim, Align::Center);
            }
        }
        out
    }

    /// Lo escrito o lo que ha dado, como en la pantalla de cualquier calculadora.
    fn screen(&mut self, r: RectF) {
        let c = self.c;
        let (calc, f, k) = (c.calc(), c.format(), self.k);
        self.area(r, Act::Screen);
        let mut r = RectF::new(r.x + 10.0, r.y, r.w - 20.0, r.h);
        let (pieces, at) = calc.line();
        let (text, places) = f.line(pieces);
        let small = 20.0;
        let Some(out) = calc.out() else {
            let foot = RectF::new(r.x, r.bottom() - small, r.w, small);
            let note = c.note.map(|n| (n.to_string(), k.danger));
            let below = note.or_else(|| calc.preview().map(|v| (format!("= {}", f.number(v)), k.dim)));
            if let Some((text, color)) = below {
                r.h -= small;
                let size = self.shrunk(&text, 15.0, 400, r.w);
                self.text(foot, text, size, 400, color, Align::Right);
            }
            if pieces.is_empty() {
                return self.whole(r, "0", LETTERS[0], 400, k.dim);
            }
            let breaks: Vec<usize> =
                pieces.iter().zip(&places).filter(|(p, _)| matches!(p, Piece::Op(_))).map(|(_, at)| *at).collect();
            let laid = self.lay(&text, &breaks, (r.w, r.h), LETTERS[0], places[at]);
            let rows = self.lines(r, &text, &laid, 400, k.text);
            return self.carets(r, &text, &places, at, &rows, laid.size);
        };
        let above = cut(&mut r, small);
        if let Some(note) = c.note {
            self.text(above, note, 13.0, 400, k.danger, Align::Right);
        } else {
            let line = self.tail(&text, 13.0, r.w - 12.0);
            let w = self.m.text(&line, &k.font(13.0, 400)).0;
            let button = RectF::new(above.right() - w - 6.0, above.y, w + 12.0, above.h);
            self.click(button, Act::Caret(pieces.len()));
            self.text(RectF::new(button.x + 6.0, above.y, w, above.h), line, 13.0, 400, k.dim, Align::Left);
        }
        match out {
            Ok(v) => self.whole(r, &f.number(v), LETTERS[0], 600, k.text),
            Err(e) => self.whole(r, e.text(c.spanish), 21.0, 400, k.danger),
        }
    }

    /// En un solo renglón si puede ser, aunque la letra sea más pequeña, y si no, como [`View::lay`].
    fn whole(&mut self, r: RectF, text: &str, biggest: f32, weight: u16, color: Color) {
        let one = LETTERS.into_iter().filter(|s| *s <= biggest && s * LINE <= r.h);
        let one = one.into_iter().find(|s| self.m.text(text, &self.k.font(*s, weight)).0 <= r.w);
        let gaps: Vec<usize> = text.match_indices(' ').map(|(i, _)| i).collect();
        let laid = match one {
            Some(size) => Laid { size, rows: std::iter::once(0..text.len()).collect(), seen: 0..1 },
            // La letra gruesa es algo más ancha que la que se mide.
            None => self.lay(text, &gaps, (r.w * 0.93, r.h), biggest, 0),
        };
        self.lines(r, text, &laid, weight, color);
    }

    /// El final de un texto, si no cabe entero.
    fn tail(&mut self, text: &str, size: f32, w: f32) -> String {
        let most = w * 0.99 / size;
        let ems = self.ems(text);
        if ems.iter().sum::<f32>() <= most {
            return text.into();
        }
        let mut left = most - self.em('…');
        let fits = text.char_indices().rev().zip(ems.iter().rev()).take_while(|(_, e)| {
            left -= *e;
            left >= 0.0
        });
        let from = fits.last().map_or(text.len(), |((i, _), _)| i);
        format!("…{}", text[from..].trim_start())
    }

    /// El cursor, y los sitios a los que se le puede llevar.
    fn carets(&mut self, r: RectF, text: &str, places: &[usize], at: usize, rows: &[(Range<usize>, RectF)], size: f32) {
        let mut shown = false;
        for (row, line) in rows {
            let ems = self.ems(&text[row.clone()]);
            // Desde la derecha, que es donde se pega el texto.
            let x = |place: usize| {
                let before = text[row.start..place].chars().count();
                line.right() - ems[before..].iter().sum::<f32>() * size
            };
            let stops: Vec<(usize, f32)> = places
                .iter()
                .enumerate()
                .filter(|(_, p)| (row.start..=row.end).contains(p))
                .map(|(n, p)| (n, x(*p)))
                .collect();
            for (i, (n, x)) in stops.iter().enumerate() {
                let left = if i == 0 { r.x - 10.0 } else { (stops[i - 1].1 + x) / 2.0 };
                let right = stops.get(i + 1).map_or(r.right() + 10.0, |next| (x + next.1) / 2.0);
                if right > left {
                    self.area(RectF::new(left, line.y, right - left, line.h), Act::Caret(*n));
                }
                if *n == at && !std::mem::replace(&mut shown, true) {
                    let caret = RectF::new(x - 1.0, line.y + line.h * 0.1, 2.0, line.h * 0.8);
                    self.s.rect(caret, 1.0, self.k.accent);
                }
            }
        }
    }

    /// Estándar, Científica y Programador. Con `over`, la lista va en el sitio de las teclas, y ha
    /// subido eso.
    fn keys(&mut self, mut r: RectF, over: Option<f32>) {
        let c = self.c;
        let part = match c.page {
            Page::Standard => 0.25,
            Page::Scientific => 0.2,
            _ => 0.17,
        };
        let high = (r.h * part).clamp(76.0, 190.0).round();
        self.screen(cut(&mut r, high));
        if let (Page::Programmer, Some(bits)) = (c.page, c.calc().bits()) {
            self.bases(&mut r, bits);
            if over.is_none() {
                let tools = cut(&mut r, 33.0);
                self.tools(tools, bits);
            }
            if c.bits && over.is_none() {
                return self.bits(r, bits);
            }
        } else if over.is_none() {
            let row = cut(&mut r, 33.0);
            self.memory(row);
        }
        match (over, c.page) {
            (Some(by), _) => self.list(r, by, true),
            (_, Page::Standard) => self.grid(r, self.standard()),
            (_, Page::Scientific) => self.grid(r, self.scientific()),
            _ => self.grid(r, self.programmer()),
        }
    }

    fn figure(&self, d: u8) -> Cap {
        let radix = self.c.calc().bits().map_or(10, |b| b.base.radix());
        Cap::key(crate::bits::figure(d), Key::Digit(d)).tone(Tone::Figure).off(u32::from(d) >= radix)
    }

    fn sign(op: Op) -> Cap {
        let text = match op {
            Op::Add => "+",
            Op::Sub => "−",
            Op::Mul => "×",
            _ => "÷",
        };
        Cap::key(text, Key::Op(op)).tone(Tone::Sign)
    }

    /// Una función o una operación, con su nombre.
    fn named(&self, p: Piece) -> Cap {
        let key = match p {
            Piece::Func(f) => Key::Func(f),
            Piece::Op(op) => Key::Op(op),
            _ => return Cap::new("", Act::Screen).off(true),
        };
        Cap::key(self.c.name_of(p), key)
    }

    fn back(&self) -> Cap {
        Cap::key("⌫", Key::Back)
    }

    /// Borra lo que se está escribiendo o, si no hay más, todo.
    fn clear(&self) -> Cap {
        if self.c.calc().partly() { Cap::key("CE", Key::ClearEntry) } else { Cap::key("C", Key::Clear) }
    }

    fn point(&self) -> Cap {
        let whole = self.c.calc().bits().is_some();
        Cap::key(self.c.marks().point, Key::Point).tone(Tone::Figure).off(whole)
    }

    fn turn(&self) -> Cap {
        Cap::key("±", Key::Sign).tone(Tone::Figure)
    }

    fn equals(&self) -> Cap {
        Cap::key("=", Key::Equals).tone(Tone::Equals)
    }

    /// Una fila con tres cifras seguidas, y lo que lleva a los lados.
    fn three(&self, left: Option<Cap>, first: u8, right: Op) -> Vec<Cap> {
        let figures = (first..first + 3).map(|d| self.figure(d));
        left.into_iter().chain(figures).chain([Self::sign(right)]).collect()
    }

    fn standard(&self) -> Vec<Vec<Cap>> {
        vec![
            vec![
                Cap::key("%", Key::Post(Post::Percent)),
                Cap::key("CE", Key::ClearEntry),
                Cap::key("C", Key::Clear),
                self.back(),
            ],
            vec![
                Cap::key("1/x", Key::Post(Post::Inverse)),
                Cap::key("x²", Key::Post(Post::Square)),
                Cap::key("√x", Key::Func(Func::Sqrt)),
                Self::sign(Op::Div),
            ],
            self.three(None, 7, Op::Mul),
            self.three(None, 4, Op::Sub),
            self.three(None, 1, Op::Add),
            vec![self.turn(), self.figure(0), self.point(), self.equals()],
        ]
    }

    fn scientific(&self) -> Vec<Vec<Cap>> {
        let second = self.c.second;
        let either = |a: (&str, Key), b: (&str, Key)| if second { Cap::key(b.0, b.1) } else { Cap::key(a.0, a.1) };
        let (post, func, op) = (Key::Post, Key::Func, Key::Op);
        let trig = |of| self.named(Piece::Func(Func::Trig { of, inverse: second, hyperbolic: false }));
        vec![
            vec![
                trig(Trig::Sin),
                trig(Trig::Cos),
                trig(Trig::Tan),
                Cap::new("Trig", Act::Menu(Menu::Trig)).more(),
                Cap::new("ƒ", Act::Menu(Menu::More)).more(),
            ],
            vec![
                Cap::new(self.say("2ª", "2nd"), Act::Second).on(second),
                Cap::key("π", Key::Pi),
                Cap::key("e", Key::E),
                self.clear(),
                self.back(),
            ],
            vec![
                either(("x²", post(Post::Square)), ("x³", post(Post::Cube))),
                Cap::key("1/x", post(Post::Inverse)),
                Cap::key("|x|", func(Func::Abs)),
                Cap::key("exp", Key::Exp),
                Cap::key("mod", op(Op::Mod)),
            ],
            vec![
                either(("√x", func(Func::Sqrt)), ("∛x", func(Func::Cbrt))),
                Cap::key("(", Key::Open),
                Cap::key(")", Key::Close),
                Cap::key("n!", post(Post::Factorial)),
                Self::sign(Op::Div),
            ],
            self.three(Some(either(("xʸ", op(Op::Pow)), ("ʸ√x", op(Op::Root)))), 7, Op::Mul),
            self.three(Some(either(("10ˣ", func(Func::Ten)), ("2ˣ", func(Func::Two)))), 4, Op::Sub),
            self.three(Some(either(("log", func(Func::Log)), ("logᵧx", op(Op::Log)))), 1, Op::Add),
            vec![
                either(("ln", func(Func::Ln)), ("eˣ", func(Func::Exp))),
                self.turn(),
                self.figure(0),
                self.point(),
                self.equals(),
            ],
        ]
    }

    fn programmer(&self) -> Vec<Vec<Cap>> {
        let [left, right] = self.c.shift_keys().map(|p| self.named(p));
        let more = Cap::new(self.say("Más", "More"), Act::Menu(Menu::Bitwise)).more();
        vec![
            vec![
                self.named(Piece::Op(Op::And)),
                self.named(Piece::Op(Op::Or)),
                self.named(Piece::Op(Op::Xor)),
                self.named(Piece::Func(Func::Not)),
                more,
            ],
            vec![self.figure(10), left, right, self.clear(), self.back()],
            vec![
                self.figure(11),
                Cap::key("(", Key::Open),
                Cap::key(")", Key::Close),
                Cap::key("%", Key::Op(Op::Mod)),
                Self::sign(Op::Div),
            ],
            self.three(Some(self.figure(12)), 7, Op::Mul),
            self.three(Some(self.figure(13)), 4, Op::Sub),
            self.three(Some(self.figure(14)), 1, Op::Add),
            vec![self.figure(15), self.turn(), self.figure(0), self.point(), self.equals()],
        ]
    }

    /// Las teclas de la página de gráficas.
    fn letters(&self) -> Vec<Vec<Cap>> {
        let second = self.c.second;
        let either = |a: (&str, Key), b: (&str, Key)| if second { Cap::key(b.0, b.1) } else { Cap::key(a.0, a.1) };
        let (post, func, op) = (Key::Post, Key::Func, Key::Op);
        let trig = |of| self.named(Piece::Func(Func::Trig { of, inverse: second, hyperbolic: false }));
        let three = |left: [Cap; 2], first, right| {
            let [a, b] = left;
            [a].into_iter().chain(self.three(Some(b), first, right)).collect()
        };
        vec![
            vec![
                Cap::new(self.say("2ª", "2nd"), Act::Second).on(second),
                trig(Trig::Sin),
                trig(Trig::Cos),
                trig(Trig::Tan),
                Cap::new("Trig", Act::Menu(Menu::Trig)).more(),
                Cap::new("ƒ", Act::Menu(Menu::More)).more(),
            ],
            vec![
                Cap::key("x", Key::X).tone(Tone::Figure),
                either(("xʸ", op(Op::Pow)), ("ʸ√x", op(Op::Root))),
                Cap::key("(", Key::Open),
                Cap::key(")", Key::Close),
                Cap::key("C", Key::Clear),
                self.back(),
            ],
            three(
                [
                    either(("x²", post(Post::Square)), ("x³", post(Post::Cube))),
                    either(("√x", func(Func::Sqrt)), ("∛x", func(Func::Cbrt))),
                ],
                7,
                Op::Div,
            ),
            three([Cap::key("1/x", post(Post::Inverse)), Cap::key("|x|", func(Func::Abs))], 4, Op::Mul),
            three(
                [
                    either(("ln", func(Func::Ln)), ("eˣ", func(Func::Exp))),
                    either(("log", func(Func::Log)), ("10ˣ", func(Func::Ten))),
                ],
                1,
                Op::Sub,
            ),
            vec![
                Cap::key("π", Key::Pi),
                Cap::key("e", Key::E),
                self.figure(0),
                self.point(),
                Cap::key("enter", Key::Equals).tone(Tone::Enter),
                Self::sign(Op::Add),
            ],
        ]
    }

    /// La página de gráficas entera.
    fn graph(&mut self, p: &Parts, by: f32) {
        // Lo primero, para que lo demás quede encima.
        self.area(p.plane, Act::Graph(graph::Act::Plane));
        self.head(p.head, false);
        self.plane(p.plane);
        self.curves(p.curves);
        if self.c.open {
            return self.points(p.keys, by);
        }
        self.grid(p.keys, self.letters());
    }

    /// La gráfica: la cuadrícula, las curvas y lo que se señala.
    fn plane(&mut self, r: RectF) {
        const ACTS: [(&str, graph::Act); 4] = [
            ("zoomout", graph::Act::Farther),
            ("zoomin", graph::Act::Nearer),
            ("fit", graph::Act::Fit),
            ("home", graph::Act::Home),
        ];
        let (c, k) = (self.c, self.k);
        let map = c.graph.map();
        self.s.rect(r, 0.0, k.text.faded(0.035));
        let w = (TOOL + 2.0) * ACTS.len() as f32 - 2.0;
        let tools = RectF::new(r.right() - EDGE - w, r.y + EDGE, w, TOOL);
        self.ruler(&map, tools);

        let traced = c.graph.traced();
        // La que se escribe, encima de las demás.
        let (last, rest): (Vec<_>, Vec<_>) = traced.iter().partition(|t| t.curve == c.graph.at);
        for t in rest.into_iter().chain(last) {
            let width = if t.curve == c.graph.at { 2.75 } else { 2.0 };
            let color = self.color(t.curve);
            self.s.ops.push(crate::ui::Op::Line { runs: t.runs.clone(), width, color, clip: r });
        }

        let shown = c.graph.shown.zip(c.graph.chosen());
        let shown = shown.map(|(s, curve)| (Mark { curve, kind: Some(s.kind), x: s.x, y: s.y }, 1000.0));
        let under = c.graph.under(&traced).map(|m| (m, if m.kind.is_some() { 1000.0 } else { 10.0 }));
        if let Some((mark, finer)) = under.or(shown) {
            self.mark(&map, tools, mark, finer, traced.len() > 1);
        }
        if let Some(note) = c.note {
            let size = self.shrunk(note, 12.5, 400, r.w - 4.0 * EDGE - 16.0);
            let w = self.m.text(note, &k.font(size, 400)).0 + 16.0;
            let at = RectF::new(r.x + 2.0 * EDGE, r.bottom() - 24.0 - 2.0 * EDGE, w, 24.0);
            self.tag(at, note, size, k.danger);
        }
        for (i, (name, act)) in ACTS.into_iter().enumerate() {
            let at = RectF::new(tools.x + (TOOL + 2.0) * i as f32, tools.y, TOOL, TOOL);
            self.s.rect(at, ROUND, Color { a: 215, ..k.background });
            self.cap(at, Cap::new(name, Act::Graph(act)).tone(Tone::Symbol));
        }
    }

    /// El color de una curva.
    fn color(&self, curve: usize) -> Color {
        let all = if self.k.background.is_light() { ON_LIGHT } else { ON_DARK };
        let v = all[self.c.graph.curves[curve].color % all.len()];
        Color { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 }
    }

    /// La cuadrícula, los ejes y lo que vale cada línea. Ningún número pisa a otro ni cae en `tools`.
    fn ruler(&mut self, map: &Map, tools: RectF) {
        /// Lo que hay como poco entre una línea y la siguiente.
        const APART: f32 = 30.0;
        const SIZE: f32 = 10.5;
        const HIGH: f32 = 14.0;
        const OFF: f32 = 3.0;
        let (k, r) = (self.k, map.r);
        let (across, up) = map.grid((APART, APART));
        let zero = map.place((0.0, 0.0));
        let (axis, faint) = (k.text.faded(0.35), k.text.faded(0.07));
        for l in &across {
            let x = l.at.round().clamp(r.x, r.right() - 1.0);
            self.s.rect(RectF::new(x, r.y, 1.0, r.h), 0.0, if l.n == 0 { axis } else { faint });
        }
        for l in &up {
            let y = l.at.round().clamp(r.y, r.bottom() - 1.0);
            self.s.rect(RectF::new(r.x, y, r.w, 1.0), 0.0, if l.n == 0 { axis } else { faint });
        }

        let font = k.font(SIZE, 400);
        let marks = self.c.marks();
        let name = |l: &graph::Line| {
            // Las que hacen falta para que dos líneas seguidas no digan lo mismo.
            let figures = l.n.unsigned_abs().checked_ilog10().map_or(1, |d| d as usize + 1).max(6);
            let value = Num::parse(&format!("{}e{}", l.n, l.e)).unwrap_or(Num::ZERO);
            marks.dress(&value.text(figures, Style::Auto))
        };
        let within = |v: f64, from: f32, to: f32| (v as f32).clamp(from, to.max(from));
        // Los de abajo van bajo el eje, o en el borde si el eje no se ve; los de los lados, igual.
        let below = within(zero.1 + f64::from(OFF), r.y + OFF, r.bottom() - HIGH - OFF);
        let origin = across.iter().any(|l| l.n == 0);
        let mut taken = vec![tools];
        let mut put = |v: &mut Self, at: RectF, text: String| {
            let free = r.contains(at.x - 1.0, at.y) && r.contains(at.right() + 1.0, at.bottom());
            if free && !taken.iter().any(|t| t.meets(&at)) {
                taken.push(at.inset(-OFF));
                v.s.text(at, text, &font, k.dim, Align::Center);
            }
        };
        let names: Vec<(String, f32)> = across
            .iter()
            .map(name)
            .map(|t| {
                let w = self.m.text(&t, &font).0;
                (t, w)
            })
            .collect();
        // Si no caben todos, uno de cada dos, de cada cinco...
        let widest = names.iter().map(|n| n.1).fold(0.0, f32::max) + 2.0 * OFF;
        let (gap, one) = match across[..] {
            [a, b, ..] => (b.at - a.at, b.n - a.n),
            _ => (f32::MAX, 1),
        };
        let each = [1, 2, 5, 10, 20, 50].into_iter().find(|n| gap * *n as f32 >= widest).unwrap_or(100);
        for (l, (text, w)) in across.iter().zip(names) {
            if l.n % (one * each) == 0 {
                let x = if l.n == 0 { l.at - w - OFF } else { l.at - w / 2.0 };
                put(self, RectF::new(x, below, w, HIGH), text);
            }
        }
        for l in up.iter().filter(|l| l.n != 0 || !origin) {
            let text = name(l);
            let w = self.m.text(&text, &font).0;
            let x = within(zero.0 - f64::from(w + OFF + 2.0), r.x + EDGE, r.right() - EDGE - w);
            let y = if l.n == 0 { below } else { l.at - HIGH / 2.0 };
            put(self, RectF::new(x, y, w, HIGH), text);
        }
    }

    /// Un letrero encima de la gráfica.
    fn tag(&mut self, r: RectF, text: impl Into<String>, size: f32, color: Color) {
        let k = self.k;
        self.s.rect(r, ROUND, Color { a: 255, ..k.background });
        self.s.edge(r, ROUND, 1.0, k.text.shades([0.18; 4]));
        self.text(r, text, size, 600, color, Align::Center);
    }

    /// Un punto de una curva y lo que vale, con el detalle de esas partes de un punto de la ventana.
    fn mark(&mut self, map: &Map, tools: RectF, m: Mark, finer: f64, many: bool) {
        const HIGH: f32 = 24.0;
        let (k, r) = (self.k, map.r);
        let at = map.place((m.x, m.y));
        let at = (at.0 as f32, at.1 as f32);
        if !r.contains(at.0, at.1) {
            return;
        }
        for (round, color) in [(6.5, Color { a: 255, ..k.background }), (4.5, self.color(m.curve))] {
            self.s.rect(RectF::new(at.0 - round, at.1 - round, 2.0 * round, 2.0 * round), round, color);
        }
        let mut text = self.point_at(map, m.x, m.y, finer);
        if let Some(kind) = m.kind {
            text = format!("{} {text}", self.kind(kind));
        }
        if many {
            text = format!("{} · {text}", m.curve + 1);
        }
        let size = self.shrunk(&text, 12.5, 600, r.w - 4.0 * EDGE - 16.0);
        let w = self.m.text(&text, &k.font(size, 600)).0 + 16.0;
        let x = (at.0 - w / 2.0).clamp(r.x + EDGE, r.right() - EDGE - w);
        // Encima, donde no lo tapa el puntero, si no se sale ni cae en los botones.
        let up = RectF::new(x, at.1 - 12.0 - HIGH, w, HIGH);
        let mut below = RectF { y: at.1 + 18.0, ..up };
        if below.meets(&tools) {
            below.y = tools.bottom() + EDGE;
        }
        let fits = up.y >= r.y + EDGE && !up.meets(&tools);
        self.tag(if fits { up } else { below }, text, size, k.text);
    }

    /// Un punto como se escribe: (1,25; 3,5).
    fn point_at(&self, map: &Map, x: f64, y: f64, finer: f64) -> String {
        let (per, f) = (map.per(), self.c.format());
        let apart = if f.marks.point == ',' { ';' } else { ',' };
        let (x, y) = (graph::rounded(x, per.0 / finer), graph::rounded(y, per.1 / finer));
        format!("({}{apart} {})", f.number(x), f.number(y))
    }

    fn kind(&self, kind: Kind) -> String {
        match kind {
            Kind::Zero => self.say("Corte con x", "x-intercept").into(),
            Kind::Start => self.say("Corte con y", "y-intercept").into(),
            Kind::Top => self.say("Máximo", "Maximum").into(),
            Kind::Bottom => self.say("Mínimo", "Minimum").into(),
            Kind::Cross(n) => format!("{} {}", self.say("Cruce con", "Meets"), n + 1),
        }
    }

    /// Las funciones que hay escritas, y la siguiente.
    fn curves(&mut self, r: RectF) {
        const BAR: f32 = 3.0;
        let g = &self.c.graph;
        for (i, n) in (g.first..g.curves.len()).take(g.rows).enumerate() {
            self.curve(RectF::new(r.x, r.y + CURVE * i as f32, r.w - 2.0 * BAR, CURVE - 2.0), n);
        }
        if g.curves.len() > g.rows {
            let one = (CURVE * g.rows as f32 - 2.0) / g.curves.len() as f32;
            let bar = RectF::new(r.right() - BAR, r.y + one * g.first as f32, BAR, one * g.rows as f32);
            self.s.rect(bar, BAR / 2.0, self.k.text.faded(0.3));
        }
    }

    /// Una función: su color y su número, lo escrito y lo que la quita.
    fn curve(&mut self, r: RectF, n: usize) {
        const SIZE: f32 = 16.0;
        const SIDE: f32 = 10.0;
        let (c, k) = (self.c, self.k);
        let curve = &c.graph.curves[n];
        let (here, color) = (n == c.graph.at, self.color(n));
        let (pieces, at) = curve.calc.line();
        let empty = pieces.is_empty();
        let middle = |x: f32, w: f32, h: f32| RectF::new(x, r.y + (r.h - h) / 2.0, w, h);
        if here {
            self.s.rect(r, ROUND, k.text.faded(0.08));
        }

        let button = middle(r.x + 2.0, TOOL, TOOL);
        let round = button.inset(4.5);
        let ink = match (empty, curve.on) {
            (true, _) => k.dim.faded(0.6),
            (_, true) => Color { a: 255, ..k.background },
            _ => k.dim,
        };
        if !empty {
            self.s.click(button, TOOL / 2.0, Command::Pick(self.acts.len()));
            self.acts.push(Act::Graph(graph::Act::Show(n)));
        }
        if !empty && curve.on {
            self.s.rect(round, round.w / 2.0, color);
        } else {
            self.s.edge(round, round.w / 2.0, 1.5, if empty { k.dim.faded(0.4) } else { color }.shades([1.0; 4]));
        }
        self.text(round, (n + 1).to_string(), 11.0, 600, ink, Align::Center);

        let name = RectF::new(button.right() + 4.0, r.y, 28.0, r.h);
        self.text(name, "y =", 14.0, 400, k.dim, Align::Left);
        let close = middle(r.right() - TOOL - 2.0, TOOL, TOOL);
        let line = RectF::new(name.right(), r.y, close.x - name.right(), r.h);
        if here {
            self.area(line, Act::Screen);
        } else {
            self.click(line, Act::Graph(graph::Act::Edit(n)));
        }
        let inner = RectF::new(line.x + SIDE, line.y, line.w - 2.0 * SIDE, line.h);
        if empty {
            let text = match n {
                0 => self.say("Por ejemplo, x² − 1", "For example, x² − 1"),
                _ => self.say("Otra función", "Another function"),
            };
            let size = self.shrunk(text, 14.0, 400, inner.w);
            self.text(inner, text, size, 400, k.dim.faded(0.75), Align::Left);
            if here {
                self.s.rect(middle(inner.x - 3.0, 2.0, SIZE * 1.2), 1.0, k.accent);
            }
            return;
        }
        self.cap(close, Cap::new("close", Act::Graph(graph::Act::Remove(n))).tone(Tone::Small));

        let (text, places) = curve.calc.format(c.marks(), c.spanish).line(pieces);
        let seen = self.around(&text, SIZE, inner.w, if here { places[at] } else { 0 });
        let ink = match curve.calc.formula() {
            None if !here => k.danger,
            _ if curve.on => k.text,
            _ => k.dim,
        };
        let font = k.font(SIZE, 400);
        let w = self.m.text(&text[seen.clone()], &font).0;
        let row = middle(inner.x, w, SIZE * LINE);
        self.s.text(row, &text[seen.clone()], &font, ink, Align::Left);
        for (x, there) in [(line.x, seen.start > 0), (inner.right(), seen.end < text.len())] {
            if there {
                self.text(RectF::new(x, r.y, SIDE, r.h), "…", 11.0, 400, k.dim, Align::Center);
            }
        }
        if here {
            self.carets(inner, &text, &places, at, &[(seen, row)], SIZE);
        }
    }

    /// El trozo de un texto que cabe en ese ancho, con `keep` más o menos en medio.
    fn around(&mut self, text: &str, size: f32, w: f32, keep: usize) -> Range<usize> {
        let ems = self.ems(text);
        let most = w * 0.97 / size;
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        let at = ends.partition_point(|i| *i < keep).min(ems.len());
        let (mut from, mut to, mut wide) = (at, at, 0.0);
        // Primero hacia atrás, hasta la mitad; luego hacia delante, y lo que sobre, otra vez hacia atrás.
        for (back, most) in [(true, most / 2.0), (false, most), (true, most)] {
            loop {
                let next = if back { from.checked_sub(1) } else { Some(to).filter(|i| *i < ems.len()) };
                let Some(i) = next.filter(|i| wide + ems[*i] <= most) else { break };
                wide += ems[i];
                if back { from = i } else { to = i + 1 }
            }
        }
        ends[from]..ends[to]
    }

    /// Lo que tiene de particular la función elegida, en lo que se ve de ella.
    fn points(&mut self, r: RectF, by: f32) {
        let (c, k) = (self.c, self.k);
        let map = c.graph.map();
        let close = RectF::new(r.right() - 36.0, r.y + 2.0, 34.0, 32.0);
        self.cap(close, Cap::new("close", Act::Open(false)).tone(Tone::Symbol));
        let mut title = self.say("Puntos notables", "Key points").to_string();
        if let Some(n) = c.graph.chosen().filter(|_| c.graph.drawn().len() > 1) {
            title = format!("{title} {} {}", self.say("de", "of"), n + 1);
        }
        let at = RectF::new(r.x + 8.0, r.y + 2.0, close.x - r.x - 8.0, 32.0);
        self.text(at, title, 13.0, 600, k.text, Align::Left);

        let clip = RectF::new(r.x, r.y + TABS, r.w - 10.0, r.h - TABS);
        let spots = c.graph.spots();
        if spots.is_empty() {
            let text = self.say("No hay nada que señalar en lo que se ve", "There's nothing to point out in this view");
            let at = RectF { h: clip.h.min(60.0), ..clip };
            let size = self.shrunk(text, 13.0, 400, at.w);
            return self.text(at, text, size, 400, k.dim, Align::Center);
        }
        self.s.list(Scroll { clip, by, long: POINT * spots.len() as f32 });
        for (n, Spot { kind, x, y }) in spots.into_iter().enumerate() {
            let at = RectF::new(clip.x, clip.y + POINT * n as f32, clip.w, POINT - SLIT);
            self.click(at, Act::Graph(graph::Act::Point(n)));
            let (name, value) = (self.kind(kind), self.point_at(&map, x, y, 1000.0));
            let mut line = RectF::new(at.x + 8.0, at.y, at.w - 16.0, at.h);
            let w = self.m.text(&name, &k.font(13.0, 400)).0;
            self.text(RectF { w, ..line }, name, 13.0, 400, k.dim, Align::Left);
            line = RectF::new(line.x + w + 8.0, line.y, line.w - w - 8.0, line.h);
            let size = self.shrunk(&value, 14.0, 600, line.w).max(10.0);
            self.text(line, value, size, 600, k.text, Align::Right);
        }
        self.s.end_list(k.text.faded(0.3));
    }

    /// Los botones de la memoria.
    fn memory(&mut self, r: RectF) {
        let none = self.c.calc().memory.is_empty();
        let bare = |text: &str, act| Cap::new(text, act).tone(Tone::Bare);
        let row = vec![
            bare("MC", Act::Wipe(Tab::Memory)).off(none),
            bare("MR", Act::Stored(Stored::Recall, 0)).off(none),
            bare("M+", Act::Stored(Stored::Add, 0)),
            bare("M−", Act::Stored(Stored::Sub, 0)),
            bare("MS", Act::Store),
            self.remembered(),
        ];
        self.row(RectF { h: r.h - SLIT, ..r }, row);
    }

    /// El que enseña todo lo que hay en la memoria.
    fn remembered(&self) -> Cap {
        let c = self.c;
        let on = c.open && c.tab == Tab::Memory;
        let act = if on { Act::Open(false) } else { Act::Tab(Tab::Memory) };
        Cap::new("M", act).tone(Tone::Bare).more().on(on).off(c.calc().memory.is_empty() && !on)
    }

    fn tools(&mut self, r: RectF, bits: Bits) {
        let c = self.c;
        let (name, next) = match bits.width {
            64 => ("QWORD", 32),
            32 => ("DWORD", 16),
            16 => ("WORD", 8),
            _ => ("BYTE", 64),
        };
        let bare = |text: &str, act| Cap::new(text, act).tone(Tone::Bare);
        let row = vec![
            bare(self.say("Teclas", "Keys"), Act::Bits(false)).on(!c.bits),
            bare("Bits", Act::Bits(true)).on(c.bits),
            bare(name, Act::Width(next)),
            bare("MR", Act::Stored(Stored::Recall, 0)).off(c.calc().memory.is_empty()),
            bare("MS", Act::Store),
            self.remembered(),
        ];
        self.row(RectF { h: r.h - SLIT, ..r }, row);
    }

    /// El número en las cuatro bases, y con cuál se escribe.
    fn bases(&mut self, r: &mut RectF, bits: Bits) {
        const NAME: f32 = 52.0;
        const SMALL: f32 = 11.5;
        let (c, k) = (self.c, self.k);
        let high = (r.h * 0.06).clamp(22.0, 30.0).round();
        let shown = if c.calc().line().0.is_empty() { Some(Num::ZERO) } else { c.calc().value() };
        for base in Base::ALL {
            let to = Bits { base, ..bits };
            let text = shown.map(|v| to.text(to.wrap(v.whole().unwrap_or(0)), c.marks().group)).unwrap_or_default();
            let w = r.w - NAME - 8.0;
            // Con 64 bits hacen falta dos renglones, y el sitio se guarda aunque sobre: que lo de debajo
            // no suba y baje según lo que se escriba.
            let long = || self.m.text(&["1111"; 16].join(" "), &k.font(SMALL, 600)).0;
            let two = base == Base::Bin && bits.width == 64 && long() > w;
            let row = cut(r, if two { high + 14.0 } else { high });
            let on = bits.base == base;
            self.click(row, Act::Base(base));
            if on {
                self.s.rect(RectF::new(row.x, row.y + 4.0, 3.0, row.h - 8.0), 1.5, k.accent);
            }
            let (weight, color) = if on { (600, k.text) } else { (400, k.dim) };
            let name = ["HEX", "DEC", "OCT", "BIN"][Base::ALL.iter().position(|b| *b == base).unwrap_or(0)];
            self.text(RectF::new(row.x + 12.0, row.y, NAME - 12.0, row.h), name, 12.0, weight, color, Align::Left);
            let at = RectF::new(row.x + NAME, row.y, w, row.h);
            // Los 32 de abajo, con sus huecos.
            let half = text.len().checked_sub(39).filter(|n| two && *n > 0);
            if let Some(half) = half {
                let (up, down) = (text[..half].trim_end(), &text[half..]);
                let line = |i: f32| RectF::new(at.x, row.y + 4.0 + i * (row.h - 8.0) / 2.0, w, (row.h - 8.0) / 2.0);
                self.text(line(0.0), up, SMALL, weight, k.text, Align::Left);
                self.text(line(1.0), down, SMALL, weight, k.text, Align::Left);
            } else {
                let size = self.shrunk(&text, if base == Base::Bin { SMALL } else { 13.0 }, weight, w);
                self.text(at, text, size, weight, k.text, Align::Left);
            }
        }
        cut(r, 3.0);
    }

    /// Los bits, uno a uno, del más alto al más bajo.
    fn bits(&mut self, r: RectF, bits: Bits) {
        const APART: f32 = 6.0;
        const MARK: f32 = 16.0;
        let k = self.k;
        let n = self.c.calc().shown().and_then(Num::whole).map_or(0, |n| bits.raw(bits.wrap(n)));
        let (w, h) = ((r.w - 3.0 * APART) / 16.0, (r.h / 4.0).min(64.0));
        for bit in (0..64).rev() {
            let i = 63 - bit;
            let (row, column) = (i / 16, i % 16);
            let x = r.x + w * column as f32 + APART * (column / 4) as f32;
            let at = RectF::new(x, r.y + h * row as f32, w, h - MARK);
            let (on, real) = (n >> bit & 1 == 1, bit < bits.width);
            if real {
                self.click(at, Act::Bit(bit));
            }
            let color = match (real, on) {
                (false, _) => k.dim.faded(0.4),
                (_, true) => k.ink(),
                _ => k.text,
            };
            let text = if on { "1" } else { "0" };
            self.text(at, text, 15.0, if on { 700 } else { 400 }, color, Align::Center);
            if bit % 4 == 0 {
                let mark = RectF::new(x, at.bottom(), w, MARK - 4.0);
                self.text(mark, bit.to_string(), 10.0, 400, k.dim, Align::Center);
            }
        }
    }

    /// Un conversor: lo que se escribe, lo que vale en la otra medida y las teclas.
    fn units(&mut self, mut r: RectF, over: Option<f32>) {
        let c = self.c;
        let Some((family, (from, to))) = c.family() else { return };
        let high = (r.h * 0.2).clamp(84.0, 140.0).round();
        for (n, up) in [(from, true), (to, false)] {
            let mut block = cut(&mut r, high);
            let foot = RectF::new(block.x, block.bottom() - 34.0, block.w, 30.0);
            block.h -= 34.0;
            if up {
                self.screen(block);
            } else {
                self.click(block, Act::Swap);
                let at = RectF::new(block.x + 10.0, block.y, block.w - 20.0, block.h);
                self.whole(at, c.converted().as_deref().unwrap_or("–"), LETTERS[0], 600, self.k.text);
            }
            let unit = &family.units[n];
            let name = c.say(unit.name);
            let size = self.shrunk(name, 14.0, 400, foot.w - 40.0 - 30.0 - 60.0);
            let w = self.m.text(name, &self.k.font(size, 400)).0 + 14.0 + 20.0;
            let button = Cap::new(name, Act::Choose(up)).more().on(c.open && c.from == up);
            self.cap(RectF::new(foot.x, foot.y, w, foot.h), button);
            if up {
                let swap = Cap::new("swap", Act::Swap).tone(Tone::Symbol);
                self.cap(RectF::new(foot.right() - 40.0, foot.y, 40.0, foot.h), swap);
            }
        }
        if let Some(by) = over {
            return self.list(r, by, true);
        }
        let rows = vec![
            vec![Cap::key("(", Key::Open), Cap::key(")", Key::Close), Cap::key("C", Key::Clear), self.back()],
            self.three(None, 7, Op::Div),
            self.three(None, 4, Op::Mul),
            self.three(None, 1, Op::Sub),
            vec![self.turn(), self.figure(0), self.point(), Self::sign(Op::Add)],
        ];
        self.grid(r, rows);
    }

    /// El historial, la memoria o las medidas. Con `over` está en el sitio de las teclas, y se puede quitar.
    fn list(&mut self, r: RectF, by: f32, over: bool) {
        let (c, k) = (self.c, self.k);
        let mut icons = r.right();
        let mut icon = |v: &mut Self, name: &str, act| {
            icons -= 36.0;
            v.cap(RectF::new(icons, r.y + 2.0, 34.0, 32.0), Cap::new(name, act).tone(Tone::Symbol));
        };
        if over {
            icon(self, "close", Act::Open(false));
        }
        let family = c.family();
        let (many, high) = match (family, c.tab) {
            (Some((f, _)), _) => (f.units.len(), UNIT),
            (_, Tab::History) => (c.calc().history.len(), ENTRY),
            (_, Tab::Memory) => (c.calc().memory.len(), STORED),
        };
        if family.is_some() {
            let text = match (c.open, c.from) {
                (true, true) => self.say("Pasar de", "Convert from"),
                (true, false) => self.say("Pasar a", "Convert to"),
                _ => self.say("Lo mismo en cada medida", "The same in every unit"),
            };
            let at = RectF::new(r.x + 8.0, r.y + 2.0, icons - r.x - 8.0, 32.0);
            self.text(at, text, 13.0, 600, k.text, Align::Left);
        } else {
            if many > 0 {
                icon(self, "delete", Act::Wipe(c.tab));
            }
            let tabs = [(Tab::History, "Historial", "History"), (Tab::Memory, "Memoria", "Memory")];
            for (i, (tab, es, en)) in tabs.into_iter().enumerate() {
                let w = ((r.right() - 72.0 - r.x) / 2.0).min(110.0);
                let at = RectF::new(r.x + w * i as f32, r.y + 2.0, w - SLIT, 32.0);
                self.cap(at, Cap::new(self.say(es, en), Act::Tab(tab)).tone(Tone::Bare).on(tab == c.tab));
            }
        }
        let clip = RectF::new(r.x, r.y + TABS, r.w - 10.0, r.h - TABS);
        if many == 0 {
            let text = if c.tab == Tab::History {
                self.say("Aquí saldrá lo que calcules", "What you calculate will show up here")
            } else {
                self.say("No hay nada en la memoria", "There's nothing in memory")
            };
            let at = RectF { h: clip.h.min(60.0), ..clip };
            let size = self.shrunk(text, 13.0, 400, at.w);
            return self.text(at, text, size, 400, k.dim, Align::Center);
        }
        self.s.list(Scroll { clip, by, long: high * many as f32 });
        // Las que se ven y las de alrededor, que asoman al moverse la lista antes de volver a dibujar.
        let row = |y: f32| (y / high).floor().max(0.0) as usize;
        for n in row(by - clip.h / 2.0).min(many)..(row(by + clip.h * 1.5) + 1).min(many) {
            let at = RectF::new(clip.x, clip.y + high * n as f32, clip.w, high - 4.0);
            match (family, c.tab) {
                (Some(_), _) => self.measure(at, n),
                (_, Tab::History) => self.entry(at, n),
                (_, Tab::Memory) => self.kept(at, n),
            }
        }
        self.s.end_list(k.text.faded(0.3));
    }

    /// Una operación del historial.
    fn entry(&mut self, r: RectF, n: usize) {
        let Some(e) = self.c.calc().history.get(n) else { return };
        let f = Format { bits: e.bits, ..self.c.format() };
        self.click(r, Act::Recall(n));
        let line = |y: f32, h: f32| RectF::new(r.x + 8.0, r.y + y, r.w - 16.0, h);
        let text = self.tail(&f.line(&e.pieces).0, 12.5, r.w - 16.0);
        self.text(line(5.0, 18.0), text, 12.5, 400, self.k.dim, Align::Right);
        let value = f.number(e.value);
        let size = self.shrunk(&value, 18.0, 600, r.w - 16.0).max(11.0);
        self.text(line(24.0, 26.0), value, size, 600, self.k.text, Align::Right);
    }

    /// Un número de la memoria.
    fn kept(&mut self, mut r: RectF, n: usize) {
        let Some(v) = self.c.calc().memory.get(n) else { return };
        let value = self.c.format().number(*v);
        let top = cut(&mut r, 34.0);
        self.click(top, Act::Stored(Stored::Recall, n));
        let size = self.shrunk(&value, 18.0, 600, top.w - 16.0).max(11.0);
        let at = RectF::new(top.x + 8.0, top.y, top.w - 16.0, top.h);
        self.text(at, value, size, 600, self.k.text, Align::Right);
        for (i, (name, what)) in
            [("MC", Stored::Clear), ("M+", Stored::Add), ("M−", Stored::Sub)].into_iter().enumerate()
        {
            let at = RectF::new(r.right() - 44.0 * (3 - i) as f32, r.y, 42.0, r.h - 4.0);
            self.cap(at, Cap::new(name, Act::Stored(what, n)));
        }
    }

    /// Una medida, y lo que vale en ella.
    fn measure(&mut self, r: RectF, n: usize) {
        let (c, k) = (self.c, self.k);
        let Some((family, (from, to))) = c.family() else { return };
        let unit = &family.units[n];
        self.click(r, Act::Unit(n));
        if n == if c.from { from } else { to } {
            self.s.rect(r, ROUND, k.accent.faded(0.2));
        }
        const SHORT: f32 = 70.0;
        let line = |y: f32, h: f32| RectF::new(r.x + 10.0, r.y + y, r.w - 20.0 - SHORT, h);
        let name = c.say(unit.name);
        let size = self.shrunk(name, 13.5, 400, r.w - 20.0 - SHORT).max(11.0);
        self.text(line(3.0, 20.0), name, size, 400, k.text, Align::Left);
        let value = c.converted_to(n).unwrap_or_else(|| "–".into());
        self.text(line(23.0, 18.0), value, 12.5, 600, k.dim, Align::Left);
        let short = RectF::new(r.right() - SHORT - 8.0, r.y, SHORT, r.h);
        let size = self.shrunk(c.say(unit.short), 12.5, 400, SHORT);
        self.text(short, c.say(unit.short), size, 400, k.dim, Align::Right);
    }

    fn dates(&mut self, mut r: RectF) {
        let (c, k) = (self.c, self.k);
        let d = &c.dates;
        let high = (r.h * 0.16).clamp(64.0, 120.0).round();
        let mut screen = cut(&mut r, high);
        self.area(screen, Act::Screen);
        let (text, more) = d.answer(c.marks(), c.spanish);
        let foot = RectF::new(screen.x + 10.0, screen.bottom() - 24.0, screen.w - 20.0, 18.0);
        let below = c.note.map(|n| (n.to_string(), k.danger)).or((!more.is_empty()).then_some((more, k.dim)));
        screen = RectF::new(screen.x + 10.0, screen.y, screen.w - 20.0, screen.h - 6.0);
        if let Some((text, color)) = below {
            screen.h -= 18.0;
            self.text(foot, text, 13.0, 400, color, Align::Right);
        }
        self.whole(screen, &text, 25.0, 600, k.text);

        let tabs = cut(&mut r, 40.0);
        let w = (tabs.w * 0.44).round();
        let between = Cap::new(self.say("Entre dos fechas", "Between dates"), Act::Dates(almanac::Act::Between));
        self.cap(RectF::new(tabs.x, tabs.y, w - SLIT, 32.0), between.on(!d.adding));
        let caps = [(false, "Sumar", "Add"), (true, "Restar", "Subtract")];
        let caps = caps.map(|(minus, es, en)| {
            Cap::new(self.say(es, en), Act::Dates(almanac::Act::Adding { minus })).on(d.adding && d.minus == minus)
        });
        self.row(RectF::new(tabs.x + w, tabs.y, tabs.w - w, 32.0), caps.into());

        let row = cut(&mut r, 56.0);
        let row = RectF { h: 50.0, ..row };
        if d.adding {
            self.field(row, Field::From, d.from, self.say("Desde", "From"));
            let row = cut(&mut r, 60.0);
            let names = [
                (Field::Years, self.say("Años", "Years")),
                (Field::Months, self.say("Meses", "Months")),
                (Field::Days, self.say("Días", "Days")),
            ];
            for (i, (field, name)) in names.into_iter().enumerate() {
                self.count(part(RectF { h: 54.0, ..row }, 3, i), field, name, d.count[i]);
            }
        } else {
            self.field(part(row, 2, 0), Field::From, d.from, self.say("Desde", "From"));
            self.field(part(row, 2, 1), Field::To, d.to, self.say("Hasta", "To"));
        }
        self.calendar(r);
    }

    /// El hueco de algo que se puede escribir, con un trozo suyo que lo elige. Dice si es lo que se está
    /// escribiendo.
    fn well(&mut self, r: RectF, middle: RectF, field: Field) -> bool {
        let k = self.k;
        let on = self.c.dates.field == field;
        self.s.rect(r, ROUND, k.text.faded(0.055));
        self.click(middle, Act::Dates(almanac::Act::Field(field)));
        if on {
            self.s.edge(r, ROUND, 1.5, k.accent.shades([1.0; 4]));
        }
        on
    }

    /// Lo escrito en un campo, con su cursor si se está en ello.
    fn written(&mut self, r: RectF, text: String, align: Align, on: bool) {
        let w = self.m.text(&text, &self.k.font(16.0, 600)).0;
        let x = if align == Align::Center { r.x + (r.w - w) / 2.0 } else { r.x };
        self.text(RectF::new(x, r.y, w, r.h), text, 16.0, 600, self.k.text, Align::Left);
        if on && !self.c.dates.typing.is_empty() {
            self.s.rect(RectF::new(x + w, r.y + 3.0, 2.0, r.h - 6.0), 1.0, self.k.accent);
        }
    }

    fn field(&mut self, r: RectF, field: Field, date: Date, name: &str) {
        let (c, k) = (self.c, self.k);
        let on = self.well(r, r, field);
        let long = date.text(c.spanish);
        let day = long.split(',').next().unwrap_or_default();
        let label = RectF::new(r.x + 12.0, r.y + 6.0, r.w - 24.0, 16.0);
        self.text(label, format!("{name} · {day}"), 11.5, 400, k.dim, Align::Left);
        let typing = &c.dates.typing;
        let text = if on && !typing.is_empty() { typing.clone() } else { c.dates.short(date) };
        self.written(RectF::new(r.x + 12.0, r.y + 22.0, r.w - 24.0, 24.0), text, Align::Left, on);
    }

    /// Los años, los meses o los días, con lo que los sube y los baja.
    fn count(&mut self, r: RectF, field: Field, name: &str, n: u32) {
        const SIDE: f32 = 30.0;
        let middle = RectF::new(r.x + SIDE, r.y, r.w - 2.0 * SIDE, r.h);
        let on = self.well(r, middle, field);
        self.text(RectF::new(middle.x, r.y + 5.0, middle.w, 16.0), name, 11.5, 400, self.k.dim, Align::Center);
        self.written(RectF::new(middle.x, r.y + 23.0, middle.w, 24.0), n.to_string(), Align::Center, on);
        for (x, name, by) in [(r.x, "minus", -1), (middle.right(), "add", 1)] {
            let at = RectF::new(x, r.y, SIDE, r.h);
            self.cap(at, Cap::new(name, Act::Dates(almanac::Act::Step(field, by))).tone(Tone::Symbol));
        }
    }

    /// El mes que se ve, de lunes a domingo.
    fn calendar(&mut self, mut r: RectF) {
        let (c, k) = (self.c, self.k);
        let d = &c.dates;
        let head = cut(&mut r, 32.0);
        let turns = [(0.0, "«", -12), (30.0, "‹", -1), (head.w - 60.0, "›", 1), (head.w - 30.0, "»", 12)];
        for (x, text, by) in turns {
            let at = RectF::new(head.x + x, head.y + 1.0, 30.0 - SLIT, 28.0);
            self.cap(at, Cap::new(text, Act::Dates(almanac::Act::Turn(by))).tone(Tone::Bare));
        }
        let title = RectF::new(head.x + 62.0, head.y, head.w - 124.0, 30.0);
        self.text(title, d.month.month_text(c.spanish), 14.0, 600, k.text, Align::Center);
        let names = if c.spanish { "LMXJVSD" } else { "MTWTFSS" };
        let week = cut(&mut r, 18.0);
        let column = |i: u32| (r.x + r.w * i as f32 / 7.0).round();
        for (i, name) in names.chars().enumerate() {
            let i = i as u32;
            let at = RectF::new(column(i), week.y, column(i + 1) - column(i), week.h);
            self.text(at, name.to_string(), 11.0, 600, k.dim, Align::Center);
        }
        let high = (r.h / 6.0).min(46.0).floor();
        let other = if d.adding { d.sum() } else { Some(d.to) };
        let (first, last) = other.map_or((d.from, d.from), |o| (d.from.min(o), d.from.max(o)));
        let before = (d.month.weekday() + 6) % 7;
        for day in 1..=days_in(d.month.year, d.month.month) {
            let i = before + day - 1;
            let date = Date { day, ..d.month };
            let left = column(i % 7);
            let cell = RectF::new(left, r.y + high * (i / 7) as f32, column(i % 7 + 1) - left, high);
            let round = (cell.w.min(cell.h) - 2.0).min(36.0);
            let spot = RectF::new(cell.x + (cell.w - round) / 2.0, cell.y + (cell.h - round) / 2.0, round, round);
            let end = date == d.from || Some(date) == other;
            // Lo que va de una a otra, de lado a lado y acabando en cada una.
            if first < last && (first..=last).contains(&date) {
                let (left, right) = (if date == first { spot.x + round / 2.0 } else { cell.x }, cell.right());
                let right = if date == last { spot.x + round / 2.0 } else { right };
                self.s.rect(RectF::new(left, spot.y, right - left, round), 0.0, k.accent.faded(0.16));
            }
            if end {
                self.s.rect(spot, round / 2.0, Color { a: 255, ..k.accent });
            } else if date == d.today {
                self.s.edge(spot, round / 2.0, 1.5, k.accent.shades([1.0; 4]));
            }
            self.s.click(cell, ROUND, Command::Pick(self.acts.len()));
            self.acts.push(Act::Dates(almanac::Act::Day(date)));
            let color = if end { Color { a: 255, ..k.background } } else { k.text };
            let weight = if end || date == d.today { 600 } else { 400 };
            self.text(cell, day.to_string(), 13.0, weight, color, Align::Center);
        }
    }
}

/// Parte un texto en renglones de `most` por cada punto de la letra, en los sitios de `breaks` mientras
/// se pueda. Dice también si ha tenido que partir por otro sitio.
fn wrap(text: &str, ems: &[f32], breaks: &[usize], most: f32) -> (Vec<Range<usize>>, bool) {
    let (mut rows, mut broken) = (vec![], false);
    let (mut start, mut wide) = (0, 0.0);
    let mut stop: Option<(usize, f32)> = None;
    for ((i, _), em) in text.char_indices().zip(ems) {
        if i > start && breaks.binary_search(&i).is_ok() {
            stop = Some((i, wide));
        }
        while wide + em > most && i > start {
            let (cut, before) = stop.take().unwrap_or_else(|| {
                broken = true;
                (i, wide)
            });
            rows.push(start..cut);
            (start, wide) = (cut, wide - before);
        }
        wide += em;
    }
    rows.push(start..text.len());
    (rows, broken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::almanac::{Dates, Order};
    use crate::calc::{Marks, Op as Sign};
    use crate::calculator::{Shift, What};
    use crate::graph;
    use crate::panels::tests::{Mono, inside, look};
    use crate::ui::{Flow, Hit, Op};
    use crate::units::FAMILIES;

    const ES: Marks = Marks { point: ',', group: Some('.') };
    /// La más pequeña que puede ser, la de serie, estrechas y altas, y a los dos lados de donde cabe
    /// la lista.
    const ROOMS: [(f32, f32); 7] =
        [MIN, SIZE, (330.0, 1000.0), (619.0, 500.0), (620.0, 500.0), (900.0, 640.0), (1900.0, 1000.0)];

    fn day(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn new(page: Page) -> Calculator {
        let mut c = Calculator::new(true, ES, Dates::new(day(2026, 12, 27), Order::DayMonthYear));
        c.act(Act::Page(page));
        c
    }

    fn typed(c: &mut Calculator, text: &str) {
        for ch in text.chars() {
            assert!(c.typed(ch), "«{ch}» de «{text}»");
        }
    }

    fn drawn(c: &Calculator, room: (f32, f32)) -> (Scene, Vec<Act>) {
        draw(&mut c.clone(), room, 0.0, &look(), &Mono)
    }

    /// Todos los textos y dónde cae su tinta, sin contar los de la lista ni los que quedan tapados.
    fn inks(s: &Scene) -> Vec<(String, RectF)> {
        let mut out: Vec<(String, RectF)> = vec![];
        let mut listed = false;
        for o in &s.ops {
            match o {
                Op::Scroll(l) => listed = l.is_some(),
                // Un rectángulo opaco, si no es el cursor.
                Op::Rect { rect, color, .. } if color.a == 255 && rect.w > 2.0 => out.retain(|(_, r)| !r.meets(rect)),
                Op::Text { rect, text, font, flow, .. } if !listed => {
                    let w = Mono.text(text, font).0;
                    let x = match flow {
                        Flow::Line(Align::Center) => rect.x + (rect.w - w) / 2.0,
                        Flow::Line(Align::Right) => rect.right() - w,
                        _ => rect.x,
                    };
                    out.push((text.clone(), RectF::new(x, rect.y + (rect.h - font.size) / 2.0, w, font.size)));
                }
                _ => {}
            }
        }
        out
    }

    /// Lo que se puede pulsar que se enciende, y qué hace.
    fn buttons<'a>(s: &'a Scene, acts: &'a [Act]) -> impl Iterator<Item = (&'a Hit, Act)> {
        s.hits.iter().filter(|h| h.glows).filter_map(|h| {
            let Command::Pick(n) = h.command else { return None };
            Some((h, acts[n]))
        })
    }

    /// Los botones que llevan ese texto, en orden.
    fn labelled(c: &Calculator, room: (f32, f32), label: &str) -> Vec<Act> {
        let (s, acts) = drawn(c, room);
        let all = inks(&s);
        let has = |h: &Hit| {
            let within = |r: &RectF| h.rect.contains(r.x + r.w / 2.0, r.y + r.h / 2.0);
            all.iter().any(|(text, r)| text == label && within(r))
        };
        buttons(&s, &acts).filter(|(h, _)| has(h)).map(|(_, a)| a).collect()
    }

    /// Pulsa los botones que llevan esos textos.
    fn press(c: &mut Calculator, labels: &str) {
        for label in labels.split(' ') {
            let found = labelled(c, MIN, label);
            assert_eq!(found.len(), 1, "«{label}» en {:?}: {found:?}", c.page);
            c.act(found[0]);
        }
    }

    /// El puntero de [`graphs`] está en partes de la gráfica: lo pone en su sitio.
    fn point(c: &mut Calculator, room: (f32, f32)) {
        if let Some((x, y)) = c.graph.pointer {
            draw(c, room, 0.0, &look(), &Mono);
            let r = c.graph.plane;
            c.graph.pointer = Some((r.x + r.w * x, r.y + r.h * y));
        }
    }

    /// Los textos que se ven.
    fn shown(c: &Calculator, room: (f32, f32)) -> Vec<String> {
        inks(&drawn(c, room).0).into_iter().map(|(t, _)| t).collect()
    }

    fn value(c: &Calculator) -> String {
        c.calc().value().map(|v| c.format().number(v)).unwrap_or_default()
    }

    /// La página de gráficas con estas funciones, y escribiendo en la siguiente.
    fn graphing(texts: &[&str]) -> Calculator {
        let mut c = new(Page::Graph);
        for text in texts {
            typed(&mut c, text);
            typed(&mut c, "=");
        }
        c
    }

    /// La página de gráficas como puede estar.
    fn graphs() -> Vec<(&'static str, Calculator)> {
        let mut out = vec![("una", graphing(&["x^2-1"]))];
        let mut all = graphing(&["x^2", "sen(x)*10", "x", "-x/2", "1/x", "sqrt(x)", "e^x", "tan(x)"]);
        assert_eq!(all.graph.curves.len(), graph::MOST);
        out.push(("todas", all.clone()));
        all.act(Act::Open(true));
        out.push(("todas, con los puntos", all.clone()));
        for n in [0, 3, 7] {
            all.act(Act::Graph(graph::Act::Edit(n)));
            all.act(Act::Graph(graph::Act::Show(n)));
            out.push(("todas, y alguna sin dibujar", all.clone()));
        }
        // El puntero por toda la gráfica, también en los bordes y debajo de los botones.
        for (x, y) in [(0.5, 0.5), (0.02, 0.98), (0.98, 0.02), (0.9, 0.12), (0.6, 0.2), (0.99, 0.99), (0.01, 0.01)] {
            let mut c = graphing(&["x^2-1", "sen(x)*10", "x/123456"]);
            c.graph.pointer = Some((x, y));
            out.push(("el puntero", c));
        }
        // Muy cerca y muy lejos, y lejos del centro.
        for (x, y, wide, tall) in [
            (0.0, 0.0, 1e-8, 1.0),
            (0.0, 0.0, 1e11, 1.0),
            (123456.789, -98765.4321, 1e-3, 1.0),
            (-7654321.0, 7654321.0, 50.0, 1.0),
            (3.0, 1e6, 10.0, 1e5),
            (12.0, 0.0, 10.0, 1.0),
            (0.0, -30.0, 10.0, 3.0),
        ] {
            let mut c = graphing(&["x^2-1", "x"]);
            c.graph.view = graph::View { x, y, wide, tall };
            out.push(("otro sitio", c));
        }
        let mut c = graphing(&["sen(x)"]);
        c.act(Act::Angle(Angle::Degrees));
        c.graph.view = graph::View { x: 0.0, y: 0.0, wide: 400.0, tall: 0.01 };
        c.act(Act::Open(true));
        out.push(("en grados, con los puntos", c));
        let mut c = graphing(&["x", "cos"]);
        out.push(("una que no se entiende", c.clone()));
        c.act(Act::Open(true));
        c.act(Act::Second);
        out.push(("con lo de la tecla 2ª", c));
        out
    }

    /// La calculadora como puede estar en cada página.
    fn states() -> Vec<(&'static str, Calculator)> {
        let mut out = vec![];
        for page in Page::all() {
            let c = new(page);
            out.push(("recién abierta", c.clone()));
            for (name, tab) in [("historial vacío", Tab::History), ("memoria vacía", Tab::Memory)] {
                let mut c = c.clone();
                c.act(Act::Tab(tab));
                out.push((name, c));
            }
            if page == Page::Dates {
                let mut long = c.clone();
                long.paste("1/1/0001");
                long.act(Act::Dates(almanac::Act::Field(Field::To)));
                long.paste("30/11/9999");
                out.push(("de punta a punta", long));
                for month in 1..=12 {
                    let mut c = c.clone();
                    c.act(Act::Dates(almanac::Act::Day(day(2026, month, 28))));
                    out.push(("otro mes", c.clone()));
                    c.act(Act::Dates(almanac::Act::Adding { minus: false }));
                    c.act(Act::Dates(almanac::Act::Field(Field::Years)));
                    typed(&mut c, "999");
                    out.push(("sumando", c));
                }
                let mut half = c.clone();
                typed(&mut half, "27/1");
                out.push(("a medio escribir", half));
                continue;
            }
            let whole = page == Page::Programmer;
            for text in ["7", "12+34*5", "12+34*5=", "1/0", "1/0="] {
                let mut c = c.clone();
                typed(&mut c, text);
                out.push((text, c));
            }
            let mut long = c.clone();
            let line = if whole { "1234567890123456789+" } else { "1234567,1234567*(9+1)+" };
            while long.calc().line().0.len() < 390 {
                typed(&mut long, line);
            }
            out.push(("muy larga", long.clone()));
            long.act(Act::Key(Key::Home));
            out.push(("muy larga, por el principio", long.clone()));
            long.act(Act::Key(Key::Equals));
            for _ in 0..30 {
                long.act(Act::Key(Key::Equals));
                long.act(Act::Store);
            }
            out.push(("muy larga, resuelta", long.clone()));
            for tab in [Tab::History, Tab::Memory] {
                long.act(Act::Tab(tab));
                out.push(("lista llena", long.clone()));
            }
            let mut wrong = c.clone();
            wrong.paste("esto no es una operación");
            out.push(("mal pegada", wrong));
            for from in [true, false] {
                let mut c = c.clone();
                if let Page::Units(_) = page {
                    c.act(Act::Choose(from));
                }
                out.push(("eligiendo la medida", c));
            }
            if page == Page::Graph {
                out.extend(graphs());
            }
            if page == Page::Scientific {
                let mut c = c.clone();
                typed(&mut c, "-1/3=");
                for act in [Act::Second, Act::Style, Act::Angle(Angle::Gradians)] {
                    c.act(act);
                    out.push(("científica", c.clone()));
                }
            }
            if whole {
                for base in Base::ALL {
                    for width in [64, 32, 16, 8] {
                        let mut c = c.clone();
                        c.act(Act::Base(base));
                        c.act(Act::Width(width));
                        typed(&mut c, "0-1=");
                        c.act(Act::Store);
                        out.push(("todo unos", c.clone()));
                        c.act(Act::Bits(true));
                        out.push(("los bits", c));
                    }
                }
            }
        }
        out
    }

    /// Sin él, lo que no tapa ningún botón se ve negro; y con un tema claro no se lee nada.
    #[test]
    fn todo_va_sobre_el_fondo_del_tema() {
        for (what, c) in states() {
            for room in ROOMS {
                let (s, _) = drawn(&c, room);
                let whole = RectF::new(0.0, 0.0, room.0, room.1);
                let is_back = matches!(&s.ops[0], Op::Rect { rect, radius: 0.0, color } if *rect == whole && *color == look().background);
                assert!(is_back, "{:?}, {what}, {room:?}: {:?}", c.page, s.ops[0]);
            }
        }
    }

    #[test]
    fn nada_se_sale_ni_se_pisa() {
        for (name, c) in states() {
            for room in ROOMS {
                for spanish in [true, false] {
                    let mut c = c.clone();
                    c.spanish = spanish;
                    let at = format!("{name}, {:?}, {room:?}, {spanish}", c.page);
                    point(&mut c, room);
                    let (s, acts) = drawn(&c, room);
                    inside(room, &s);
                    let all = inks(&s);
                    for (i, (text, r)) in all.iter().enumerate() {
                        assert!(r.x >= -0.1 && r.right() <= room.0 + 0.1, "«{text}» se sale: {at}");
                        for (other, o) in &all[..i] {
                            assert!(r.w == 0.0 || o.w == 0.0 || !r.meets(o), "«{text}» pisa «{other}»: {at}");
                        }
                    }
                    for o in &s.ops {
                        if let Op::Text { rect, text, font, .. } = o {
                            assert!(rect.h + 0.1 >= font.size, "«{text}» no cabe de alto: {at}");
                        }
                    }
                    let glowing: Vec<(RectF, Act)> =
                        buttons(&s, &acts).filter_map(|(h, a)| Some((h.seen()?, a))).collect();
                    for (i, (r, a)) in glowing.iter().enumerate() {
                        assert!(r.w >= 14.0 && r.h > 0.0, "{a:?} es muy pequeño: {at}");
                        for (o, b) in &glowing[..i] {
                            assert!(!r.meets(o), "{a:?} pisa {b:?}: {at}");
                        }
                        // El texto de un botón no se sale de él.
                        for (text, ink) in &all {
                            let inside = ink.x >= r.x - 0.1 && ink.right() <= r.right() + 0.1;
                            assert!(!ink.meets(r) || inside, "«{text}» se sale de {a:?}: {at}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn estandar_calcula_con_sus_botones() {
        let mut c = new(Page::Standard);
        press(&mut c, "7 × 6 =");
        assert_eq!(value(&c), "42");
        press(&mut c, "C 1 2 , 5 0 + 3 0 % =");
        assert_eq!(value(&c), "16,25");
        press(&mut c, "C 9 √x");
        assert_eq!(value(&c), "3");
        press(&mut c, "C 2 + 3 = x² ÷ 5 − 1 =");
        assert_eq!(value(&c), "4");
        press(&mut c, "± 1/x =");
        assert_eq!(value(&c), "−0,25");
        press(&mut c, "8 9 CE");
        assert_eq!(value(&c), "");
        // La memoria solo se puede usar cuando hay algo en ella.
        assert!(labelled(&c, MIN, "MR").is_empty() && labelled(&c, MIN, "MC").is_empty());
        press(&mut c, "4 5 MS C 6 M+ M− MR");
        assert_eq!(value(&c), "45");
        press(&mut c, "MC");
        assert!(c.calc().memory.is_empty());
    }

    #[test]
    fn cientifica_tiene_las_de_windows() {
        let mut c = new(Page::Scientific);
        for (keys, want) in [
            ("3 x² =", "9"),
            ("2 xʸ 1 0 =", "1.024"),
            ("10ˣ 2 =", "100"),
            ("log 1 0 0 0 =", "3"),
            ("ln e =", "1"),
            ("5 n! =", "120"),
            ("|x| 5 ± =", "5"),
            ("1 0 mod 3 =", "1"),
            ("5 exp 3 =", "5.000"),
            ("sen 3 0 =", "0,5"),
            ("cos 6 0 =", "0,5"),
            ("tan 4 5 =", "1"),
            ("8 1/x =", "0,125"),
            ("√x 1 6 =", "4"),
            ("2ª", ""),
            ("2 x³ =", "8"),
            ("∛x 2 7 =", "3"),
            ("3 2 ʸ√x 5 =", "2"),
            ("2ˣ 8 =", "256"),
            ("8 logᵧx 2 =", "3"),
            ("eˣ 0 =", "1"),
            ("sen⁻¹ 1 =", "90"),
            ("cos⁻¹ 1 =", "0"),
            ("tan⁻¹ 1 =", "45"),
        ] {
            c.act(Act::Key(Key::Clear));
            press(&mut c, keys);
            assert_eq!(value(&c), want, "{keys}");
        }
        // El ángulo va de uno a otro, y se ve en cuál está.
        for (label, next) in [("DEG", Angle::Radians), ("RAD", Angle::Gradians), ("GRAD", Angle::Degrees)] {
            press(&mut c, label);
            assert_eq!(c.calc().angle, next);
        }
        c.act(Act::Key(Key::Clear));
        press(&mut c, "π =");
        assert_eq!(value(&c), "3,1415926535897932384626433832795");
        press(&mut c, "F-E");
        assert_eq!(value(&c), "3,1415926535897932384626433832795e+0");
    }

    #[test]
    fn programador_ensena_las_cuatro_bases() {
        let mut c = new(Page::Programmer);
        press(&mut c, "4 5 AND 3 9 =");
        let shown = |c: &Calculator, room| {
            let (s, _) = drawn(c, room);
            inks(&s).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
        };
        for room in ROOMS {
            let texts = shown(&c, room);
            for (name, text) in [("HEX", "25"), ("DEC", "37"), ("OCT", "45"), ("BIN", "10 0101")] {
                let at = texts.iter().position(|t| t == name).unwrap_or_else(|| panic!("falta {name}: {room:?}"));
                assert_eq!(texts[at + 1], text, "{room:?}");
            }
        }
        press(&mut c, "HEX");
        assert_eq!((c.calc().bits().unwrap().base, value(&c).as_str()), (Base::Hex, "25"));
        press(&mut c, "A B D E F");
        assert_eq!(value(&c), "A BDEF");
        // Las cifras que no hay en una base no se pueden pulsar.
        for (base, digits) in [("BIN", 2), ("OCT", 8), ("DEC", 10)] {
            press(&mut c, base);
            for d in 0..10 {
                let found = labelled(&c, MIN, &d.to_string()).len();
                assert_eq!(found, usize::from(d < digits), "{d} en {base}");
            }
            assert!(labelled(&c, MIN, "A").is_empty());
        }
        for (label, width) in [("QWORD", 32), ("DWORD", 16), ("WORD", 8), ("BYTE", 64)] {
            press(&mut c, label);
            assert_eq!(c.calc().bits().unwrap().width, width);
        }
        for (label, act) in [
            ("NOT", Act::Key(Key::Func(Func::Not))),
            ("OR", Act::Key(Key::Op(Sign::Or))),
            ("XOR", Act::Key(Key::Op(Sign::Xor))),
            ("<<", Act::Key(Key::Op(Sign::Shl))),
            (">>", Act::Key(Key::Op(Sign::Shr))),
            ("%", Act::Key(Key::Op(Sign::Mod))),
        ] {
            assert_eq!(labelled(&c, MIN, label), [act]);
        }
        c.act(Act::Shift(Shift::Circular));
        assert_eq!(labelled(&c, MIN, "RoL"), [Act::Key(Key::Func(Func::RotateLeft))]);
        // Menos uno son 64 unos: en dos renglones si hace falta, y enteros.
        c.act(Act::Key(Key::Clear));
        typed(&mut c, "0-1=");
        for room in ROOMS {
            let ones: usize = shown(&c, room)
                .iter()
                .filter(|t| t.len() > 20 && t.chars().all(|c| "1 ".contains(c)))
                .map(|t| t.matches('1').count())
                .sum();
            assert_eq!(ones, 64, "{room:?}");
        }
    }

    #[test]
    fn los_bits_se_cambian_de_uno_en_uno() {
        let mut c = new(Page::Programmer);
        c.act(Act::Bits(true));
        typed(&mut c, "5");
        for width in [64, 32, 16, 8] {
            c.act(Act::Width(width));
            for room in ROOMS {
                let (s, acts) = drawn(&c, room);
                let mut bits: Vec<(f32, f32, u32)> = buttons(&s, &acts)
                    .filter_map(|(h, a)| if let Act::Bit(n) = a { Some((h.rect.y, h.rect.x, n)) } else { None })
                    .collect();
                bits.sort_by(|a, b| a.partial_cmp(b).unwrap());
                // De izquierda a derecha y de arriba abajo, del más alto al más bajo.
                let order: Vec<u32> = bits.iter().map(|b| b.2).collect();
                assert_eq!(order, (0..width).rev().collect::<Vec<_>>(), "{room:?}");
            }
        }
        c.act(Act::Bit(1));
        assert_eq!(value(&c), "7");
        let (s, acts) = drawn(&c, SIZE);
        let ink = |n| {
            let r = buttons(&s, &acts).find(|(_, a)| *a == Act::Bit(n)).unwrap().0.rect;
            inks(&s).into_iter().find(|(_, t)| r.contains(t.x + t.w / 2.0, t.y + t.h / 2.0)).unwrap().0
        };
        assert_eq!([0, 1, 2, 3].map(ink), ["1", "1", "1", "0"]);
        // Volver a las teclas.
        press(&mut c, "Teclas");
        assert!(!c.bits);
    }

    #[test]
    fn los_conversores_dan_lo_que_vale_en_las_demas_medidas() {
        let mut c = new(Page::Units(1));
        press(&mut c, "1 2 , 7");
        c.act(Act::Choose(true));
        // La lista va al lado o en el sitio de las teclas, con lo que vale en cada una.
        let list = |c: &Calculator, room| {
            let (s, acts) = drawn(c, room);
            let mut listed = false;
            let texts: Vec<String> = s
                .ops
                .iter()
                .filter_map(|o| match o {
                    Op::Scroll(l) => {
                        listed = l.is_some();
                        None
                    }
                    Op::Text { text, .. } if listed => Some(text.clone()),
                    _ => None,
                })
                .collect();
            (texts, buttons(&s, &acts).filter(|(_, a)| matches!(a, Act::Unit(_))).count())
        };
        let (texts, rows) = list(&c, (330.0, 1900.0));
        let (family, _) = c.family().unwrap();
        assert_eq!(rows, family.units.len());
        for unit in family.units {
            assert!(texts.iter().any(|t| t == unit.name.0), "falta {}", unit.name.0);
        }
        let at = |name: &str| family.units.iter().position(|u| u.name.0 == name).unwrap();
        c.act(Act::Unit(at("Centímetros")));
        c.act(Act::Choose(false));
        c.act(Act::Unit(at("Pulgadas")));
        // Al elegir se quita la lista, y vuelven las teclas; con sitio, está siempre.
        assert_eq!(list(&c, SIZE).1, 0);
        let (texts, rows) = list(&c, (900.0, 1900.0));
        assert_eq!(rows, family.units.len());
        let inches = texts.iter().position(|t| t == "Pulgadas").unwrap();
        assert!(texts[inches.saturating_sub(1)..=inches + 1].contains(&"5".to_string()), "{texts:?}");

        let shown: Vec<String> = inks(&drawn(&c, SIZE).0).into_iter().map(|(t, _)| t).collect();
        for text in ["12,7", "Centímetros", "5", "Pulgadas"] {
            assert!(shown.iter().any(|t| t == text), "falta «{text}»: {shown:?}");
        }
        // Pulsar el nombre abre la lista de ese lado.
        assert_eq!(labelled(&c, SIZE, "Centímetros"), [Act::Choose(true)]);
        assert_eq!(labelled(&c, SIZE, "Pulgadas"), [Act::Choose(false)]);
        // Se le da la vuelta con su botón, o pulsando el número de abajo.
        let (s, acts) = drawn(&c, SIZE);
        assert_eq!(buttons(&s, &acts).filter(|(_, a)| *a == Act::Swap).count(), 2);
    }

    #[test]
    fn las_fechas_se_eligen_en_el_calendario() {
        let mut c = new(Page::Dates);
        for (month, first, days) in [(12, 1, 31), (2, 6, 28), (6, 0, 30)] {
            c.act(Act::Dates(almanac::Act::Day(day(2026, month, 15))));
            for room in ROOMS {
                let (s, acts) = drawn(&c, room);
                let cells: Vec<(RectF, Date)> = buttons(&s, &acts)
                    .filter_map(
                        |(h, a)| {
                            if let Act::Dates(almanac::Act::Day(d)) = a { Some((h.rect, d)) } else { None }
                        },
                    )
                    .collect();
                assert_eq!(cells.len(), days, "{month}, {room:?}");
                // De lunes a domingo: el día uno cae en su columna, y siete después, justo debajo.
                let (one, _) = cells.iter().find(|(_, d)| d.day == 1).unwrap();
                let left = cells.iter().map(|(r, _)| r.x).fold(f32::MAX, f32::min);
                assert_eq!(((one.x - left) / one.w).round() as i32, first, "{month}, {room:?}");
                let (eight, _) = cells.iter().find(|(_, d)| d.day == 8).unwrap();
                assert!(eight.x == one.x && eight.y >= one.bottom());
            }
        }
        let shown = |c: &Calculator| inks(&drawn(c, SIZE).0).into_iter().map(|(t, _)| t).collect::<Vec<_>>();
        c.paste("27/12/1987");
        c.act(Act::Dates(almanac::Act::Field(Field::To)));
        c.paste("27/12/2026");
        let texts = shown(&c);
        for text in ["27/12/1987", "27/12/2026", "39 años", "14.245 días", "diciembre de 2026"] {
            assert!(texts.iter().any(|t| t == text), "falta «{text}»: {texts:?}");
        }
        press(&mut c, "Sumar");
        for text in ["Años", "Meses", "Días"] {
            assert!(shown(&c).iter().any(|t| t == text), "falta «{text}»");
        }
        for (field, act) in [(Field::Years, 2), (Field::Months, 1), (Field::Days, -1)] {
            for _ in 0..2 {
                c.act(Act::Dates(almanac::Act::Step(field, act)));
            }
        }
        assert!(shown(&c).contains(&"jueves, 27 de febrero de 1992".to_string()), "{:?}", shown(&c));
        press(&mut c, "Restar");
        assert!(c.dates.minus);
        press(&mut c, "Hoy");
        assert_eq!(c.dates.from, day(2026, 12, 27));
        // Lo que se va escribiendo se ve en su sitio.
        typed(&mut c, "3/4");
        assert!(shown(&c).iter().any(|t| t == "3/4"));
    }

    #[test]
    fn la_grafica_tiene_su_sitio_y_no_se_mueve() {
        for room in ROOMS {
            let mut place = None;
            for (name, mut c) in states().into_iter().filter(|(_, c)| c.page == Page::Graph) {
                let at = format!("{name}, {room:?}");
                let (s, acts) = draw(&mut c, room, 0.0, &look(), &Mono);
                // Lo primero es la gráfica, y lo demás va encima.
                assert_eq!(acts[0], Act::Graph(graph::Act::Plane), "{at}");
                assert_eq!(s.hits[0].rect, c.graph.plane, "{at}");
                let now = (c.graph.plane, c.graph.rows);
                assert_eq!(*place.get_or_insert(now), now, "{at}");
                assert!(now.0.w >= 240.0 && now.0.h >= 150.0, "{at}: {now:?}");
                assert!((2..=graph::MOST).contains(&now.1), "{at}: {now:?}");
            }
        }
    }

    /// Lo que vale un número tal y como se escribe aquí.
    fn read(text: &str) -> Option<f64> {
        text.replace('.', "").replace(',', ".").replace('−', "-").parse().ok()
    }

    #[test]
    fn la_cuadricula_y_lo_que_vale_cada_linea() {
        for (name, c) in graphs() {
            for room in ROOMS {
                let mut c = c.clone();
                c.graph.pointer = None;
                let (s, _) = draw(&mut c, room, 0.0, &look(), &Mono);
                let (r, map, at) = (c.graph.plane, c.graph.map(), format!("{name}, {room:?}"));
                let lines = |up: bool| -> Vec<RectF> {
                    let thin = |o: &Op| match o {
                        Op::Rect { rect, .. } if up && rect.w == 1.0 && rect.h == r.h => Some(*rect),
                        Op::Rect { rect, .. } if !up && rect.h == 1.0 && rect.w == r.w => Some(*rect),
                        _ => None,
                    };
                    s.ops.iter().filter_map(thin).collect()
                };
                for (up, line) in [true, false].into_iter().flat_map(|up| lines(up).into_iter().map(move |l| (up, l))) {
                    let on = if up { line.x } else { line.y };
                    assert_eq!(on.fract(), 0.0, "una línea borrosa: {at}");
                    let seen =
                        line.x >= r.x && line.right() <= r.right() && line.y >= r.y && line.bottom() <= r.bottom();
                    assert!(seen, "{line:?} se sale de {r:?}: {at}");
                }
                assert!((2..=60).contains(&lines(true).len()) && (2..=60).contains(&lines(false).len()), "{at}");

                // Cada número está en su línea: debajo del eje o a su izquierda.
                let (mut under, mut beside) = (vec![], vec![]);
                for (text, ink) in inks(&s).into_iter().filter(|(_, i)| i.x >= r.x && i.right() <= r.right()) {
                    if ink.y < r.y || ink.bottom() > r.bottom() {
                        continue;
                    }
                    let Some(v) = read(&text) else { continue };
                    let x = map.place((v, 0.0)).0 as f32 - (ink.x + ink.w / 2.0);
                    let y = map.place((0.0, v)).1 as f32 - (ink.y + ink.h / 2.0);
                    if v == 0.0 {
                        continue;
                    }
                    assert!(x.abs() < 1.5 || y.abs() < 1.5, "«{text}» no está en su sitio: {at}");
                    if x.abs() < 1.5 { under.push(text) } else { beside.push(text) }
                }
                assert!(under.len() + beside.len() >= 2, "faltan números: {at}");
                for mut all in [under, beside] {
                    let n = all.len();
                    all.sort();
                    all.dedup();
                    assert_eq!(all.len(), n, "dos líneas con el mismo número: {at}");
                }
            }
        }
        // Al principio, diez a cada lado, con un solo cero y lo mismo a lo alto que a lo ancho.
        let mut c = graphing(&[]);
        let (s, _) = draw(&mut c, (900.0, 640.0), 0.0, &look(), &Mono);
        let r = c.graph.plane;
        let texts: Vec<String> = inks(&s).into_iter().filter(|(_, i)| r.contains(i.x, i.y)).map(|(t, _)| t).collect();
        let count = |t: &str| texts.iter().filter(|o| *o == t).count();
        assert_eq!([count("−4"), count("4"), count("0"), count("3")], [2, 2, 1, 0], "{texts:?}");
    }

    /// Las curvas dibujadas: su color, su grueso y su hueco.
    fn curves(s: &Scene) -> Vec<(Color, f32, RectF, usize)> {
        let line = |o: &Op| match o {
            Op::Line { runs, width, color, clip } => Some((*color, *width, *clip, runs.iter().map(Vec::len).sum())),
            _ => None,
        };
        s.ops.iter().filter_map(line).collect()
    }

    #[test]
    fn cada_curva_con_su_color() {
        let mut c = graphing(&["x^2-1", "sen(x)", "x/2"]);
        for light in [false, true] {
            let k = Look { background: Color { r: 250, g: 250, b: 250, a: 255 }, ..look() };
            let k = if light { k } else { look() };
            let (s, _) = draw(&mut c, SIZE, 0.0, &k, &Mono);
            let all = curves(&s);
            assert_eq!(all.len(), 3);
            for (i, (color, _, clip, points)) in all.iter().enumerate() {
                assert!(*clip == c.graph.plane && *points > 1 && color.a == 255);
                assert!(all[..i].iter().all(|o| o.0 != *color));
                // Se distingue del fondo.
                let far = |a: u8, b: u8| i32::from(a).abs_diff(i32::from(b));
                let b = k.background;
                assert!(far(color.r, b.r) + far(color.g, b.g) + far(color.b, b.b) > 150, "{color:?}");
            }
        }
        let colors = |c: &Calculator| curves(&drawn(c, SIZE).0).iter().map(|c| c.0).collect::<Vec<_>>();
        let before = colors(&c);
        // La que se escribe va encima y es más gruesa. Quitar otra no le cambia el color a ninguna.
        c.act(Act::Graph(graph::Act::Edit(1)));
        let all = curves(&drawn(&c, SIZE).0);
        assert_eq!(all[2].0, before[1]);
        assert!(all[2].1 > all[0].1 && all[0].1 == all[1].1);
        c.act(Act::Graph(graph::Act::Remove(0)));
        assert_eq!(colors(&c), [before[2], before[1]]);
        c.act(Act::Graph(graph::Act::Show(0)));
        assert_eq!(colors(&c), [before[2]]);
    }

    #[test]
    fn bajo_el_puntero_se_lee_lo_que_vale() {
        let mut c = graphing(&["x^2-4"]);
        draw(&mut c, SIZE, 0.0, &look(), &Mono);
        let plane = c.graph.plane;
        let over = |c: &mut Calculator, x: f64, y: f64, spanish: bool| {
            let at = c.graph.map().place((x, y));
            c.graph.pointer = Some((at.0 as f32, at.1 as f32));
            c.spanish = spanish;
            let (s, _) = drawn(c, SIZE);
            let found = inks(&s).into_iter().filter(|(t, r)| t.contains('(') && plane.contains(r.x, r.y));
            let found: Vec<_> = found.collect();
            assert!(found.len() < 2, "{found:?}");
            let (text, ink) = found.into_iter().next()?;
            let fixed = plane.contains(ink.x, ink.y) && plane.contains(ink.right(), ink.bottom());
            assert!(fixed && !ink.inset(-4.0).contains(at.0 as f32, at.1 as f32), "{text} tapa el punto");
            // El punto se ve, sobre la curva.
            let dot = |o: &Op| {
                matches!(o, Op::Rect { rect, radius, .. } if *radius >= 4.0 && *radius == rect.w / 2.0
                && (rect.x + rect.w / 2.0 - at.0 as f32).abs() < 3.0 && (rect.y + rect.h / 2.0 - at.1 as f32).abs() < 3.0)
            };
            assert_eq!(s.ops.iter().filter(|o| dot(o)).count(), 2, "{text}");
            Some(text)
        };
        assert_eq!(over(&mut c, 0.0, -4.0, true).as_deref(), Some("Mínimo (0; −4)"));
        assert_eq!(over(&mut c, 0.0, -4.0, false).as_deref(), Some("Minimum (0; −4)"));
        assert_eq!(over(&mut c, -2.0, 0.0, true).as_deref(), Some("Corte con x (−2; 0)"));
        let text = over(&mut c, 3.0, 5.0, true).unwrap();
        let (x, y) =
            text.trim_matches(['(', ')']).split_once("; ").map(|(x, y)| (read(x).unwrap(), read(y).unwrap())).unwrap();
        assert!((x - 3.0).abs() < 0.06 && (y - (x * x - 4.0)).abs() < 0.06, "{text}");
        // Lejos de la curva no se dice nada.
        assert_eq!(over(&mut c, -9.0, -5.0, true), None);
        // Con dos, de cuál es.
        typed(&mut c, "x-2=");
        let both = ["1 · Cruce con 2 (2; 0)", "2 · Cruce con 1 (2; 0)"];
        assert!(both.contains(&over(&mut c, 2.0, 0.0, true).unwrap().as_str()));
        assert_eq!(over(&mut c, -9.0, -5.0, true), None);
        // Donde los decimales van con punto, las dos cifras se separan con una coma.
        let mut c = Calculator::new(
            false,
            Marks { point: '.', group: Some(',') },
            Dates::new(day(2026, 12, 27), Order::DayMonthYear),
        );
        c.act(Act::Page(Page::Graph));
        typed(&mut c, "x^2-2.25=");
        c.act(Act::Graph(graph::Act::Previous));
        c.act(Act::Open(true));
        draw(&mut c, SIZE, 0.0, &look(), &Mono);
        c.act(Act::Graph(graph::Act::Point(0)));
        assert!(shown(&c, SIZE).contains(&"x-intercept (−1.5, 0)".to_string()), "{:?}", shown(&c, SIZE));
    }

    #[test]
    fn los_puntos_notables_se_ven_en_una_lista() {
        let mut c = graphing(&["x^2-1", "x-1"]);
        c.act(Act::Graph(graph::Act::Edit(0)));
        for room in ROOMS {
            let mut c = c.clone();
            let plain = drawn(&c, room);
            assert!(!plain.1.iter().any(|a| matches!(a, Act::Graph(graph::Act::Point(_)))));
            c.act(Act::Open(true));
            // Van en el sitio de las teclas.
            let (s, acts) = draw(&mut c, room, 0.0, &look(), &Mono);
            assert!(!acts.contains(&Act::Key(Key::X)) && acts.contains(&Act::Open(false)), "{room:?}");
            let rows = buttons(&s, &acts).filter(|(_, a)| matches!(a, Act::Graph(graph::Act::Point(_)))).count();
            let list = s.ops.iter().find_map(|o| if let Op::Scroll(l) = o { *l } else { None }).unwrap();
            assert_eq!((rows, list.long), (6, 6.0 * POINT), "{room:?}");
            let mut listed = false;
            let texts: Vec<&str> = s
                .ops
                .iter()
                .filter_map(|o| match o {
                    Op::Scroll(l) => {
                        listed = l.is_some();
                        None
                    }
                    Op::Text { text, .. } if listed => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            for (kind, at) in [
                ("Corte con x", "(−1; 0)"),
                ("Corte con x", "(1; 0)"),
                ("Corte con y", "(0; −1)"),
                ("Mínimo", "(0; −1)"),
                ("Cruce con 2", "(0; −1)"),
                ("Cruce con 2", "(1; 0)"),
            ] {
                assert!(texts.windows(2).any(|t| t == [kind, at]), "falta {kind} {at}: {texts:?}");
            }
            // Al elegir uno, se señala.
            c.act(Act::Graph(graph::Act::Point(1)));
            assert!(shown(&c, room).contains(&"1 · Corte con x (1; 0)".to_string()), "{room:?}: {:?}", shown(&c, room));
        }
        // Si no hay ninguno, se dice.
        let mut c = graphing(&["e^x+1"]);
        c.graph.view.x = 30.0;
        c.act(Act::Open(true));
        assert!(shown(&c, SIZE).contains(&"No hay nada que señalar en lo que se ve".to_string()));
    }

    #[test]
    fn la_lista_de_funciones() {
        let mut c = graphing(&["x^2", "cos", "sen(x)"]);
        let find = |c: &mut Calculator, act: graph::Act| {
            let (s, acts) = draw(c, SIZE, 0.0, &look(), &Mono);
            let all: Vec<RectF> =
                buttons(&s, &acts).filter(|(_, a)| *a == Act::Graph(act)).map(|(h, _)| h.rect).collect();
            all
        };
        use graph::Act::{Edit, Remove, Show};
        // Caben tres, y se está en la cuarta, que está vacía: ni se quita ni se deja de dibujar.
        assert_eq!((c.graph.curves.len(), c.graph.rows, c.graph.first), (4, 1, 3));
        assert!(find(&mut c, Show(0)).is_empty());
        assert_eq!((c.graph.rows, c.graph.first), (3, 1));
        for n in [1, 2] {
            for act in [Show(n), Remove(n), Edit(n)] {
                assert_eq!(find(&mut c, act).len(), 1, "{act:?}");
            }
        }
        for act in [Show(3), Remove(3), Edit(3), Edit(0)] {
            assert!(find(&mut c, act).is_empty(), "{act:?}");
        }
        assert!(shown(&c, SIZE).contains(&"Otra función".to_string()));
        assert!(shown(&graphing(&[]), SIZE).contains(&"Por ejemplo, x² − 1".to_string()));
        // Una debajo de otra, con su número.
        let (a, b) = (find(&mut c, Show(1))[0], find(&mut c, Show(2))[0]);
        assert!(a.x == b.x && a.bottom() <= b.y);
        // La que no se entiende se señala cuando se deja de escribir en ella.
        let red = Color { r: 200, g: 0, b: 0, a: 255 };
        let k = Look { danger: red, ..look() };
        let marked = |c: &mut Calculator| {
            let (s, _) = draw(c, SIZE, 0.0, &k, &Mono);
            let red = |o: &Op| {
                if let Op::Text { text, color, .. } = o { (*color == red).then(|| text.clone()) } else { None }
            };
            s.ops.iter().filter_map(red).collect::<Vec<_>>()
        };
        assert_eq!(marked(&mut c).len(), 1);
        c.act(Act::Graph(Edit(1)));
        assert!(marked(&mut c).is_empty());
        // La marca de que hay más de las que se ven.
        let bar = |c: &mut Calculator| {
            let (s, _) = draw(c, SIZE, 0.0, &look(), &Mono);
            let bar = |o: &Op| if let Op::Rect { rect, .. } = o { (rect.w == 3.0).then_some(*rect) } else { None };
            s.ops.iter().find_map(bar)
        };
        let low = bar(&mut c).unwrap();
        c.graph.roll(-9);
        let high = bar(&mut c).unwrap();
        assert!(high.y < low.y && high.h == low.h);
        assert!(bar(&mut graphing(&["x"])).is_none());
    }

    #[test]
    fn una_funcion_larga_se_ve_por_donde_se_escribe() {
        let caret = |s: &Scene| {
            let thin = |o: &Op| if let Op::Rect { rect, .. } = o { (rect.w == 2.0).then_some(*rect) } else { None };
            s.ops.iter().filter_map(thin).collect::<Vec<_>>()
        };
        for room in [MIN, SIZE, (900.0, 640.0)] {
            let mut c = graphing(&[]);
            assert_eq!(caret(&drawn(&c, room).0).len(), 1, "se ve dónde se escribe aunque no haya nada");
            while c.calc().line().0.len() < 200 {
                typed(&mut c, "123,5*x^2-(x+1)+");
            }
            let n = c.calc().line().0.len();
            for at in (0..=n).step_by(7).chain([n]) {
                c.act(Act::Caret(at));
                let (s, acts) = drawn(&c, room);
                let all = caret(&s);
                assert_eq!(all.len(), 1, "{at}: {room:?}");
                let hit = s.at(all[0].x + 1.0, all[0].y + all[0].h / 2.0).map(|i| s.hits[i].command.clone());
                let Some(Command::Pick(n)) = hit else { panic!("{at}: {room:?}: {hit:?}") };
                assert_eq!(acts[n], Act::Caret(at), "{room:?}");
            }
            // Al dejarla, se ve por el principio.
            c.act(Act::Graph(graph::Act::Next));
            let texts = shown(&c, room);
            assert!(texts.iter().any(|t| t.starts_with("123,5·x^2") && t.len() < 60), "{texts:?}");
        }
    }

    /// La operación, y en qué renglones ha quedado.
    fn rows(c: &Calculator, room: (f32, f32)) -> Vec<(String, f32, RectF)> {
        let whole = c.format().line(c.calc().line().0).0;
        let (s, _) = drawn(c, room);
        let mut from = 0;
        let mut out = vec![];
        for o in &s.ops {
            if let Op::Text { text, font, rect, .. } = o
                && !text.is_empty()
                && font.size >= SMALLEST
                && let Some(at) = whole[from..].find(text.as_str())
            {
                from += at + text.len();
                out.push((text.clone(), font.size, *rect));
            }
        }
        out
    }

    #[test]
    fn la_operacion_se_ve_entera_mientras_quepa() {
        for room in ROOMS {
            let mut c = new(Page::Scientific);
            let mut last = f32::MAX;
            for n in 1..=40 {
                typed(&mut c, "7");
                if n % 9 == 0 {
                    typed(&mut c, "+");
                }
                let whole = c.format().line(c.calc().line().0).0;
                let rows = rows(&c, room);
                assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<String>(), whole, "{room:?}");
                // Cada vez más pequeña, y todos los renglones igual.
                assert!(rows.iter().all(|r| r.1 == rows[0].1) && rows[0].1 <= last);
                last = rows[0].1;
                // Se parte delante de una operación, y no por en medio de un número.
                for r in &rows[1..] {
                    assert!(r.0.starts_with(" +"), "{rows:?}");
                }
            }
        }
    }

    #[test]
    fn el_cursor_se_ve_siempre_y_se_puede_llevar_a_cualquier_sitio() {
        let caret = |s: &Scene| {
            let thin = |o: &Op| if let Op::Rect { rect, .. } = o { (rect.w == 2.0).then_some(*rect) } else { None };
            s.ops.iter().filter_map(thin).collect::<Vec<_>>()
        };
        for room in [MIN, SIZE, (1900.0, 1000.0)] {
            let mut c = new(Page::Standard);
            // Sin nada escrito no hay dónde ponerlo.
            assert!(caret(&drawn(&c, room).0).is_empty());
            while c.calc().line().0.len() < 390 {
                typed(&mut c, "1234567,1234567*(9+1)+");
            }
            let n = c.calc().line().0.len();
            for at in (0..=n).step_by(13).chain([n]) {
                c.act(Act::Caret(at));
                let (s, acts) = drawn(&c, room);
                let all = caret(&s);
                assert_eq!(all.len(), 1, "{at}: {room:?}");
                let c = all[0];
                // Pulsar donde está lo deja donde está.
                let hit = s.at(c.x + 1.0, c.y + c.h / 2.0).map(|i| s.hits[i].command.clone());
                let Some(Command::Pick(n)) = hit else { panic!("{at}: {room:?}: {hit:?}") };
                assert_eq!(acts[n], Act::Caret(at), "{room:?}");
            }
        }
        // En cada renglón, de izquierda a derecha, y sin dejar huecos.
        let mut c = new(Page::Standard);
        typed(&mut c, "123+456*(7-8)");
        let (s, acts) = drawn(&c, (1900.0, 1000.0));
        let mut last: Option<(usize, RectF)> = None;
        for h in s.hits.iter().filter(|h| !h.glows) {
            let Command::Pick(n) = h.command else { continue };
            let Act::Caret(at) = acts[n] else { continue };
            if let Some((before, r)) = last.replace((at, h.rect)) {
                assert_eq!(at, before + 1);
                assert!((h.rect.x - r.right()).abs() < 0.1);
            }
        }
        assert_eq!(last.unwrap().0, c.calc().line().0.len());
    }

    #[test]
    fn el_resultado_va_en_grande_y_la_operacion_encima() {
        let size = |c: &Calculator, text: &str| {
            let (s, _) = drawn(c, SIZE);
            let found = s.ops.iter().find_map(|o| match o {
                Op::Text { text: t, font, rect, .. } if t == text => Some((font.size, rect.y)),
                _ => None,
            });
            found.unwrap_or_else(|| panic!("falta «{text}»"))
        };
        let mut c = new(Page::Standard);
        typed(&mut c, "12+30");
        // Mientras se escribe, lo que lleva va debajo y en pequeño.
        let ((line, above), (value, below)) = (size(&c, "12 + 30"), size(&c, "= 42"));
        assert!(line > value && above < below);
        c.act(Act::Key(Key::Equals));
        let ((line, above), (value, below)) = (size(&c, "12 + 30"), size(&c, "42"));
        assert!(line < value && above < below);
        // Pulsando la operación se vuelve a ella.
        let (s, acts) = drawn(&c, SIZE);
        let carets = acts.iter().filter(|a| matches!(a, Act::Caret(_))).count();
        assert_eq!(carets, 1, "{acts:?}");
        let n = acts.iter().position(|a| *a == Act::Caret(5)).unwrap();
        assert!(s.hits.iter().any(|h| h.command == Command::Pick(n)));
        c.act(Act::Caret(5));
        assert_eq!(size(&c, "12 + 30").0, 44.0);
        // De una muy larga se ve el final, que es lo último que se ha escrito.
        while c.calc().line().0.len() < 300 {
            typed(&mut c, "+1234567");
        }
        c.act(Act::Key(Key::Equals));
        let texts = inks(&drawn(&c, SIZE).0);
        let tail = texts.iter().find(|(t, _)| t.starts_with('…')).unwrap_or_else(|| panic!("{texts:?}"));
        assert!(tail.0.ends_with("+ 1.234.567") && tail.0.len() > 20);
        // Lo que no se puede calcular se explica.
        let mut c = new(Page::Standard);
        typed(&mut c, "1/0=");
        size(&c, "No se puede dividir entre cero");
        typed(&mut c, "5");
        assert_eq!(size(&c, "5").0, 44.0);
        c.paste("nada");
        size(&c, c.note.unwrap());
    }

    #[test]
    fn el_historial_y_la_memoria_se_ven_al_lado_o_encima_de_las_teclas() {
        let mut c = new(Page::Standard);
        for n in 1..=50 {
            typed(&mut c, &format!("{n}+{n}="));
            c.act(Act::Store);
        }
        let wide = (900.0, 640.0);
        let count = |c: &Calculator, room, what: fn(&Act) -> bool| {
            let (s, acts) = drawn(c, room);
            buttons(&s, &acts).filter(|(h, a)| h.seen().is_some() && what(a)).count()
        };
        let recall = |a: &Act| matches!(a, Act::Recall(_));
        let stored = |a: &Act| matches!(a, Act::Stored(Stored::Recall, n) if *n > 0);
        let keys = |a: &Act| matches!(a, Act::Key(Key::Digit(_)));
        assert!(count(&c, wide, recall) > 5 && count(&c, wide, keys) == 10);
        assert!(count(&c, SIZE, recall) == 0 && count(&c, SIZE, keys) == 10);
        c.act(Act::Tab(Tab::History));
        assert!(count(&c, SIZE, recall) > 3 && count(&c, SIZE, keys) == 0);
        c.act(Act::Tab(Tab::Memory));
        assert!(count(&c, SIZE, stored) > 3 && count(&c, SIZE, recall) == 0);
        assert!(count(&c, wide, stored) > 3 && count(&c, wide, keys) == 10);
        // Se cierra, y se vacía.
        for room in [SIZE, wide] {
            assert!(count(&c, room, |a| *a == Act::Wipe(Tab::Memory)) > 0);
        }
        assert_eq!(count(&c, SIZE, |a| *a == Act::Open(false)), 1);
        // Las últimas se ven al bajar la lista, y no antes.
        c.act(Act::Tab(Tab::History));
        let last = |by| {
            let (s, acts) = draw(&mut c.clone(), SIZE, by, &look(), &Mono);
            let list = s.ops.iter().find_map(|o| if let Op::Scroll(l) = o { *l } else { None }).unwrap();
            let there = buttons(&s, &acts).any(|(h, a)| a == Act::Recall(49) && h.seen().is_some());
            (there, list.long - list.clip.h)
        };
        let (there, most) = last(0.0);
        assert!(!there && last(most).0);
        // Lo que se copia de una fila es lo suyo.
        assert_eq!(count(&c, SIZE, |a| *a == Act::Copy(What::Entry(0))), 0);
    }

    /// Todo lo que se puede hacer con el teclado o con los menús está también a la vista.
    #[test]
    fn la_medida_elegida_se_ve_al_abrir_la_lista() {
        for room in [MIN, SIZE, (WIDE, 500.0), (900.0, 700.0)] {
            for n in 0..FAMILIES.len() {
                for unit in 0..FAMILIES[n].units.len() {
                    let mut c = new(Page::Units(n));
                    c.units[n] = (usize::from(unit == 0), unit);
                    c.act(Act::Choose(false));
                    let first = drawn(&c, room).0;
                    let by = start(&c, &first);
                    let (s, acts) = draw(&mut c, room, by, &look(), &Mono);
                    let list = s.ops.iter().find_map(|o| if let Op::Scroll(Some(l)) = o { Some(*l) } else { None });
                    let list = list.unwrap();
                    assert!((0.0..=(list.long - list.clip.h).max(0.0)).contains(&by), "{by} de {list:?}");
                    let hit = buttons(&s, &acts).find(|(_, a)| *a == Act::Unit(unit)).unwrap().0;
                    let seen = hit.seen().map_or(0.0, |r| r.h);
                    assert!(seen >= UNIT - 5.0, "{} de {} en {room:?}: {seen}", unit, FAMILIES[n].name.0);
                }
            }
        }
        // Las demás listas empiezan por lo último que se ha hecho.
        let mut c = new(Page::Standard);
        typed(&mut c, "1+1=");
        c.act(Act::Tab(Tab::History));
        assert_eq!(start(&c, &drawn(&c, SIZE).0), 0.0);
        assert_eq!(start(&c, &Scene::default()), 0.0);
    }

    #[test]
    fn cada_pagina_tiene_lo_suyo() {
        let has = |c: &Calculator, act: Act| {
            let (_, acts) = drawn(c, MIN);
            assert!(acts.contains(&act), "falta {act:?} en {:?}", c.page);
        };
        for page in Page::all() {
            let c = new(page);
            has(&c, Act::Menu(crate::calculator::Menu::Pages));
            has(&c, Act::Top(true));
            if page == Page::Dates {
                continue;
            }
            for d in 0..10 {
                has(&c, Act::Key(Key::Digit(d)));
            }
            for key in [Key::Clear, Key::Back] {
                has(&c, Act::Key(key));
            }
            // El menos de delante de una función es el de restar.
            if page != Page::Graph {
                has(&c, Act::Key(Key::Sign));
            }
            if page != Page::Standard {
                has(&c, Act::Key(Key::Open));
                has(&c, Act::Key(Key::Close));
            }
            for op in [Sign::Add, Sign::Sub, Sign::Mul, Sign::Div] {
                has(&c, Act::Key(Key::Op(op)));
            }
            if page != Page::Programmer {
                has(&c, Act::Key(Key::Point));
            }
            if let Page::Units(_) = page {
                continue;
            }
            has(&c, Act::Key(Key::Equals));
            if page == Page::Graph {
                has(&c, Act::Key(Key::X));
                has(&c, Act::Angle(Angle::Gradians));
                has(&c, Act::Open(true));
                has(&c, Act::Menu(Menu::Trig));
                has(&c, Act::Menu(Menu::More));
                for act in [graph::Act::Nearer, graph::Act::Farther, graph::Act::Fit, graph::Act::Home] {
                    has(&c, Act::Graph(act));
                }
                continue;
            }
            has(&c, Act::Store);
            has(&c, Act::Tab(Tab::History));
            let mut c = c;
            c.act(Act::Store);
            typed(&mut c, "1");
            c.act(Act::Store);
            has(&c, Act::Tab(Tab::Memory));
            has(&c, Act::Stored(Stored::Recall, 0));
        }
        let mut c = new(Page::Scientific);
        for menu in [crate::calculator::Menu::Trig, crate::calculator::Menu::More] {
            has(&c, Act::Menu(menu));
        }
        // Con dos cosas escritas, el botón borra solo la que se está escribiendo.
        typed(&mut c, "12");
        has(&c, Act::Key(Key::Clear));
        typed(&mut c, "+3");
        has(&c, Act::Key(Key::ClearEntry));
        has(&c, Act::Key(Key::Post(Post::Square)));
        let c = new(Page::Programmer);
        has(&c, Act::Menu(crate::calculator::Menu::Bitwise));
        has(&c, Act::Bits(true));
        has(&c, Act::Width(32));
        assert_eq!(c.calc().bits(), Some(Bits { base: Base::Dec, width: 64 }));
    }
}
