//! Lo que se repite al dibujar una ventana: textos, botones y barras, y qué se hace al pulsar cada cosa.

use crate::command::Command;
use crate::panels::{Look, glyph};
use crate::ui::{Align, Color, Measure, RectF, Scene};

/// Lo que se redondean los botones, y lo mínimo que mide la marca de una barra.
pub const ROUND: f32 = 6.0;
pub const SHORT: f32 = 30.0;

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
        self.s.rect(r.inset(1.0), ROUND - 1.0, k.background);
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
