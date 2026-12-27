//! La página Gráfica de la calculadora: las funciones que hay escritas, el trozo del plano que se ve,
//! por dónde pasa cada curva y sus puntos notables. Cómo se ve está en [`crate::calc_view`].

use crate::calc::Calc;
use crate::formula::Formula;
use crate::math::Angle;
use crate::number::Num;
use crate::ui::RectF;
use std::cell::RefCell;
use std::rc::Rc;

/// Las funciones que caben. Cada una tiene su color, y no hay más que se distingan bien.
pub const MOST: usize = 8;
/// Las cifras que se pueden escribir en un número.
const DIGITS: usize = 16;

type P = (f64, f64);
/// Por dónde pasa una curva, en puntos de la ventana: sus trozos seguidos.
pub type Runs = Vec<Vec<(f32, f32)>>;

#[derive(Clone, Debug)]
pub struct Curve {
    pub calc: Calc,
    /// Se dibuja.
    pub on: bool,
    /// Cuál de los colores es el suyo. No cambia aunque se quiten otras.
    pub color: usize,
}

/// El trozo del plano que se ve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// El centro.
    pub x: f64,
    pub y: f64,
    /// Lo que se ve a cada lado del centro.
    pub wide: f64,
    /// Lo que vale un punto de la ventana a lo alto, comparado con lo que vale a lo ancho.
    pub tall: f64,
}

/// Lo que se puede hacer con la gráfica y con la lista de funciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// La gráfica entera, que se arrastra.
    Plane,
    /// Escribir en esa función.
    Edit(usize),
    /// Dibujarla o dejar de dibujarla.
    Show(usize),
    Remove(usize),
    /// Escribir en la siguiente o en la anterior.
    Next,
    Previous,
    Nearer,
    Farther,
    /// La vista del principio.
    Home,
    /// Que las curvas quepan a lo alto.
    Fit,
    /// Hacia la derecha y hacia arriba, en décimas de lo que se ve.
    Move(i8, i8),
    /// Enseñar uno de los puntos notables.
    Point(usize),
}

/// Qué tiene de notable un punto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Corta el eje x.
    Zero,
    /// Corta el eje y.
    Start,
    Top,
    Bottom,
    /// Se cruza con otra función.
    Cross(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
}

/// Dónde cae el plano en un hueco de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    pub r: RectF,
    pub view: View,
}

/// Una línea de la cuadrícula: lo que vale, como `n` × 10^`e`, y por dónde pasa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub n: i64,
    pub e: i32,
    pub at: f32,
}

#[derive(Clone, Debug)]
pub struct Graph {
    pub curves: Vec<Curve>,
    /// La que se está escribiendo.
    pub at: usize,
    pub angle: Angle,
    /// Lo que se ve ahora mismo, y hacia dónde va.
    pub view: View,
    goal: View,
    /// Dónde está la gráfica en la ventana, y cuántas funciones caben en la lista: se sabe al dibujar.
    pub plane: RectF,
    pub rows: usize,
    /// La primera que se ve en la lista.
    pub first: usize,
    /// Dónde está el puntero, si está encima.
    pub pointer: Option<(f32, f32)>,
    /// El punto notable que se ha pedido ver.
    pub shown: Option<Spot>,
    /// La hora del último paso, mientras se mueve.
    last: Option<f64>,
    /// Las curvas del último cuadro, y dónde se trazaron.
    traces: RefCell<Option<(Map, Rc<[Traced]>)>>,
}

impl Default for View {
    fn default() -> View {
        View { x: 0.0, y: 0.0, wide: 10.0, tall: 1.0 }
    }
}

impl View {
    /// De camino a otra: con `k` a 0 es esta, y con 1, la otra. El centro va a la par que el tamaño, y así
    /// el sitio de la ventana hacia el que se acerca no se mueve.
    fn toward(&self, to: &View, k: f64) -> View {
        let step = |here: f64, there: f64, at: f64, goal: f64| {
            let size = here * (there / here).powf(k);
            let done = if (there / here - 1.0).abs() < 1e-9 { k } else { (size - here) / (there - here) };
            (size, at + (goal - at) * done)
        };
        let (wide, x) = step(self.wide, to.wide, self.x, to.x);
        let (high, y) = step(self.wide * self.tall, to.wide * to.tall, self.y, to.y);
        View { x, y, wide, tall: high / wide }
    }
}

impl Map {
    /// Lo que vale un punto de la ventana a lo ancho y a lo alto.
    pub fn per(&self) -> P {
        let x = 2.0 * self.view.wide / f64::from(self.r.w.max(1.0));
        (x, x * self.view.tall)
    }

    fn center(&self) -> P {
        (f64::from(self.r.x + self.r.w / 2.0), f64::from(self.r.y + self.r.h / 2.0))
    }

    /// Dónde se ve un punto del plano.
    pub fn place(&self, (x, y): P) -> P {
        let (per, center) = (self.per(), self.center());
        (center.0 + (x - self.view.x) / per.0, center.1 - (y - self.view.y) / per.1)
    }

    /// Qué punto del plano hay en un sitio de la ventana.
    pub fn value(&self, (x, y): P) -> P {
        let (per, center) = (self.per(), self.center());
        (self.view.x + (x - center.0) * per.0, self.view.y - (y - center.1) * per.1)
    }

    /// Lo que se ve: de izquierda a derecha y de abajo arriba.
    fn seen(&self) -> (P, P) {
        let (a, b) = (
            self.value((f64::from(self.r.x), f64::from(self.r.bottom()))),
            self.value((f64::from(self.r.right()), f64::from(self.r.y))),
        );
        ((a.0, b.0), (a.1, b.1))
    }

    /// Las líneas de la cuadrícula, separadas esto como poco: las de arriba abajo y las de lado a lado.
    pub fn grid(&self, least: (f32, f32)) -> (Vec<Line>, Vec<Line>) {
        let (per, (across, up)) = (self.per(), self.seen());
        let lines = |per: f64, least: f32, (from, to): P, place: &dyn Fn(f64) -> f64| {
            let (m, e) = step(per * f64::from(least));
            let one = power(m, e);
            // Un pelo de más, para la que cae justo en el borde.
            let (first, last) = ((from / one - 1e-9).ceil(), (to / one + 1e-9).floor());
            (first as i64..=last as i64).map(|i| i * m).map(|n| Line { n, e, at: place(power(n, e)) as f32 }).collect()
        };
        (
            lines(per.0, least.0, across, &|x| self.place((x, 0.0)).0),
            lines(per.1, least.1, up, &|y| self.place((0.0, y)).1),
        )
    }

    /// Por dónde pasa una función.
    pub fn trace(&self, f: &mut dyn FnMut(f64) -> f64) -> Runs {
        const PAIR: f64 = 2.0;
        let (left, wide) = (f64::from(self.r.x), f64::from(self.r.w));
        let pairs = (wide / PAIR).ceil().max(1.0) as usize;
        let mut pen = Pen {
            f,
            map: *self,
            top: f64::from(self.r.y) - BEYOND,
            bottom: f64::from(self.r.bottom()) + BEYOND,
            left: AT_FIRST,
            runs: vec![],
        };
        let mut a = pen.ask(left);
        for i in 1..=pairs {
            pen.left += EACH;
            let b = pen.ask(left + wide * i as f64 / pairs as f64);
            // El de en medio no va siempre en el mismo sitio: una que se repita justo cada dos puntos
            // parecería una recta.
            pen.join(a, b, 0.4 + 0.2 * (i as f64 * 0.618).fract(), 5);
            a = b;
        }
        pen.runs.iter().map(|run| fewer(run)).collect()
    }

    /// Lo que se ve de una función que tenga algo de particular.
    pub fn spots(&self, f: &Formula, others: &[(usize, Formula)]) -> Vec<Spot> {
        self.spots_from(f, others, 0, self.r.w.ceil() as usize)
    }

    /// Lo mismo, solo de un punto a otro de la ventana.
    fn spots_from(&self, f: &Formula, others: &[(usize, Formula)], first: usize, last: usize) -> Vec<Spot> {
        let xs: Vec<f64> = (first..=last).map(|i| self.value((f64::from(self.r.x) + i as f64, 0.0)).0).collect();
        let (across, up) = self.seen();
        let seen = |y: f64| (up.0..=up.1).contains(&y);
        // Más juntos no se distinguen, y no dicen nada.
        let most = xs.len().div_ceil(16);
        let mut all = vec![];
        let mut add = |found: Vec<Spot>| {
            if found.len() <= most {
                all.extend(found);
            }
        };

        let mut along = f.along();
        let mut walk = Walk::new(&xs, &mut along);
        let peaks = walk.peaks(most);
        if seen(0.0) {
            let touching = peaks.iter().filter(|p| p.y.abs() < 1e-9 * p.change).map(|p| p.x);
            add(walk
                .zeros(touching.collect(), most)
                .into_iter()
                .map(|x| Spot { kind: Kind::Zero, x, y: 0.0 })
                .collect());
        }
        let start = f.at(0.0);
        if (across.0..=across.1).contains(&0.0) && (xs[0]..=xs[xs.len() - 1]).contains(&0.0) && seen(start) {
            add(vec![Spot { kind: Kind::Start, x: 0.0, y: start }]);
        }
        for (kind, top) in [(Kind::Top, true), (Kind::Bottom, false)] {
            let these = peaks.iter().filter(|p| p.top == top && seen(p.y));
            add(these.map(|p| Spot { kind, x: p.x, y: p.y }).collect());
        }
        for (n, other) in others {
            let (mut a, mut b) = (f.along(), other.along());
            let mut apart = |x: f64| {
                let (a, b) = (a(x), b(x));
                // Lo que se pierde al contar no las separa.
                if (a - b).abs() <= 1e-13 * a.abs().max(b.abs()) { 0.0 } else { a - b }
            };
            let mut walk = Walk::new(&xs, &mut apart);
            let touching = walk.peaks(most).iter().filter(|p| p.y.abs() < 1e-9 * p.change).map(|p| p.x).collect();
            let crossed = walk.zeros(touching, most).into_iter().map(|x| Spot { kind: Kind::Cross(*n), x, y: f.at(x) });
            add(crossed.filter(|s| seen(s.y)).collect());
        }
        all
    }
}

/// Lo que se dibuja por encima y por debajo de lo que se ve.
const BEYOND: f64 = 8.0;
/// Más lejos que esto da igual dónde sea.
const FAR: f64 = 1e15;
/// Las veces que se puede preguntar lo que vale una función: al empezar, y las que se añaden cada dos
/// puntos de la ventana. Las que se ahorra donde es suave se gastan donde no lo es.
const AT_FIRST: usize = 1000;
const EACH: usize = 40;
/// Lo que puede separarse una raya de la curva sin que se note.
const FLAT: f64 = 0.1;

/// Va dibujando una curva, y pregunta más donde hace falta.
struct Pen<'a> {
    f: &'a mut dyn FnMut(f64) -> f64,
    map: Map,
    top: f64,
    bottom: f64,
    left: usize,
    runs: Vec<Vec<P>>,
}

impl Pen<'_> {
    /// Por dónde pasa en ese punto de la ventana.
    fn ask(&mut self, x: f64) -> P {
        self.left = self.left.saturating_sub(1);
        let y = (self.f)(self.map.value((x, 0.0)).0);
        (x, self.map.place((0.0, y)).1.clamp(-FAR, FAR))
    }

    fn between(&mut self, a: P, b: P) -> P {
        self.ask((a.0 + b.0) / 2.0)
    }

    /// Por encima de lo que se dibuja, por debajo o dentro.
    fn side(&self, p: P) -> i8 {
        i8::from(p.1 > self.bottom) - i8::from(p.1 < self.top)
    }

    /// Una dos puntos, y mira antes si entre ellos hay algo más que una recta: `at` dice dónde.
    fn join(&mut self, a: P, b: P, at: f64, deep: u32) {
        if self.left == 0 {
            return self.line(a, b);
        }
        // De un sitio con valor a otro sin él: hasta donde llegue.
        if a.1.is_nan() || b.1.is_nan() {
            if !a.1.is_nan() {
                let end = self.edge(a, b);
                self.curve(a, end, at, deep);
            } else if !b.1.is_nan() {
                let end = self.edge(b, a);
                self.curve(end, b, at, deep);
            }
            return;
        }
        self.curve(a, b, at, deep);
    }

    fn curve(&mut self, a: P, b: P, at: f64, deep: u32) {
        if a.0 >= b.0 {
            return;
        }
        let m = self.ask(a.0 + (b.0 - a.0) * at);
        let off = (m.1 - (a.1 + (b.1 - a.1) * at)).abs();
        let (run, rise) = (b.0 - a.0, (b.1 - a.1).abs());
        let side = self.side(a);
        if side != 0 && self.side(m) == side && self.side(b) == side && !m.1.is_nan() {
            // Nada que se vea.
        } else if off <= FLAT || (off <= 0.3 * rise && off * run <= FLAT * rise) {
            self.line(a, m);
            self.line(m, b);
        } else if deep == 0 {
            self.leap(a, m);
            self.leap(m, b);
        } else {
            self.join(a, m, 0.5, deep - 1);
            self.join(m, b, 0.5, deep - 1);
        }
    }

    /// El último sitio con valor, de uno que lo tiene a otro que no.
    fn edge(&mut self, mut has: P, mut not: P) -> P {
        for _ in 0..50 {
            let m = self.between(has, not);
            if m.1.is_nan() {
                not = m;
                continue;
            }
            // Ya no va a volver, o ya no cambia.
            let gone = self.side(m) != 0 && self.side(m) == self.side(has) && {
                if m.1 > self.bottom { m.1 >= has.1 } else { m.1 <= has.1 }
            };
            let still = (m.1 - has.1).abs() < 0.01 && not.0 - m.0 < 1e-3 && m.0 - not.0 < 1e-3;
            has = m;
            if gone || still {
                break;
            }
        }
        has
    }

    /// Une dos puntos que en la ventana son casi el mismo, salvo que entre ellos dé un salto.
    fn leap(&mut self, a: P, b: P) {
        let first = (b.1 - a.1).abs();
        if a.1.is_nan() || b.1.is_nan() {
            return;
        }
        let (mut from, mut to) = (a, b);
        if first > 1.0 {
            for _ in 0..24 {
                if self.left == 0 {
                    return self.line(a, b);
                }
                let m = self.between(from, to);
                if m.1.is_nan() {
                    break;
                }
                if (m.1 - from.1).abs() > (to.1 - m.1).abs() {
                    to = m;
                } else {
                    from = m;
                }
                // Si se va repartiendo, es que es muy empinada.
                if (to.1 - from.1).abs() < 0.6 * first {
                    return self.line(a, b);
                }
            }
            self.line(a, from);
            return self.line(to, b);
        }
        self.line(a, b);
    }

    /// Tira una línea, recortada a lo que se dibuja.
    fn line(&mut self, a: P, b: P) {
        let Some((a, b)) = self.cut(a, b).filter(|(a, b)| a != b) else { return };
        match self.runs.last_mut() {
            Some(run) if run.last() == Some(&a) => run.push(b),
            _ => self.runs.push(vec![a, b]),
        }
    }

    fn cut(&self, a: P, b: P) -> Option<(P, P)> {
        let (sa, sb) = (self.side(a), self.side(b));
        if a.1.is_nan() || b.1.is_nan() || (sa != 0 && sa == sb) {
            return None;
        }
        let at = |side: i8, p: P| {
            if side == 0 {
                return p;
            }
            let y = if side < 0 { self.top } else { self.bottom };
            (a.0 + (b.0 - a.0) * ((y - a.1) / (b.1 - a.1)), y)
        };
        Some((at(sa, a), at(sb, b)))
    }
}

/// La misma línea con menos puntos: sobran los que caen casi en la recta que une a los de al lado.
fn fewer(run: &[P]) -> Vec<(f32, f32)> {
    const FINE: f64 = 0.05;
    let mut kept = vec![run[0]];
    let mut last = run[0];
    // Entre qué inclinaciones puede ir la recta desde el último que se queda.
    let mut open = (f64::MIN, f64::MAX);
    for &p in &run[1..] {
        let slope = |from: P| {
            let run = (p.0 - from.0).max(1e-9);
            let slope = (p.1 - from.1) / run;
            (slope, FINE * slope.hypot(1.0) / run)
        };
        let (mut to, mut give) = slope(kept[kept.len() - 1]);
        if !(open.0..=open.1).contains(&to) {
            kept.push(last);
            open = (f64::MIN, f64::MAX);
            (to, give) = slope(last);
        }
        open = (open.0.max(to - give), open.1.min(to + give));
        last = p;
    }
    kept.push(last);
    kept.iter().map(|p| (p.0 as f32, p.1 as f32)).collect()
}

/// El primer 1, 2 o 5 seguido de ceros que no sea menor.
fn step(least: f64) -> (i64, i32) {
    let e = least.log10().floor() as i32;
    let m = least / power(1, e) * (1.0 - 1e-9);
    if m <= 1.0 {
        (1, e)
    } else if m <= 2.0 {
        (2, e)
    } else if m <= 5.0 {
        (5, e)
    } else {
        (1, e + 1)
    }
}

/// `n` × 10^`e`, sin lo que se pierde al multiplicar por una décima.
fn power(n: i64, e: i32) -> f64 {
    if e < 0 { n as f64 / 10f64.powi(-e) } else { n as f64 * 10f64.powi(e) }
}

/// Una función vista de punto en punto, para buscarle lo que tiene de particular.
struct Walk<'a> {
    f: &'a mut dyn FnMut(f64) -> f64,
    xs: &'a [f64],
    ys: Vec<f64>,
}

struct Peak {
    top: bool,
    x: f64,
    y: f64,
    /// Lo que cambia de un punto de la ventana a otro.
    change: f64,
}

impl<'a> Walk<'a> {
    fn new(xs: &'a [f64], f: &'a mut dyn FnMut(f64) -> f64) -> Walk<'a> {
        let ys = xs.iter().map(|x| f(*x)).collect();
        Walk { f, xs, ys }
    }

    /// Dónde vale cero, con los sitios en los que toca el eje sin cortarlo. Nada si son demasiados.
    fn zeros(&mut self, touching: Vec<f64>, most: usize) -> Vec<f64> {
        let mut found = touching;
        let near = |i: usize| self.ys.get(i).copied().unwrap_or(f64::NAN);
        // Un trozo entero a cero no es un corte.
        let exact = |i: &usize| near(*i) == 0.0 && near(i.wrapping_sub(1)) != 0.0 && near(i + 1) != 0.0;
        found.extend((0..self.ys.len()).filter(exact).map(|i| self.xs[i]));
        let between = |i: &usize| {
            let (a, b) = (near(*i), near(i + 1));
            a * b < 0.0 || (a.is_nan() != b.is_nan() && a != 0.0 && b != 0.0)
        };
        let some: Vec<usize> = (0..self.ys.len() - 1).filter(between).collect();
        if some.len() + found.len() > 2 * most {
            return vec![];
        }
        found.extend(some.into_iter().filter_map(|i| self.zero(i)));
        found.sort_by(f64::total_cmp);
        let close = (self.xs[self.xs.len() - 1] - self.xs[0]) / self.xs.len() as f64 / 1000.0;
        found.dedup_by(|a, b| (*a - *b).abs() < close);
        found
    }

    /// Entre dos puntos seguidos: donde cambia de signo, o el borde en el que deja de tener valor.
    fn zero(&mut self, i: usize) -> Option<f64> {
        let (mut a, mut b) = ((self.xs[i], self.ys[i]), (self.xs[i + 1], self.ys[i + 1]));
        if a.1.is_nan() {
            std::mem::swap(&mut a, &mut b);
        }
        let ends = b.1.is_nan();
        let first = if ends { a.1.abs() } else { a.1.abs() + b.1.abs() };
        for _ in 0..200 {
            let x = (a.0 + b.0) / 2.0;
            if x == a.0 || x == b.0 {
                break;
            }
            let m = (x, (self.f)(x));
            if m.1 == 0.0 {
                return Some(x);
            }
            if if ends { !m.1.is_nan() } else { m.1 * a.1 > 0.0 } {
                a = m;
            } else {
                b = m;
            }
        }
        // En un salto se queda como estaba, y en un polo crece.
        let left = if ends { a.1.abs() } else { a.1.abs() + b.1.abs() };
        (left < first * if ends { 1e-4 } else { 0.01 }).then_some(if ends || a.1.abs() < b.1.abs() { a.0 } else { b.0 })
    }

    /// Dónde deja de subir o de bajar. Nada si son demasiados.
    fn peaks(&mut self, most: usize) -> Vec<Peak> {
        let mut some = vec![];
        let mut i = 1;
        while i + 1 < self.ys.len() {
            // Uno justo en medio de dos puntos los deja a la misma altura.
            let same = self.ys[i..].iter().take_while(|y| **y == self.ys[i]).count().max(1);
            if same <= 2
                && let Some(after) = self.ys.get(i + same)
            {
                let (before, y) = (self.ys[i - 1], self.ys[i]);
                if (y > before && y > *after) || (y < before && y < *after) {
                    some.push((i, i + same));
                }
            }
            i += same;
        }
        if some.len() > 2 * most {
            return vec![];
        }
        some.into_iter().filter_map(|(i, end)| self.peak(i, end)).collect()
    }

    fn peak(&mut self, i: usize, end: usize) -> Option<Peak> {
        const GOLD: f64 = 0.618_033_988_749_894_9;
        let top = self.ys[i] > self.ys[i - 1];
        let mut f = |x: f64| if top { (self.f)(x) } else { -(self.f)(x) };
        let (mut a, mut b) = (self.xs[i - 1], self.xs[end]);
        let (mut c, mut d) = (b - GOLD * (b - a), a + GOLD * (b - a));
        let (mut fc, mut fd) = (f(c), f(d));
        for _ in 0..80 {
            if fc > fd {
                (b, d, fd) = (d, c, fc);
                c = b - GOLD * (b - a);
                fc = f(c);
            } else {
                (a, c, fc) = (c, d, fd);
                d = a + GOLD * (b - a);
                fd = f(d);
            }
        }
        let (x, y) = if fc > fd { (c, fc) } else { (d, fd) };
        let sample = |i: usize| if top { self.ys[i] } else { -self.ys[i] };
        let (x, y) = if sample(i) >= y { (self.xs[i], sample(i)) } else { (x, y) };
        let change = (y - sample(i - 1)).max(y - sample(end));
        // Que llegue de verdad, y no sea la punta de un salto o de un polo, ni lo que se pierde al contar.
        let near = (self.xs[1] - self.xs[0]) * 1e-4;
        let holds = [x - near, x + near].iter().all(|x| (y - f(*x)).abs() <= 0.2 * change);
        (holds && change > 1e-12 * y.abs()).then_some(Peak { top, x, y: if top { y } else { -y }, change })
    }
}

/// El sitio de una curva más cerca de un punto de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub at: P,
    /// A qué distancia está.
    pub far: f64,
    /// Los dos puntos entre los que cae.
    pub from: P,
    pub to: P,
}

pub fn nearest(runs: &Runs, p: (f32, f32)) -> Option<Near> {
    let wide = |(x, y): (f32, f32)| (f64::from(x), f64::from(y));
    let p = wide(p);
    let near = |pair: &[(f32, f32)]| {
        let (from, to) = (wide(pair[0]), wide(pair[1]));
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let t = (((p.0 - from.0) * dx + (p.1 - from.1) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
        let at = (from.0 + dx * t, from.1 + dy * t);
        Near { at, far: (at.0 - p.0).hypot(at.1 - p.1), from, to }
    };
    runs.iter().flat_map(|run| run.windows(2)).map(near).min_by(|a, b| a.far.total_cmp(&b.far))
}

/// Una de las funciones que se dibujan, con por dónde pasa.
#[derive(Debug)]
pub struct Traced {
    pub curve: usize,
    pub formula: Formula,
    pub runs: Runs,
}

/// Lo que hay bajo el puntero: un punto de una de las curvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub curve: usize,
    pub kind: Option<Kind>,
    pub x: f64,
    pub y: f64,
}

/// Un número con las cifras que dicen algo cuando lo más pequeño que se distingue es esto.
pub fn rounded(v: f64, fine: f64) -> Num {
    // Ni más de las que caben en un número de la máquina.
    let most = if v == 0.0 { i32::MIN } else { v.abs().log10().floor() as i32 - 14 };
    let e = ((fine.log10() + 1e-9).floor() as i32).max(most);
    let text = if e < 0 { format!("{v:.*}", -e as usize) } else { format!("{:.0}e{e}", v / power(1, e)) };
    Num::parse(&text).unwrap_or(Num::ZERO)
}

impl Default for Graph {
    fn default() -> Graph {
        Graph::new()
    }
}

/// A qué distancia del puntero se busca una curva, y a cuál se pega a un punto notable.
const REACH: f64 = 40.0;
const STICKS: f64 = 9.0;
/// Lo más cerca y lo más lejos que se puede mirar.
const CLOSEST: f64 = 1e-9;
const FARTHEST: f64 = 1e12;
/// Lo que tarda en llegar a donde va: a este ritmo le falta siempre un tercio, en segundos.
const PACE: f64 = 0.045;

impl Graph {
    pub fn new() -> Graph {
        let mut g = Graph {
            curves: vec![],
            at: 0,
            angle: Angle::Radians,
            view: View::default(),
            goal: View::default(),
            plane: RectF::default(),
            rows: 1,
            first: 0,
            pointer: None,
            shown: None,
            last: None,
            traces: RefCell::default(),
        };
        g.tidy();
        g
    }

    /// Dónde está la gráfica en la ventana, y cuántas funciones caben en la lista.
    pub fn place(&mut self, plane: RectF, rows: usize) {
        self.plane = plane;
        if std::mem::replace(&mut self.rows, rows.max(1)) != self.rows {
            self.reveal();
        }
    }

    /// Que se vea la que se está escribiendo, y no quede sitio de sobra debajo de la última.
    fn reveal(&mut self) {
        self.first = self.first.min(self.at).max((self.at + 1).saturating_sub(self.rows));
        self.roll(0);
    }

    pub fn map(&self) -> Map {
        Map { r: self.plane, view: self.view }
    }

    pub fn calc(&self) -> &Calc {
        &self.curves[self.at].calc
    }

    pub fn calc_mut(&mut self) -> &mut Calc {
        &mut self.curves[self.at].calc
    }

    /// Las que se dibujan, con cuál es cada una.
    pub fn drawn(&self) -> Vec<(usize, Formula)> {
        let all = self.curves.iter().enumerate().filter(|(_, c)| c.on);
        all.filter_map(|(n, c)| Some((n, c.calc.formula()?))).collect()
    }

    pub fn set_angle(&mut self, angle: Angle) {
        self.angle = angle;
        for c in &mut self.curves {
            c.calc.angle = angle;
        }
        self.shown = None;
    }

    /// Tras escribir algo, o pasar a otra: la última está siempre vacía, y las demás no.
    pub fn tidy(&mut self) {
        let empty = |c: &Curve| c.calc.line().0.is_empty();
        let mut n = 0;
        while n + 1 < self.curves.len() {
            // Si las dos últimas están vacías, sobra la que no se está escribiendo.
            let twice = n + 2 == self.curves.len() && empty(&self.curves[n + 1]);
            match n {
                _ if !empty(&self.curves[n]) => n += 1,
                _ if n != self.at => self.take(n),
                _ if twice => self.take(n + 1),
                _ => n += 1,
            }
        }
        if self.curves.len() < MOST && self.curves.last().is_none_or(|c| !empty(c)) {
            let color = (0..MOST).find(|n| self.curves.iter().all(|c| c.color != *n)).unwrap_or(0);
            let mut calc = Calc::with_x(DIGITS);
            calc.angle = self.angle;
            self.curves.push(Curve { calc, on: true, color });
        }
        self.at = self.at.min(self.curves.len() - 1);
        self.reveal();
        self.shown = None;
    }

    fn take(&mut self, n: usize) {
        self.curves.remove(n);
        if self.at > n {
            self.at -= 1;
        }
    }

    pub fn act(&mut self, act: Act) {
        const NEARER: f64 = std::f64::consts::FRAC_1_SQRT_2;
        let middle = (self.plane.x + self.plane.w / 2.0, self.plane.y + self.plane.h / 2.0);
        match act {
            Act::Plane => {}
            Act::Edit(n) | Act::Show(n) | Act::Remove(n) if n >= self.curves.len() => {}
            Act::Edit(n) => {
                self.at = n;
                self.tidy();
            }
            Act::Show(n) => {
                self.curves[n].on = !self.curves[n].on;
                self.shown = None;
            }
            Act::Remove(n) => {
                self.take(n);
                self.tidy();
            }
            Act::Next => {
                self.at = (self.at + 1).min(self.curves.len() - 1);
                self.tidy();
            }
            Act::Previous => {
                self.at = self.at.saturating_sub(1);
                self.tidy();
            }
            Act::Nearer => self.zoom(middle, (NEARER, NEARER)),
            Act::Farther => self.zoom(middle, (1.0 / NEARER, 1.0 / NEARER)),
            Act::Home => self.goal = View::default(),
            Act::Fit => self.fit(),
            Act::Move(right, up) => {
                let (across, high) = Map { r: self.plane, view: self.goal }.seen();
                self.goal.x += f64::from(right) * 0.1 * (across.1 - across.0);
                self.goal.y += f64::from(up) * 0.1 * (high.1 - high.0);
            }
            Act::Point(n) => self.shown = self.spots().get(n).copied(),
        }
    }

    /// Mueve la lista de funciones, sin dejar de escribir en la misma.
    pub fn roll(&mut self, rows: i32) {
        let most = self.curves.len().saturating_sub(self.rows);
        self.first = self.first.saturating_add_signed(rows as isize).min(most);
    }

    /// La gráfica va detrás del puntero.
    pub fn drag(&mut self, by: (f32, f32)) {
        let per = self.map().per();
        self.view.x -= f64::from(by.0) * per.0;
        self.view.y += f64::from(by.1) * per.1;
        self.goal = self.view;
    }

    /// Con menos de uno acerca y con más aleja, a lo ancho y a lo alto. Lo que hay en ese sitio de la
    /// ventana no se mueve.
    pub fn zoom(&mut self, at: (f32, f32), by: P) {
        let at = (f64::from(at.0), f64::from(at.1));
        let here = self.map().value(at);
        let was = self.goal;
        let within = |by: f64, size: f64, at: f64| {
            by.clamp((CLOSEST * at.abs().max(1.0) / size).min(1.0), (FARTHEST / size).max(1.0))
        };
        let mut by = (within(by.0, was.wide, here.0), within(by.1, was.wide * was.tall, here.1), by.0 == by.1);
        // Si iban a la par, siguen a la par aunque uno llegue antes al final.
        if by.2 {
            let both = if by.0 < 1.0 || by.1 < 1.0 { by.0.max(by.1) } else { by.0.min(by.1) };
            (by.0, by.1) = (both, both);
        }
        self.goal.wide = was.wide * by.0;
        self.goal.tall = was.tall * by.1 / by.0;
        let there = Map { r: self.plane, view: self.goal }.value(at);
        self.goal.x += here.0 - there.0;
        self.goal.y += here.1 - there.1;
    }

    /// Lo que se ve a lo alto, del tamaño de las curvas.
    fn fit(&mut self) {
        let map = Map { r: self.plane, view: self.goal };
        let xs = (0..=self.plane.w as usize).map(|i| map.value((f64::from(self.plane.x) + i as f64, 0.0)).0);
        let xs: Vec<f64> = xs.collect();
        let mut ys = vec![];
        for (_, f) in self.drawn() {
            let mut f = f.along();
            ys.extend(xs.iter().map(|x| f(*x)).filter(|y| !y.is_nan()));
        }
        ys.sort_by(f64::total_cmp);
        // Lo que se dispara no manda.
        let part = |of: f64| ys.get((ys.len() as f64 * of) as usize).copied();
        let (Some(low), Some(high)) = (part(0.02), part(0.98)) else { return };
        self.goal.y = f64::midpoint(low, high);
        if high - low > 1e-9 * self.goal.y.abs() {
            let per = (high - low) / (0.76 * f64::from(self.plane.h.max(1.0)));
            self.goal.tall = per / map.per().0;
        }
    }

    /// Avanza hasta esta hora lo que se esté moviendo; de una vez, si no hay animaciones. Dice si le
    /// falta.
    pub fn step(&mut self, now: f64, animated: bool) -> bool {
        // El primer paso, sin esperar al siguiente cuadro.
        let past = self.last.map_or(0.008, |last| (now - last).clamp(0.0, 0.1));
        let view = self.view.toward(&self.goal, 1.0 - (-past / PACE).exp());
        let map = Map { r: self.plane, view };
        let (per, to) = (map.per(), Map { r: self.plane, view: self.goal }.per());
        // A menos de un pelo ya está.
        let sizes = ((to.0 / per.0).ln().abs()).max((to.1 / per.1).ln().abs()) < 1e-4;
        let places = ((self.goal.x - view.x) / per.0).hypot((self.goal.y - view.y) / per.1) < 0.05;
        if !animated || (sizes && places) {
            (self.view, self.last) = (self.goal, None);
            return false;
        }
        (self.view, self.last) = (view, Some(now));
        true
    }

    /// De cuál se enseñan los puntos notables: de la que se está escribiendo o, si ahí no hay nada que
    /// dibujar, de la última de antes.
    pub fn chosen(&self) -> Option<usize> {
        let all: Vec<usize> = self.drawn().into_iter().map(|(n, _)| n).collect();
        all.iter().rfind(|n| **n <= self.at).or(all.first()).copied()
    }

    /// Los puntos notables de la elegida.
    pub fn spots(&self) -> Vec<Spot> {
        let mut others = self.drawn();
        let chosen = self.chosen();
        let Some(this) = others.iter().position(|(n, _)| Some(*n) == chosen) else { return vec![] };
        let (_, f) = others.remove(this);
        self.map().spots(&f, &others)
    }

    /// Las que se dibujan, por donde pasan ahora. Mientras no cambie nada son las del último cuadro.
    pub fn traced(&self) -> Rc<[Traced]> {
        let (map, drawn) = (self.map(), self.drawn());
        let mut last = self.traces.borrow_mut();
        if let Some((at, all)) = &*last
            && *at == map
            && all.iter().map(|t| (t.curve, &t.formula)).eq(drawn.iter().map(|(n, f)| (*n, f)))
        {
            return all.clone();
        }
        let trace = |(curve, formula): (usize, Formula)| {
            let runs = map.trace(&mut formula.along());
            Traced { curve, formula, runs }
        };
        let all: Rc<[Traced]> = drawn.into_iter().map(trace).collect();
        *last = Some((map, all.clone()));
        all
    }

    /// Lo que hay bajo el puntero.
    pub fn under(&self, traced: &[Traced]) -> Option<Mark> {
        let p = self.pointer.filter(|p| self.plane.contains(p.0, p.1))?;
        let near = traced.iter().filter_map(|t| Some((t, nearest(&t.runs, p)?)));
        let (t, near) = near.min_by(|a, b| a.1.far.total_cmp(&b.1.far)).filter(|(_, near)| near.far < REACH)?;
        let map = self.map();

        // Si al lado hay un punto notable, ese.
        let others: Vec<_> =
            traced.iter().filter(|o| o.curve != t.curve).map(|o| (o.curve, o.formula.clone())).collect();
        let here = near.at.0 - f64::from(self.plane.x);
        let (first, last) = ((here - 12.0).max(0.0) as usize, (here + 12.0).min(f64::from(self.plane.w)) as usize);
        let spots = map.spots_from(&t.formula, &others, first, last.max(first + 2)).into_iter().filter_map(|s| {
            let at = map.place((s.x, s.y));
            let far = (at.0 - near.at.0).hypot(at.1 - near.at.1);
            // De varios en el mismo sitio, el que más dice.
            let says = match s.kind {
                Kind::Top | Kind::Bottom => 0,
                Kind::Cross(_) => 1,
                Kind::Zero => 2,
                Kind::Start => 3,
            };
            (far < STICKS).then_some(((far.round() as u32, says), s))
        });
        if let Some((_, s)) = spots.min_by_key(|(order, _)| *order) {
            return Some(Mark { curve: t.curve, kind: Some(s.kind), x: s.x, y: s.y });
        }

        let mut f = t.formula.along();
        let (mut x, mut y) = map.value(near.at);
        if (near.to.1 - near.from.1).abs() > near.to.0 - near.from.0 {
            // Muy empinada: la x que da esa altura.
            let (mut a, mut b) = (map.value(near.from).0, map.value(near.to).0);
            let up = near.to.1 < near.from.1;
            for _ in 0..50 {
                x = f64::midpoint(a, b);
                if (f(x) < y) == up { a = x } else { b = x }
            }
        }
        let exact = f(x);
        if !exact.is_nan() {
            y = exact;
        }
        Some(Mark { curve: t.curve, kind: None, x, y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Key, Marks};
    use std::f64::consts::{FRAC_PI_2, SQRT_2};

    const PLANE: RectF = RectF { x: 8.0, y: 44.0, w: 400.0, h: 240.0 };

    fn formula(text: &str) -> Formula {
        let mut c = Calc::with_x(16);
        assert!(c.paste(text, Marks { point: ',', group: Some('.') }), "{text}");
        c.angle = Angle::Radians;
        c.formula().unwrap()
    }

    fn map(x: f64, y: f64, wide: f64) -> Map {
        Map { r: PLANE, view: View { x, y, wide, tall: 1.0 } }
    }

    fn close(a: P, b: P, by: f64) -> bool {
        (a.0 - b.0).abs() <= by && (a.1 - b.1).abs() <= by
    }

    fn traced(m: &Map, text: &str) -> Runs {
        let f = formula(text);
        m.trace(&mut f.along())
    }

    #[test]
    fn el_plano_y_la_ventana() {
        let m = map(0.0, 0.0, 10.0);
        assert_eq!(m.per(), (0.05, 0.05));
        assert_eq!(m.place((0.0, 0.0)), (208.0, 164.0), "el centro");
        assert_eq!(m.place((10.0, 5.0)), (408.0, 64.0), "la derecha, y hacia arriba");
        let tall = Map { view: View { tall: 4.0, ..m.view }, ..m };
        assert_eq!(tall.place((10.0, 20.0)), (408.0, 64.0));
        for m in [m, tall, map(-3.7, 1e6, 0.001), map(1e9, -2.0, 1e7)] {
            for p in [(8.0, 44.0), (100.0, 200.0), (408.0, 284.0)] {
                assert!(close(m.place(m.value(p)), p, 1e-3), "{m:?}");
            }
        }
    }

    #[test]
    fn la_cuadricula_va_de_uno_dos_o_cinco() {
        let values = |lines: &[Line]| lines.iter().map(|l| (l.n, l.e)).collect::<Vec<_>>();
        // Un punto vale 0,05: a 60 puntos hay 3, y la siguiente es de 5 en 5.
        let (across, up) = map(0.0, 0.0, 10.0).grid((60.0, 30.0));
        assert_eq!(values(&across), [(-10, 0), (-5, 0), (0, 0), (5, 0), (10, 0)]);
        assert_eq!(values(&up), [(-6, 0), (-4, 0), (-2, 0), (0, 0), (2, 0), (4, 0), (6, 0)]);
        assert_eq!(across.iter().map(|l| l.at).collect::<Vec<_>>(), [8.0, 108.0, 208.0, 308.0, 408.0]);
        assert_eq!((up[0].at, up[6].at), (284.0, 44.0), "hacia arriba");
        for wide in [1e-6, 0.003, 0.4, 7.0, 12.0, 999.0, 3e8] {
            for x in [0.0, 5.5 * wide, -1000.0 * wide] {
                let m = map(x, 0.0, wide);
                let (across, _) = m.grid((60.0, 30.0));
                assert!((2..=7).contains(&across.len()), "{wide}: {across:?}");
                for pair in across.windows(2) {
                    let gap = pair[1].at - pair[0].at;
                    assert!((59.9..151.0).contains(&gap), "{wide}: {gap}");
                    let step = pair[1].n - pair[0].n;
                    assert!([1, 2, 5].contains(&step) && pair[0].e == pair[1].e, "{pair:?}");
                }
                for l in &across {
                    let v: f64 = format!("{}e{}", l.n, l.e).parse().unwrap();
                    assert!((m.place((v, 0.0)).0 - f64::from(l.at)).abs() < 0.01, "{l:?}");
                    assert!((8.0..=408.0).contains(&l.at));
                }
            }
        }
    }

    /// Las que no dan saltos: la línea va por encima de la curva de lado a lado, sin dejarse nada.
    #[test]
    fn la_linea_va_por_donde_la_curva() {
        for text in [
            "x",
            "-2x+3",
            "x^2-3x+2",
            "x^3-4x",
            "sen(x)",
            "3sen(4x)",
            "exp(-x²/2)*4",
            "abs(x)-2",
            "abs(x^2-4)",
            "atan(x)",
            "x^9/1000",
            "1000x",
            "100sen(x)",
            "1/(1+x²)",
            "∛(x)",
            "x^2*sen(3x)",
            "7",
        ] {
            for m in [map(0.0, 0.0, 10.0), map(1.3, 0.7, 2.0), map(-20.0, 3.0, 60.0)] {
                let f = formula(text);
                let runs = m.trace(&mut f.along());
                let near = |p: P| nearest(&runs, (p.0 as f32, p.1 as f32)).map_or(f64::MAX, |n| n.far);
                let (top, bottom) = (f64::from(PLANE.y), f64::from(PLANE.bottom()));
                // Todo lo que se ve de la curva tiene una línea encima.
                for i in 0..=4000 {
                    let x = 8.0 + 400.0 * f64::from(i) / 4000.0;
                    let y = m.place((0.0, f.at(m.value((x, 0.0)).0))).1;
                    if (top..=bottom).contains(&y) {
                        assert!(near((x, y)) < 0.3, "{text} en {x}, {y}: a {} de la línea", near((x, y)));
                    }
                }
                // Y ningún punto de la línea está donde no hay curva.
                for p in runs.iter().flatten() {
                    let (x, y) = (f64::from(p.0), f64::from(p.1));
                    let around = [-0.1, 0.0, 0.1].map(|d| m.place((0.0, f.at(m.value((x + d, 0.0)).0))).1);
                    let (low, high) = (
                        around.iter().copied().fold(f64::MAX, f64::min),
                        around.iter().copied().fold(f64::MIN, f64::max),
                    );
                    assert!((low - 0.3..=high + 0.3).contains(&y), "{text}: {p:?} y la curva por {around:?}");
                }
            }
        }
    }

    #[test]
    fn una_linea_tiene_los_puntos_justos() {
        let m = map(0.0, 0.0, 10.0);
        assert_eq!(traced(&m, "x/3"), [[(8.0, 230.66667), (408.0, 97.333336)]]);
        assert_eq!(traced(&m, "2").len(), 1);
        for (text, most) in [("x^2", 60), ("sen(x)", 160), ("100sen(x)", 200), ("x^3-4x", 120)] {
            let runs = traced(&m, text);
            let points: usize = runs.iter().map(Vec::len).sum();
            assert!(points <= most, "{text}: {points}");
            // Lo que se sale por arriba o por abajo no se dibuja, más que un poco.
            assert!(runs.iter().flatten().all(|p| (30.0..=300.0).contains(&p.1)), "{text}");
        }
    }

    /// Un salto no se tapa con una raya de arriba abajo.
    #[test]
    fn donde_da_un_salto_se_corta() {
        // Cuántos trozos se ven, y dónde están los saltos.
        for (text, runs, jumps) in [
            ("1/x", 2, vec![0.0]),
            ("tan(x)", 7, [-5.0, -3.0, -1.0, 1.0, 3.0, 5.0].map(|n| n * FRAC_PI_2).to_vec()),
            ("1/(x-0,013)", 2, vec![0.013]),
            ("abs(x)/x", 2, vec![0.0]),
            ("1/x²", 2, vec![0.0]),
            ("atan(1/x)", 2, vec![0.0]),
            ("(x²-9,5)/(x-3)", 2, vec![3.0]),
        ] {
            let m = map(0.0, 0.0, 10.0);
            let all = traced(&m, text);
            assert_eq!(all.len(), runs, "{text}: {all:?}");
            for jump in jumps {
                let x = m.place((jump, 0.0)).0 as f32;
                for pair in all.iter().flat_map(|r| r.windows(2)) {
                    let crosses = pair[0].0 < x - 0.001 && pair[1].0 > x + 0.001;
                    assert!(!crosses, "{text}: {pair:?} pasa por encima del salto en {x}");
                }
            }
        }
        // Escalones: cada uno, plano y suelto.
        let m = map(0.0, 0.0, 10.0);
        let steps = traced(&m, "piso(x)");
        assert!((11..=13).contains(&steps.len()), "{}", steps.len());
        assert!(steps.iter().all(|r| r.iter().all(|p| (p.1 - r[0].1).abs() < 0.01)), "{steps:?}");
        for step in &steps {
            assert!((step[step.len() - 1].0 - step[0].0 - 20.0).abs() < 0.1, "{step:?}");
        }
        let teeth = traced(&m, "xmod2");
        assert!((10..=11).contains(&teeth.len()), "{}", teeth.len());
    }

    #[test]
    fn empieza_donde_empieza_a_tener_valor() {
        let m = map(0.0, 0.0, 10.0);
        let ends = |text: &str| {
            let runs = traced(&m, text);
            assert_eq!(runs.len(), 1, "{text}: {runs:?}");
            let r = &runs[0];
            (r[0], r[r.len() - 1])
        };
        let near = |a: (f32, f32), b: P| (f64::from(a.0) - b.0).abs() < 0.05 && (f64::from(a.1) - b.1).abs() < 0.3;
        assert!(near(ends("√(x)").0, (208.0, 164.0)), "{:?}", ends("√(x)"));
        // Media circunferencia, con los dos lados de pie.
        let (a, b) = ends("√(9-x²)");
        assert!(near(a, m.place((-3.0, 0.0))) && near(b, m.place((3.0, 0.0))), "{a:?} {b:?}");
        let (a, b) = ends("asen(x)");
        assert!(near(a, m.place((-1.0, -FRAC_PI_2))) && near(b, m.place((1.0, FRAC_PI_2))), "{a:?} {b:?}");
        // El logaritmo baja hasta el borde.
        let a = ends("ln(x)").0;
        assert!((a.0 - 208.0).abs() < 0.1 && a.1 >= 284.0, "{a:?}");
        assert!(traced(&m, "√(-1-x²)").is_empty());
    }

    /// Las que se mueven más deprisa que los puntos de la ventana no tardan una eternidad.
    #[test]
    fn se_pregunta_lo_justo() {
        let m = map(0.0, 0.0, 10.0);
        for (text, most) in [
            ("x^2", 1000),
            ("sen(x)", 1000),
            ("tan(x)", 2000),
            ("piso(x)", 2000),
            ("sen(1/x)", 12000),
            ("sen(1000000x)", 12000),
            ("tan(100000x)", 12000),
            ("x*sen(x^9)", 12000),
        ] {
            let f = formula(text);
            let (mut along, mut asked) = (f.along(), 0);
            let runs = m.trace(&mut |x| {
                asked += 1;
                along(x)
            });
            assert!(asked <= most, "{text}: {asked}");
            assert!(!runs.is_empty() && runs.iter().all(|r| r.len() > 1), "{text}");
            for pair in runs.iter().flat_map(|r| r.windows(2)) {
                assert!(pair[0].0 <= pair[1].0, "{text}: siempre hacia la derecha");
            }
        }
    }

    fn spots(m: &Map, text: &str, others: &[&str]) -> Vec<(Kind, f64, f64)> {
        let others: Vec<_> = others.iter().enumerate().map(|(i, t)| (i + 1, formula(t))).collect();
        m.spots(&formula(text), &others).into_iter().map(|s| (s.kind, s.x, s.y)).collect()
    }

    fn same(got: &[(Kind, f64, f64)], want: &[(Kind, f64, f64)], what: &str) {
        let equal = got.len() == want.len()
            && got.iter().zip(want).all(|(a, b)| a.0 == b.0 && close((a.1, a.2), (b.1, b.2), 1e-6));
        assert!(equal, "{what}: {got:?} y no {want:?}");
    }

    #[test]
    fn los_puntos_notables() {
        use Kind::*;
        let m = map(0.0, 0.0, 10.0);
        let third = 1.0 / 3f64.sqrt();
        let high = 2.0 * third / 3.0;
        for (text, others, want) in [
            ("x-2", vec![], vec![(Zero, 2.0, 0.0), (Start, 0.0, -2.0)]),
            (
                "x^3-x",
                vec![],
                vec![
                    (Zero, -1.0, 0.0),
                    (Zero, 0.0, 0.0),
                    (Zero, 1.0, 0.0),
                    (Start, 0.0, 0.0),
                    (Top, -third, high),
                    (Bottom, third, -high),
                ],
            ),
            // Lo toca sin cortarlo.
            ("(x-1,7)²", vec![], vec![(Zero, 1.7, 0.0), (Start, 0.0, 2.89), (Bottom, 1.7, 0.0)]),
            (
                "abs(x+0,33)-1",
                vec![],
                vec![(Zero, -1.33, 0.0), (Zero, 0.67, 0.0), (Start, 0.0, -0.67), (Bottom, -0.33, -1.0)],
            ),
            // Empieza en el eje.
            ("√(x)", vec![], vec![(Zero, 0.0, 0.0), (Start, 0.0, 0.0)]),
            ("√(x-0,777)", vec![], vec![(Zero, 0.777, 0.0)]),
            ("ln(x)", vec![], vec![(Zero, 1.0, 0.0)]),
            // Un salto no es un corte, ni una punta que no llega a tocar es un máximo.
            ("1/x", vec![], vec![]),
            ("1/x²", vec![], vec![]),
            ("1/(x-0,013)²", vec![], vec![]),
            ("abs(x)/x", vec![], vec![]),
            ("piso(x)+0,5", vec![], vec![(Start, 0.0, 0.5)]),
            ("3", vec![], vec![(Start, 0.0, 3.0)]),
            // Con los ejes no hay cortes si está siempre en él.
            ("0*x", vec![], vec![(Start, 0.0, 0.0)]),
            (
                "x²",
                vec!["x+2", "-1-x²"],
                vec![
                    (Zero, 0.0, 0.0),
                    (Start, 0.0, 0.0),
                    (Bottom, 0.0, 0.0),
                    (Cross(1), -1.0, 1.0),
                    (Cross(1), 2.0, 4.0),
                ],
            ),
        ] {
            same(&spots(&m, text, &others), &want, text);
        }
        let got = spots(&m, "tan(x)", &[]);
        assert!(got.iter().all(|s| s.0 == Zero || s.0 == Start), "{got:?}");
        assert_eq!(got.len(), 8, "{got:?}");
        assert!(spots(&m, "xmod2", &[]).iter().all(|s| s.0 != Top), "no llega a dos");
    }

    #[test]
    fn solo_los_que_se_ven_y_si_no_son_demasiados() {
        let m = map(0.0, 0.0, 10.0);
        // El mínimo está en y = −25.
        assert!(spots(&m, "x²-25", &[]).iter().all(|s| s.0 == Kind::Zero));
        assert!(spots(&map(100.0, 0.0, 10.0), "x²", &[]).is_empty());
        assert_eq!(spots(&m, "sen(x)", &[]).len(), 7 + 1 + 3 + 3);
        assert!(spots(&map(0.0, 0.0, 1000.0), "sen(x)", &[]).len() <= 1);
        // De cerca se afina más.
        let m = map(1.4143, 0.0, 0.001);
        let got = spots(&m, "x²-2", &[]);
        assert!(got.len() == 1 && (got[0].1 - SQRT_2).abs() < 1e-14, "{got:?}");
    }

    #[test]
    fn lo_mas_cerca_del_puntero() {
        let runs: Runs = vec![vec![(0.0, 0.0), (10.0, 0.0)], vec![(20.0, 0.0), (20.0, 100.0)]];
        let near = nearest(&runs, (5.0, 3.0)).unwrap();
        assert!(close(near.at, (5.0, 0.0), 1e-6) && (near.far - 3.0).abs() < 1e-6);
        assert_eq!((near.from, near.to), ((0.0, 0.0), (10.0, 0.0)));
        let near = nearest(&runs, (24.0, 60.0)).unwrap();
        assert!(close(near.at, (20.0, 60.0), 1e-6) && (near.far - 4.0).abs() < 1e-6);
        assert_eq!((near.from, near.to), ((20.0, 0.0), (20.0, 100.0)));
        assert!(close(nearest(&runs, (-3.0, -4.0)).unwrap().at, (0.0, 0.0), 1e-6));
        assert!(nearest(&vec![], (0.0, 0.0)).is_none());
    }

    #[test]
    fn el_puntero_se_pega_a_la_curva() {
        let mut g = graph();
        typed(&mut g, "x²");
        let under = |g: &Graph| g.under(&g.traced());
        assert_eq!(under(&g), None, "no hay puntero");
        // x = 1,5 cae en 238, y 2,25 en 119.
        g.pointer = Some((240.0, 118.0));
        let m = under(&g).unwrap();
        assert!((m.curve, m.kind) == (0, None) && (m.y - m.x * m.x).abs() < 1e-9, "{m:?}");
        let (x, y) = g.map().place((m.x, m.y));
        assert!((x - 240.0).hypot(y - 118.0) < 3.0, "{m:?}");
        // Cerca de uno notable, va a él. El mínimo dice más que el corte con los ejes.
        g.pointer = Some((213.0, 160.0));
        let m = under(&g).unwrap();
        assert!(m.kind == Some(Kind::Bottom) && close((m.x, m.y), (0.0, 0.0), 1e-6), "{m:?}");
        // Lejos de todas, nada.
        g.pointer = Some((40.0, 270.0));
        assert_eq!(under(&g), None);
        // La más cercana de las dos, y donde se cruzan.
        g.act(Act::Next);
        typed(&mut g, "2-x");
        g.pointer = Some((148.0, 68.0));
        let m = under(&g).unwrap();
        assert!(m.curve == 1 && (m.y - 2.0 + m.x).abs() < 1e-9, "{m:?}");
        g.pointer = Some((230.0, 142.0));
        let m = under(&g).unwrap();
        assert!(matches!(m.kind, Some(Kind::Cross(_))) && close((m.x, m.y), (1.0, 1.0), 1e-6), "{m:?}");
    }

    /// En una muy empinada, un pelo de lado es mucho de alto: manda la altura del puntero.
    #[test]
    fn el_puntero_en_una_muy_empinada() {
        type Back = fn(f64) -> f64;
        let all: [(&str, Back); 3] =
            [("1000x", |y| y / 1000.0), ("exp(30x)-3", |y| (y + 3.0).ln() / 30.0), ("tan(x)", f64::atan)];
        for (text, back) in all {
            let mut g = graph();
            typed(&mut g, text);
            for y in [60.0, 90.0, 120.0, 150.0] {
                let beside = g.map().place((back(g.map().value((0.0, y)).1), 0.0)).0 + 1.0;
                g.pointer = Some((beside as f32, y as f32));
                let m = g.under(&g.traced()).unwrap();
                let at = g.map().place((m.x, m.y));
                assert!(m.kind.is_none() && (at.1 - y).abs() < 0.5, "{text} a {y}: {m:?} está en {at:?}");
                assert!((formula(text).at(m.x) - m.y).abs() < 1e-9 * m.y.abs().max(1.0), "{text}: {m:?}");
            }
        }
        // Donde empieza no se queda sin valor.
        let mut g = graph();
        typed(&mut g, "√(x-0,777)+1");
        g.pointer = Some((210.0, 150.0));
        let m = g.under(&g.traced()).unwrap();
        assert!(close((m.x, m.y), (0.777, 1.0), 0.05), "{m:?}");
    }

    #[test]
    fn los_numeros_se_redondean_a_lo_que_se_distingue() {
        for (v, fine, want) in [
            (FRAC_PI_2, 5e-5, "1.5708"),
            (0.1 + 0.2, 5e-5, "0.3"),
            (-1e-17, 5e-5, "0"),
            (-0.6666666, 5e-3, "-0.667"),
            (1_234_567.89, 1000.0, "1235000"),
            (1_234_567.89, 0.5, "1234567.9"),
            (SQRT_2, 1e-14, "1.41421356237310"),
            (2.5e-9, 1e-13, "0.0000000025"),
            (7e13, 1e6, "70000000000000"),
        ] {
            let got = rounded(v, fine);
            assert_eq!(got, Num::parse(want).unwrap(), "{v} de {fine} en {fine}: {got:?}");
        }
        assert!(!rounded(-1e-17, 5e-5).is_negative());
    }

    fn graph() -> Graph {
        Graph { plane: PLANE, rows: 3, ..Graph::new() }
    }

    fn typed(g: &mut Graph, text: &str) {
        for c in text.chars() {
            assert!(g.calc_mut().typed(c), "«{c}» de «{text}»");
            g.tidy();
        }
    }

    #[test]
    fn siempre_hay_sitio_para_otra() {
        let mut g = graph();
        assert_eq!((g.curves.len(), g.at, g.drawn().len()), (1, 0, 0));
        typed(&mut g, "x²");
        assert_eq!((g.curves.len(), g.at), (2, 0));
        g.act(Act::Next);
        typed(&mut g, "sen(x)");
        g.act(Act::Next);
        typed(&mut g, "3");
        assert_eq!((g.curves.len(), g.at), (4, 2));
        assert_eq!(g.drawn().iter().map(|(n, _)| *n).collect::<Vec<_>>(), [0, 1, 2]);
        // Cada una con su color, y lo conserva cuando se quita otra.
        assert_eq!(g.curves.iter().map(|c| c.color).collect::<Vec<_>>(), [0, 1, 2, 3]);
        g.act(Act::Remove(1));
        assert_eq!(g.curves.iter().map(|c| c.color).collect::<Vec<_>>(), [0, 2, 3]);
        assert_eq!(g.at, 1, "se sigue en la misma");
        g.act(Act::Edit(2));
        typed(&mut g, "x");
        assert_eq!(g.curves.iter().map(|c| c.color).collect::<Vec<_>>(), [0, 2, 3, 1], "el que quedó libre");
        // Una que se deja vacía por el camino sobra.
        g.act(Act::Edit(1));
        g.calc_mut().press(Key::Clear);
        g.tidy();
        assert_eq!(g.curves.len(), 4, "mientras se escribe en ella, no");
        g.act(Act::Next);
        assert_eq!((g.curves.len(), g.at), (3, 1));
        assert_eq!(g.calc().line().0.len(), 1);
        // Hasta ocho.
        while g.curves.len() < MOST {
            g.act(Act::Edit(g.curves.len() - 1));
            typed(&mut g, "x+1");
        }
        g.act(Act::Edit(MOST - 1));
        typed(&mut g, "x");
        g.act(Act::Next);
        assert_eq!((g.curves.len(), g.at), (MOST, MOST - 1));
        let mut colors: Vec<usize> = g.curves.iter().map(|c| c.color).collect();
        colors.sort_unstable();
        assert_eq!(colors, (0..MOST).collect::<Vec<_>>());
        // Quitarlas todas deja una vacía.
        for _ in 0..MOST + 2 {
            g.act(Act::Remove(0));
        }
        assert_eq!((g.curves.len(), g.at, g.calc().line().0.len()), (1, 0, 0));
        // Lo que no existe no hace nada.
        for act in [Act::Edit(9), Act::Show(9), Act::Remove(9), Act::Previous, Act::Point(5)] {
            g.act(act);
            assert_eq!((g.curves.len(), g.at), (1, 0));
        }
    }

    #[test]
    fn la_que_se_escribe_se_ve_en_la_lista() {
        let mut g = graph();
        for _ in 0..6 {
            typed(&mut g, "x");
            g.act(Act::Next);
            assert!((g.first..g.first + g.rows).contains(&g.at), "{} desde {}", g.at, g.first);
        }
        assert_eq!((g.curves.len(), g.at, g.first), (7, 6, 4));
        for _ in 0..6 {
            g.act(Act::Previous);
            assert!((g.first..g.first + g.rows).contains(&g.at));
        }
        assert_eq!(g.first, 0);
        // Con la rueda se mira el resto sin dejar de escribir en la misma, y sin pasarse.
        g.roll(2);
        assert_eq!((g.first, g.at), (2, 0));
        g.roll(99);
        assert_eq!(g.first, 4);
        g.roll(-99);
        assert_eq!(g.first, 0);
        g.roll(3);
        typed(&mut g, "+1");
        assert_eq!(g.first, 0, "al escribir vuelve a verse");
    }

    /// Si la ventana encoge, la que se escribe sigue a la vista; si crece, no queda hueco debajo.
    #[test]
    fn los_puntos_son_de_la_que_se_escribe_o_de_la_ultima() {
        let mut g = Graph::new();
        g.place(PLANE, 3);
        assert_eq!((g.chosen(), g.spots().len()), (None, 0));
        for text in ["x-1", "x^2-4", "x-3"] {
            g.calc_mut().paste(text, Marks { point: ',', group: None });
            g.tidy();
            g.act(Act::Next);
        }
        let zeros = |g: &Graph| g.spots().iter().filter(|s| s.kind == Kind::Zero).count();
        // En la vacía, de la que acaba de escribirse.
        assert_eq!((g.at, g.chosen(), zeros(&g)), (3, Some(2), 1));
        g.act(Act::Edit(1));
        assert_eq!((g.chosen(), zeros(&g)), (Some(1), 2));
        // Si no se dibuja, de la de antes; y si no hay ninguna antes, de la que haya.
        g.act(Act::Show(1));
        assert_eq!((g.chosen(), zeros(&g)), (Some(0), 1));
        g.act(Act::Show(0));
        assert_eq!(g.chosen(), Some(2));
        g.act(Act::Show(2));
        assert_eq!(g.chosen(), None);
    }

    #[test]
    fn la_lista_cambia_de_tamano() {
        let mut g = graph();
        for _ in 0..7 {
            typed(&mut g, "x");
            g.act(Act::Next);
        }
        g.place(PLANE, 2);
        assert_eq!((g.at, g.first), (7, 6));
        g.place(PLANE, 5);
        assert_eq!(g.first, 3);
        // Sin cambiar de tamaño, no toca lo que se ha movido con la rueda.
        g.roll(-3);
        g.place(PLANE, 5);
        assert_eq!(g.first, 0);
    }

    /// Con el puntero encima se dibuja un cuadro tras otro, y las curvas son las mismas.
    #[test]
    fn solo_se_trazan_otra_vez_si_cambian() {
        let mut g = graph();
        for text in ["x^2", "sen(x)"] {
            typed(&mut g, text);
            g.act(Act::Next);
        }
        let mut last = g.traced();
        assert_eq!(last.len(), 2);
        g.pointer = Some((100.0, 100.0));
        assert!(Rc::ptr_eq(&last, &g.traced()));
        type Change = (&'static str, fn(&mut Graph));
        let changes: [Change; 6] = [
            ("arrastrar", |g| g.drag((3.0, 0.0))),
            ("otro sitio", |g| g.place(RectF { w: 300.0, ..PLANE }, 3)),
            ("grados", |g| g.set_angle(Angle::Degrees)),
            ("esconder", |g| g.act(Act::Show(0))),
            ("escribir", |g| typed(g, "x")),
            ("quitar", |g| g.act(Act::Remove(1))),
        ];
        for (what, change) in changes {
            change(&mut g);
            let now = g.traced();
            assert!(!Rc::ptr_eq(&last, &now), "{what}");
            assert!(Rc::ptr_eq(&now, &g.traced()), "{what}");
            let same = g.clone();
            *same.traces.borrow_mut() = None;
            let again = same.traced();
            let all = |t: &[Traced]| t.iter().map(|t| (t.curve, t.runs.clone())).collect::<Vec<_>>();
            assert_eq!(all(&now), all(&again), "{what}");
            last = now;
        }
    }

    #[test]
    fn se_esconden_y_se_cambia_el_angulo() {
        let mut g = graph();
        typed(&mut g, "sen(x)");
        g.act(Act::Next);
        typed(&mut g, "x");
        assert!((g.drawn()[0].1.at(1.0) - 1f64.sin()).abs() < 1e-12, "en radianes");
        g.set_angle(Angle::Degrees);
        assert!((g.drawn()[0].1.at(90.0) - 1.0).abs() < 1e-12);
        g.act(Act::Show(0));
        assert_eq!(g.drawn().iter().map(|(n, _)| *n).collect::<Vec<_>>(), [1]);
        g.act(Act::Show(0));
        assert_eq!(g.drawn().len(), 2);
        // Las que se escriban después, igual.
        g.act(Act::Next);
        typed(&mut g, "sen(x)");
        assert!((g.drawn()[2].1.at(90.0) - 1.0).abs() < 1e-12);
        // A medio escribir se dibuja lo que lleve, y si no dice nada, nada.
        g.calc_mut().press(Key::Clear);
        g.calc_mut().typed('s');
        assert_eq!(g.drawn().len(), 2);
    }

    /// Lo que se ve, ya quieto.
    fn settled(g: &mut Graph) -> View {
        let mut now = 100.0;
        while g.step(now, true) {
            now += 0.016;
            assert!(now < 102.0, "no acaba de llegar");
        }
        g.view
    }

    #[test]
    fn se_acerca_hacia_el_puntero() {
        let mut g = graph();
        let p = (300.0, 100.0);
        let under = |g: &Graph| g.map().value((300.0, 100.0));
        let before = under(&g);
        g.zoom(p, (0.8, 0.8));
        assert_eq!(g.view, View::default(), "no se mueve hasta el siguiente cuadro");
        let mut last = g.view.wide;
        let mut now = 5.0;
        while g.step(now, true) {
            now += 0.016;
            assert!(close(under(&g), before, 1e-9), "lo de debajo no se mueve: {:?}", under(&g));
            assert!(g.view.wide < last && g.view.wide > 8.0, "{} después de {last}", g.view.wide);
            last = g.view.wide;
        }
        assert!((g.view.wide - 8.0).abs() < 1e-9 && close(under(&g), before, 1e-9));
        assert!((0.1..0.5).contains(&(now - 5.0)), "{now}");
        // Sin animaciones, de una vez.
        g.zoom(p, (1.25, 1.25));
        assert!(!g.step(now, false));
        assert!((g.view.wide - 10.0).abs() < 1e-9);
        // Solo a lo ancho, o solo a lo alto.
        g.zoom(p, (0.5, 1.0));
        let v = settled(&mut g);
        assert!((v.wide - 5.0).abs() < 1e-9 && (v.tall - 2.0).abs() < 1e-9 && close(under(&g), before, 1e-9));
        g.zoom(p, (1.0, 0.5));
        let v = settled(&mut g);
        assert!((v.wide - 5.0).abs() < 1e-9 && (v.tall - 1.0).abs() < 1e-9 && close(under(&g), before, 1e-9));
        // Varias seguidas se suman aunque la primera no haya acabado.
        g.act(Act::Home);
        settled(&mut g);
        for i in 0..5 {
            g.act(Act::Nearer);
            g.step(200.0 + f64::from(i) * 0.01, true);
        }
        let near = settled(&mut g).wide;
        for _ in 0..5 {
            g.act(Act::Farther);
        }
        assert!(near < 5.0 && (settled(&mut g).wide - 10.0).abs() < 1e-9);
    }

    #[test]
    fn ni_tan_cerca_ni_tan_lejos_que_no_se_vea_nada() {
        for x in [0.0, 12345.0] {
            let mut g = graph();
            typed(&mut g, "x");
            (g.view.x, g.goal.x) = (x, x);
            for by in [0.01, 100.0] {
                for _ in 0..60 {
                    g.zoom((208.0, 164.0), (by, by));
                }
                let v = settled(&mut g);
                assert!(v.wide > 0.0 && v.wide.is_finite() && (v.x - x).abs() < 1.0 + v.wide, "{v:?}");
                let (across, up) = g.map().grid((60.0, 30.0));
                assert!(across.len() > 1 && up.len() > 1, "{v:?}");
                assert_eq!(g.map().trace(&mut |x| x - v.x + v.y).len(), 1, "{v:?}");
            }
        }
    }

    #[test]
    fn se_arrastra_y_se_vuelve() {
        let mut g = graph();
        g.drag((40.0, -20.0));
        assert_eq!((g.view.x, g.view.y), (-2.0, -1.0), "sin esperar a nada");
        assert!(!g.step(1.0, true));
        g.act(Act::Move(1, -2));
        let v = settled(&mut g);
        assert!(close((v.x, v.y), (0.0, -1.0 - 0.2 * 12.0), 1e-9), "{v:?}");
        // Arrastrar a medio acercarse se queda con lo que se ve.
        g.act(Act::Nearer);
        g.step(300.0, true);
        g.step(300.02, true);
        let wide = g.view.wide;
        g.drag((1.0, 0.0));
        assert!(!g.step(300.04, true) && g.view.wide == wide);
        g.act(Act::Home);
        assert_eq!(settled(&mut g), View::default());
    }

    #[test]
    fn se_ajusta_a_lo_que_hay() {
        for (text, low, high) in [("1000sen(x)", -1000.0, 1000.0), ("x²", 0.0, 100.0), ("x/1000", -0.01, 0.01)] {
            let mut g = graph();
            typed(&mut g, text);
            g.act(Act::Fit);
            settled(&mut g);
            assert_eq!((g.view.x, g.view.wide), (0.0, 10.0), "{text}: a lo ancho, lo mismo");
            let (a, b) = (g.map().place((0.0, high)).1, g.map().place((0.0, low)).1);
            assert!((44.0..90.0).contains(&a) && (238.0..=284.0).contains(&b), "{text}: de {a} a {b}");
        }
        // Lo que se va al infinito no manda, y lo que no sube ni baja se queda en medio.
        let mut g = graph();
        typed(&mut g, "tan(x)");
        g.act(Act::Fit);
        let v = settled(&mut g);
        assert!((0.1..20.0).contains(&v.tall), "{v:?}");
        let mut g = graph();
        typed(&mut g, "5000");
        g.act(Act::Fit);
        let v = settled(&mut g);
        assert_eq!((v.y, v.tall), (5000.0, 1.0));
        // Sin nada que ver no cambia nada.
        let mut g = graph();
        g.act(Act::Fit);
        assert_eq!(settled(&mut g), View::default());
    }

    #[test]
    fn se_ensena_el_punto_que_se_pide() {
        let mut g = graph();
        typed(&mut g, "(x-3)²-2");
        let spots = g.spots();
        let n = spots.iter().position(|s| s.kind == Kind::Bottom).unwrap();
        g.act(Act::Point(n));
        let shown = g.shown.unwrap();
        assert!(shown.kind == Kind::Bottom && close((shown.x, shown.y), (3.0, -2.0), 1e-6));
        // Hasta que se hace otra cosa.
        g.act(Act::Nearer);
        assert!(g.shown.is_some(), "acercarse a él no lo quita");
        typed(&mut g, "+1");
        assert!(g.shown.is_none());
    }
}
