//! Lo que hace el ratón en el explorador de archivos.

use crate::browse::{Ask, BIN, Browse, Focus, Kit, SLIDE};
use crate::browse_apart;
use crate::browse_menu::{Act, Field, Menu};
use crate::browse_peek_view;
use crate::browse_prefs::WIDE;
use crate::browse_view::{self, NAME, Parts};
use crate::folder::By;
use crate::pick::Pick;
use crate::roll::{GLIDE, Roll};
use crate::tab::Place;
use crate::ui::RectF;

/// Lo que puede moverse el ratón sin que deje de ser un clic, en puntos.
pub(crate) const NEAR: f32 = 4.0;
/// Lo que corre la tira de pestañas con cada muesca de la rueda, en puntos.
const NOTCH: f32 = 80.0;
/// Con el recuadro fuera de la lista, lo que corre en un segundo por cada punto que se ha pasado. Y lo más que
/// se cuenta de una vez, en segundos.
const PULL: f32 = 12.0;
pub(crate) const LATE: f64 = 0.1;

/// Lo que se tiene cogido.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Grip {
    #[default]
    None,
    /// Uno de la lista, sin haberlo movido aún.
    Item {
        i: usize,
        at: (f32, f32),
        /// Se ha cogido de donde se lo puede llevar: si no, al mover el ratón se hace un recuadro.
        drags: bool,
        /// Ya estaba elegido: lo que haga el clic se hace al soltar, por si se lo llevan con los demás.
        later: bool,
        ctrl: bool,
        before: Pick,
    },
    /// Lo elegido, cogido con el botón derecho y sin haberlo movido aún.
    Right((f32, f32)),
    /// El recuadro: desde qué punto de la lista, cómo estaba todo, por dónde va el ratón y cuándo se movió la
    /// lista por última vez.
    Sweep {
        from: (f32, f32),
        start: Pick,
        ctrl: bool,
        to: (f32, f32),
        since: Option<f64>,
    },
    /// La marca de una barra, y a cuánto de su principio.
    Down(Act, f32),
    PeekDown(f32),
    /// Una pestaña: a cuánto de su borde de arriba, y en qué puesto estaba.
    Tab(f32, usize),
    /// La raya que hay a la izquierda de una columna: dónde estaba, y lo que medían ella y la de ese lado.
    Edge {
        by: By,
        at: f32,
        own: f32,
        left: (By, f32),
    },
    /// La de un panel, y a cuánto de ella.
    SideEdge(f32),
    FactsEdge(f32),
    Field(Field),
}

impl Grip {
    /// Se cuenta con que cada cosa de la lista siga en su sitio.
    pub fn holds_list(&self) -> bool {
        matches!(self, Grip::Item { .. } | Grip::Sweep { .. })
    }
}

/// Los clics que van seguidos.
#[derive(Default)]
pub(crate) struct Taps {
    on: Option<Act>,
    at: (f32, f32),
    when: f64,
    many: u8,
}

/// Qué puntero toca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Arrow,
    Text,
    /// Se puede llevar a los lados.
    Sides,
}

fn within(r: &RectF, at: (f32, f32)) -> (f32, f32) {
    (at.0 - r.x, at.1 - r.y)
}

/// Por dónde se coge la marca de una barra. Si se ha pulsado fuera de ella, por el medio.
fn held(mark: &RectF, at: (f32, f32)) -> f32 {
    if mark.contains(mark.x, at.1) { at.1 - mark.y } else { mark.h / 2.0 }
}

/// Por dónde va una barra si su marca empieza ahí, de 0 a 1.
fn along(all: &RectF, mark: &RectF, y: f32) -> f32 {
    (y - all.y) / (all.h - mark.h).max(1.0)
}

impl Browse {
    /// Cuántos clics van seguidos.
    fn tap(&mut self, on: &Act, at: (f32, f32), now: f64) -> u8 {
        let t = &self.taps;
        let is_near = (at.0 - t.at.0).hypot(at.1 - t.at.1) <= NEAR;
        let goes_on = t.on.as_ref() == Some(on) && is_near && now - t.when <= self.here.double;
        let many = if goes_on { t.many % 3 + 1 } else { 1 };
        self.taps = Taps { on: Some(on.clone()), at, when: now, many };
        many
    }

    /// Un sitio de la ventana, contando desde el principio de la lista.
    fn inside(&self, at: (f32, f32), p: &Parts, kit: &Kit) -> (f32, f32) {
        let (x, y) = within(&p.list, at);
        (x, y + self.tab().roll.at(kit.now, kit.scale))
    }

    /// Se aprieta el botón en un sitio de la ventana, encima de algo. Devuelve si lo que importa es dónde,
    /// y lo que venga hasta soltarlo es de [`Browse::moved`]. Si no, al soltarlo es un clic: [`Browse::act`].
    pub fn press(&mut self, on: &Act, at: (f32, f32), ctrl: bool, shift: bool, kit: &Kit) -> bool {
        let many = self.tap(on, at, kit.now);
        self.awake = kit.now;
        self.forget();
        match on {
            Act::Field(field) if self.focus == Focus::Field(*field) => {}
            Act::Hint(_) => {}
            Act::Bar | Act::SideBar | Act::FactsBar if self.look_away() => {}
            // Pulsar en otra parte es dejar de escribir.
            _ => self.leave(kit),
        }
        let p = self.fit(kit);
        match *on {
            Act::Item(i) => self.hold(i, at, (ctrl, shift), many, &p, kit),
            Act::List => {
                if !self.tab().is_stale() {
                    if !ctrl && !shift {
                        self.choose().none();
                    }
                    let (from, start) = (self.inside(at, &p, kit), self.tab().pick.clone());
                    self.grip = Grip::Sweep { from, start, ctrl, to: at, since: None };
                }
            }
            Act::Field(field) => {
                self.focus = Focus::Field(field);
                let r = browse_view::line(self, field, &p, kit);
                self.edit(kit, |pad, t| pad.press(within(&r, at), many, shift, t));
                self.grip = Grip::Field(field);
            }
            Act::Blank => self.write_address(kit),
            Act::Bar | Act::SideBar | Act::FactsBar => {
                let (all, roll) = self.bar(on, &p);
                self.grip = Grip::Down(on.clone(), held(&browse_view::mark(roll, &all, kit), at));
                self.moved(at, kit);
            }
            Act::PeekBar => {
                self.grip = Grip::PeekDown(held(&browse_peek_view::mark(self, kit), at));
                self.moved(at, kit);
            }
            Act::Tab(id) => {
                self.act(Act::Tab(id), kit);
                self.strip.grab(id, at.0 - p.strip.x, kit.now);
                self.grip = Grip::Tab(at.1 - p.strip.y, self.at);
            }
            Act::Strip => {
                if many == 2 {
                    self.act(Act::New, kit);
                }
            }
            Act::Edge(by) => {
                let all = browse_view::columns(self, &p);
                if let Some(n) = all.iter().position(|c| c.0 == by).filter(|n| *n > 0) {
                    let left = (all[n - 1].0, all[n - 1].1.w);
                    self.grip = Grip::Edge { by, at: at.0, own: all[n].1.w, left };
                }
            }
            Act::SideEdge => self.grip = Grip::SideEdge(at.0 - p.side.right()),
            Act::FactsEdge => self.grip = Grip::FactsEdge(at.0 - p.facts.x),
            _ => return false,
        }
        true
    }

    /// Dónde va una barra, y lo que corre con ella.
    fn bar(&mut self, on: &Act, p: &Parts) -> (RectF, &mut Roll) {
        match on {
            Act::SideBar => (p.side_down, &mut self.side_roll),
            Act::FactsBar => (p.facts_down, &mut self.facts.roll),
            _ => (p.down, &mut self.tab_mut().roll),
        }
    }

    /// Se aprieta en uno de la lista.
    fn hold(&mut self, i: usize, at: (f32, f32), keys: (bool, bool), many: u8, p: &Parts, kit: &Kit) {
        let ((ctrl, shift), t) = (keys, self.tab());
        // Lo que se ve mientras se va a otra carpeta ya no es de donde se está.
        if t.is_stale() || i >= t.shown.all.len() {
            return;
        }
        if many == 2 && !ctrl && !shift {
            // Entre un clic y otro la lista puede haber puesto ahí a otro: ese aún no se ha pulsado.
            if t.pick.focus() == Some(i) {
                // Lo que se abra puede poner otra cosa debajo del ratón: lo siguiente vuelve a ser un clic.
                self.taps = Taps::default();
                self.choose().go(i, false, false);
                return self.act(Act::Open, kit);
            }
            self.taps.many = 1;
        }
        let t = self.tab();
        let before = t.pick.clone();
        let (is_on, drags) = (before.has(i), self.is_held_by_name(i, at, p, kit));
        match (ctrl, shift) {
            (_, true) => self.choose().go(i, ctrl, true),
            _ if is_on => {}
            (true, _) => self.choose().turn(i),
            _ => self.choose().go(i, false, false),
        }
        self.grip = Grip::Item { i, at, drags, later: is_on && !shift, ctrl, before };
    }

    /// Desde ahí se lo puede llevar: es su nombre, o ya estaba elegido.
    fn is_held_by_name(&self, i: usize, at: (f32, f32), p: &Parts, kit: &Kit) -> bool {
        let (x, y) = self.inside(at, p, kit);
        self.tab().pick.has(i) || browse_view::name_place(self, i, p, kit).contains(x, y)
    }

    /// Se mueve el ratón con el botón apretado.
    pub fn moved(&mut self, at: (f32, f32), kit: &Kit) {
        let p = self.fit(kit);
        match self.grip.clone() {
            Grip::None => {}
            Grip::Item { at: from, .. } | Grip::Right(from) if (at.0 - from.0).hypot(at.1 - from.1) <= NEAR => {}
            Grip::Item { drags: true, .. } | Grip::Right(_) => {
                self.let_go(kit);
                if self.can(&Act::Copy)
                    && let Some(paths) = self.usable(kit.now)
                {
                    self.asks.push(Ask::Drag { paths, moves: self.can(&Act::Cut) });
                }
            }
            Grip::Item { at: from, ctrl, before, .. } => {
                let start = if ctrl { before } else { Pick::new(self.tab().shown.all.len()) };
                self.grip = Grip::Sweep { from: self.inside(from, &p, kit), start, ctrl, to: at, since: None };
                self.sweep(&p, kit);
            }
            Grip::Sweep { from, start, ctrl, since, .. } => {
                self.grip = Grip::Sweep { from, start, ctrl, to: at, since };
                self.sweep(&p, kit);
            }
            Grip::Down(on, hold) => {
                let (all, roll) = self.bar(&on, &p);
                let part = along(&all, &browse_view::mark(roll, &all, kit), at.1 - hold);
                roll.go(part * roll.most(), kit.now, 0.0);
            }
            Grip::PeekDown(hold) => {
                let part = along(&browse_peek_view::sheet(kit).1, &browse_peek_view::mark(self, kit), at.1 - hold);
                self.jump_peek(part, kit);
            }
            Grip::Tab(high, was) if browse_apart::is_far(at, &p, kit) => self.tear(high, was, kit),
            Grip::Tab(..) => {
                if let Some((from, to)) = self.strip.drag(at.0 - p.strip.x, kit.now) {
                    self.bring_tab(from, to);
                    self.lay_tabs(&p, kit);
                }
            }
            Grip::Edge { by, at: from, own, left: (left, wide) } => {
                // Lo que gana una lo pierde la de al lado, y la raya va con el ratón.
                let (least, most) = if left == By::Name { (NAME, f32::MAX) } else { WIDE };
                let by_so = (at.0 - from).min(own - WIDE.0).min(most - wide).max(least - wide).max(own - WIDE.1);
                self.prefs.columns.change(by, |c| c.wide = own - by_so);
                self.prefs.columns.change(left, |c| c.wide = wide + by_so);
            }
            Grip::SideEdge(hold) => self.prefs.side_to(at.0 - hold),
            Grip::FactsEdge(hold) => self.prefs.facts_to(p.status.right() - at.0 + hold),
            Grip::Field(field) => {
                let r = browse_view::line(self, field, &p, kit);
                self.edit(kit, |pad, t| pad.drag(within(&r, at), t));
            }
        }
    }

    /// Elige lo que toca el recuadro.
    fn sweep(&mut self, p: &Parts, kit: &Kit) {
        let (Some(r), Grip::Sweep { start, ctrl, .. }) = (self.swept(p, kit), &self.grip) else { return };
        let (start, ctrl, touched) = (start.clone(), *ctrl, self.tab().spread.touching(r));
        self.choose().sweep(&start, &touched, ctrl);
    }

    /// El recuadro, contando desde el principio de la lista.
    pub(crate) fn swept(&self, p: &Parts, kit: &Kit) -> Option<RectF> {
        let Grip::Sweep { from, to, .. } = &self.grip else { return None };
        let own = (to.0.clamp(p.list.x, p.list.right()), to.1.clamp(p.list.y, p.list.bottom()));
        Some(swept(*from, self.inside(own, p, kit)))
    }

    /// Con el recuadro por encima o por debajo de la lista, ella sigue corriendo. Devuelve si aún le queda.
    pub(crate) fn stretch(&mut self, p: &Parts, kit: &Kit) -> bool {
        let Grip::Sweep { to, since, .. } = &mut self.grip else { return false };
        let past = (to.1 - p.list.y).min(0.0) + (to.1 - p.list.bottom()).max(0.0);
        let long = kit.now - since.replace(kit.now).unwrap_or(kit.now);
        if past == 0.0 {
            *since = None;
            return false;
        }
        let roll = &mut self.tab_mut().roll;
        let from = roll.goal();
        roll.go(from + past * PULL * long.clamp(0.0, LATE) as f32, kit.now, 0.0);
        let goes_on = if past < 0.0 { roll.goal() > 0.0 } else { roll.goal() < roll.most() };
        self.sweep(p, kit);
        goes_on
    }

    /// Se suelta. Con `copy`, el texto que se llevaba se queda también donde estaba.
    pub fn release(&mut self, copy: bool, kit: &Kit) {
        match self.grip.clone() {
            Grip::Item { i, later: true, ctrl, .. } => {
                let pick = self.choose();
                if ctrl { pick.turn(i) } else { pick.go(i, false, false) }
            }
            Grip::Edge { .. } | Grip::SideEdge(_) | Grip::FactsEdge(_) => self.asks.push(Ask::Prefs),
            Grip::Field(_) => self.edit(kit, |pad, t| _ = pad.release(copy, t)),
            _ => {}
        }
        self.let_go(kit);
    }

    /// Suelta lo que se tuviera cogido, sin hacer nada con ello.
    pub(crate) fn let_go(&mut self, kit: &Kit) {
        match std::mem::take(&mut self.grip) {
            Grip::Tab(..) => self.strip.release(kit.now, kit.seconds(SLIDE)),
            Grip::Field(field) => {
                if let Some(pad) = self.pad_mut(field) {
                    pad.let_go();
                }
            }
            _ => {}
        }
        self.catch_up(kit);
    }

    /// Lo mismo, y lo deja como estaba.
    pub(crate) fn cancel(&mut self, kit: &Kit) {
        match self.grip.clone() {
            Grip::Sweep { start, .. } => *self.choose() = start,
            Grip::Edge { by, own, left: (left, wide), .. } => {
                self.prefs.columns.change(by, |c| c.wide = own);
                self.prefs.columns.change(left, |c| c.wide = wide);
            }
            _ => {}
        }
        self.let_go(kit);
    }

    /// El botón del medio.
    pub fn middle(&mut self, on: &Act, kit: &Kit) {
        match on {
            Act::Tab(id) | Act::Close(Some(id)) => self.act(Act::Close(Some(*id)), kit),
            Act::To(place) => self.act(Act::Beside(place.clone()), kit),
            Act::Item(i) => {
                let t = self.tab();
                let is_folder = !t.is_stale() && t.shown.all.get(*i).is_some_and(|n| t.list.is_folder(*n));
                if let Some(path) = self.path(*i).filter(|_| is_folder)
                    && !self.refuses(*i, kit.now)
                {
                    self.act(Act::Beside(Place::Folder(path)), kit);
                }
            }
            _ => {}
        }
    }

    /// Se aprieta el botón derecho. Lo que esté debajo queda elegido, y se lo puede llevar con [`Browse::moved`].
    /// Devuelve qué menú sale si se suelta sin haberlo movido.
    pub fn aim(&mut self, on: &Act, at: (f32, f32), kit: &Kit) -> Option<Menu> {
        self.let_go(kit);
        self.forget();
        if let Act::Field(field) = *on {
            if self.focus != Focus::Field(field) {
                self.leave(kit);
                self.focus = Focus::Field(field);
            }
            let p = self.fit(kit);
            let r = browse_view::line(self, field, &p, kit);
            self.edit(kit, |pad, t| pad.aim(within(&r, at), t));
            return Some(Menu::Field(field));
        }
        self.leave(kit);
        Some(match on {
            Act::Item(_) | Act::List if self.tab().is_stale() => return None,
            Act::Item(i) => {
                let p = self.fit(kit);
                let drags = self.is_held_by_name(*i, at, &p, kit);
                match self.tab().pick.has(*i) {
                    true => self.choose().look(*i),
                    false => self.choose().go(*i, false, false),
                }
                if drags {
                    self.grip = Grip::Right(at);
                }
                Menu::Items
            }
            Act::List => {
                self.choose().none();
                Menu::Folder
            }
            Act::Tab(id) | Act::Close(Some(id)) => Menu::Tab(*id),
            Act::To(place) => Menu::Place(place.clone()),
            Act::Windows(what) if what == BIN => Menu::Bin,
            Act::Blank => Menu::Place(self.tab().place.clone()),
            Act::Sort(_) | Act::Edge(_) => Menu::Columns,
            Act::Back | Act::Forth => Menu::Past(*on == Act::Forth),
            _ => return None,
        })
    }

    /// Lo mismo con la tecla del menú.
    pub fn aim_here(&mut self) -> Option<Menu> {
        match self.focus {
            Focus::Field(field) => Some(Menu::Field(field)),
            // Puede que se haya ido una unidad, y que ya no haya tantos.
            Focus::Side(at) => match self.spots().into_iter().nth(at)?.act {
                Act::To(place) => Some(Menu::Place(place)),
                Act::Windows(what) if what == BIN => Some(Menu::Bin),
                _ => None,
            },
            // Con la vista rápida, lo de la lista está debajo.
            Focus::List if self.peek.is_some() || self.tab().is_stale() => None,
            Focus::List if self.tab().pick.many() > 0 => Some(Menu::Items),
            Focus::List => Some(Menu::Folder),
        }
    }

    /// La rueda, hacia delante en positivo. `lines` son los renglones que mueve cada muesca.
    pub fn wheel(&mut self, turns: f32, lines: f32, ctrl: bool, at: (f32, f32), kit: &Kit) {
        if self.peek.is_some() {
            if !ctrl {
                self.wheel_peek(turns, lines, kit);
            }
            return;
        }
        if ctrl {
            self.turned += turns;
            let steps = self.turned.trunc();
            self.turned -= steps;
            for _ in 0..steps.abs().min(50.0) as u32 {
                self.act(Act::Zoom(steps as i32), kit);
            }
            return;
        }
        let p = self.fit(kit);
        if p.strip.contains(at.0, at.1) {
            let seconds = kit.seconds(if turns.abs() < 1.0 { GLIDE / 4.0 } else { GLIDE });
            return self.strip.roll(-turns * NOTCH, kit.now, seconds);
        }
        // El hueco en el que se escribe un nombre no va con la lista.
        if !self.look_away() {
            self.settle(false, kit);
        }
        let on = match at.0 {
            x if p.side.contains(x, at.1) => Act::SideBar,
            x if p.facts.contains(x, at.1) => Act::FactsBar,
            _ => Act::Bar,
        };
        self.bar(&on, &p).1.wheel(turns, lines, kit.now, kit.moves);
        self.sweep(&p, kit);
    }

    /// Qué puntero toca encima de algo, o con algo cogido.
    pub fn hover(&mut self, on: Option<&Act>, at: (f32, f32), kit: &Kit) -> Hover {
        let field = match (&self.grip, on) {
            (Grip::Edge { .. } | Grip::SideEdge(_) | Grip::FactsEdge(_), _) => return Hover::Sides,
            (Grip::Field(field), _) => *field,
            (Grip::None, Some(Act::Edge(_) | Act::SideEdge | Act::FactsEdge)) => return Hover::Sides,
            (Grip::None, Some(Act::Field(field))) => *field,
            _ => return Hover::Arrow,
        };
        let p = self.fit(kit);
        let r = browse_view::line(self, field, &p, kit);
        let picks = self.pad_mut(field).is_some_and(|pad| pad.picks(within(&r, at), kit.field));
        if picks { Hover::Text } else { Hover::Arrow }
    }
}

/// El recuadro que va de un punto a otro.
fn swept(a: (f32, f32), b: (f32, f32)) -> RectF {
    RectF::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::{Desk, Thing, all, at, renamed};
    use crate::browse_prefs::Prefs;
    use crate::browse_view::parts;
    use crate::tab::View;

    /// Encima del nombre de uno, y en lo que sobra de su fila.
    fn name(d: &mut Desk, i: usize) -> (f32, f32) {
        let r = d.find(&Act::Item(i)).unwrap();
        (r.x + 40.0, r.y + r.h / 2.0)
    }

    fn rest(d: &mut Desk, i: usize) -> (f32, f32) {
        let r = d.find(&Act::Item(i)).unwrap();
        (r.right() - 5.0, r.y + r.h / 2.0)
    }

    fn press(d: &mut Desk, at: (f32, f32)) {
        d.now += 1.0;
        assert_eq!(d.down(at, false, false), None);
    }

    fn drag(paths: &[&str]) -> Ask {
        Ask::Drag { paths: all(paths), moves: true }
    }

    fn many(n: usize) -> Desk {
        let mut d = Desk::new(r"C:\uno", "");
        (0..n).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d
    }

    // ---------------------------------------------------------------- la lista

    #[test]
    fn un_clic_elige() {
        let mut d = Desk::new(r"C:\uno", "a b c d e");
        let mut click = |on: Act, ctrl, shift| {
            d.now += 1.0;
            let at = d.place(&on);
            d.click_at(at, ctrl, shift);
            (d.says(), d.asks())
        };
        let clicks = [
            (Act::Item(1), false, false, "a [b*] c d e"),
            (Act::Item(3), true, false, "a [b] c [d*] e"),
            (Act::Item(1), true, false, "a b* c [d] e"),
            (Act::Item(2), false, true, "a [b] [c*] d e"),
            (Act::Item(4), true, false, "a [b] [c] d [e*]"),
            (Act::Item(3), true, true, "a [b] [c] [d*] [e]"),
            // En lo vacío no se elige nada, pero con Ctrl o Mayús se queda lo que había.
            (Act::List, true, false, "a [b] [c] [d*] [e]"),
            (Act::List, false, true, "a [b] [c] [d*] [e]"),
            (Act::List, false, false, "a b c d* e"),
        ];
        for (on, ctrl, shift, then) in clicks {
            assert_eq!(click(on.clone(), ctrl, shift), (then.into(), vec![]), "{on:?} {ctrl} {shift}");
        }
    }

    #[test]
    fn de_los_elegidos_se_decide_al_soltar() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("end ctrl+a");
        let on = name(&mut d, 1);
        press(&mut d, on);
        assert_eq!(d.says(), "[a] [b] [c*]");
        d.up();
        assert_eq!(d.says(), "a [b*] c");
        d.keys("end ctrl+a");
        d.now += 1.0;
        d.down(on, true, false);
        assert_eq!(d.says(), "[a] [b] [c*]");
        d.up();
        assert_eq!(d.says(), "[a] b* [c]");
        // Con Mayús, al momento.
        d.now += 1.0;
        d.down(on, false, true);
        assert_eq!(d.says(), "a [b*] c");
        d.up();
        assert_eq!((d.says(), d.asks()), ("a [b*] c".into(), vec![]));
    }

    #[test]
    fn un_doble_clic_abre() {
        let mut d = Desk::new(r"C:\uno", "dos/ a b");
        let (on, open) = (name(&mut d, 1), Ask::Open(all(&[r"C:\uno\a"])));
        let mut twice = |then: f64, by: (f32, f32), ctrl, shift| {
            d.now += 1.0;
            d.click_at(on, ctrl, shift);
            d.now += then;
            d.click_at((on.0 + by.0, on.1 + by.1), ctrl, shift);
            d.asks()
        };
        assert_eq!(twice(0.5, (4.0, 0.0), false, false), std::slice::from_ref(&open));
        assert_eq!(twice(0.51, (0.0, 0.0), false, false), []);
        assert_eq!(twice(0.1, (3.0, 3.0), false, false), []);
        assert_eq!(twice(0.1, (0.0, 0.0), true, false), []);
        assert_eq!(twice(0.1, (0.0, 0.0), false, true), []);
        // Con el primero se han podido dejar otros elegidos: se abre solo ese.
        for (ctrl, shift) in [(true, false), (false, true)] {
            d.keys("end");
            d.now += 1.0;
            d.click_at(on, ctrl, shift);
            assert_eq!(d.says(), "dos [a*] [b]");
            d.click_at(on, false, false);
            assert_eq!(d.asks(), std::slice::from_ref(&open));
        }
        // El tercero vuelve a ser el primero.
        d.now += 1.0;
        (0..3).for_each(|_| d.click_at(on, false, false));
        assert_eq!(d.asks(), std::slice::from_ref(&open));
        d.click_at(on, false, false);
        assert_eq!(d.asks(), [open]);
        // Entre dos distintos no es doble, aunque estén pegados.
        d.now += 1.0;
        let r = d.find(&Act::Item(1)).unwrap();
        d.click_at((r.x + 40.0, r.bottom() - 1.0), false, false);
        d.click_at((r.x + 40.0, r.bottom() + 1.0), false, false);
        assert_eq!((d.asks(), d.says()), (vec![], "dos a [b*]".into()));
        // Con varios elegidos abre solo ese, y una carpeta, aquí.
        d.key("ctrl+a");
        d.now += 1.0;
        let on = name(&mut d, 0);
        (0..2).for_each(|_| d.click_at(on, false, false));
        assert_eq!((d.asks(), d.path()), (vec![], r"C:\uno\dos".into()));
    }

    /// Entre los dos clics puede llegar otra lista, y debajo del ratón haber otra cosa.
    #[test]
    fn un_doble_clic_es_en_lo_mismo() {
        let mut d = Desk::new(r"C:\uno", "a b");
        let on = name(&mut d, 0);
        d.click_at(on, false, false);
        d.add(r"C:\uno", "0");
        d.arrive();
        assert_eq!(d.says(), "0 [a*] b");
        d.click_at(on, false, false);
        assert_eq!((d.asks(), d.says()), (vec![], "[0*] a b".into()));
        d.click_at(on, false, false);
        assert_eq!(d.asks(), [Ask::Open(all(&[r"C:\uno\0"]))]);
    }

    /// Lo que se pulsa es de la última vez que se dibujó, y la lista puede ser ya otra.
    #[test]
    fn se_pulsa_en_uno_que_ya_no_esta() {
        let mut d = Desk::new(r"C:\uno", "a b");
        for i in [2, 9] {
            d.b.press(&Act::Item(i), (400.0, 200.0), false, false, &d.kit());
            assert_eq!((d.says(), &d.b.grip), ("a b".into(), &Grip::None), "{i}");
        }
    }

    #[test]
    fn se_llevan_del_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        let on = name(&mut d, 1);
        press(&mut d, on);
        d.to((on.0 + 4.0, on.1));
        assert_eq!((d.says(), d.asks()), ("a [b*] c".into(), vec![]));
        d.to((on.0 + 3.0, on.1 + 3.0));
        assert_eq!(d.asks(), [drag(&[r"C:\uno\b"])]);
        // Ya es cosa de Windows.
        d.to((on.0 + 50.0, on.1 + 50.0));
        d.up();
        assert_eq!((d.says(), d.asks()), ("a [b*] c".into(), vec![]));
        // Los que estén elegidos, de cualquier sitio de su fila.
        d.keys("home shift+down");
        let on = rest(&mut d, 0);
        press(&mut d, on);
        d.to((on.0 - 5.0, on.1));
        assert_eq!((d.asks(), d.says()), (vec![drag(&[r"C:\uno\a", r"C:\uno\b"])], "[a] [b*] c".into()));
        // En iconos, de toda la casilla.
        d.key("ctrl+shift+2");
        d.asks();
        let r = d.find(&Act::Item(2)).unwrap();
        press(&mut d, (r.x + 2.0, r.y + 2.0));
        d.to((r.x + 10.0, r.y + 2.0));
        assert_eq!(d.asks(), [drag(&[r"C:\uno\c"])]);
    }

    /// Con el botón derecho se llevan igual, y al soltarlos se pregunta. Si el ratón no se mueve, sale su menú.
    #[test]
    fn se_llevan_con_el_boton_derecho() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        let aim = |d: &mut Desk, i, at| d.b.aim(&Act::Item(i), at, &d.kit());
        let on = name(&mut d, 1);
        assert_eq!(aim(&mut d, 1, on), Some(Menu::Items));
        d.to((on.0 + 4.0, on.1));
        assert_eq!((d.says(), d.asks()), ("a [b*] c".into(), vec![]));
        d.to((on.0 + 3.0, on.1 + 3.0));
        assert_eq!(d.asks(), [drag(&[r"C:\uno\b"])]);
        d.to((on.0 + 50.0, on.1 + 50.0));
        d.up();
        assert_eq!((d.says(), d.asks()), ("a [b*] c".into(), vec![]));
        // Los que estén elegidos, de cualquier sitio de su fila.
        d.keys("home shift+down");
        let on = rest(&mut d, 0);
        aim(&mut d, 0, on);
        d.to((on.0 - 5.0, on.1));
        assert_eq!((d.asks(), d.says()), (vec![drag(&[r"C:\uno\a", r"C:\uno\b"])], "[a*] [b] c".into()));
        // De lo que sobra de la fila de otro no se lleva nada, y tampoco sale un recuadro.
        let on = rest(&mut d, 2);
        assert_eq!(aim(&mut d, 2, on), Some(Menu::Items));
        d.to((on.0 - 5.0, on.1 - 60.0));
        d.up();
        assert_eq!((d.says(), d.asks()), ("a b [c*]".into(), vec![]));
        // Una vez suelto, el ratón ya no lleva nada.
        let on = name(&mut d, 0);
        aim(&mut d, 0, on);
        d.up();
        d.to((on.0 + 50.0, on.1));
        assert_eq!(d.asks(), []);
    }

    #[test]
    fn lo_que_no_se_puede_llevar() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.put(r"C:\uno\b.", Thing { odd: true, ..Thing::default() });
        d.arrive();
        let on = name(&mut d, 1);
        press(&mut d, on);
        d.to((on.0 + 9.0, on.1));
        assert_eq!((d.asks(), d.note().is_empty()), (vec![], false));
        // Del inicio, una unidad no, y lo demás no se quita de donde está.
        d.go("");
        let on = d.place(&Act::Item(2));
        press(&mut d, on);
        d.to((on.0 + 9.0, on.1));
        d.up();
        assert_eq!((d.asks(), d.b.tab().name(2)), (vec![], r"C:\"));
        let on = d.place(&Act::Item(0));
        press(&mut d, on);
        d.to((on.0 + 9.0, on.1));
        assert_eq!(d.asks(), [Ask::Drag { paths: all(&[r"C:\Users\yo\Downloads"]), moves: false }]);
    }

    #[test]
    fn con_un_recuadro_se_eligen_los_que_toca() {
        let mut d = Desk::new(r"C:\uno", "a b c d e");
        d.keys("end ctrl+a");
        // Desde lo vacío, hacia arriba.
        let r = d.find(&Act::Item(4)).unwrap();
        press(&mut d, (r.x + 200.0, r.bottom() + 20.0));
        assert_eq!(d.says(), "a b c d e*");
        d.to((r.x + 190.0, r.bottom() + 1.0));
        assert_eq!(d.says(), "a b c d e*");
        d.to((r.x + 180.0, r.y - 1.0));
        assert_eq!(d.says(), "a b c [d] [e*]");
        d.to((r.x + 180.0, r.y + 1.0));
        assert_eq!(d.says(), "a b c d [e*]");
        d.up();
        // Desde lo que sobra de la fila de uno. Hasta que se mueve es un clic.
        let on = rest(&mut d, 1);
        press(&mut d, on);
        assert_eq!(d.says(), "a [b*] c d e");
        d.to((on.0 - 4.0, on.1));
        d.to((on.0 - 9.0, on.1 + 60.0));
        assert_eq!(d.says(), "a [b] [c] [d*] e");
        d.up();
        assert_eq!((d.says(), d.asks()), ("a [b] [c] [d*] e".into(), vec![]));
        // Con Ctrl les da la vuelta, y al volver se quedan como estaban.
        d.now += 1.0;
        let on = rest(&mut d, 4);
        d.down(on, true, false);
        assert_eq!(d.says(), "a [b] [c] [d] [e*]");
        d.to((on.0 - 9.0, on.1 - 60.0));
        assert_eq!(d.says(), "a [b] c d [e*]");
        d.to((on.0 - 9.0, on.1));
        assert_eq!(d.says(), "a [b] [c] [d] [e*]");
        d.up();
        // Esc lo deja todo como antes.
        let on = rest(&mut d, 0);
        press(&mut d, on);
        d.to((on.0 - 9.0, on.1 + 200.0));
        d.key("esc");
        d.to((on.0 - 9.0, on.1 + 30.0));
        d.up();
        assert_eq!(d.b.tab().pick.many(), 0);
    }

    /// Con el recuadro a medias, si se hace otra cosa se queda como iba: la lista ya puede ser otra.
    #[test]
    fn el_recuadro_se_suelta_al_hacer_otra_cosa() {
        let others: [fn(&mut Desk); 4] = [
            |d| d.key("ctrl+f"),
            |d| d.act(Act::Sort(By::Size)),
            |d| d.act(Act::View(View::Icons(48))),
            |d| d.b.adjust(Prefs::default(), &d.kit()),
        ];
        for (n, other) in others.into_iter().enumerate() {
            let mut d = Desk::new(r"C:\uno", "a b c d e");
            let r = d.find(&Act::Item(4)).unwrap();
            press(&mut d, (r.x + 200.0, r.bottom() + 20.0));
            d.to((r.x + 180.0, r.y - 1.0));
            assert_eq!(d.says(), "a b c [d] [e*]");
            other(&mut d);
            d.to((r.x + 180.0, r.y - 100.0));
            assert_eq!((d.b.tab().pick.many(), &d.b.grip), (2, &Grip::None), "{n}");
            d.up();
        }
    }

    #[test]
    fn el_recuadro_corre_la_lista() {
        let mut d = many(40);
        let p = parts(&d.b, &d.kit());
        let on = rest(&mut d, 2);
        press(&mut d, on);
        let past = |by: f32| (on.0 - 20.0, p.list.bottom() + by);
        d.to(past(10.0));
        let at = |d: &Desk| d.b.tab().roll.at(d.now, 1.0);
        assert_eq!(at(&d), 0.0);
        // Doce por punto y segundo.
        d.wait(1.0);
        assert!((at(&d) - 120.0).abs() < 1.0, "{}", at(&d));
        assert!(d.step());
        d.to(past(-1.0));
        d.wait(1.0);
        let was = at(&d);
        assert!((was - 120.0).abs() < 8.0, "dentro de la lista se para: {was}");
        assert!(!d.step());
        d.to(past(10.0));
        assert_eq!(at(&d), was, "vuelve a empezar poco a poco");
        d.to(past(100.0));
        d.wait(3.0);
        assert_eq!((at(&d), d.b.tab().pick.many()), (d.b.tab().roll.most(), 38));
        assert!(!d.step(), "ya no le queda");
        d.to((on.0 - 20.0, -50.0));
        d.wait(0.1);
        assert!(d.step());
        d.wait(3.0);
        assert_eq!((at(&d), d.b.tab().pick.many()), (0.0, 3));
        assert!(!d.step(), "ya no le queda");
        d.up();
        // Con la rueda también.
        d.act(Act::Unpick);
        let on = rest(&mut d, 2);
        press(&mut d, on);
        d.to((on.0 - 20.0, on.1 + 30.0));
        assert_eq!(d.b.tab().pick.many(), 2);
        d.b.wheel(-1.0, 3.0, false, on, &d.kit());
        assert_eq!(d.b.tab().pick.many(), 5);
        d.up();
    }

    #[test]
    fn el_recuadro_en_iconos() {
        let mut d = many(40);
        d.key("ctrl+shift+2");
        let r: Vec<_> = (0..14).map(|i| d.find(&Act::Item(i)).unwrap()).collect();
        let row = r.iter().take_while(|o| o.y == r[0].y).count();
        assert!((3..8).contains(&row));
        // Del hueco que hay entre el tercero y el cuarto a en medio del segundo de la fila de abajo.
        press(&mut d, (r[2].right() + 2.0, r[2].y + 50.0));
        d.to((r[1].x + 50.0, r[row].y + 50.0));
        assert_eq!(d.b.tab().pick.all().collect::<Vec<_>>(), [1, 2, row + 1, row + 2]);
        d.to((r[4].x + 1.0, r[2].y + 60.0));
        assert_eq!(d.b.tab().pick.all().collect::<Vec<_>>(), [3, 4]);
        d.up();
    }

    #[test]
    fn lo_que_se_lee_espera_a_que_se_suelte() {
        let mut d = Desk::new(r"C:\uno", "b c d");
        for moves in [false, true] {
            let on = rest(&mut d, 1);
            press(&mut d, on);
            if moves {
                d.to((on.0 - 9.0, on.1 + 9.0));
            }
            let was = d.says();
            d.add(r"C:\uno", if moves { "0" } else { "a" });
            d.arrive();
            assert_eq!(d.says(), was, "{moves}");
            d.up();
            assert_ne!(d.says(), was, "{moves}");
        }
        assert_eq!(d.says(), "0 a [b*] c d");
        // Si mientras tanto se va a otra pestaña, no se pierde.
        let on = rest(&mut d, 1);
        press(&mut d, on);
        d.add(r"C:\uno", "9");
        d.arrive();
        d.key("ctrl+t");
        d.slow = true;
        d.key("ctrl+tab");
        assert_eq!(d.says(), "0 [a*] 9 b c d".replace("[a*] 9", "9 [a*]"));
    }

    // ---------------------------------------------------------------- las barras

    #[test]
    fn la_barra_de_la_lista() {
        let mut d = many(60);
        let p = parts(&d.b, &d.kit());
        let mark = |d: &Desk| browse_view::mark(&d.b.tab().roll, &p.down, &d.kit());
        let roll = |d: &Desk| (d.b.tab().roll.goal(), d.b.tab().roll.most());
        let (x, own) = (p.down.x + 6.0, mark(&d));
        // Cogida por donde sea, no se mueve hasta que se mueve el ratón.
        press(&mut d, (x, own.y + 20.0));
        assert_eq!(roll(&d).0, 0.0);
        d.to((x, own.y + 30.0));
        // La lista corre por píxeles enteros.
        assert!((mark(&d).y - own.y - 10.0).abs() < 0.2);
        d.to((x + 300.0, 2000.0));
        assert_eq!(roll(&d).0, roll(&d).1);
        d.to((x, 0.0));
        assert_eq!(roll(&d).0, 0.0);
        d.up();
        d.to((x, 2000.0));
        assert_eq!(roll(&d).0, 0.0);
        // Fuera de la marca, la marca va al ratón.
        press(&mut d, (x, p.down.y + 300.0));
        assert!((mark(&d).y + own.h / 2.0 - p.down.y - 300.0).abs() < 0.2);
        d.up();
        // Lo elegido no cambia.
        assert_eq!((d.b.tab().pick.many(), d.b.grip.clone()), (0, Grip::None));
    }

    #[test]
    fn la_barra_del_panel() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.room.1 = 320.0;
        d.step();
        let p = parts(&d.b, &d.kit());
        let most = d.b.side_roll.most();
        assert!(most > 0.0);
        press(&mut d, (p.side_down.x + 6.0, p.side_down.bottom() - 1.0));
        assert_eq!(d.b.side_roll.goal(), most);
        d.to((0.0, 0.0));
        assert_eq!((d.b.side_roll.goal(), d.b.tab().roll.goal()), (0.0, 0.0));
        d.up();
        // Y con el teclado, se ve en el que se está.
        d.keys("tab end");
        assert_eq!(d.b.side_roll.goal(), most);
        assert!(d.find(&Act::Windows("shell:RecycleBinFolder".into())).is_some());
    }

    #[test]
    fn la_rueda() {
        let mut d = many(60);
        d.room.1 = 320.0;
        d.step();
        let p = parts(&d.b, &d.kit());
        let mut wheel = |turns: f32, ctrl: bool, r: RectF| {
            d.b.wheel(turns, 3.0, ctrl, (r.x + r.w / 2.0, r.y + r.h / 2.0), &d.kit());
            d.serve();
            (d.b.tab().roll.goal(), d.b.side_roll.goal())
        };
        let (down, _) = wheel(-1.0, false, p.list);
        assert!(down > 0.0);
        assert_eq!(wheel(-1.0, false, p.tools), (2.0 * down, 0.0));
        let (list, side) = wheel(-1.0, false, p.side);
        assert_eq!(list, 2.0 * down);
        assert!(side > 0.0);
        assert_eq!(wheel(5.0, false, p.list), (0.0, side));
        // Con Ctrl, el tamaño, aunque la muesca llegue a trozos. La lista no corre.
        assert_eq!(wheel(-0.5, true, p.list).0, 0.0);
        wheel(1.0, true, p.list);
        assert_eq!(d.b.tab().form.view, View::Rows);
        d.b.wheel(0.5, 3.0, true, (500.0, 300.0), &d.kit());
        assert_eq!(d.b.tab().form.view, View::Icons(48));
        d.b.wheel(2.0, 3.0, true, (500.0, 300.0), &d.kit());
        assert_eq!(d.b.tab().form.view, View::Icons(96));
        d.b.wheel(-9.0, 3.0, true, (500.0, 300.0), &d.kit());
        assert_eq!(d.b.tab().form.view, View::Rows);
    }

    #[test]
    fn la_rueda_en_las_pestanas() {
        let mut d = Desk::with(Prefs::default(), &[(r"C:\uno", "a")], &[r"C:\uno"; 15]);
        let p = parts(&d.b, &d.kit());
        let on = (p.strip.x + 50.0, p.strip.y + 5.0);
        let first = |d: &Desk| d.b.strip.places(d.now)[0].1;
        let was = first(&d);
        for (turns, by) in [(-1.0, -80.0), (-0.5, -120.0), (1.0, -40.0)] {
            d.b.wheel(turns, 3.0, false, on, &d.kit());
            d.step();
            assert_eq!(first(&d) - was, by, "{turns}");
        }
        assert_eq!(d.b.tab().roll.goal(), 0.0);
        // Con el panel táctil llega a trozos muy seguidos, y cada uno va más deprisa.
        d.moves = true;
        for (turns, long) in [(-1.0, GLIDE), (-0.5, GLIDE / 4.0)] {
            d.b.wheel(turns, 3.0, false, on, &d.kit());
            d.now += f64::from(long) - 0.01;
            assert!(d.step(), "{turns}");
            d.now += 0.02;
            assert!(!d.step(), "{turns}");
        }
    }

    /// Mientras corre una lista no se enciende lo que pasa por debajo del puntero.
    #[test]
    fn si_corre_alguna_lista() {
        let mut d = many(60);
        (d.moves, d.room.1) = (true, 320.0);
        d.step();
        let p = parts(&d.b, &d.kit());
        assert!(!d.b.slides());
        for r in [p.list, p.side] {
            d.b.wheel(-1.0, 3.0, false, (r.x + r.w / 2.0, r.y + r.h / 2.0), &d.kit());
            d.now += 0.01;
            assert!(d.step() && d.b.slides(), "{r:?}");
            d.wait(1.0);
            assert!(!d.step() && !d.b.slides(), "{r:?}");
        }
    }

    /// Un nombre que no vale se deja, y no se queda en un sitio en el que ya no se ve.
    #[test]
    fn la_rueda_con_un_nombre_a_medias() {
        for (name, then) in [("con", None), ("x", Some("x"))] {
            let mut d = many(60);
            d.keys("home f2");
            d.write(name);
            d.asks();
            d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit());
            assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
            d.serve();
            let want = then.map(|n| renamed(r"C:\uno\a0", n));
            assert_eq!(d.asks(), Vec::from_iter(want), "{name}");
        }
    }

    /// Con varios nombres a la vez se puede mirar cómo quedarían los demás sin dejar de escribir.
    #[test]
    fn la_rueda_con_varios_nombres_a_medias() {
        let mut d = many(60);
        d.keys("home shift+end f2");
        d.write("con");
        let is_seen = |d: &Desk| browse_view::name_line(&d.b, &parts(&d.b, &d.kit()), &d.kit()).is_some();
        let own = |d: &Desk| (d.field(Field::Name), d.b.focus);
        let writing = ("con".to_string(), Focus::Field(Field::Name));
        let p = parts(&d.b, &d.kit());
        let (list, side) = ((500.0, 300.0), (p.side.x + 20.0, p.side.y + 20.0));
        let bar = (p.down.x + 6.0, p.down.y + 5.0);
        assert!(is_seen(&d));
        for by in [list, bar] {
            d.asks();
            if by == bar {
                press(&mut d, bar)
            } else {
                d.b.wheel(50.0, 3.0, false, by, &d.kit())
            }
            d.serve();
            d.step();
            assert_eq!((own(&d), d.asks(), d.b.tab().roll.goal()), (writing.clone(), vec![], 0.0));
            d.up();
            assert!(!is_seen(&d));
            assert_eq!((d.b.label(0), d.b.label(59)), ("con (1)", "con (60)"));
            // Al volver a escribir se ve lo que se escribe, y donde se estaba.
            d.key("shift+left");
            assert!(is_seen(&d) && d.b.tab().roll.goal() > 0.0);
            assert_eq!(d.field(Field::Name), "co[n]");
            d.key("end");
        }
        // Lo del panel no tiene que ver con la lista.
        d.b.wheel(-1.0, 3.0, false, side, &d.kit());
        assert!(own(&d) == writing && is_seen(&d));
        // Pulsar en otra parte sí es dejarlo.
        let on = name(&mut d, 58);
        press(&mut d, on);
        d.up();
        assert_eq!(own(&d), ("-".into(), Focus::List));
        // Con dos ya son varios.
        d.keys("home shift+down f2");
        d.b.wheel(-1.0, 3.0, false, list, &d.kit());
        assert_eq!(d.b.focus, Focus::Field(Field::Name));
    }

    /// Girarla con algo cogido no lo suelta.
    #[test]
    fn la_rueda_con_algo_cogido() {
        let mut d = many(60);
        let p = parts(&d.b, &d.kit());
        press(&mut d, (p.down.x + 6.0, p.down.y + 5.0));
        d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.to((p.down.x + 6.0, 2000.0));
        assert_eq!(d.b.tab().roll.goal(), d.b.tab().roll.most());
        d.up();
        let on = d.place(&Act::SideEdge);
        press(&mut d, on);
        d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.to((on.0 + 50.0, on.1));
        assert_eq!(d.b.prefs.side_wide, 250.0);
        d.up();
        let on = name(&mut d, 59);
        press(&mut d, on);
        d.b.wheel(1.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.asks();
        d.to((on.0 + 50.0, on.1));
        assert_eq!(d.asks(), [drag(&[r"C:\uno\a59"])]);
    }

    // ---------------------------------------------------------------- pestañas

    #[test]
    fn las_pestanas_con_el_raton() {
        let mut d = Desk::with(Prefs::default(), &[(r"C:\uno", "a")], &["", r"C:\uno", r"D:\"]);
        let (home, uno, last) = (d.id(0), d.id(1), d.id(2));
        // Se enseña al pulsarla, sin esperar a soltar.
        let on = d.place(&Act::Tab(uno));
        press(&mut d, on);
        assert_eq!(d.names(), "Inicio [uno] Datos (D:)");
        d.to(on);
        assert_eq!(d.place(&Act::Tab(uno)), on);
        d.to((on.0 + 60.0, on.1));
        assert_eq!(d.names(), "Inicio [uno] Datos (D:)");
        d.to((on.0 + 300.0, on.1));
        assert_eq!(d.names(), "Inicio Datos (D:) [uno]");
        d.to((0.0, 20.0));
        assert_eq!(d.names(), "[uno] Inicio Datos (D:)");
        // Pueden llegar varios movimientos antes de volver a colocar nada.
        for x in [300.0, 300.0, 0.0, 0.0] {
            d.b.moved((x, 20.0), &d.kit());
        }
        assert_eq!(d.names(), "[uno] Inicio Datos (D:)");
        d.up();
        d.to((900.0, 20.0));
        assert_eq!(d.names(), "[uno] Inicio Datos (D:)");
        // La «x», y el botón del medio.
        d.click(Act::Close(Some(home)));
        assert_eq!(d.names(), "[uno] Datos (D:)");
        d.b.middle(&Act::Tab(last), &d.kit());
        d.b.middle(&Act::Strip, &d.kit());
        assert_eq!(d.names(), "[uno]");
        // Una nueva: el botón, o un doble clic en lo vacío.
        d.click(Act::New);
        assert_eq!(d.names(), "uno [Inicio]");
        d.now += 1.0;
        d.click(Act::Strip);
        assert_eq!(d.b.tabs().len(), 2);
        d.click(Act::Strip);
        assert_eq!(d.names(), "uno Inicio [Inicio]");
    }

    #[test]
    fn el_boton_del_medio() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.put(r"C:\uno\rara.", Thing { is_folder: true, odd: true, ..Thing::default() });
        d.arrive();
        for on in [Act::Item(0), Act::Item(2), Act::Item(9), Act::List, Act::To(at(r"D:\"))] {
            d.b.middle(&on, &d.kit());
            d.serve();
        }
        assert_eq!((d.names(), d.asks(), d.says()), ("[uno] dos Datos (D:)".into(), vec![], "dos rara. a.txt".into()));
        // En la que Windows no entiende, nada: abriría otra.
        d.b.middle(&Act::Item(1), &d.kit());
        assert_eq!((d.b.tabs().len(), d.note().is_empty()), (3, false));
    }

    // ---------------------------------------------------------------- columnas y panel

    fn wide(d: &Desk) -> Vec<f32> {
        browse_view::columns(&d.b, &parts(&d.b, &d.kit())).iter().map(|c| c.1.w).collect()
    }

    /// Lleva algo de un sitio a otro.
    fn pull(d: &mut Desk, on: Act, by: f32) {
        let from = d.place(&on);
        press(d, from);
        d.to((from.0 + by, from.1 + 300.0));
        d.up();
    }

    #[test]
    fn el_ancho_de_las_columnas() {
        let mut d = Desk::new(r"C:\uno", "a");
        assert_eq!(wide(&d), [380.0, 150.0, 160.0, 90.0]);
        // Lo que gana una lo pierde la de su izquierda.
        pull(&mut d, Act::Edge(By::Size), -30.0);
        assert_eq!((wide(&d), d.asks()), (vec![380.0, 150.0, 130.0, 120.0], vec![Ask::Prefs]));
        pull(&mut d, Act::Edge(By::Changed), 20.0);
        assert_eq!(wide(&d), [400.0, 130.0, 130.0, 120.0]);
        // Hasta lo mínimo de cada una.
        pull(&mut d, Act::Edge(By::Size), -500.0);
        assert_eq!(wide(&d), [400.0, 130.0, 60.0, 190.0]);
        pull(&mut d, Act::Edge(By::Size), 500.0);
        assert_eq!(wide(&d), [400.0, 130.0, 190.0, 60.0]);
        pull(&mut d, Act::Edge(By::Changed), -500.0);
        assert_eq!(wide(&d), [180.0, 350.0, 190.0, 60.0]);
        // Con Esc se quedan como estaban.
        let on = d.place(&Act::Edge(By::Kind));
        press(&mut d, on);
        d.to((on.0 - 40.0, on.1));
        assert_eq!(wide(&d), [180.0, 310.0, 230.0, 60.0]);
        d.asks();
        d.key("esc");
        d.to((on.0 - 90.0, on.1));
        d.up();
        assert_eq!((wide(&d), d.asks()), (vec![180.0, 350.0, 190.0, 60.0], vec![]));
    }

    /// Entre dos que ya miden lo suyo, ninguna pasa de lo que puede medir.
    #[test]
    fn el_ancho_mas_grande_de_una_columna() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.room.0 = 3000.0;
        d.b.prefs.columns.change(By::Changed, |c| c.wide = 700.0);
        d.b.prefs.columns.change(By::Kind, |c| c.wide = 400.0);
        let name = wide(&d)[0];
        pull(&mut d, Act::Edge(By::Kind), 300.0);
        assert_eq!(wide(&d), [name, 800.0, 300.0, 90.0]);
        pull(&mut d, Act::Edge(By::Kind), -900.0);
        assert_eq!(wide(&d), [name, 300.0, 800.0, 90.0]);
    }

    #[test]
    fn el_ancho_del_panel() {
        let mut d = Desk::new(r"C:\uno", "a");
        for (by, then) in [(30.0, 230.0), (-500.0, 140.0), (900.0, 480.0)] {
            pull(&mut d, Act::SideEdge, by);
            assert_eq!((d.b.prefs.side_wide, d.asks()), (then, vec![Ask::Prefs]), "{by}");
        }
        assert_eq!(parts(&d.b, &d.kit()).side.w, 480.0);
        // Se coja por donde se coja, va con el ratón.
        let on = d.place(&Act::SideEdge);
        press(&mut d, (on.0 + 2.0, on.1));
        assert_eq!(d.b.prefs.side_wide, 480.0);
        d.to((on.0 - 78.0, on.1));
        assert_eq!(d.b.prefs.side_wide, 400.0);
        d.to((on.0 + 2.0, on.1));
        d.up();
        // A la lista siempre le queda algo.
        d.room.0 = 600.0;
        assert_eq!(parts(&d.b, &d.kit()).side.w, 300.0);
        d.click(Act::To(at(r"D:\")));
        assert_eq!(d.path(), r"D:\");
    }

    #[test]
    fn el_ancho_del_panel_de_detalles() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.room.0 = 1400.0;
        d.act(Act::Facts);
        d.asks();
        for (by, then) in [(-30.0, 290.0), (500.0, 200.0), (-900.0, 480.0)] {
            pull(&mut d, Act::FactsEdge, by);
            assert_eq!((d.b.prefs.facts_wide, d.asks()), (then, vec![Ask::Prefs]), "{by}");
        }
        assert_eq!(parts(&d.b, &d.kit()).facts.w, 480.0);
        // Se coja por donde se coja, va con el ratón.
        let on = d.place(&Act::FactsEdge);
        press(&mut d, (on.0 + 2.0, on.1));
        assert_eq!(d.b.prefs.facts_wide, 480.0);
        d.to((on.0 + 82.0, on.1));
        assert_eq!(d.b.prefs.facts_wide, 400.0);
        d.to((on.0 + 2.0, on.1));
        d.up();
        // A la lista siempre le queda algo.
        d.room.0 = 800.0;
        assert_eq!(parts(&d.b, &d.kit()).facts.w, 300.0);
    }

    // ---------------------------------------------------------------- los campos

    #[test]
    fn el_raton_en_un_campo() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.key("ctrl+f");
        d.write("uno dos");
        d.key("tab");
        let p = parts(&d.b, &d.kit());
        let on = |n: f32| (p.seek.x + 8.0 * n + 1.0, p.seek.y + 4.0);
        press(&mut d, on(2.0));
        d.up();
        d.write("X");
        assert_eq!((d.b.focus, d.field(Field::Seek)), (Focus::Field(Field::Seek), "unXo dos".into()));
        d.key("backspace");
        // Arrastrando, y con dos clics, la palabra.
        press(&mut d, on(1.0));
        d.to(on(5.0));
        assert_eq!(d.field(Field::Seek), "u[no d]os");
        d.up();
        d.to(on(1.0));
        assert_eq!(d.field(Field::Seek), "u[no d]os");
        d.now += 1.0;
        (0..2).for_each(|_| d.click_at(on(5.0), false, false));
        assert_eq!(d.field(Field::Seek), "uno [dos]");
        // Con tres, todo, y el cuarto vuelve a ser el primero.
        d.click_at(on(5.0), false, false);
        assert_eq!(d.field(Field::Seek), "[uno dos]");
        d.click_at(on(5.0), false, false);
        assert_eq!(d.field(Field::Seek), "uno dos");
        d.now += 1.0;
        d.click_at(on(1.0), false, false);
        d.click_at(on(3.0), false, true);
        assert_eq!(d.field(Field::Seek), "u[no] dos");
        // En lo vacío de la dirección se empieza a escribirla, y en cualquier otra parte se deja.
        d.now += 1.0;
        d.click(Act::Blank);
        assert_eq!((d.b.focus, d.field(Field::Address)), (Focus::Field(Field::Address), r"[C:\uno]".into()));
        d.now += 1.0;
        d.click_at((p.address.x + 25.0, p.address.y + 4.0), false, false);
        d.write("X");
        assert_eq!(d.field(Field::Address), r"C:\Xuno");
        d.click(Act::Field(Field::Seek));
        assert_eq!((d.b.focus, d.field(Field::Address)), (Focus::Field(Field::Seek), "-".into()));
        d.click(Act::List);
        assert_eq!((d.b.focus, d.field(Field::Seek)), (Focus::List, "uno dos".into()));
        d.click(Act::Unseek);
        assert_eq!((d.field(Field::Seek), d.says()), ("".into(), "a".into()));
        // El del nombre.
        d.keys("home f2");
        d.write("abc");
        let r = browse_view::line(&d.b, Field::Name, &parts(&d.b, &d.kit()), &d.kit());
        press(&mut d, (r.x + 9.0, r.y + 4.0));
        d.up();
        d.write("X");
        assert_eq!(d.field(Field::Name), "aXbc");
    }

    #[test]
    fn que_puntero_toca() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.key("ctrl+l");
        let p = parts(&d.b, &d.kit());
        let address = (p.address.x + 20.0, p.address.y + 4.0);
        let (field, edge) = (Act::Field(Field::Address), Act::Edge(By::Size));
        let hover = |d: &mut Desk, on: Option<&Act>, at| d.b.hover(on, at, &d.kit());
        // Encima de lo elegido, la flecha: se puede coger.
        assert_eq!(hover(&mut d, Some(&field), address), Hover::Arrow);
        d.key("end");
        assert_eq!(hover(&mut d, Some(&field), address), Hover::Text);
        for on in [&edge, &Act::SideEdge, &Act::FactsEdge] {
            assert_eq!(hover(&mut d, Some(on), address), Hover::Sides);
        }
        for on in [None, Some(&Act::Item(0)), Some(&Act::Blank), Some(&Act::New)] {
            assert_eq!(hover(&mut d, on, address), Hover::Arrow);
        }
        // Con algo cogido, el suyo aunque se salga.
        press(&mut d, address);
        assert_eq!(hover(&mut d, Some(&Act::Item(0)), (500.0, 300.0)), Hover::Text);
        d.up();
        let on = d.place(&edge);
        press(&mut d, on);
        assert_eq!(hover(&mut d, None, (500.0, 300.0)), Hover::Sides);
        d.up();
        let on = rest(&mut d, 0);
        press(&mut d, on);
        d.to((on.0 - 20.0, on.1 + 60.0));
        assert_eq!(hover(&mut d, Some(&Act::SideEdge), on), Hover::Arrow);
    }

    // ---------------------------------------------------------------- el botón derecho

    #[test]
    fn el_boton_derecho() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        let id = d.id(0);
        let aim = |d: &mut Desk, on: Act| {
            let at = d.place(&on);
            d.b.aim(&on, at, &d.kit())
        };
        // Lo que hay debajo queda elegido, si no lo estaba. Siempre se lleva el borde: el nombre es el suyo.
        assert_eq!((aim(&mut d, Act::Item(1)), d.says()), (Some(Menu::Items), "a [b*] c".into()));
        d.key("ctrl+a");
        assert_eq!((aim(&mut d, Act::Item(2)), d.says()), (Some(Menu::Items), "[a] [b] [c*]".into()));
        assert_eq!((aim(&mut d, Act::List), d.says()), (Some(Menu::Folder), "a b c*".into()));
        assert_eq!(aim(&mut d, Act::Tab(id)), Some(Menu::Tab(id)));
        assert_eq!(aim(&mut d, Act::Close(Some(id))), Some(Menu::Tab(id)));
        assert_eq!(aim(&mut d, Act::To(at(r"D:\"))), Some(Menu::Place(at(r"D:\"))));
        assert_eq!(aim(&mut d, Act::Blank), Some(Menu::Place(at(r"C:\uno"))));
        assert_eq!(aim(&mut d, Act::Sort(By::Name)), Some(Menu::Columns));
        assert_eq!(aim(&mut d, Act::Edge(By::Size)), Some(Menu::Columns));
        assert_eq!(aim(&mut d, Act::Windows("shell:RecycleBinFolder".into())), Some(Menu::Bin));
        let net = Act::Windows("shell:NetworkPlacesFolder".into());
        for on in [Act::New, Act::Up, Act::Strip, Act::Menu(Menu::More), net] {
            assert_eq!(aim(&mut d, on), None);
        }
        d.go(r"D:\");
        d.go(r"C:\uno");
        assert_eq!(aim(&mut d, Act::Back), Some(Menu::Past(false)));
        d.key("alt+left");
        assert_eq!(aim(&mut d, Act::Forth), Some(Menu::Past(true)));
        // En un campo se va a él, y lo elegido se queda si se pulsa encima.
        d.key("alt+right");
        assert_eq!(aim(&mut d, Act::Field(Field::Seek)), Some(Menu::Field(Field::Seek)));
        assert_eq!(d.b.focus, Focus::Field(Field::Seek));
        d.write("aaaa");
        d.key("ctrl+a");
        let p = parts(&d.b, &d.kit());
        let mut at = |n: f32| {
            d.b.aim(&Act::Field(Field::Seek), (p.seek.x + 8.0 * n, p.seek.y + 3.0), &d.kit());
            d.field(Field::Seek)
        };
        assert_eq!((at(2.0), at(9.0)), ("[aaaa]".into(), "aaaa".into()));
        // Y con la tecla del menú.
        assert_eq!(d.b.aim_here(), Some(Menu::Field(Field::Seek)));
        d.key("esc");
        assert_eq!(d.b.aim_here(), Some(Menu::Folder));
        d.keys("home");
        assert_eq!(d.b.aim_here(), Some(Menu::Items));
    }

    /// Acaba lo que se estuviera haciendo, con el ratón o escribiendo.
    #[test]
    fn el_boton_derecho_con_algo_a_medias() {
        // En un campo, el recuadro que se estaba haciendo ya no elige nada más.
        let mut d = Desk::new(r"C:\uno", "a b c");
        let r = d.find(&Act::Item(2)).unwrap();
        press(&mut d, (r.x + 200.0, r.bottom() + 20.0));
        let on = d.place(&Act::Field(Field::Seek));
        d.b.aim(&Act::Field(Field::Seek), on, &d.kit());
        assert_eq!(d.b.grip, Grip::None);
        d.to((r.x + 180.0, r.y + 5.0));
        assert_eq!(d.says(), "a b c");

        let mut d = Desk::new(r"C:\uno", "a b c");
        let r = d.find(&Act::Item(2)).unwrap();
        press(&mut d, (r.x + 200.0, r.bottom() + 20.0));
        d.to((r.x + 180.0, r.y + 5.0));
        assert_eq!(d.b.aim(&Act::Item(2), (r.x + 180.0, r.y + 5.0), &d.kit()), Some(Menu::Items));
        assert!(matches!(d.b.grip, Grip::Right(_)), "{:?}", d.b.grip);
        d.up();
        d.to((r.x + 180.0, r.y - 100.0));
        assert_eq!((d.says(), &d.b.grip), ("a b [c*]".into(), &Grip::None));
        d.keys("home f2");
        d.write("x");
        let on = d.place(&Act::Field(Field::Seek));
        assert_eq!(d.b.aim(&Act::Field(Field::Seek), on, &d.kit()), Some(Menu::Field(Field::Seek)));
        d.serve();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::Field(Field::Seek)));
        assert_eq!(d.asks(), [renamed(r"C:\uno\a", "x")]);
        for on in [Act::Item(1), Act::List] {
            let mut d = Desk::new(r"C:\uno", "a b c");
            d.keys("home f2");
            d.write("x");
            let at = d.place(&on);
            assert!(d.b.aim(&on, at, &d.kit()).is_some());
            d.serve();
            assert_eq!(d.asks(), [renamed(r"C:\uno\a", "x")], "{on:?}");
            assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List), "{on:?}");
        }
    }

    #[test]
    fn mientras_se_abre_otra_no_se_coge_nada() {
        let mut d = Desk::new(r"C:\uno", "dos/ a b");
        d.slow = true;
        d.keys("home enter");
        let was = d.says();
        let on = name(&mut d, 1);
        press(&mut d, on);
        d.to((on.0 + 50.0, on.1 + 50.0));
        d.up();
        press(&mut d, (on.0, 500.0));
        d.to((on.0 + 50.0, on.1));
        d.up();
        assert_eq!((d.says(), d.asks()), (was, vec![]));
        assert_eq!(d.b.aim(&Act::Item(1), on, &d.kit()), None);
        assert_eq!(d.b.aim(&Act::List, on, &d.kit()), None);
        assert_eq!(d.b.aim_here(), None);
        d.b.middle(&Act::Item(0), &d.kit());
        assert_eq!(d.b.tabs().len(), 1);
    }
}
