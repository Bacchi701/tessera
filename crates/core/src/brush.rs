//! Lo que se repite al dibujar una ventana: textos, botones y barras, y qué se hace al pulsar cada cosa.

use crate::command::Command;
use crate::panels::{Look, glyph};
use crate::ui::{Align, Color, Measure, RectF, Scene};

/// Lo que se redondean los botones, y lo mínimo que mide la marca de una barra.
pub const ROUND: f32 = 6.0;
pub const SHORT: f32 = 30.0;

/// En una barra que mide eso, dónde empieza la marca y cuánto mide: `at` es por dónde va, y `seen`, cuánto se ve de todo,
/// de 0 a 1.
pub(crate) fn mark(long: f32, (at, seen): (f32, f32)) -> (f32, f32) {
    let own = (long * seen).max(SHORT).min(long);
    ((long - own) * at, own)
}

/// Lo que dice un botón: un texto o el nombre de un símbolo.
#[derive(Clone, Copy)]
pub enum Face<'a> {
    Text(&'a str),
    Symbol(&'a str),
}

/// Lo que se va dibujando, y a qué corresponde cada cosa que se puede pulsar.
pub struct Brush<'a, A> {
    pub look: &'a Look,
    pub measure: &'a dyn Measure,
    pub s: Scene,
    pub acts: Vec<A>,
}

impl<'a, A> Brush<'a, A> {
    /// Con el fondo de la ventana.
    pub fn new(look: &'a Look, measure: &'a dyn Measure, room: (f32, f32)) -> Self {
        let mut s = Scene::default();
        s.rect(RectF::new(0.0, 0.0, room.0, room.1), 0.0, look.background);
        Self { look, measure, s, acts: vec![] }
    }

    fn command(&mut self, act: A) -> Command {
        self.acts.push(act);
        Command::Pick(self.acts.len() - 1)
    }

    /// Lo que se dibuje a continuación se puede pulsar.
    pub fn click(&mut self, r: RectF, act: A) {
        let c = self.command(act);
        self.s.click(r, ROUND, c);
    }

    /// Un hueco en el que cuenta dónde se pulsa.
    pub fn area(&mut self, r: RectF, act: A) {
        let c = self.command(act);
        self.s.area(r, c);
    }

    pub fn text(&mut self, r: RectF, text: &str, size: f32, color: Color, align: Align) {
        self.s.text(r, text, &self.look.font(size, 400), color, align);
    }

    pub fn symbol(&mut self, r: RectF, name: &str, size: f32, color: Color) {
        self.s.text(r, glyph(name), &self.look.symbols(size), color, Align::Center);
    }

    /// Lo que mide un texto a lo ancho.
    pub fn wide(&self, text: &str, size: f32) -> f32 {
        self.measure.text(text, &self.look.font(size, 400)).0.ceil()
    }

    /// Un botón. Con `on`, está puesto.
    pub fn cap(&mut self, r: RectF, face: Face, act: A, on: bool) {
        let k = self.look;
        if on {
            self.s.rect(r, ROUND, k.accent.faded(0.28));
        } else if matches!(face, Face::Text(_)) {
            self.s.rect(r, ROUND, k.text.faded(0.055));
        }
        self.click(r, act);
        let color = if on { k.ink() } else { k.text };
        match face {
            Face::Text(t) => self.text(r, t, 13.0, color, Align::Center),
            Face::Symbol(name) => self.symbol(r, name, 12.0, color),
        }
    }

    /// Una raya de lado a lado, o de arriba abajo.
    pub fn line(&mut self, r: RectF) {
        self.s.rect(r, 0.0, self.look.text.faded(0.08));
    }

    /// El hueco de un campo. Con `on`, se está escribiendo en él.
    pub fn field(&mut self, r: RectF, on: bool) {
        let k = self.look;
        self.s.rect(r, ROUND, if on { k.accent.faded(0.9) } else { k.text.faded(0.12) });
        // El color del borde no se ve por dentro.
        self.s.rect(r.inset(1.0), ROUND - 1.0, if on { k.solid() } else { k.background });
        self.s.rect(r.inset(1.0), ROUND - 1.0, k.card);
    }

    /// Una barra para desplazarse, que se puede pulsar en toda ella. `mark` es por dónde va, y `seen`, lo que
    /// se ve de ella.
    pub fn bar(&mut self, all: RectF, mark: RectF, seen: RectF, act: A) {
        if mark.area() > 0.0 {
            self.area(all, act);
            self.s.rect(seen, seen.w.min(seen.h) / 2.0, self.look.text.faded(0.25));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::tests::{Mono, paints};
    use crate::ui::{Flow, Op};

    const HERE: RectF = RectF { x: 10.0, y: 20.0, w: 100.0, h: 30.0 };

    fn rect(rect: RectF, radius: f32, color: Color) -> Op {
        Op::Rect { rect, radius, color }
    }

    /// Un sitio que se pulsa: dónde, con qué esquinas, si brilla y lo que hace.
    type Spot = (RectF, f32, bool, &'static str);

    /// Lo que pinta algo, sin el fondo, y lo que se puede pulsar.
    fn draws(paint: impl FnOnce(&mut Brush<&'static str>)) -> (Vec<Op>, Vec<Spot>) {
        draws_as(&paints(), paint)
    }

    fn draws_as(k: &Look, paint: impl FnOnce(&mut Brush<&'static str>)) -> (Vec<Op>, Vec<Spot>) {
        let mut b = Brush::new(k, &Mono, (300.0, 200.0));
        assert_eq!(b.s.ops, [rect(RectF::new(0.0, 0.0, 300.0, 200.0), 0.0, k.background)]);
        paint(&mut b);
        let spots = b.s.hits.iter().zip(&b.acts).enumerate().map(|(n, (h, act))| {
            assert_eq!(h.command, Command::Pick(n));
            (h.rect, h.radius, h.glows, *act)
        });
        let spots: Vec<_> = spots.collect();
        assert_eq!((spots.len(), b.s.hits.len()), (b.acts.len(), b.acts.len()));
        (b.s.ops.split_off(1), spots)
    }

    #[test]
    fn cada_cosa_sabe_lo_que_hace() {
        let other = RectF { y: 60.0, ..HERE };
        let (ops, spots) = draws(|b| {
            b.click(HERE, "una");
            b.area(other, "otra");
        });
        assert!(ops.is_empty());
        assert_eq!(spots, [(HERE, ROUND, true, "una"), (other, 0.0, false, "otra")]);
    }

    #[test]
    fn un_boton_se_ve_puesto_o_sin_poner() {
        let k = paints();
        let word = |text: &str, font, color| {
            let (text, flow) = (text.to_string(), Flow::Line(Align::Center));
            Op::Text { rect: HERE, text, font, color, flow }
        };
        let cap = |face, on| {
            let (ops, spots) = draws(|b| b.cap(HERE, face, "una", on));
            assert_eq!(spots, [(HERE, ROUND, true, "una")]);
            ops
        };
        let (letters, signs) = (k.font(13.0, 400), k.symbols(12.0));
        let off = rect(HERE, ROUND, k.text.faded(0.055));
        assert_eq!(cap(Face::Text("Hola"), false), [off, word("Hola", letters.clone(), k.text)]);
        let on = || rect(HERE, ROUND, k.accent.faded(0.28));
        assert_eq!(cap(Face::Text("Hola"), true), [on(), word("Hola", letters, k.ink())]);
        // Un símbolo suelto no lleva fondo hasta que está puesto.
        assert_eq!(cap(Face::Symbol("add"), false), [word(&glyph("add"), signs.clone(), k.text)]);
        assert_eq!(cap(Face::Symbol("add"), true), [on(), word(&glyph("add"), signs, k.ink())]);
    }

    #[test]
    fn el_campo_y_las_rayas() {
        let k = paints();
        let (inner, round) = (HERE.inset(1.0), ROUND - 1.0);
        for (on, edge) in [(true, k.accent.faded(0.9)), (false, k.text.faded(0.12))] {
            let (ops, _) = draws(|b| b.field(HERE, on));
            assert_eq!(ops, [rect(HERE, ROUND, edge), rect(inner, round, k.background), rect(inner, round, k.card)]);
        }
        let (ops, _) = draws(|b| b.line(HERE));
        assert_eq!(ops, [rect(HERE, 0.0, k.text.faded(0.08))]);
    }

    /// Con vidrio, el fondo apenas tapa: en el campo en el que se escribe, el color del borde se vería por
    /// dentro y no se distinguiría lo elegido. Los demás dejan ver el vidrio.
    #[test]
    fn el_campo_sobre_vidrio() {
        let k = paints().over_glass(0.2);
        assert!(k.background.a < 60);
        for (on, ground) in [(true, paints().background), (false, k.background)] {
            let (ops, _) = draws_as(&k, |b| b.field(HERE, on));
            let inner = |color| rect(HERE.inset(1.0), ROUND - 1.0, color);
            assert_eq!(ops[1..], [inner(ground), inner(k.card)]);
        }
    }

    /// Se pulsa en toda ella, y se ve solo la marca, de puntas redondas.
    #[test]
    fn una_barra() {
        let k = paints();
        let all = RectF::new(280.0, 0.0, 12.0, 200.0);
        let (mark, seen) = (RectF::new(280.0, 10.0, 12.0, 50.0), RectF::new(284.0, 10.0, 4.0, 50.0));
        let (ops, spots) = draws(|b| b.bar(all, mark, seen, "una"));
        assert_eq!(ops, [rect(seen, 2.0, k.text.faded(0.25))]);
        assert_eq!(spots, [(all, 0.0, false, "una")]);
        // Cuando todo cabe no hay barra.
        let (ops, spots) = draws(|b| b.bar(all, RectF { h: 0.0, ..mark }, seen, "una"));
        assert!(ops.is_empty() && spots.is_empty());
    }

    #[test]
    fn lo_que_mide_un_texto_es_entero() {
        let k = paints();
        let b = Brush::<&str>::new(&k, &Mono, (300.0, 200.0));
        assert_eq!((b.wide("abc", 13.0), b.wide("abcd", 13.0)), (20.0, 26.0));
    }
}
