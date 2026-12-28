//! Un hueco en el que se escribe: lo que hacen en él el teclado y el ratón, y cómo se pinta. Sirve para
//! una hoja entera y para un campo de una línea.
//!
//! El ratón llega en puntos, contando desde la esquina del hueco.

use crate::anim::Track;
use crate::find::Finder;
use crate::page::{Move, Page, Shape, Spot, Typist, View};
use crate::spell::{Mark, Spell};
use crate::text::{Eol, Text, is_over};
use crate::ui::{Color, Flow, Font, Op, RectF, Scene, Scroll};
use crate::writer::Writer;
use std::borrow::Cow;
use std::ops::Range;

/// Cómo se pinta.
pub struct Ink<'a> {
    pub font: &'a Font,
    pub text: Color,
    /// El fondo de lo elegido.
    pub picked: Color,
    /// El cursor, si toca que se vea.
    pub caret: Option<Color>,
    /// Lo que se está buscando, y el fondo de cada sitio en el que está.
    pub found: Option<(&'a Finder, Color)>,
    /// Lo que se sabe de cómo están escritas las palabras, y con qué color se subrayan.
    pub wrong: Option<(&'a Spell, Color)>,
}

/// De qué en qué se elige con el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Letter,
    Word,
    Line,
}

/// Lo que está haciendo el ratón mientras se tiene pulsado.
#[derive(Default)]
enum Hand {
    #[default]
    Idle,
    /// Elige desde esa parte hasta donde está.
    Picks { from: Range<usize>, by: Unit },
    /// Se ha pulsado en lo elegido: puede ser un clic o que se lo quieran llevar.
    Holds { at: (f32, f32) },
    /// Se lo lleva, y de momento caería ahí.
    Carries { to: Spot },
}

/// El grueso del cursor, en puntos.
const CARET: f32 = 1.0;
/// Lo que hay que mover el ratón para que no sea un clic.
const STEP: f32 = 4.0;
/// Lo que asoma por cada lado: hay letras que se salen de su hueco, y el cursor puede ir justo al final.
const SIDE: f32 = 4.0;
/// Lo que puede haberse desplazado la lista antes de volver a contar desde cero, en píxeles. Con números
/// más grandes los renglones dejarían de caer en píxeles enteros.
const FAR: i32 = 10_000;

pub struct Pad {
    pub writer: Writer,
    page: Page,
    shape: Shape,
    /// Al final de un renglón, y no al principio del que sigue.
    late: bool,
    /// La distancia que se conserva al subir y bajar.
    goal: Option<f32>,
    hand: Hand,
    /// Dónde está el ratón mientras se tiene pulsado.
    mouse: (f32, f32),
    /// Lo que se desplaza poco a poco, en píxeles, y cuánto va ya.
    glide: Track,
    done: i32,
    /// Se está pasando de página: al acabar tiene que verse el cursor.
    turning: bool,
    /// El cursor se ha puesto sin saber si se ve: hay que enseñarlo.
    is_lost: bool,
    /// Se veía la última vez que se pintó.
    is_seen: bool,
    /// La hora del último cuadro, si sigue moviéndose.
    since: Option<f64>,
    /// Lo que ha subido la lista en la que se pinta, en píxeles: así cada renglón sigue en su sitio de
    /// ella y al desplazarse no hay que volver a pintarlo.
    by: i32,
}

/// Lo marcado en un trozo, contando desde el principio del texto.
fn marks(spell: &Spell, text: &Text, piece: &Range<usize>) -> Vec<Mark> {
    let mut all = spell.marks(&text.read(piece.clone()));
    for m in &mut all {
        m.at = piece.start + m.at.start..piece.start + m.at.end;
    }
    all
}

impl Pad {
    pub fn new(text: Text, eol: Eol) -> Self {
        Self {
            writer: Writer::new(text, eol),
            page: Page::default(),
            shape: Shape::default(),
            late: false,
            goal: None,
            hand: Hand::Idle,
            mouse: (0.0, 0.0),
            glide: Track::new(0.0),
            done: 0,
            turning: false,
            is_lost: false,
            is_seen: false,
            since: None,
            by: 0,
        }
    }

    /// Pone otro texto en lugar del que había.
    pub fn load(&mut self, text: Text) {
        *self = Self { shape: self.shape, ..Self::new(text, Eol::Crlf) };
    }

    /// Lo que dice ahora su archivo, que lo ha cambiado otro. El cursor y lo que se ve siguen donde estaban.
    pub fn renew(&mut self, text: Text) {
        self.stop();
        self.writer.renew(text);
        self.hand = Hand::Idle;
    }

    /// Vuelve a elegir desde un sitio hasta otro, que es donde queda el cursor. Se verá en cuanto se
    /// pinte.
    pub fn recall(&mut self, from: usize, head: usize) {
        self.place(from.into(), false);
        self.place(head.into(), true);
        self.is_lost = true;
    }

    /// Cambia lo que cabe. Si se estaba viendo el cursor, se sigue viendo.
    pub fn fit(&mut self, shape: Shape) {
        self.is_lost |= self.is_seen && shape != self.shape;
        self.shape = shape;
    }

    pub fn view<'a>(&'a mut self, t: &'a dyn Typist) -> View<'a> {
        let s = self.spot();
        let mut v = self.page.on(self.writer.text(), t, self.shape);
        if std::mem::take(&mut self.is_lost) {
            v.reveal(s);
        }
        v
    }

    /// Dónde está el cursor.
    pub fn spot(&self) -> Spot {
        Spot { at: self.writer.head(), late: self.late }
    }

    /// Lleva el cursor a un sitio.
    fn place(&mut self, to: Spot, picking: bool) {
        self.writer.go(to.at, picking);
        (self.late, self.goal) = (to.late, None);
    }

    /// Baja, o sube, y devuelve lo que se ha podido.
    fn roll(&mut self, by: i32, t: &dyn Typist) -> i32 {
        let done = self.view(t).roll(by);
        self.moved(done);
        done
    }

    fn moved(&mut self, by: i32) {
        self.by = Some(self.by + by).filter(|by| by.abs() < FAR).unwrap_or(0);
    }

    /// Deja de desplazarse, esté donde esté.
    fn stop(&mut self) {
        (self.glide, self.done, self.turning) = (Track::new(0.0), 0, false);
    }

    /// Enseña el cursor. Lo que quedara por desplazarse se hace de golpe.
    fn show(&mut self, t: &dyn Typist) {
        self.roll(self.glide.goal().round() as i32 - self.done, t);
        self.stop();
        let s = self.spot();
        let done = self.view(t).reveal(s);
        self.moved(done);
    }

    /// Tras cambiar el texto.
    fn edited(&mut self, t: &dyn Typist) {
        (self.late, self.goal, self.hand) = (false, None, Hand::Idle);
        self.show(t);
    }

    /// Teclear y pegar. Lo que había elegido desaparece.
    pub fn write(&mut self, new: &str, t: &dyn Typist) {
        self.writer.write(new);
        self.edited(t);
    }

    pub fn put(&mut self, new: &str, t: &dyn Typist) {
        self.writer.put(new);
        self.edited(t);
    }

    /// Cambia una parte y deja el cursor detrás. Al deshacerlo vuelve a donde estaba.
    pub fn put_in(&mut self, r: Range<usize>, new: &str, t: &dyn Typist) {
        self.writer.put_in(r, new);
        self.edited(t);
    }

    /// Borra lo elegido o, si no hay nada, desde el cursor hasta donde lo llevaría esa tecla.
    pub fn erase(&mut self, m: Move, t: &dyn Typist) {
        let mut r = self.writer.picked();
        if r.is_empty() {
            let from = self.spot();
            let to = self.view(t).go(from, m, 0.0).at;
            r = r.start.min(to)..r.end.max(to);
            // Hacia atrás, un acento suelto se borra solo.
            let last = self.writer.text().read(r.clone()).chars().next_back();
            if let Some(c) = last.filter(|c| m == Move::Left && is_over(*c)) {
                r.start = r.end - c.len_utf8();
            }
        }
        self.writer.erase(r);
        self.edited(t);
    }

    /// Mueve el cursor. Con `picking`, elige lo que haya por el camino.
    pub fn go(&mut self, m: Move, picking: bool, t: &dyn Typist) {
        let r = Some(self.writer.picked()).filter(|r| !picking && !r.is_empty());
        match (m, r) {
            // Lo elegido se suelta por ese lado.
            (Move::Left, Some(r)) => self.place(r.start.into(), false),
            (Move::Right, Some(r)) => self.place(r.end.into(), false),
            _ => self.step_to(m, picking, t),
        }
        self.hand = Hand::Idle;
        self.show(t);
    }

    fn step_to(&mut self, m: Move, picking: bool, t: &dyn Typist) {
        let (from, goal) = (self.spot(), self.goal);
        let v = self.view(t);
        let x = goal.unwrap_or_else(|| v.x(from));
        let to = v.go(from, m, x);
        self.place(to, picking);
        self.goal = matches!(m, Move::Rows(_)).then_some(x);
    }

    /// Una página hacia abajo, o hacia arriba, en ese tiempo.
    pub fn turn(&mut self, down: bool, picking: bool, now: f64, seconds: f32, t: &dyn Typist) {
        if self.glide.goal() == 0.0 {
            self.show(t);
        }
        let Shape { high, row, scale, .. } = self.shape;
        // Se conserva un renglón de la anterior.
        let rows = (high / row.max(1) - 1).max(1) * if down { 1 } else { -1 };
        self.step_to(Move::Rows(rows), picking, t);
        self.wheel((rows * row) as f32 / scale, now, seconds);
        (self.hand, self.turning) = (Hand::Idle, true);
    }

    /// Deshace, o rehace, y enseña dónde.
    pub fn undo(&mut self, t: &dyn Typist) {
        self.writer.undo();
        self.edited(t);
    }

    pub fn redo(&mut self, t: &dyn Typist) {
        self.writer.redo();
        self.edited(t);
    }

    /// Elige una parte y la enseña.
    pub fn pick(&mut self, r: Range<usize>, t: &dyn Typist) {
        for at in [r.start, r.end] {
            self.place(at.into(), at > r.start);
            self.show(t);
        }
        self.hand = Hand::Idle;
    }

    /// Elige todo. Lo que se ve no se mueve.
    pub fn all(&mut self) {
        self.place(0.into(), false);
        self.place(self.writer.text().len().into(), true);
        self.hand = Hand::Idle;
    }

    /// Lleva la barra a un sitio, de 0 a 1.
    pub fn jump(&mut self, to: f32, t: &dyn Typist) {
        self.stop();
        self.view(t).drag(to);
    }

    /// Cambia varias partes de una vez.
    pub fn change(&mut self, places: Vec<Range<usize>>, new: &str, t: &dyn Typist) {
        self.steady(t, |w, at| w.change(places, new, at));
    }

    /// Cambia con qué acaban las líneas.
    pub fn set_eol(&mut self, eol: Eol, t: &dyn Typist) {
        self.steady(t, |w, at| w.set_eol(eol, at));
    }

    /// Cambia muchas cosas a la vez. El renglón del cursor se queda a la misma altura y, si no se ve, el
    /// primero de los que se ven. `change` dice dónde queda lo que había en un sitio.
    fn steady(&mut self, t: &dyn Typist, change: impl FnOnce(&mut Writer, usize) -> usize) {
        let head = self.spot();
        let v = self.view(t);
        let (from, y) = match v.place(head) {
            Some((_, y)) => (head, y),
            None => (v.seen()[0].piece.at.start.into(), v.seen()[0].y),
        };
        self.stop();
        let to = Spot { at: change(&mut self.writer, from.at), ..from };
        (self.goal, self.hand) = (None, Hand::Idle);
        self.view(t).show(to, y);
    }

    /// El sitio más cercano a un punto, y la letra. También si el punto está en ella.
    fn hit(&mut self, (x, y): (f32, f32), t: &dyn Typist) -> (Spot, usize, bool) {
        let y = (y * self.shape.scale).floor() as i32;
        let v = self.view(t);
        let (letter, is_on) = v.touch(x, y);
        (v.hit(x, y), letter, is_on)
    }

    /// Si se toca lo elegido.
    fn is_on(&mut self, at: (f32, f32), t: &dyn Typist) -> bool {
        let (_, letter, is_on) = self.hit(at, t);
        is_on && self.writer.picked().contains(&letter)
    }

    /// Si con el ratón ahí se elige texto. Si no, es que se lleva lo elegido.
    pub fn picks(&mut self, at: (f32, f32), t: &dyn Typist) -> bool {
        match self.hand {
            Hand::Idle => !self.is_on(at, t),
            Hand::Picks { .. } => true,
            Hand::Holds { .. } | Hand::Carries { .. } => false,
        }
    }

    /// Se pulsa. `times` es cuántas veces seguidas: letra, palabra o línea.
    pub fn press(&mut self, at: (f32, f32), times: u8, picking: bool, t: &dyn Typist) {
        self.stop();
        self.mouse = at;
        if times < 2 && !picking && self.is_on(at, t) {
            self.hand = Hand::Holds { at };
            return;
        }
        let by = [Unit::Letter, Unit::Word, Unit::Line][times.clamp(1, 3) as usize - 1];
        let from = if picking {
            // Desde la otra punta de lo que ya había.
            let r = self.writer.picked();
            let at = if self.writer.head() == r.end { r.start } else { r.end };
            at..at
        } else {
            self.unit(by, t).0
        };
        self.hand = Hand::Picks { from, by };
        self.follow(t);
    }

    /// Lo que hay bajo el ratón, y dónde quedaría el cursor.
    fn unit(&mut self, by: Unit, t: &dyn Typist) -> (Range<usize>, Spot) {
        let (spot, letter, _) = self.hit(self.mouse, t);
        let own = match by {
            Unit::Letter => spot.at..spot.at,
            Unit::Word => self.view(t).word(letter),
            Unit::Line => {
                let t = self.writer.text();
                t.start(letter)..t.below(t.end(letter)).unwrap_or(t.len())
            }
        };
        (own, spot)
    }

    /// Lleva hasta el ratón lo que se está haciendo con él.
    fn follow(&mut self, t: &dyn Typist) {
        match &self.hand {
            Hand::Picks { from, by } => {
                let (from, by) = (from.clone(), *by);
                let (own, spot) = self.unit(by, t);
                // Lo primero que se eligió no se suelta.
                let (a, b) = if own.start < from.start { (from.end, own.start) } else { (from.start, own.end) };
                self.place(a.into(), false);
                self.place(Spot { at: b, late: spot.late && by == Unit::Letter }, true);
            }
            Hand::Carries { .. } => self.hand = Hand::Carries { to: self.hit(self.mouse, t).0 },
            Hand::Idle | Hand::Holds { .. } => {}
        }
    }

    /// Lo mismo con el otro botón: lo elegido se queda si se pulsa en ello.
    pub fn aim(&mut self, at: (f32, f32), t: &dyn Typist) {
        self.stop();
        self.hand = Hand::Idle;
        if !self.is_on(at, t) {
            let to = self.hit(at, t).0;
            self.place(to, false);
        }
    }

    /// Se mueve el ratón con el botón pulsado.
    pub fn drag(&mut self, at: (f32, f32), t: &dyn Typist) {
        self.mouse = at;
        if let Hand::Holds { at: from } = self.hand
            && (at.0 - from.0).hypot(at.1 - from.1) > STEP
        {
            self.hand = Hand::Carries { to: Spot::default() };
        }
        self.follow(t);
    }

    /// Se suelta. Con `copy`, lo que se llevaba se queda también donde estaba. Devuelve si ha cambiado el
    /// texto.
    pub fn release(&mut self, copy: bool, t: &dyn Typist) -> bool {
        let before = self.writer.text().stamp();
        match std::mem::take(&mut self.hand) {
            Hand::Holds { at } => {
                let to = self.hit(at, t).0;
                self.place(to, false);
            }
            Hand::Carries { to } => {
                self.writer.bring(to.at, copy);
                (self.late, self.goal) = (false, None);
            }
            Hand::Idle | Hand::Picks { .. } => {}
        }
        self.writer.text().stamp() != before
    }

    /// Se deja sin hacer nada de lo que estuviera haciendo el ratón.
    pub fn let_go(&mut self) {
        self.hand = Hand::Idle;
    }

    /// Se desplaza eso, en puntos, en ese tiempo.
    pub fn wheel(&mut self, by: f32, now: f64, seconds: f32) {
        self.glide.go(self.glide.goal() + by * self.shape.scale, now, seconds);
        self.turning = false;
    }

    /// Lo que tira del texto el ratón al salirse con el botón pulsado, en puntos por segundo: hacia un
    /// lado y hacia abajo.
    fn pull(&self) -> (f32, f32) {
        if !matches!(self.hand, Hand::Picks { .. } | Hand::Carries { .. }) {
            return (0.0, 0.0);
        }
        let speed = |v: f32, most: f32| {
            let out = v - v.clamp(0.0, most.max(0.0));
            if out == 0.0 { 0.0 } else { out * 12.0 + 60f32.copysign(out) }
        };
        let Shape { wide, high, scale, wrap, .. } = self.shape;
        let side = if wrap { 0.0 } else { speed(self.mouse.0, wide) };
        (side, speed(self.mouse.1, high as f32 / scale))
    }

    /// Lo que se mueve en un cuadro. Devuelve si aún queda.
    pub fn step(&mut self, now: f64, t: &dyn Typist) -> bool {
        let (side, down) = self.pull();
        let is_pulled = side != 0.0 || down != 0.0;
        let long = self.since.map_or(0.0, |since| (now - since).clamp(0.0, 0.1) as f32);
        if is_pulled {
            self.wheel(down * long, now, 0.0);
        }
        let by = self.glide.at(now).round() as i32 - self.done;
        let done = self.roll(by, t);
        self.done += done;
        let mut goes_on = done == by && (self.glide.moves(now) || down != 0.0);
        if side != 0.0 {
            let mut v = self.view(t);
            let left = v.left();
            v.slide(side * long);
            goes_on |= long == 0.0 || v.left() != left;
        }
        if is_pulled {
            self.follow(t);
        }
        if !goes_on {
            if self.turning {
                self.show(t);
            }
            self.stop();
        }
        self.since = goes_on.then_some(now);
        goes_on
    }

    /// Dónde se pinta el cursor, contando desde la esquina del hueco. Nada si no se ve.
    pub fn caret(&mut self, t: &dyn Typist) -> Option<RectF> {
        let s = if let Hand::Carries { to } = self.hand { to } else { self.spot() };
        let Shape { wide, row, scale, .. } = self.shape;
        let (x, y) = self.view(t).place(s)?;
        // Los espacios del final de un renglón no caben, y el cursor tras ellos se queda en la orilla.
        let x = (x.min(wide) * scale).round() / scale;
        Some(RectF::new(x, y as f32 / scale, CARET, row as f32 / scale))
    }

    /// Lo que dice cada trozo de los que se ven.
    pub fn pieces(&mut self, t: &dyn Typist) -> Vec<Cow<'_, str>> {
        let seen = self.view(t).seen();
        seen.into_iter().map(|s| self.writer.text().read(s.piece.at)).collect()
    }

    /// La palabra marcada que se toca en un punto o, sin él, en la que está el cursor. Con algo elegido,
    /// solo si es ella o una parte.
    pub fn flaw(&mut self, spell: &Spell, at: Option<(f32, f32)>, t: &dyn Typist) -> Option<Mark> {
        // Donde no se toca ninguna letra no hay palabra.
        let letter = match at.map(|at| self.hit(at, t)) {
            Some((_, _, false)) => return None,
            hit => hit.map(|h| h.1),
        };
        let picked = self.writer.picked();
        let is_it = |m: &Mark| {
            let is_there = letter.is_none_or(|l| m.at.contains(&l));
            is_there && m.at.start <= picked.start && picked.end <= m.at.end
        };
        let seen = self.view(t).seen();
        let text = self.writer.text();
        seen.into_iter().flat_map(|s| marks(spell, text, &s.piece.at)).find(is_it)
    }

    /// Pinta lo que se ve con la esquina en ese sitio.
    pub fn draw(&mut self, on: &mut Scene, at: (f32, f32), ink: &Ink, t: &dyn Typist) {
        let Shape { wide, letter, high, row, scale, wrap, .. } = self.shape;
        let caret = self.caret(t);
        self.is_seen = caret.is_some();
        let by = self.by;
        let v = self.view(t);
        let (left, seen) = (at.0 - v.left(), v.seen());
        let (text, picked) = (self.writer.text(), self.writer.picked());
        let clip = RectF::new(at.0 - SIDE, at.1, wide + 2.0 * SIDE, high as f32 / scale);
        on.ops.push(Op::Scroll(Some(Scroll { clip, by: by as f32 / scale, long: 0.0 })));
        let place = |x: f32, y: i32, w: f32, rows: i32| {
            RectF::new(left + x, at.1 + (y + by) as f32 / scale, w, (rows * row) as f32 / scale)
        };
        let mut mark = |r: Range<usize>, color| {
            for s in &seen {
                let own = &s.piece.at;
                let (a, b) = (r.start.max(own.start), r.end.min(own.end));
                let mut boxes = if a < b { s.laid.boxes(a - own.start..b - own.start) } else { vec![] };
                // Un salto de línea elegido se nota.
                if s.piece.is_last() && (r.start..r.end).contains(&own.end) {
                    let (n, end) = s.laid.place(own.len(), true);
                    match boxes.last_mut().filter(|b| b.0 == n && b.1 + b.2 == end) {
                        Some(b) => b.2 += letter,
                        None => boxes.push((n, end, letter)),
                    }
                }
                boxes.iter().for_each(|(n, x, w)| on.rect(place(*x, s.y + *n as i32 * row, *w, 1), 0.0, color));
            }
        };
        if let Some((what, color)) = &ink.found {
            let all = seen[0].piece.at.start..seen[seen.len() - 1].piece.at.end;
            what.all(text, all).for_each(|r| mark(r, *color));
        }
        mark(picked, ink.picked);
        for s in seen.iter().filter(|s| !s.piece.at.is_empty()) {
            let w = if wrap { wide } else { s.laid.wide() };
            on.ops.push(Op::Text {
                rect: place(0.0, s.y, w, s.laid.rows() as i32),
                text: text.read(s.piece.at.clone()).into_owned(),
                font: ink.font.clone(),
                color: ink.text,
                flow: Flow::Rows(wrap.then_some(wide)),
            });
        }
        if let Some((spell, color)) = ink.wrong {
            let high = ((ink.font.size / 5.0).max(3.0) * scale).round() / scale;
            // La que se está escribiendo aún puede acabar bien.
            let going = self.writer.is_typing().then(|| self.writer.head());
            for s in &seen {
                let start = s.piece.at.start;
                let mut marks = marks(spell, text, &s.piece.at);
                marks.retain(|m| !going.is_some_and(|at| (m.at.start..=m.at.end).contains(&at)));
                for (n, x, w) in marks.into_iter().flat_map(|m| s.laid.boxes(m.at.start - start..m.at.end - start)) {
                    let row = place(x, s.y + n as i32 * row, w, 1);
                    on.ops.push(Op::Wave { rect: RectF::new(row.x, row.bottom() - high, w, high), color });
                }
            }
        }
        if let Some((r, color)) = caret.zip(ink.caret) {
            on.rect(RectF::new(at.0 + r.x, at.1 + r.y + by as f32 / scale, r.w, r.h), 0.0, color);
        }
        on.ops.push(Op::Scroll(None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find::Find;
    use crate::page::tests::Tens;
    use crate::spell::tests::check;
    use crate::text::tests::Dice;

    const T: &Tens = &Tens;

    /// Veinte letras a lo ancho y diez renglones de veinte píxeles.
    fn shape() -> Shape {
        Shape { wide: 200.0, letter: 10.0, high: 200, row: 20, scale: 1.0, wrap: true, font: 0 }
    }

    fn pad(t: &str) -> Pad {
        let mut p = Pad::new(Text::new(t.into()), Eol::Crlf);
        p.fit(shape());
        p
    }

    /// El texto con el cursor marcado, y lo elegido entre corchetes.
    fn seen(p: &Pad) -> String {
        let (t, r, head) = (p.writer.text(), p.writer.picked(), p.writer.head());
        let read = |r: Range<usize>| t.read(r).into_owned();
        let picked = read(r.clone());
        let middle = match () {
            _ if r.is_empty() => "|".into(),
            _ if head == r.end => format!("[{picked}|]"),
            _ => format!("[|{picked}]"),
        };
        [read(0..r.start), middle, read(r.end..t.len())].concat()
    }

    fn go(p: &mut Pad, all: &[Move]) -> String {
        all.iter().for_each(|m| p.go(*m, false, T));
        seen(p)
    }

    use Move::*;

    /// A un campo se le pone lo que dice y se elige en él antes de saber cuánto mide.
    #[test]
    fn se_puede_elegir_antes_de_tener_medidas() {
        let mut p = Pad::new(Text::new("uno dos".into()), Eol::Crlf);
        p.pick(0..3, T);
        p.fit(Shape { high: 20, wrap: false, ..shape() });
        assert_eq!(p.caret(T).map(|r| r.x), Some(30.0));
        p.press((52.0, 5.0), 1, false, T);
        assert_eq!(seen(&p), "uno d|os");
    }

    #[test]
    fn escribir_y_borrar() {
        let mut p = pad("");
        "hola".chars().for_each(|c| p.write(&c.to_string(), T));
        p.write("\n", T);
        p.write("adiós", T);
        assert_eq!(seen(&p), "hola\r\nadiós|");
        p.erase(Left, T);
        p.erase(WordLeft, T);
        assert_eq!(seen(&p), "hola\r\n|");
        // Un salto de línea se borra entero, desde los dos lados.
        p.erase(Left, T);
        assert_eq!(seen(&p), "hola|");
        p.put("\nuno dos\ntres", T);
        p.go(Move::Above, false, T);
        p.go(Left, false, T);
        assert_eq!(seen(&p), "hola\r\nuno dos|\r\ntres");
        p.erase(Right, T);
        assert_eq!(seen(&p), "hola\r\nuno dos|tres");
        p.go(WordLeft, false, T);
        p.erase(WordRight, T);
        assert_eq!(seen(&p), "hola\r\nuno |");
        // Con algo elegido se borra eso, sea cual sea la tecla.
        p.go(WordLeft, true, T);
        assert_eq!(seen(&p), "hola\r\n[|uno ]");
        p.erase(WordRight, T);
        assert_eq!(seen(&p), "hola\r\n|");
        p.go(Top, true, T);
        p.write("x", T);
        assert_eq!(seen(&p), "x|");
        p.undo(T);
        assert_eq!(seen(&p), "[|hola\r\n]");
        p.redo(T);
        assert_eq!(seen(&p), "x|");
        // En las puntas no pasa nada.
        p.erase(Right, T);
        p.go(Top, false, T);
        p.erase(Left, T);
        assert_eq!(seen(&p), "|x");
    }

    #[test]
    fn hacia_atras_un_acento_suelto_se_borra_solo() {
        let mut p = pad("ne\u{301}");
        p.go(Bottom, false, T);
        p.erase(Left, T);
        assert_eq!(seen(&p), "ne|");
        let mut p = pad("ne\u{301}t");
        go(&mut p, &[Right]);
        p.erase(Right, T);
        assert_eq!(seen(&p), "n|t", "hacia delante, la letra entera");
    }

    #[test]
    fn el_cursor_con_algo_elegido() {
        let mut p = pad("uno dos tres");
        let pick = |p: &mut Pad| p.pick(4..7, T);
        pick(&mut p);
        assert_eq!(seen(&p), "uno [dos|] tres");
        assert_eq!(go(&mut p, &[Left]), "uno |dos tres", "a un lado, a esa orilla");
        pick(&mut p);
        assert_eq!(go(&mut p, &[Right]), "uno dos| tres");
        pick(&mut p);
        p.go(Right, true, T);
        assert_eq!(seen(&p), "uno [dos |]tres");
        p.go(Home, true, T);
        assert_eq!(seen(&p), "[|uno ]dos tres");
    }

    #[test]
    fn al_subir_y_bajar_se_conserva_la_distancia() {
        let mut p = pad("una línea larga\r\ncorta\r\notra larga");
        go(&mut p, &[Right; 12]);
        assert_eq!(go(&mut p, &[Rows(1)]), "una línea larga\r\ncorta|\r\notra larga");
        assert_eq!(go(&mut p, &[Rows(1)]), "una línea larga\r\ncorta\r\notra larga|");
        assert_eq!(go(&mut p, &[Rows(-1), Rows(-1)]), "una línea la|rga\r\ncorta\r\notra larga");
        // Al moverse a un lado se olvida.
        assert_eq!(go(&mut p, &[Rows(1), Left, Rows(-1)]), "una |línea larga\r\ncorta\r\notra larga");
        // Y al escribir.
        go(&mut p, &[End, Rows(1)]);
        p.write("!", T);
        assert_eq!(go(&mut p, &[Rows(1)]), "una línea larga\r\ncorta!\r\notra l|arga");
    }

    #[test]
    fn el_final_de_un_renglon_no_es_el_principio_del_otro() {
        // Dos renglones: «una línea que no » y «cabe entera».
        let mut p = pad("una línea que no cabe entera");
        go(&mut p, &[End]);
        assert_eq!((p.spot().late, p.caret(T).unwrap().y), (true, 0.0));
        go(&mut p, &[End]);
        assert_eq!(p.caret(T).unwrap().y, 0.0, "y no baja al repetirlo");
        go(&mut p, &[Home]);
        assert_eq!(p.spot(), 0.into());
        go(&mut p, &[End, Rows(1)]);
        assert_eq!((p.spot(), p.caret(T).unwrap().y), (p.writer.text().len().into(), 20.0));
        // Al escribir ahí, lo escrito va en el renglón de abajo y el cursor con ello.
        go(&mut p, &[Rows(-1), End]);
        p.write("x", T);
        assert_eq!((p.spot().late, p.caret(T).unwrap()), (false, RectF::new(10.0, 20.0, CARET, 20.0)));
    }

    #[test]
    fn el_cursor_siempre_queda_a_la_vista() {
        let mut p = pad(&"línea\r\n".repeat(100));
        for (keys, first) in [(vec![Rows(9)], 0), (vec![Rows(1)], 20), (vec![Bottom], 1820), (vec![Top], 0)] {
            go(&mut p, &keys);
            let down = -p.view(T).seen()[0].y + p.view(T).seen()[0].piece.at.start as i32 / 8 * 20;
            assert_eq!(down, first, "tras {keys:?}");
        }
        p.wheel(500.0, 0.0, 0.0);
        assert!(!p.step(0.0, T) && p.caret(T).is_none(), "la rueda no mueve el cursor");
        p.write("x", T);
        assert_eq!(p.caret(T).unwrap().y, 0.0, "pero escribir vuelve a él");
        p.wheel(500.0, 0.0, 0.0);
        p.step(1.0, T);
        p.put_in(0..1, "y", T);
        assert_eq!(p.caret(T).unwrap().y, 0.0, "y cambiar una palabra, también");
    }

    #[test]
    fn elegir_todo_no_mueve_lo_que_se_ve() {
        let mut p = pad(&"línea\r\n".repeat(100));
        p.wheel(400.0, 0.0, 0.0);
        p.step(0.0, T);
        let top = p.view(T).seen()[0].piece.at.start;
        p.all();
        assert_eq!((p.writer.picked(), p.writer.head()), (0..800, 800));
        assert_eq!((top, p.view(T).seen()[0].piece.at.start), (160, 160));
        // Ni al pintarlo, ni si sobra un clic a medias.
        (0..2).for_each(|_| _ = (p.press((0.0, 0.0), 1, false, T), p.release(false, T)));
        p.press((0.0, 0.0), 1, false, T);
        p.all();
        p.drag((50.0, 50.0), T);
        assert_eq!((p.writer.picked(), p.view(T).seen()[0].piece.at.start), (0..800, 160));
    }

    #[test]
    fn cambiar_los_saltos_no_mueve_nada() {
        let mut p = pad(&"línea\r\n".repeat(100));
        p.go(Bottom, false, T);
        p.go(Rows(-3), false, T);
        p.go(Right, true, T);
        let place = |p: &mut Pad| {
            let s = p.spot();
            (p.view(T).place(s), p.writer.text().line_at(s.at))
        };
        let before = place(&mut p);
        assert!(before.0.is_some());
        p.set_eol(Eol::Lf, T);
        assert_eq!((p.writer.text().len(), p.writer.eol()), (700, Eol::Lf));
        assert_eq!(place(&mut p), before);
        // Tampoco con el cursor al final de un renglón que sigue en el de abajo.
        let mut p = pad(&"una línea que no cabe entera\r\n".repeat(100));
        go(&mut p, &[Rows(40), End]);
        let before = place(&mut p);
        assert!(p.spot().late && before.0.is_some());
        p.set_eol(Eol::Lf, T);
        assert_eq!((place(&mut p), p.spot().late), (before, true));
        // Aunque no haya ninguno, los que se escriban serán así.
        let mut p = pad("a");
        p.set_eol(Eol::Cr, T);
        p.write("\n", T);
        assert_eq!(seen(&p), "\r|a");
    }

    #[test]
    fn cambiar_muchas_cosas_no_mueve_lo_que_se_mira() {
        // El cursor está arriba del todo, y se mira más abajo.
        let mut p = pad(&"línea uno\r\n".repeat(100));
        p.wheel(410.0, 0.0, 0.0);
        p.step(0.0, T);
        let top = |p: &mut Pad| {
            let (at, y) = (p.view(T).seen()[0].piece.at.start, p.view(T).seen()[0].y);
            (p.writer.text().line_at(at), y)
        };
        assert_eq!(top(&mut p), (20, -10));
        p.set_eol(Eol::Lf, T);
        assert_eq!(top(&mut p), (20, -10));
        let all = (0..100).map(|i| i * 11 + 7..i * 11 + 10);
        p.change(all.collect(), "muchos", T);
        assert_eq!((top(&mut p), &*p.writer.text().read(0..28)), ((20, -10), "línea muchos\nlínea muchos\n"));
        // Si aún se estaba desplazando, se queda donde iba.
        p.wheel(400.0, 0.0, 1.0);
        p.step(0.1, T);
        let before = top(&mut p);
        assert_ne!(before, (20, -10));
        p.set_eol(Eol::Crlf, T);
        assert!(!p.step(0.2, T));
        assert_eq!(top(&mut p), before);
    }

    #[test]
    fn cambiar_muchas_cosas_olvida_lo_que_se_estaba_haciendo() {
        let mut p = pad("largo largo\r\nx\r\nlargo largo");
        let change = |p: &mut Pad, at, new| p.change(Vec::from_iter(Some(at)), new, T);
        // Lo que se elegía con el ratón: el sitio en el que se empezó ya no dice lo mismo.
        p.press((40.0, 5.0), 1, false, T);
        change(&mut p, 0..5, "ancho");
        p.drag((90.0, 5.0), T);
        assert!(p.writer.picked().is_empty());
        // Y la distancia que se conservaba al bajar.
        go(&mut p, &[Top, End]);
        assert_eq!(go(&mut p, &[Rows(1)]), "ancho largo\r\nx|\r\nlargo largo");
        change(&mut p, 13..14, "yy");
        assert_eq!(go(&mut p, &[Rows(1)]), "ancho largo\r\nyy\r\nla|rgo largo");
    }

    #[test]
    fn elegir_una_parte_la_ensena_entera() {
        let mut p = pad(&"línea\r\n".repeat(100));
        // El final ya se ve, y el principio no.
        p.wheel(440.0, 0.0, 0.0);
        p.step(0.0, T);
        p.press((0.0, 5.0), 1, false, T);
        p.pick(20 * 8..25 * 8, T);
        let line = p.view(T).seen()[0].piece.at.start / 8;
        assert_eq!((line, p.writer.picked(), p.writer.head()), (20, 160..200, 200));
        // Un clic a medias se olvida.
        p.drag((0.0, 5.0), T);
        assert_eq!(p.writer.picked(), 160..200);
        // Si no cabe, manda el final, que es donde está el cursor.
        p.pick(0..60 * 8, T);
        assert!(p.caret(T).is_some());
    }

    #[test]
    fn la_barra_lleva_a_un_sitio() {
        let mut p = pad(&"línea\r\n".repeat(100));
        // Lo que quedara por desplazarse se olvida.
        for to in [0.5, 1.0] {
            p.wheel(400.0, 0.0, 1.0);
            p.step(0.1, T);
            p.jump(to, T);
            assert_eq!(p.view(T).bar().unwrap().0, to);
            assert!(!p.step(0.2, T));
            assert_eq!(p.view(T).bar().unwrap().0, to);
        }
        p.jump(0.0, T);
        assert_eq!((p.view(T).bar().unwrap().0, p.writer.head()), (0.0, 0));
    }

    #[test]
    fn de_pagina_en_pagina() {
        let mut p = pad(&"línea\r\n".repeat(100));
        go(&mut p, &[Rows(3), Right, Right]);
        let at = p.caret(T).unwrap();
        p.turn(true, false, 0.0, 0.2, T);
        while p.step(9.0, T) {}
        assert_eq!((p.caret(T).unwrap(), p.writer.text().line_at(p.spot().at)), (at, 12));
        p.turn(false, true, 10.0, 0.2, T);
        while p.step(19.0, T) {}
        assert_eq!((p.caret(T).unwrap(), p.writer.picked().len()), (at, 9 * 8));
        // Por el camino, el cursor va con el texto.
        p.turn(true, false, 20.0, 0.2, T);
        assert!(p.step(20.01, T));
        let y = p.caret(T).map(|c| c.y);
        assert!(y.is_none_or(|y| y > at.y), "{y:?}");
        // Otra tecla no espera a que acabe.
        p.go(Right, false, T);
        assert_eq!(p.caret(T).unwrap().y, at.y);
        assert!(!p.step(20.02, T));
        // En las puntas, a la primera y a la última.
        p.turn(false, false, 30.0, 0.2, T);
        p.turn(false, false, 30.0, 0.2, T);
        assert_eq!(p.writer.text().line_at(p.spot().at), 0);
        (0..12).for_each(|_| p.turn(true, false, 40.0, 0.2, T));
        assert_eq!(p.spot().at, p.writer.text().len());
        // Sin animaciones, de golpe.
        go(&mut p, &[Top]);
        p.turn(true, false, 50.0, 0.0, T);
        assert!(!p.step(50.0, T));
        assert_eq!((p.caret(T).unwrap().y, p.writer.text().line_at(p.spot().at)), (0.0, 9));
    }

    #[test]
    fn elegir_con_el_raton() {
        let mut p = pad("uno dos, tres\r\ncuatro cinco\r\n\r\nseis");
        p.press((42.0, 5.0), 1, false, T);
        assert_eq!(seen(&p), "uno |dos, tres\r\ncuatro cinco\r\n\r\nseis");
        p.drag((18.0, 30.0), T);
        assert_eq!(seen(&p), "uno [dos, tres\r\ncu|]atro cinco\r\n\r\nseis");
        p.drag((0.0, 5.0), T);
        assert_eq!(seen(&p), "[|uno ]dos, tres\r\ncuatro cinco\r\n\r\nseis");
        assert!(!p.release(false, T));
        p.drag((99.0, 5.0), T);
        assert_eq!(seen(&p), "[|uno ]dos, tres\r\ncuatro cinco\r\n\r\nseis", "ya se ha soltado");
        // Con Mayús, desde donde estaba.
        p.press((70.0, 21.0), 1, true, T);
        assert_eq!(seen(&p), "uno [dos, tres\r\ncuatro |]cinco\r\n\r\nseis");
        p.release(false, T);
        // Dos veces, por palabras; y al arrastrar no se suelta la primera.
        p.press((55.0, 5.0), 2, false, T);
        assert_eq!(seen(&p), "uno [dos|], tres\r\ncuatro cinco\r\n\r\nseis");
        p.drag((15.0, 5.0), T);
        assert_eq!(seen(&p), "[|uno dos], tres\r\ncuatro cinco\r\n\r\nseis");
        p.drag((85.0, 25.0), T);
        assert_eq!(seen(&p), "uno [dos, tres\r\ncuatro cinco|]\r\n\r\nseis");
        p.release(false, T);
        // Vale la letra que se toca, aunque se pulse más cerca de la que sigue.
        p.press((69.0, 5.0), 2, false, T);
        assert_eq!(seen(&p), "uno [dos|], tres\r\ncuatro cinco\r\n\r\nseis");
        // Tres, por líneas, con su salto.
        p.press((55.0, 25.0), 3, false, T);
        assert_eq!(seen(&p), "uno dos, tres\r\n[cuatro cinco\r\n|]\r\nseis");
        p.drag((15.0, 5.0), T);
        assert_eq!(seen(&p), "[|uno dos, tres\r\ncuatro cinco\r\n]\r\nseis");
        p.release(false, T);
        p.press((5.0, 65.0), 3, false, T);
        assert_eq!(seen(&p), "uno dos, tres\r\ncuatro cinco\r\n\r\n[seis|]");
    }

    #[test]
    fn llevarse_lo_elegido() {
        let mut p = pad("uno dos tres");
        p.pick(4..8, T);
        // Un clic en lo elegido pone ahí el cursor, pero al soltar.
        p.press((52.0, 5.0), 1, false, T);
        assert_eq!(seen(&p), "uno [dos |]tres");
        p.drag((54.0, 5.0), T);
        assert!(!p.release(false, T));
        assert_eq!(seen(&p), "uno d|os tres");
        p.pick(4..8, T);
        p.press((52.0, 5.0), 1, false, T);
        p.drag((2.0, 5.0), T);
        assert_eq!(seen(&p), "uno [dos |]tres", "hasta soltar no cambia nada");
        assert!(p.release(false, T));
        assert_eq!(seen(&p), "[dos |]uno tres");
        p.press((12.0, 5.0), 1, false, T);
        p.drag((199.0, 5.0), T);
        assert!(p.release(true, T));
        assert_eq!(seen(&p), "dos uno tres[dos |]");
        p.undo(T);
        p.undo(T);
        assert_eq!(seen(&p), "uno [dos |]tres");
        // Si algo lo interrumpe, se queda como estaba.
        p.press((52.0, 5.0), 1, false, T);
        p.drag((2.0, 5.0), T);
        p.let_go();
        assert!(!p.release(false, T));
        assert_eq!(seen(&p), "uno [dos |]tres");
        // El otro botón: en lo elegido no lo suelta, y fuera pone el cursor.
        p.aim((52.0, 5.0), T);
        assert_eq!(seen(&p), "uno [dos |]tres");
        p.aim((111.0, 5.0), T);
        assert_eq!(seen(&p), "uno dos tre|s");
    }

    #[test]
    fn el_puntero_dice_si_se_elige_o_se_lleva() {
        let mut p = pad("uno dos tres");
        assert!(p.picks((52.0, 5.0), T));
        p.pick(4..8, T);
        assert_eq!([12.0, 41.0, 79.0, 81.0].map(|x| p.picks((x, 5.0), T)), [true, false, false, true]);
        assert!(p.picks((52.0, 150.0), T), "debajo del texto no se toca nada");
        // Lo que se está haciendo con el botón pulsado no cambia por pasar por otro sitio.
        p.press((52.0, 5.0), 1, false, T);
        assert!(!p.picks((52.0, 5.0), T));
        p.drag((12.0, 5.0), T);
        assert!(!p.picks((12.0, 5.0), T));
        p.let_go();
        p.press((12.0, 5.0), 1, false, T);
        p.drag((61.0, 5.0), T);
        assert_eq!(seen(&p), "u[no do|]s tres");
        assert!(p.picks((41.0, 5.0), T));
        p.release(false, T);
        assert!(!p.picks((41.0, 5.0), T));
    }

    #[test]
    fn al_salirse_arrastrando_el_texto_sigue_al_raton() {
        let mut p = pad(&"línea\r\n".repeat(100));
        p.press((4.0, 5.0), 1, false, T);
        assert!(!p.step(0.0, T), "sin salirse no se mueve nada");
        p.drag((25.0, 215.0), T);
        let mut now = 0.0;
        while p.step(now, T) && now < 60.0 {
            now += 0.01;
        }
        assert!((0.5..30.0).contains(&now), "llega al final en {now} s");
        assert_eq!(p.writer.picked(), 0..p.writer.text().len());
        // Más lejos, más deprisa; y al volver, se para.
        let speed = |y: f32| {
            let mut p = pad(&"línea\r\n".repeat(100));
            p.press((5.0, 5.0), 1, false, T);
            p.drag((25.0, y), T);
            assert!((0..=100).all(|i| p.step(i as f64 / 100.0, T)));
            let moved = p.view(T).seen()[0].piece.at.start;
            p.drag((25.0, 100.0), T);
            assert!(!p.step(1.01, T));
            moved
        };
        let (slow, fast) = (speed(203.0), speed(290.0));
        assert!(slow > 0 && fast > 3 * slow, "{slow} y {fast}");
    }

    #[test]
    fn la_rueda_llega_a_donde_va_y_se_para() {
        let mut p = pad(&"línea\r\n".repeat(100));
        let down = |p: &mut Pad| p.view(T).seen()[0].piece.at.start as i32 / 8 * 20 - p.view(T).seen()[0].y;
        p.wheel(60.0, 0.0, 0.2);
        assert!(p.step(0.05, T));
        assert!((1..60).contains(&down(&mut p)));
        p.wheel(60.0, 0.1, 0.2);
        let (mut now, mut last) = (0.1, 0);
        while p.step(now, T) {
            assert!(down(&mut p) >= last, "no va hacia atrás");
            last = down(&mut p);
            now += 0.004;
        }
        assert_eq!(down(&mut p), 120);
        // Contra el final se para, y volver no tiene que deshacer lo que no se movió.
        p.wheel(99999.0, 1.0, 0.2);
        while p.step(now, T) {
            now += 0.004;
        }
        assert_eq!(down(&mut p), 1820);
        p.wheel(-20.0, now, 0.0);
        assert!(!p.step(now, T));
        assert_eq!(down(&mut p), 1800);
    }

    #[test]
    fn reemplazar_todo_deja_el_cursor_donde_estaba() {
        let mut p = pad(&"hola\r\n".repeat(100));
        go(&mut p, &[Rows(50), Right]);
        p.wheel(-60.0, 0.0, 0.0);
        p.step(0.0, T);
        let at = p.caret(T).unwrap();
        let f = Finder::new(&Find { what: "h".into(), ..Find::default() }).unwrap();
        let all: Vec<_> = f.all(p.writer.text(), 0..p.writer.text().len()).collect();
        p.change(all, "\n--", T);
        assert_eq!(p.writer.text().lines(), 201);
        assert_eq!(p.caret(T).unwrap().y, at.y);
        assert_eq!(p.writer.text().line_at(p.spot().at), 101);
    }

    #[test]
    fn otro_texto_en_el_mismo_hueco() {
        let lines = "línea\r\n".repeat(100);
        let mut p = pad("algo");
        p.write("x", T);
        p.load(Text::new(lines.clone()));
        assert_eq!((p.spot(), p.writer.can_undo(), p.writer.is_saved()), (0.into(), false, true));
        // Se vuelve a donde se estaba la otra vez, y se ve.
        p.recall(400, 416);
        assert_eq!(p.writer.picked(), 400..416);
        assert!(p.caret(T).is_some());
        p.recall(416, 400);
        assert_eq!((p.writer.picked(), p.writer.head()), (400..416, 400));
        // Lo que ya no exista se queda lo más cerca posible.
        p.recall(5000, 9000);
        assert_eq!(p.writer.picked(), 800..800);
        // Al cambiar el archivo no se mueve lo que se ve, aunque el cursor no esté ahí.
        p.recall(400, 400);
        p.caret(T);
        p.wheel(-400.0, 0.0, 0.0);
        p.step(0.0, T);
        let top = |p: &mut Pad| p.view(T).seen()[0].piece.at.start;
        let was = top(&mut p);
        assert!(was > 0 && p.caret(T).is_none());
        p.renew(Text::new(lines + "una más"));
        assert_eq!((top(&mut p), p.spot()), (was, 400.into()));
        assert!(p.caret(T).is_none() && p.writer.is_saved());
    }

    #[test]
    fn el_archivo_cambia_y_lo_demas_sigue_en_su_sitio() {
        let lines = "una línea que no cabe entera\r\n".repeat(100);
        let mut p = pad(&lines);
        // Al final de un renglón que sigue en el de abajo.
        go(&mut p, &[Rows(40), End]);
        let before = p.caret(T);
        assert!(p.spot().late && before.is_some());
        p.renew(Text::new(lines.clone() + "una más"));
        assert_eq!(p.caret(T), before);
        // Lo que se estuviera haciendo se deja.
        p.press((0.0, 5.0), 1, false, T);
        p.wheel(400.0, 0.0, 1.0);
        assert!(p.step(0.1, T));
        p.renew(Text::new(lines));
        assert!(!p.step(0.2, T));
        p.drag((50.0, 50.0), T);
        assert!(p.writer.picked().is_empty());
    }

    #[test]
    fn lo_que_se_pinta() {
        let font = Font::new("Consolas", 14.0, 400);
        let color = |r| Color { r, g: 0, b: 0, a: 255 };
        let (text, picked, caret) = (color(1), color(2), Some(color(3)));
        let ink = Ink { font: &font, text, picked, caret, found: None, wrong: None };
        let mut p = pad("uno\r\n\r\ndos y medio que no cabe\r\nfin");
        let draw = |p: &mut Pad, ink: &Ink| {
            let mut s = Scene::default();
            p.draw(&mut s, (30.0, 40.0), ink, T);
            s.ops
        };
        let ops = draw(&mut p, &ink);
        let Op::Scroll(Some(list)) = &ops[0] else { panic!("{ops:?}") };
        assert_eq!((list.clip, list.by), (RectF::new(26.0, 40.0, 208.0, 200.0), 0.0));
        let text = |y, h, t: &str| Op::Text {
            rect: RectF::new(30.0, y, 200.0, h),
            text: t.into(),
            font: font.clone(),
            color: color(1),
            flow: Flow::Rows(Some(200.0)),
        };
        let rect = |x, y, w, r| Op::Rect { rect: RectF::new(x, y, w, 20.0), radius: 0.0, color: color(r) };
        let lines = [text(40.0, 20.0, "uno"), text(80.0, 40.0, "dos y medio que no cabe"), text(120.0, 20.0, "fin")];
        // Una línea vacía no se pinta. El cursor, encima de todo.
        assert_eq!(ops[1..4], lines);
        assert_eq!(ops[4..], [rect(30.0, 40.0, CARET, 3), Op::Scroll(None)]);
        // Lo elegido va detrás de las letras, y un salto de línea elegido se nota.
        p.pick(1..11, T);
        let ops = draw(&mut p, &Ink { caret: None, ..ink });
        let picked = [rect(40.0, 40.0, 30.0, 2), rect(30.0, 60.0, 10.0, 2), rect(30.0, 80.0, 40.0, 2)];
        assert_eq!(ops[1..4], picked);
        assert_eq!(ops[4..7], lines);
        // Al desplazarse, lo que se veía sigue en el mismo sitio de la lista.
        let mut p = pad(&"línea\r\n".repeat(100));
        let before = draw(&mut p, &ink);
        p.wheel(30.0, 0.0, 0.0);
        p.step(0.0, T);
        let after = draw(&mut p, &ink);
        assert!(matches!(after[0], Op::Scroll(Some(s)) if s.by == 30.0), "{:?}", after[0]);
        assert!(after[1] == before[2] && after[8] == before[9], "{after:?}");
        // Lo que se busca.
        let f = Finder::new(&Find { what: "ne".into(), ..Find::default() }).unwrap();
        let mut p = pad("línea ne\r\nNE");
        let ops = draw(&mut p, &Ink { found: Some((&f, color(4))), ..ink });
        let found: Vec<_> = ops.iter().filter(|o| matches!(o, Op::Rect { color, .. } if color.r == 4)).collect();
        assert_eq!(found, [&rect(50.0, 40.0, 20.0, 4), &rect(90.0, 40.0, 20.0, 4), &rect(30.0, 60.0, 20.0, 4)]);
    }

    #[test]
    fn lo_mal_escrito_se_subraya() {
        let red = Color { r: 9, g: 0, b: 0, a: 255 };
        let mut spell = Spell::default();
        let mut now = 0.0;
        // Lo subrayado, después de que Windows haya mirado lo que se ve.
        let mut waves = |p: &mut Pad, size| {
            now += 1.0;
            spell.see(&p.pieces(T), now);
            let all = spell.ask(now + 0.5);
            spell.answer(all.into_iter().map(|t| (t.clone(), check(&t))).collect());
            let (font, c) = (Font::new("", size, 400), Color::default());
            let ink = Ink { font: &font, text: c, picked: c, caret: Some(c), found: None, wrong: Some((&spell, red)) };
            let mut s = Scene::default();
            p.draw(&mut s, (30.0, 40.0), &ink, T);
            let own = |o: &Op| if let Op::Wave { rect, color } = o { Some((*rect, *color)) } else { None };
            let all: Vec<_> = s.ops.iter().filter_map(own).collect();
            assert!(all.iter().all(|w| w.1 == red));
            // El cursor va encima.
            assert!(matches!(s.ops[s.ops.len() - 2..], [Op::Rect { .. }, Op::Scroll(None)]), "{:?}", s.ops);
            all.into_iter().map(|w| w.0).collect::<Vec<_>>()
        };
        let under = |x: f32, y: f32, w| RectF::new(30.0 + x, 40.0 + y - 3.0, w, 3.0);
        let mut p = pad("bien malx\r\n\r\nuna palabra muymalx y la la");
        assert_eq!(p.pieces(T), ["bien malx", "", "una palabra muymalx y la la"]);
        let all = [under(50.0, 20.0, 40.0), under(120.0, 60.0, 70.0), under(50.0, 80.0, 20.0)];
        assert_eq!(waves(&mut p, 14.0), all);
        // Una palabra que se está escribiendo aún puede acabar bien.
        p.go(Bottom, false, T);
        p.write(" pex", T);
        assert_eq!(waves(&mut p, 14.0), all);
        p.write(" ", T);
        assert_eq!(waves(&mut p, 14.0), [&all[..], &[under(80.0, 80.0, 30.0)]].concat());
        p.erase(Left, T);
        assert_eq!(waves(&mut p, 14.0), all);
        // Con solo pasar por ella, no.
        p.go(Left, false, T);
        p.go(Right, false, T);
        assert_eq!(waves(&mut p, 14.0).len(), 4);
        // Con letras más grandes se nota lo mismo, y siempre en píxeles enteros.
        p.fit(Shape { scale: 1.5, ..shape() });
        let r = waves(&mut p, 29.0)[0];
        assert_eq!((r.h * 1.5, r.bottom()), (9.0, 40.0 + 20.0 / 1.5));
    }

    #[test]
    fn la_palabra_marcada_a_la_que_se_apunta() {
        let mut p = pad("bien malx, otro\r\nla la fin pex");
        let mut spell = Spell::default();
        spell.see(&p.pieces(T), 0.0);
        let all = spell.ask(1.0);
        spell.answer(all.into_iter().map(|t| (t.clone(), check(&t))).collect());
        let said = |p: &Pad, m: Option<Mark>| {
            m.map(|m| p.writer.text().read(m.at).into_owned() + if m.twice { "²" } else { "" }).unwrap_or_default()
        };
        // Con el ratón, la que se toca: en el hueco de al lado no hay ninguna, aunque el cursor quede pegado.
        let row = |p: &mut Pad, n: usize| -> Vec<String> {
            let one = |x| {
                let at = (x as f32 * 10.0 + 8.0, n as f32 * 20.0 + 5.0);
                p.aim(at, T);
                let m = p.flaw(&spell, Some(at), T);
                said(p, m)
            };
            (0..18).map(one).collect()
        };
        let times = |t: &str, n| vec![t.to_string(); n];
        assert_eq!(row(&mut p, 0), [times("", 5), times("malx", 4), times("", 9)].concat());
        assert_eq!(
            row(&mut p, 1),
            [times("", 3), times("la²", 2), times("", 5), times("pex", 3), times("", 5)].concat()
        );
        assert_eq!(row(&mut p, 2), times("", 18));
        // Con el teclado, en la que está el cursor, también en sus orillas.
        let keys = |p: &mut Pad| {
            let m = p.flaw(&spell, None, T);
            said(p, m)
        };
        for (at, word) in [(4, ""), (5, "malx"), (7, "malx"), (9, "malx"), (10, ""), (19, ""), (20, "la²"), (30, "pex")]
        {
            p.pick(at..at, T);
            assert_eq!(keys(&mut p), word, "{at}");
        }
        // Lo elegido es para otra cosa, salvo que sea ella o una parte.
        for (r, word) in [(5..9, "malx"), (6..8, "malx"), (5..10, ""), (0..9, ""), (0..30, "")] {
            p.pick(r.clone(), T);
            let at = (68.0, 5.0);
            p.aim(at, T);
            let m = p.flaw(&spell, Some(at), T);
            assert_eq!([said(&p, m), keys(&mut p)], [word, word], "{r:?}");
        }
    }

    #[test]
    fn el_cursor_se_sigue_viendo_aunque_quepa_menos() {
        let font = Font::new("", 1.0, 1);
        let c = Color::default();
        let ink = |caret| Ink { font: &font, text: c, picked: c, caret, found: None, wrong: None };
        let mut p = pad(&"línea\r\n".repeat(100));
        go(&mut p, &[Rows(9)]);
        p.draw(&mut Scene::default(), (0.0, 0.0), &ink(None), T);
        p.fit(Shape { high: 100, ..shape() });
        assert_eq!(p.caret(T).unwrap().y, 80.0);
        // Al haber más sitio no se mueve nada.
        p.draw(&mut Scene::default(), (0.0, 0.0), &ink(None), T);
        p.fit(shape());
        assert_eq!(p.caret(T).unwrap().y, 80.0);
        // Si no se veía, tampoco.
        p.wheel(400.0, 0.0, 0.0);
        p.step(0.0, T);
        let top = p.view(T).seen()[0].piece.at.start;
        p.draw(&mut Scene::default(), (0.0, 0.0), &ink(None), T);
        p.fit(Shape { high: 100, ..shape() });
        assert_eq!((p.caret(T), p.view(T).seen()[0].piece.at.start), (None, top));
    }

    /// Un campo de una línea, como el de buscar: lo que no cabe se va hacia un lado.
    #[test]
    fn un_campo_de_una_linea() {
        let mut p = Pad::new(Text::default(), Eol::Lf);
        p.fit(Shape { wide: 100.0, high: 20, wrap: false, ..shape() });
        "0123456789abcdef".chars().for_each(|c| p.write(&c.to_string(), T));
        let c = p.caret(T).unwrap();
        assert!((50.0..=100.0).contains(&c.x) && c.y == 0.0, "{c:?}");
        go(&mut p, &[Home]);
        assert_eq!(p.caret(T).unwrap(), RectF::new(0.0, 0.0, CARET, 20.0));
    }

    #[test]
    fn a_golpes_no_se_rompe() {
        let moves =
            [Left, Right, WordLeft, WordRight, Home, End, Rows(1), Rows(-1), Rows(7), Above, Below, Top, Bottom];
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let mut p = pad(&crate::page::tests::some_text(&mut d, 60));
            let mut now = 0.0;
            for _ in 0..80 {
                now += d.below(100) as f64 / 1000.0;
                let at = (d.below(260) as f32 - 30.0, d.below(260) as f32 - 30.0);
                let (m, is_on) = (moves[d.below(moves.len())], d.below(2) > 0);
                // Lo que hace el teclado deja siempre el cursor a la vista.
                let mut is_key = true;
                match d.below(16) {
                    0..3 => p.go(m, is_on, T),
                    3 => p.write(["x", " ", "\n", "\t", "ñ", "\u{301}"][d.below(6)], T),
                    4 => p.put(&crate::page::tests::some_text(&mut d, 4), T),
                    5 => p.erase(m, T),
                    6 => p.undo(T),
                    7 => p.redo(T),
                    8 => {
                        p.turn(is_on, d.below(2) > 0, now, 0.2, T);
                        p.step(now + 9.0, T);
                    }
                    _ => is_key = false,
                }
                if is_key && p.shape.high > 0 {
                    let c = p.caret(T).expect("se ve el cursor");
                    let high = p.shape.high.max(p.shape.row) as f32 / p.shape.scale;
                    assert!(c.y >= 0.0 && c.bottom() <= high + 0.01, "{c:?} en {high}");
                }
                if !is_key {
                    match d.below(8) {
                        0 => p.press(at, 1 + d.below(3) as u8, is_on, T),
                        1 => p.drag(at, T),
                        2 => drop(p.release(is_on, T)),
                        3 => p.aim(at, T),
                        4 => p.wheel(at.1 * 3.0, now, 0.1),
                        5 => p.turn(is_on, d.below(2) > 0, now, 0.2, T),
                        6 => p.fit(crate::page::tests::some_shape(&mut d)),
                        _ => drop(p.step(now, T)),
                    }
                }
                let (t, r) = (p.writer.text().clone(), p.writer.picked());
                assert!(r.end <= t.len() && t.near(r.start) == r.start && t.near(r.end) == r.end);
                let font = Font::new("", 1.0, 1);
                let c = Color::default();
                p.draw(
                    &mut Scene::default(),
                    (0.0, 0.0),
                    &Ink { font: &font, text: c, picked: c, caret: Some(c), found: None, wrong: None },
                    T,
                );
            }
        }
    }
}
