//! Cómo se ven los avisos, y el calendario que hay debajo.

use crate::anim::Track;
use crate::center::Dial;
use crate::command::Command;
use crate::dates::Date;
use crate::notices::{Note, Notice, Notices, Row, ago};
use crate::panels::{Kit, Pen};
use crate::roll::Roll;
use crate::ui::{Align, Color, Op, RectF, Scene, Scroll, rows};
use std::collections::{BTreeMap, BTreeSet};

const WIDE: f32 = 360.0;
const SIDE: f32 = 18.0;
const INNER: f32 = WIDE - 2.0 * SIDE;
/// Lo que ocupan a lo alto la cabecera, el nombre de un programa, el botón para ver los demás y lo que
/// se dice si no hay ninguno.
const HEAD: f32 = 54.0;
const NAME: f32 = 36.0;
const MORE: f32 = 34.0;
const EMPTY: f32 = 60.0;
/// Lo que hay entre dos avisos, y lo que se deja dentro de cada uno por arriba y por abajo y por los
/// lados.
const GAP: f32 = 6.0;
const PAD: f32 = 10.0;
const EDGE: f32 = 12.0;
/// Un renglón del título de un aviso y uno de su cuerpo, y lo que los separa.
const TITLE: f32 = 18.0;
const BODY: f32 = 17.0;
const LEAD: f32 = 3.0;
/// La cruz de un aviso, lo que se le deja a la derecha contando su aire, y el botón de cuando no se
/// pueden leer.
const CROSS: f32 = 24.0;
const RIGHT: f32 = CROSS + 8.0;
const BUTTON: f32 = 30.0;
/// El tamaño y el grosor de las letras de un aviso: el título, el cuerpo y la hora.
const HEADING: (f32, u16) = (13.0, 600);
const PLAIN: (f32, u16) = (12.5, 400);
const WHEN: (f32, u16) = (11.0, 400);
/// Del calendario: lo que lo separa de la lista, la fecha de hoy, el mes, las letras de los días y lo
/// que queda debajo.
const APART: f32 = 14.0;
const DATE: f32 = 40.0;
const MONTH: f32 = 34.0;
const NAMES: f32 = 20.0;
const FOOT: f32 = 12.0;
/// Lo que ocupa una semana: en una pantalla baja, menos. Lo que se le quita es para que de la lista se
/// vea al menos esto.
const WEEK: f32 = 32.0;
const TIGHT: f32 = 22.0;
const LEAST: f32 = 88.0;

/// Lo que tardan en aparecer un renglón y en llegar un mes, en segundos. La mitad del camino la hacen
/// en la sexta parte.
const GROW: f32 = 0.28;
const TURN: f32 = 0.32;
/// Lo que se corren un aviso que se quita y los días al cambiar de mes.
const SHIFT: f32 = 16.0;
const SLIDE: f32 = SIDE;

/// Los textos de un aviso, ya partidos en renglones.
struct Texts {
    when: String,
    /// El sitio que hay para lo que va al lado de cuándo llegó.
    beside: f32,
    title: Vec<String>,
    body: Vec<String>,
}

impl Texts {
    fn high(&self) -> f32 {
        self.lead() + self.body.len() as f32 * BODY + PAD
    }

    /// A qué altura empieza el cuerpo.
    fn lead(&self) -> f32 {
        let both = !self.title.is_empty() && !self.body.is_empty();
        PAD + self.title.len() as f32 * TITLE + if both { LEAD } else { 0.0 }
    }
}

/// Cómo van las animaciones del panel, y lo que se guarda de un dibujo para el siguiente.
#[derive(Default)]
pub(crate) struct Stage {
    /// Ya se ha dibujado una vez: lo primero sale en su sitio.
    begun: bool,
    /// En el último dibujo quedaba algo a medias.
    pub(crate) moving: bool,
    pub(crate) list: Roll,
    /// Lo que marca el teclado se está moviendo: hay que seguirlo para que se vea.
    pub(crate) follow: bool,
    /// Cuánto se ve cada renglón.
    grown: BTreeMap<Row, Track>,
    /// El mes que se ve, y lo que le falta para llegar a su sitio: de 1 a 0, o de -1 a 0 si viene del
    /// otro lado.
    month: Option<Date>,
    turn: Track,
    texts: BTreeMap<u32, Texts>,
    /// Lo que se dice si Windows no deja leer los avisos, y con qué letra se partió todo.
    locked: Vec<String>,
    font: String,
    /// A qué altura empieza el calendario.
    pub(crate) low: f32,
    /// Lo que se ha girado la rueda sin llegar a otro mes.
    pub(crate) turned: f32,
}

impl Stage {
    /// Los avisos dicen otra cosa: hay que volver a partir sus textos.
    pub(crate) fn forget(&mut self) {
        self.texts.clear();
    }
}

impl Notices {
    /// El panel y lo que mide.
    pub(crate) fn show(&mut self, k: &Kit) -> ((f32, f32), Scene) {
        let now = k.now;
        self.pose(k);
        let row = |(row, stays)| {
            let grown = self.stage.grown.get(&row)?.at(now).clamp(0.0, 1.0);
            Some((row, stays, grown, self.high(row)))
        };
        let all: Vec<(Row, bool, f32, f32)> = self.rows().into_iter().filter_map(row).collect();
        let long: f32 = all.iter().map(|(_, _, grown, high)| grown * high).sum();
        let rest = HEAD + APART + DATE + MONTH + NAMES + FOOT;
        let week = ((k.room - rest - LEAST) / 6.0).floor().clamp(TIGHT, WEEK);
        let rest = rest + 6.0 * week;
        let seen = long.min((k.room - rest).max(LEAST).floor());
        let h = (rest + seen).round();

        let mut p = Pen { s: k.look.frame(WIDE, h), k, focus: self.hand.on, spanish: self.spanish };
        self.head(&mut p);
        self.stage.list.fit(long, seen);
        let tight = long > seen;
        if tight {
            let clip = RectF::new(SIDE - 4.0, HEAD, INNER + 8.0, seen);
            p.s.list(Scroll { clip, by: self.stage.list.at(now, k.scale), long });
        }
        let mut y = HEAD;
        for (row, stays, grown, high) in all {
            if let Row::Card(id) = row {
                self.draw_card(&mut p, id, y, grown, stays);
            } else {
                let from = p.mark();
                self.row(&mut p, row, RectF::new(SIDE, y, INNER, high));
                p.fade(from, grown, stays);
            }
            y += grown * high;
        }
        if tight {
            p.s.end_list(k.look.text.faded(0.3));
        }
        self.stage.low = HEAD + seen;
        self.calendar(&mut p, HEAD + seen + APART, week);
        self.hand.learn(&p.s);
        // Lo marcado se mueve con lo que tiene encima: se sigue hasta que se para.
        if self.stage.follow {
            self.stage.follow = self.stage.moving;
            if let Some((top, bottom)) = self.hand.place() {
                self.stage.list.reveal(top, bottom, now, k.moves);
            }
        }
        ((WIDE, h), p.s)
    }

    /// Lleva cada animación a donde toca, y parte los textos que falten.
    fn pose(&mut self, k: &Kit) {
        let (now, rows, month) = (k.now, self.rows(), self.month());
        if self.stage.font != k.look.font {
            self.stage.locked = self.locked(k);
            self.stage.font = k.look.font.clone();
            self.stage.forget();
        }
        let s = &mut self.stage;
        let moves = k.moves && std::mem::replace(&mut s.begun, true);
        let long = |seconds: f32| if moves { seconds } else { 0.0 };
        for (row, stays) in rows {
            if stays {
                s.grown.entry(row).or_default().go(1.0, now, long(GROW));
            } else if let Some(t) = s.grown.get_mut(&row) {
                t.go(0.0, now, long(GROW));
            }
        }
        s.grown.retain(|_, t| t.goal() > 0.0 || t.moves(now));
        if let Some(was) = s.month.replace(month).filter(|was| *was != month) {
            s.turn = Track::new(if was < month { 1.0 } else { -1.0 });
            s.turn.go(0.0, now, long(TURN));
        }
        s.moving = s.turn.moves(now) || s.grown.values().any(|t| t.moves(now));
        let cards: BTreeSet<u32> = s.grown.keys().filter_map(|r| r.card()).collect();
        self.sweep(|id| cards.contains(&id));
        for id in cards {
            if !self.stage.texts.contains_key(&id)
                && let Some(t) = self.notice(id).map(|n| self.lay(n, k))
            {
                self.stage.texts.insert(id, t);
            }
        }
    }

    /// Parte los textos de un aviso.
    fn lay(&self, n: &Notice, k: &Kit) -> Texts {
        let split =
            |text: &str, wide, (size, weight), most| rows(text, wide, &k.look.font(size, weight), k.letters, most);
        let when = ago(n.at, self.now(), self.spanish);
        let w = k.letters.text(&when, &k.look.font(WHEN.0, WHEN.1)).0.ceil() + 2.0;
        // Lo de arriba va al lado de cuándo llegó y de la cruz.
        let beside = INNER - EDGE - 8.0 - w - RIGHT;
        let title = split(&n.title, beside, HEADING, 2);
        let body = split(&n.body, if title.is_empty() { beside } else { INNER - 2.0 * EDGE }, PLAIN, 4);
        let none = title.is_empty() && body.is_empty();
        Texts { when, beside, title: if none { split(&n.app, beside, HEADING, 2) } else { title }, body }
    }

    fn high(&self, row: Row) -> f32 {
        match row {
            Row::Name(_) => NAME,
            Row::More(_) => MORE,
            Row::Empty => EMPTY,
            Row::Locked => self.stage.locked.len() as f32 * BODY + BUTTON + 2.0 * PAD + 2.0 * GAP,
            Row::Card(id) => self.stage.texts.get(&id).map_or(0.0, |t| t.high() + GAP),
        }
    }

    fn head(&self, p: &mut Pen) {
        let l = p.k.look;
        let title = p.tr("Notificaciones", "Notifications");
        p.text(RectF::new(SIDE, 11.0, 160.0, 34.0), title, (15.0, 600), l.text, Align::Left);
        let gear = RectF::new(SIDE + INNER - 32.0, 12.0, 32.0, 32.0);
        if self.any() {
            let text = p.tr("Borrar todo", "Clear all");
            let w = p.k.letters.text(text, &l.font(12.0, 500)).0.ceil() + 20.0;
            let r = RectF::new(gear.x - 4.0 - w, gear.y, w, gear.h);
            p.dial(r, 8.0, Dial::Note(Note::DismissAll));
            p.text(r, text, (12.0, 500), l.ink(), Align::Center);
        }
        p.dial(gear, 8.0, Dial::Note(Note::Settings));
        p.icon(gear, "settings", 15.0, l.text);
    }

    /// Lo que se dice si Windows no deja leer los avisos.
    fn locked(&self, k: &Kit) -> Vec<String> {
        let text = if self.spanish {
            "Windows no deja que Tessera lea las notificaciones. Se permite en Configuración, en Privacidad y seguridad."
        } else {
            "Windows isn't letting Tessera read notifications. You can allow it in Settings, under Privacy & security."
        };
        rows(text, INNER - 2.0 * EDGE, &k.look.font(PLAIN.0, PLAIN.1), k.letters, 5)
    }

    /// Un renglón que no es de un aviso.
    fn row(&self, p: &mut Pen, row: Row, r: RectF) {
        let l = p.k.look;
        match row {
            Row::Name(app) => {
                let line = RectF::new(r.x, r.y + r.h - 28.0, r.w, 26.0);
                let icon = RectF::new(line.x + 2.0, line.y + 4.0, 18.0, 18.0);
                if self.images.contains(&app) {
                    p.s.ops.push(Op::Image { rect: icon, image: app, alpha: 1.0 });
                } else {
                    p.icon(icon, "window", 14.0, l.dim);
                }
                let name = RectF::new(icon.right() + 8.0, line.y, r.right() - RIGHT - 8.0 - icon.right(), line.h);
                p.text(name, self.name(app), (12.0, 600), l.dim, Align::Left);
                self.cross(p, line.y + line.h / 2.0, Note::DismissApp(app));
            }
            Row::More(app) => {
                let b = RectF::new(r.x, r.y, r.w, r.h - GAP);
                p.dial(b, 8.0, Dial::Note(Note::More(app)));
                let (text, icon) = match (self.extra(app).unwrap_or(0), self.spanish) {
                    (0, true) => ("Ver menos".into(), "up"),
                    (0, false) => ("Show less".into(), "up"),
                    (n, true) => (format!("Ver {n} más"), "down"),
                    (n, false) => (format!("Show {n} more"), "down"),
                };
                p.text(RectF::new(b.x + EDGE, b.y, b.w - 48.0, b.h), text, (12.0, 500), l.ink(), Align::Left);
                p.icon(RectF::new(b.right() - CROSS - 4.0, b.y, CROSS, b.h), icon, 9.0, l.dim);
            }
            Row::Empty => {
                let text = p.tr("No hay notificaciones nuevas", "No new notifications");
                p.text(RectF { h: r.h - GAP, ..r }, text, (12.5, 400), l.dim, Align::Center);
            }
            Row::Locked => {
                p.s.rect(RectF { h: r.h - GAP, ..r }, 10.0, l.card);
                let mut y = r.y + PAD;
                for t in &self.stage.locked {
                    p.text(RectF::new(r.x + EDGE, y, r.w - 2.0 * EDGE, BODY), t.clone(), PLAIN, l.text, Align::Left);
                    y += BODY;
                }
                let text = p.tr("Abrir la configuración", "Open Settings");
                let w = p.k.letters.text(text, &l.font(12.0, 500)).0.ceil() + 28.0;
                let b = RectF::new(r.x + EDGE, y + GAP, w, BUTTON);
                p.s.rect(b, 8.0, l.text.faded(0.1));
                p.dial(b, 8.0, Dial::Note(Note::Allow));
                p.text(b, text, (12.0, 500), l.text, Align::Center);
            }
            Row::Card(_) => {}
        }
    }

    /// La cruz de la derecha de un renglón, con su centro a esa altura.
    fn cross(&self, p: &mut Pen, y: f32, what: Note) {
        let r = RectF::new(SIDE + INNER - RIGHT + 4.0, y - CROSS / 2.0, CROSS, CROSS);
        p.dial(r, 6.0, Dial::Note(what));
        p.icon(r, "close", 8.5, p.k.look.dim);
    }

    /// Un aviso. Mientras aparece o se va, su tarjeta mide lo que se ve de él; y si se quita, se corre
    /// a un lado.
    fn draw_card(&self, p: &mut Pen, id: u32, y: f32, grown: f32, stays: bool) {
        let (Some(n), Some(t)) = (self.notice(id), self.stage.texts.get(&id)) else { return };
        let l = p.k.look;
        let from = p.mark();
        let r = RectF::new(SIDE, y, INNER, t.high() * grown);
        p.s.rect(r, 10.0_f32.min(r.h / 2.0), l.card);
        if n.opens {
            p.dial(r, 10.0, Dial::Note(Note::Open(id)));
        } else {
            p.s.area(r, Command::Dial(Dial::Note(Note::Open(id))));
            p.ring(r, 10.0, Dial::Note(Note::Open(id)));
        }
        // Las letras, cuando ya hay sitio para ellas y sin salirse de la tarjeta.
        let letters = 2.0 * grown - 1.0;
        if letters > 0.0 {
            let x = r.x + EDGE + t.beside + 8.0;
            let when = RectF::new(x, y + PAD, r.right() - RIGHT - x, TITLE);
            p.text(when, t.when.clone(), WHEN, l.dim, Align::Right);
            let wide = if t.title.is_empty() { t.beside } else { INNER - 2.0 * EDGE };
            let soft = l.text.mix(l.dim, 0.4);
            for (lines, y, wide, high, font, color) in [
                (&t.title, y + PAD, t.beside, TITLE, HEADING, l.text),
                (&t.body, y + t.lead(), wide, BODY, PLAIN, soft),
            ] {
                for (i, text) in lines.iter().enumerate() {
                    let line = RectF::new(r.x + EDGE, y + i as f32 * high, wide, high);
                    if line.bottom() <= r.bottom() {
                        p.text(line, text.clone(), font, color, Align::Left);
                    }
                }
            }
            let middle = y + PAD + TITLE / 2.0;
            if middle + CROSS / 2.0 <= r.bottom() {
                self.cross(p, middle, Note::Dismiss(id));
            }
        }
        let dx = if self.left(id) { (SHIFT * (1.0 - grown) * p.k.scale).round() / p.k.scale } else { 0.0 };
        if grown < 1.0 {
            let own = &mut p.s.ops[from.0..];
            own.iter_mut().enumerate().for_each(|(i, o)| o.drift(dx, if i == 0 { grown } else { letters }));
        }
        if !stays {
            p.s.hits.truncate(from.1);
        }
    }

    fn calendar(&self, p: &mut Pen, y: f32, week: f32) {
        let l = p.k.look;
        p.s.rect(RectF::new(SIDE, y - APART / 2.0, INNER, 1.0), 0.0, l.text.faded(0.1));
        // Pulsar la fecha de hoy vuelve a su mes.
        let today = RectF::new(SIDE - 8.0, y, INNER + 16.0, DATE - 4.0);
        p.dial(today, 8.0, Dial::Note(Note::Today));
        let text = self.today().day_text(self.spanish);
        p.text(RectF::new(SIDE, y, INNER, today.h), text, (16.0, 600), l.text, Align::Left);

        let y = y + DATE;
        let next = RectF::new(SIDE + INNER - 30.0, y, 30.0, 30.0);
        for (r, icon, by) in [(RectF { x: next.x - 34.0, ..next }, "back", -1), (next, "forward", 1)] {
            p.dial(r, 8.0, Dial::Note(Note::Month(by)));
            p.icon(r, icon, 10.0, l.text);
        }
        let column = |i: usize| SIDE + (INNER * i as f32 / 7.0).round();
        let cell = |i: usize, y: f32, h: f32| RectF::new(column(i % 7), y, column(i % 7 + 1) - column(i % 7), h);
        let names = if self.spanish { "LMXJVSD" } else { "MTWTFSS" };
        for (i, name) in names.chars().enumerate() {
            p.text(cell(i, y + MONTH, NAMES), name, (11.0, 600), l.dim, Align::Center);
        }

        // El mes que llega entra por su lado.
        let from = p.s.ops.len();
        let month = self.month();
        let title = RectF::new(SIDE, y, next.x - 40.0 - SIDE, 30.0);
        p.text(title, month.month_text(self.spanish), (13.0, 600), l.text, Align::Left);
        let first = month.number() - i64::from((month.weekday() + 6) % 7);
        let y = y + MONTH + NAMES;
        for i in 0..42 {
            let Some(d) = Date::from_number(first + i as i64) else { continue };
            let r = cell(i, y + (i / 7) as f32 * week, week);
            let own = d.month == month.month;
            let (color, weight) = if d == self.today() {
                let round = (week - 2.0).min(28.0);
                let (x, y) = (r.x + (r.w - round) / 2.0, r.y + (r.h - round) / 2.0);
                p.s.rect(RectF::new(x.round(), y.round(), round, round), round / 2.0, l.accent);
                (Color { a: 255, ..l.background }, 700)
            } else {
                (if own { l.text } else { l.dim.faded(0.6) }, 400)
            };
            p.text(r, d.day.to_string(), (12.5, weight), color, Align::Center);
        }
        let turn = self.stage.turn.at(p.k.now);
        if turn != 0.0 {
            let dx = (turn * SLIDE * p.k.scale).round() / p.k.scale;
            p.s.ops[from..].iter_mut().for_each(|o| o.drift(dx, 1.0 - turn.abs()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::center::{Ask, Do, Tell, image_of};
    use crate::geom::Dir;
    use crate::notices::Notice;
    use crate::notices::tests::{notice, now, some, told};
    use crate::panels::tests::{Desk, Mono, dials, inside, paints, place, says, texts, tidy, within};
    use crate::panels::{Board, glyph};
    use crate::reach::Key;
    use crate::template::Time;
    use crate::ui::{Flow, Measure};

    fn of(app: &str) -> u64 {
        image_of(&format!("{app}!App"))
    }

    fn desk(all: Vec<Notice>) -> Desk<Notices> {
        Desk::new(told(all))
    }

    fn open(id: u32) -> Dial {
        Dial::Note(Note::Open(id))
    }

    fn close(id: u32) -> Dial {
        Dial::Note(Note::Dismiss(id))
    }

    fn gone(ids: &[u32]) -> Vec<Do> {
        vec![Do::Ask(Ask::Dismiss(ids.to_vec()))]
    }

    /// Los avisos que se ven, de arriba abajo.
    fn cards(s: &Scene) -> Vec<u32> {
        dials(s).into_iter().filter_map(|d| if let Dial::Note(Note::Open(id)) = d { Some(id) } else { None }).collect()
    }

    /// Dónde está un texto.
    fn at(s: &Scene, what: &str) -> RectF {
        texts(s).into_iter().find(|t| t.0 == what).unwrap_or_else(|| panic!("«{what}»")).1
    }

    /// Muchos avisos de muchos programas.
    fn many(n: u32) -> Vec<Notice> {
        (1..=n).map(|i| notice(i, &format!("Programa {}", i % 7), 60 * i64::from(i))).collect()
    }

    #[test]
    fn se_ven_los_avisos_y_el_calendario() {
        let mut d = desk(some());
        d.room = 2000.0;
        let size = d.draw();
        tidy(size, &d.s);
        for text in ["Notificaciones", "Borrar todo", "Chat", "Correo", "Reloj", "Título 7", "Cuerpo 7", "Ahora"] {
            assert!(says(&d.s, text), "{text}");
        }
        for text in ["10 min", "14:06", "Ayer 14:30", "Ver 2 más", "lunes, 28 de diciembre", "diciembre de 2026"] {
            assert!(says(&d.s, text), "{text}");
        }
        assert_eq!(cards(&d.s), [7, 8, 1, 2, 3, 6]);
        let has = dials(&d.s);
        for n in [
            Note::Dismiss(7),
            Note::DismissApp(of("Chat")),
            Note::More(of("Correo")),
            Note::DismissAll,
            Note::Settings,
            Note::Month(-1),
            Note::Month(1),
            Note::Today,
        ] {
            assert!(has.contains(&Dial::Note(n)), "{n:?}");
        }
        assert!(!has.contains(&Dial::Note(Note::More(of("Chat")))) && !has.contains(&Dial::Note(Note::Allow)));
        // Cada cosa, en su tarjeta, y cada tarjeta, debajo del nombre de su programa.
        for (id, app) in [(7, "Chat"), (1, "Correo"), (6, "Reloj")] {
            let card = place(&d.s, open(id));
            for what in [format!("Título {id}"), format!("Cuerpo {id}")] {
                assert!(within(&at(&d.s, &what), &card), "{what}");
            }
            assert!(within(&place(&d.s, close(id)), &card));
            assert!(at(&d.s, app).bottom() <= card.y);
        }
        // Todo cabe a lo ancho en su sitio.
        for o in &d.s.ops {
            if let Op::Text { rect, text, font, flow: Flow::Line(_), .. } = o {
                assert!(Mono.text(text, font).0 <= rect.w + 0.1, "«{text}» en {rect:?}");
            }
        }
        d.c.click(Dial::Note(Note::More(of("Correo"))), d.now);
        d.draw();
        assert_eq!(cards(&d.s), [7, 8, 1, 2, 3, 4, 5, 6]);
        assert!(says(&d.s, "Ver menos"));
    }

    #[test]
    fn sin_avisos_o_sin_permiso_lo_dice() {
        let mut d = Desk::new(Notices::new(true, now()));
        let unknown = d.draw();
        assert!(!says(&d.s, "No hay notificaciones nuevas") && !says(&d.s, "Borrar todo"));
        assert!(says(&d.s, "lunes, 28 de diciembre"));
        d.c.hear(Tell::Notices(Some(vec![])), d.now);
        let empty = d.draw();
        tidy(empty, &d.s);
        assert!(says(&d.s, "No hay notificaciones nuevas") && !says(&d.s, "Borrar todo"));
        assert!(empty.1 > unknown.1);
        d.c.hear(Tell::Notices(None), d.now);
        let locked = d.draw();
        tidy(locked, &d.s);
        let own = dials(&d.s);
        assert!(own.contains(&Dial::Note(Note::Allow)) && !own.contains(&Dial::Note(Note::DismissAll)));
        assert!(!says(&d.s, "No hay notificaciones nuevas") && says(&d.s, "Abrir la configuración"));
        let all: Vec<String> = texts(&d.s).into_iter().map(|t| t.0).collect();
        assert!(all.join(" ").contains("Se permite en Configuración, en Privacidad y seguridad."), "{all:?}");
        // En inglés, igual.
        let mut n = Notices::new(false, now());
        n.hear(Tell::Notices(None), 0.0);
        let mut d = Desk::new(n);
        let size = d.draw();
        tidy(size, &d.s);
        assert!(says(&d.s, "Notifications") && says(&d.s, "Monday, December 28") && says(&d.s, "Open Settings"));
        d.c.hear(Tell::Notices(Some(some())), d.now);
        let size = d.draw();
        tidy(size, &d.s);
        assert!(says(&d.s, "Show 2 more") && says(&d.s, "Clear all") && says(&d.s, "Yesterday 2:30 PM"));
    }

    #[test]
    fn los_textos_largos_ocupan_unos_renglones() {
        let long = "Un aviso con un texto que no se acaba nunca y sigue y sigue ".repeat(9);
        let mut all = some();
        (all[5].title, all[5].body) = (long.clone(), long);
        (all[6].body, all[7].title) = ("uno\ndos\n\ntres".into(), String::new());
        let mut d = desk(all);
        d.room = 3000.0;
        let size = d.draw();
        tidy(size, &d.s);
        let lines = |s: &Scene, id: u32, start: f32| -> Vec<String> {
            let card = place(s, open(id));
            let mut own: Vec<_> = texts(s).into_iter().filter(|t| within(&t.1, &card) && t.1.x == start).collect();
            own.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
            own.into_iter().map(|t| t.0).collect()
        };
        let start = at(&d.s, "Título 7").x;
        let all = lines(&d.s, 6, start);
        assert_eq!(all.len(), 6, "dos del título y cuatro del cuerpo: {all:?}");
        assert!(all[1].ends_with('…') && all[5].ends_with('…'), "{all:?}");
        assert_eq!(lines(&d.s, 7, start), ["Título 7", "uno", "dos", "tres"]);
        assert_eq!(lines(&d.s, 8, start), ["Cuerpo 8"], "sin título, el cuerpo va arriba");
        for o in &d.s.ops {
            if let Op::Text { rect, text, font, flow: Flow::Line(_), .. } = o {
                assert!(Mono.text(text, font).0 <= rect.w + 0.1, "«{text}» en {rect:?}");
            }
        }
        // Las tarjetas miden lo justo.
        let high = |id| place(&d.s, open(id)).h;
        assert!(high(8) < high(1) && high(1) < high(7) && high(7) < high(6));
        assert_eq!(high(1), high(2));
    }

    #[test]
    fn el_que_no_se_puede_abrir_no_se_enciende() {
        let mut all = some();
        all[5].opens = false;
        let d = desk(all);
        let hit = |id| d.s.hits.iter().find(|h| h.command == Command::Dial(open(id))).unwrap();
        assert!(hit(1).glows && !hit(6).glows);
        // Pero tiene su tarjeta, como los demás, y con el teclado se puede marcar para quitarlo.
        for id in [1, 6] {
            let r = hit(id).rect;
            assert!(d.s.ops.iter().any(|o| matches!(o, Op::Rect { rect, .. } if *rect == r)), "{id}");
        }
        let mut d = d;
        d.c.hand.on = Some(open(6));
        d.draw();
        assert!(d.ring().is_some_and(|r| r.meets(&place(&d.s, open(6)))));
    }

    #[test]
    fn al_cambiar_la_letra_se_vuelven_a_partir_los_textos() {
        /// Una letra el doble de ancha que las demás.
        struct Fat;
        impl Measure for Fat {
            fn text(&self, text: &str, f: &crate::ui::Font) -> (f32, f32) {
                let (w, h) = Mono.text(text, f);
                (if f.family == "Ancha" { 2.0 * w } else { w }, h)
            }
        }
        let mut all = some();
        all[6].body = "Un aviso que cabe en dos renglones, pero no con cualquier letra".into();
        for told in [Some(all), None] {
            let mut n = Notices::new(true, now());
            n.hear(Tell::Notices(told), 0.0);
            let mut lines = |family: &str| {
                let look = crate::panels::Look { font: family.into(), ..paints() };
                let k = Kit { look: &look, letters: &Fat, room: 900.0, scale: 1.0, now: 0.0, moves: false };
                texts(&n.draw(&k).1).len()
            };
            let (thin, fat) = (lines("Fina"), lines("Ancha"));
            assert!(fat > thin, "{thin} {fat}");
            assert_eq!(lines("Fina"), thin);
        }
    }

    #[test]
    fn cada_programa_lleva_su_icono_si_lo_tiene() {
        let mut d = desk(some());
        let icons = |d: &Desk<Notices>| {
            let is = |o: &Op| if let Op::Image { rect, image, .. } = o { Some((*image, *rect)) } else { None };
            d.s.ops.iter().filter_map(is).collect::<Vec<_>>()
        };
        assert_eq!(icons(&d), []);
        let marks = |d: &Desk<Notices>| texts(&d.s).into_iter().filter(|t| t.0 == glyph("window")).count();
        assert_eq!(marks(&d), 3);
        d.c.images.insert(of("Chat"));
        d.draw();
        assert_eq!((icons(&d).len(), icons(&d)[0].0, marks(&d)), (1, of("Chat"), 2));
        let name = at(&d.s, "Chat");
        let icon = icons(&d)[0].1;
        assert!(icon.right() <= name.x && icon.y >= name.y && icon.bottom() <= name.bottom());
    }

    #[test]
    fn en_una_pantalla_baja_encoge_la_lista_y_no_el_calendario() {
        for all in [vec![], some(), many(60)] {
            for room in [400.0, 424.0, 460.0, 500.0, 600.0, 700.0, 900.0, 1400.0] {
                let mut d = desk(all.clone());
                d.room = room;
                let size = d.draw();
                assert!(size.1 <= room, "{room}: {size:?}");
                inside(size, &d.s);
                let hit = |n| d.s.hits.iter().find(|h| h.command == Command::Dial(Dial::Note(n))).unwrap();
                for n in [Note::Today, Note::Month(1), Note::Settings] {
                    assert!(hit(n).within.is_none(), "{n:?}");
                }
                if all.len() == 60 {
                    let list = hit(Note::Open(1)).within.expect("una lista");
                    assert!(list.long > list.clip.h && list.clip.h >= 88.0, "{room}: {list:?}");
                    assert!(room - size.1 < 1.0, "se usa todo el sitio");
                }
            }
        }
        // Con sitio no hay lista.
        let mut d = desk(some());
        d.room = 2000.0;
        d.draw();
        assert!(d.s.hits.iter().all(|h| h.within.is_none()));
    }

    /// Los días que se ven: cuál es, en qué columna y en qué fila, y si es del mes.
    fn days(s: &Scene) -> Vec<(u32, u32, u32, bool)> {
        let names = at(s, "L");
        let day = |o: &Op| match o {
            Op::Text { rect, text, color, .. } if rect.y >= names.bottom() => {
                text.parse().ok().map(|n: u32| (n, *rect, color.a == 255))
            }
            _ => None,
        };
        let all: Vec<_> = s.ops.iter().filter_map(day).collect();
        let high = all[7].1.y - all[0].1.y;
        let place = |r: &RectF| (((r.x - names.x) / r.w).round() as u32, ((r.y - all[0].1.y) / high).round() as u32);
        all.iter().map(|(n, r, own)| (*n, place(r).0, place(r).1, *own)).collect()
    }

    #[test]
    fn el_calendario_ensena_seis_semanas() {
        let mut d = desk(vec![]);
        let size = d.draw();
        let month = |d: &mut Desk<Notices>, year, month| {
            d.c.turn_to(Date::new(year, month, 1).unwrap());
            let size = d.draw();
            tidy(size, &d.s);
            (days(&d.s), size)
        };
        // El 1 de diciembre de 2026 es martes.
        let (all, _) = month(&mut d, 2026, 12);
        assert_eq!(all.len(), 42);
        assert_eq!((all[0], all[1]), ((30, 0, 0, false), (1, 1, 0, true)));
        assert_eq!((all[31], all[32]), ((31, 3, 4, true), (1, 4, 4, false)));
        // Todos los meses ocupan lo mismo.
        for (y, m) in [(2027, 2), (2026, 8), (2024, 2), (2028, 1), (1900, 1)] {
            let (all, own) = month(&mut d, y, m);
            assert_eq!((all.len(), own), (42, size), "{y}-{m}");
            let own: Vec<u32> = all.iter().filter(|d| d.3).map(|d| d.0).collect();
            assert_eq!(own, (1..=crate::dates::days_in(y, m)).collect::<Vec<_>>(), "{y}-{m}");
            let first = all.iter().find(|d| d.3).unwrap();
            assert_eq!((first.1, first.2), ((Date::new(y, m, 1).unwrap().weekday() + 6) % 7, 0), "{y}-{m}");
        }
        // En las puntas del calendario no hay días de más.
        let (first, _) = month(&mut d, 1, 1);
        assert_eq!((first.len(), first[0]), (42, (1, 0, 0, true)));
        let (last, _) = month(&mut d, 9999, 12);
        assert_eq!(last.last().map(|d| (d.0, d.3)), Some((31, true)));
    }

    #[test]
    fn hoy_va_marcado() {
        let mut d = desk(vec![]);
        // El día que va sobre el color de acento.
        let marked = |d: &Desk<Notices>| {
            let round = |o: &Op| match o {
                Op::Rect { rect, color, .. } if *color == paints().accent => Some(*rect),
                _ => None,
            };
            let spots: Vec<RectF> = d.s.ops.iter().filter_map(round).collect();
            assert!(spots.len() <= 1);
            let on = |r: &RectF| texts(&d.s).into_iter().find(|t| within(r, &t.1)).map(|t| t.0);
            spots.first().and_then(on)
        };
        assert_eq!(marked(&d).as_deref(), Some("28"));
        // En enero también sale el 28, pero el de hoy es el de diciembre.
        d.c.click(Dial::Note(Note::Month(1)), d.now);
        d.draw();
        assert!(says(&d.s, "enero de 2027") && says(&d.s, "lunes, 28 de diciembre"));
        assert_eq!(marked(&d).as_deref(), Some("28"), "se ve en la primera semana");
        d.c.click(Dial::Note(Note::Month(1)), d.now);
        d.draw();
        assert_eq!(marked(&d), None);
        d.c.click(Dial::Note(Note::Today), d.now);
        d.draw();
        assert!(says(&d.s, "diciembre de 2026"));
        assert_eq!(marked(&d).as_deref(), Some("28"));
    }

    // ------------------------------------------------------------------ teclado

    #[test]
    fn la_primera_tecla_marca_el_primer_aviso() {
        for k in [Key::Next, Key::Go(Dir::Down), Key::Act, Key::Home] {
            let mut d = desk(some());
            assert_eq!(d.key(k), [], "{k:?}");
            assert_eq!(d.c.hand.on, Some(open(7)), "{k:?}");
            assert!(d.ring().is_some());
        }
        // Sin avisos, lo primero que haya.
        let mut d = desk(vec![]);
        d.key(Key::Next);
        assert_eq!(d.c.hand.on, dials(&d.s).first().copied());
        let mut d = desk(some());
        d.key(Key::Previous);
        assert_eq!(d.c.hand.on, dials(&d.s).last().copied());
    }

    #[test]
    fn con_el_teclado_se_pasa_por_todo_y_siempre_se_ve() {
        for (room, moves) in [(460.0, false), (460.0, true), (2000.0, true)] {
            let mut d = desk(some());
            (d.room, d.moves) = (room, moves);
            d.draw();
            let all = dials(&d.s);
            let mut been = vec![];
            for _ in 0..all.len() {
                assert_eq!(d.key(Key::Next), []);
                d.wait(1.0);
                let on = d.c.hand.on.unwrap();
                let (r, seen) = (place(&d.s, on), d.seen(on).unwrap_or_else(|| panic!("{room} {on:?}")));
                assert_eq!((r.w, r.h), (seen.w, seen.h), "{room} {on:?}: entero");
                assert!(d.ring().is_some(), "{on:?}");
                been.push(on);
            }
            let sorted = |mut v: Vec<Dial>| {
                v.sort_by_key(|d| format!("{d:?}"));
                v
            };
            assert_eq!(sorted(been), sorted(all));
        }
    }

    #[test]
    fn con_suprimir_se_quita_el_marcado_y_se_pasa_al_siguiente() {
        let mut d = desk(some());
        d.room = 2000.0;
        d.draw();
        let mut delete = |on: Dial| {
            d.c.hand.on = Some(on);
            let does = d.key(Key::Delete);
            (does, d.c.hand.on)
        };
        assert_eq!(delete(open(7)), (gone(&[7]), Some(open(8))));
        assert_eq!(delete(open(8)), (gone(&[8]), Some(open(1))));
        assert_eq!(delete(open(2)), (gone(&[2]), Some(open(3))));
        // En el último, el de antes.
        assert_eq!(delete(open(6)), (gone(&[6]), Some(open(4))));
        // En la cruz se sigue en la cruz, y en la de un programa se quitan todos los suyos.
        assert_eq!(delete(close(1)), (gone(&[1]), Some(close(3))));
        let app = Dial::Note(Note::DismissApp(of("Correo")));
        assert_eq!(delete(app), (gone(&[3, 4, 5]), None));
        // En lo demás no hace nada.
        let today = Dial::Note(Note::Today);
        assert_eq!(delete(today), (vec![], Some(today)));
        let mut d = desk(some());
        assert_eq!(d.key(Key::Delete), []);
    }

    #[test]
    fn con_intro_se_pulsa_y_la_marca_no_se_pierde() {
        let mut d = desk(some());
        d.c.hand.on = Some(close(7));
        assert_eq!((d.key(Key::Act), d.c.hand.on), (gone(&[7]), Some(close(8))));
        d.c.hand.on = Some(open(1));
        assert_eq!(d.key(Key::More), [Do::Menu(open(1))]);
        let mail = Do::Run(Command::Open("shell:AppsFolder\\Correo!App".into()));
        assert_eq!(d.key(Key::Act), [gone(&[1]).remove(0), mail]);
        let more = Dial::Note(Note::More(of("Correo")));
        d.c.hand.on = Some(more);
        assert_eq!((d.key(Key::Act), d.c.hand.on), (vec![], Some(more)));
        assert_eq!(cards(&d.s), [8, 2, 3, 4, 5, 6]);
        assert_eq!((d.key(Key::Escape), d.key(Key::Back)), (vec![Do::Close], vec![]));
        // Al borrarlos todos se vuelve a empezar.
        d.c.hand.on = Some(Dial::Note(Note::DismissAll));
        d.key(Key::Act);
        assert_eq!((d.c.hand.on, cards(&d.s)), (None, vec![]));
    }

    #[test]
    fn lo_marcado_se_sigue_viendo_aunque_cambien_los_avisos() {
        let mut long = notice(3, "Correo", 1800);
        long.body = "Un texto muy largo. ".repeat(20);
        let mut all = some();
        all[2] = long;
        // Al quitar uno se pasa al siguiente, que es más alto y no cabía entero.
        let mut d = desk(all.clone());
        (d.room, d.moves) = (690.0, true);
        d.draw();
        let whole = |d: &Desk<Notices>, on| d.seen(on).is_some_and(|r| r.h == place(&d.s, on).h);
        assert!(whole(&d, open(2)) && !whole(&d, open(3)));
        d.c.hand.on = Some(open(2));
        d.key(Key::Delete);
        play(&mut d, |_| {});
        d.wait(1.0);
        assert!(d.c.hand.on == Some(open(3)) && whole(&d, open(3)));
        // Si lo quita Windows, lo mismo: y si uno cambia, se lee lo nuevo.
        all.retain(|n| n.id != 3 && n.id != 2);
        all[1].title = "Otra cosa".into();
        d.c.hear(Tell::Notices(Some(all)), d.now);
        d.draw();
        assert_eq!(d.c.hand.on, Some(open(4)));
        assert!(says(&d.s, "Otra cosa"));
    }

    #[test]
    fn avanzar_pagina_cambia_de_mes() {
        let mut d = desk(some());
        assert_eq!(d.key(Key::PageDown), []);
        assert!(says(&d.s, "enero de 2027") && d.c.hand.on.is_none());
        d.c.hand.on = Some(open(1));
        d.key(Key::PageUp);
        d.key(Key::PageUp);
        assert!(says(&d.s, "noviembre de 2026"));
        assert_eq!(d.c.hand.on, Some(open(1)));
    }

    // ------------------------------------------------------------ ratón y rueda

    #[test]
    fn la_rueda_mueve_la_lista_o_cambia_de_mes() {
        let mut d = desk(many(60));
        d.room = 700.0;
        d.draw();
        assert_eq!(d.wheel(-1.0, open(1)), []);
        assert_eq!(d.c.roll(d.now, 1.0), Some((102.0, false)));
        // En la cabecera, también la lista.
        d.wheel(1.0, Dial::Note(Note::Settings));
        assert_eq!(d.c.roll(d.now, 1.0), Some((0.0, false)));
        let today = Dial::Note(Note::Today);
        d.wheel(-1.0, today);
        d.draw();
        assert!(says(&d.s, "enero de 2027"));
        assert_eq!(d.c.roll(d.now, 1.0), None);
        d.wheel(2.0, today);
        d.draw();
        assert!(says(&d.s, "noviembre de 2026"));
        // Un panel táctil manda trozos pequeños: cada mes, una muesca.
        (0..4).for_each(|_| _ = d.wheel(-0.25, today));
        d.draw();
        assert!(says(&d.s, "diciembre de 2026"));
        // Lo que se quedó a medias en un sentido no cuenta para el otro.
        d.wheel(-0.75, today);
        d.wheel(0.5, today);
        d.wheel(0.5, today);
        d.draw();
        assert!(says(&d.s, "noviembre de 2026"));
    }

    #[test]
    fn con_la_rueda_la_lista_deja_de_seguir_a_lo_marcado() {
        let mut d = desk(many(60));
        (d.room, d.moves) = (700.0, true);
        d.draw();
        d.c.hand.on = Some(open(1));
        d.key(Key::Delete);
        assert!(d.c.stirs());
        d.wheel(-10.0, open(2));
        play(&mut d, |_| {});
        d.wait(1.0);
        d.draw();
        assert_eq!(d.c.hand.on.and_then(|on| d.seen(on)), None);
    }

    #[test]
    fn se_arrastra_la_marca_de_la_lista() {
        let mut d = desk(many(60));
        let bar = d.s.hits.iter().find(|h| h.command == Command::Scrollbar).unwrap().rect;
        assert!(d.c.grab(&d.s, (bar.x + 2.0, bar.bottom() - 1.0), d.now, false));
        let end = d.c.roll(d.now, 1.0).unwrap();
        assert!(end.0 > 1000.0);
        d.c.drag(&d.s, (0.0, bar.y), d.now);
        assert_eq!(d.c.roll(d.now, 1.0), Some((0.0, false)));
        assert!(d.c.release(d.now) && !d.c.release(d.now));
        let r = place(&d.s, open(1));
        assert!(!d.c.grab(&d.s, (r.x + 5.0, r.y + 5.0), d.now, false));
    }

    // -------------------------------------------------------------- animaciones

    /// Cuadro a cuadro hasta que se para: el alto en cada uno.
    fn play(d: &mut Desk<Notices>, mut each: impl FnMut(&Desk<Notices>)) -> Vec<f32> {
        let mut all = vec![d.draw().1];
        while d.c.stirs() {
            d.wait(0.01);
            let size = d.draw();
            inside(size, &d.s);
            each(d);
            all.push(size.1);
            assert!(all.len() < 200, "no se para");
        }
        for w in all.windows(2) {
            assert!((w[0] - w[1]).abs() < 90.0, "un salto de {} a {}", w[0], w[1]);
        }
        all
    }

    #[test]
    fn lo_primero_que_llega_crece_en_su_sitio() {
        let mut d = Desk::new(Notices::new(true, now()));
        d.moves = true;
        let small = d.draw().1;
        d.c.hear(Tell::Notices(Some(some())), d.now);
        let all = play(&mut d, |_| {});
        assert_eq!(all[0], small, "empieza donde estaba");
        assert!(all.len() > 5 && all.is_sorted(), "{all:?}");
        assert_eq!(cards(&d.s), [7, 8, 1, 2, 3, 6]);
        // Si ya estaban la primera vez que se dibuja, salen en su sitio.
        let mut d = desk(some());
        d.moves = true;
        d.draw();
        assert!(!d.c.stirs());
    }

    #[test]
    fn el_que_se_quita_se_va_de_lado_y_los_demas_suben() {
        let mut d = desk(some());
        (d.moves, d.room) = (true, 2000.0);
        d.draw();
        let (from, below) = (at(&d.s, "Título 7").x, place(&d.s, open(8)).y);
        d.c.click(close(7), d.now);
        let (mut xs, mut ys) = (vec![], vec![]);
        let all = play(&mut d, |d| {
            xs.extend(texts(&d.s).into_iter().find(|t| t.0 == "Título 7").map(|t| t.1.x));
            ys.push(place(&d.s, open(8)).y);
            assert!(!dials(&d.s).contains(&open(7)), "lo que se va no se puede pulsar");
        });
        assert!(xs.len() > 2 && xs.is_sorted() && *xs.last().unwrap() > from, "{xs:?}");
        assert!(ys[0] <= below && ys.is_sorted_by(|a, b| a >= b), "{ys:?}");
        assert!(all.is_sorted_by(|a, b| a >= b) && !says(&d.s, "Título 7"));
        // Si Windows no quiso, vuelve.
        d.c.hear(Tell::Failed(Ask::Dismiss(vec![7])), d.now);
        play(&mut d, |_| {});
        assert_eq!(cards(&d.s)[0], 7);
    }

    #[test]
    fn al_quitar_el_ultimo_se_dice_que_no_hay() {
        let mut d = desk(vec![notice(1, "Uno", 5)]);
        d.moves = true;
        d.draw();
        d.c.click(Dial::Note(Note::DismissAll), d.now);
        d.c.hear(Tell::Notices(Some(vec![])), d.now + 0.02);
        let mut both = 0;
        play(&mut d, |d| both += usize::from(says(&d.s, "Título 1") && says(&d.s, "No hay notificaciones nuevas")));
        assert_eq!(both, 0, "no se leen los dos a la vez");
        assert!(says(&d.s, "No hay notificaciones nuevas") && !says(&d.s, "Uno"));
        let left = |r: &(Row, bool)| matches!(r.0, Row::Name(_) | Row::Card(_));
        assert!(!d.c.rows().iter().any(left), "no queda nada de lo que se fue");
    }

    #[test]
    fn ver_mas_y_ver_menos_tambien_se_mueven() {
        let mut d = desk(some());
        (d.moves, d.room) = (true, 2000.0);
        let start = d.draw().1;
        for grows in [true, false] {
            d.c.click(Dial::Note(Note::More(of("Correo"))), d.now);
            let all = play(&mut d, |_| {});
            assert!(all.len() > 5 && if grows { all.is_sorted() } else { all.is_sorted_by(|a, b| a >= b) });
            assert_eq!(cards(&d.s).len(), if grows { 8 } else { 6 });
        }
        assert_eq!(d.draw().1, start);
    }

    #[test]
    fn el_mes_llega_desde_su_lado() {
        let mut d = desk(some());
        d.moves = true;
        let size = d.draw();
        let left = at(&d.s, "15").x;
        for (by, later) in [(1, true), (-1, false)] {
            d.c.click(Dial::Note(Note::Month(by)), d.now);
            let mut xs = vec![];
            let all = play(&mut d, |d| xs.extend(texts(&d.s).into_iter().find(|t| t.0 == "15").map(|t| t.1.x)));
            assert!(all.iter().all(|h| *h == size.1) && xs.len() > 3);
            let end = *xs.last().unwrap();
            assert!(if later { xs[0] > end } else { xs[0] < end }, "{xs:?}");
        }
        assert_eq!(at(&d.s, "15").x, left);
        // Volver a hoy si ya se está no mueve nada.
        d.c.click(Dial::Note(Note::Today), d.now);
        d.draw();
        assert!(!d.c.stirs());
        // Sin animaciones, de golpe.
        d.moves = false;
        d.c.click(Dial::Note(Note::Month(1)), d.now);
        d.draw();
        assert!(!d.c.stirs() && says(&d.s, "enero de 2027"));
    }

    #[test]
    fn la_hora_de_cada_aviso_pasa_con_el_reloj() {
        let mut d = desk(some());
        assert!(says(&d.s, "Ahora") && says(&d.s, "10 min"));
        d.c.tick(Time { minute: 32, ..now() });
        d.draw();
        assert!(!says(&d.s, "Ahora") && says(&d.s, "2 min") && says(&d.s, "12 min"));
    }
}
