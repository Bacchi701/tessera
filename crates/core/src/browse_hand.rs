//! Lo que hace el ratón en el explorador de archivos.

use crate::browse::{Ask, Browse, Focus, Kit, SLIDE};
use crate::browse_menu::{Act, Field, Menu};
use crate::browse_prefs::WIDE;
use crate::browse_view::{self, NAME, Parts};
use crate::folder::By;
use crate::pick::Pick;
use crate::roll::{GLIDE, Roll};
use crate::tab::Place;
use crate::ui::RectF;

/// Lo que puede moverse el ratón sin que deje de ser un clic, en puntos.
const NEAR: f32 = 4.0;
/// Lo que corre la tira de pestañas con cada muesca de la rueda, en puntos.
const NOTCH: f32 = 80.0;
/// Con el recuadro fuera de la lista, lo que corre en un segundo por cada punto que se ha pasado. Y lo más que
/// se cuenta de una vez, en segundos.
const PULL: f32 = 12.0;
const LATE: f64 = 0.1;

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
    Down(f32),
    SideDown(f32),
    Tab,
    /// La raya que hay a la izquierda de una columna: dónde estaba, y lo que medían ella y la de ese lado.
    Edge {
        by: By,
        at: f32,
        own: f32,
        left: (By, f32),
    },
    /// La del panel, y a cuánto de ella.
    SideEdge(f32),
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
        match on {
            Act::Field(field) if self.focus == Focus::Field(*field) => {}
            Act::Hint(_) => {}
            // Pulsar en otra parte es dejar de escribir.
            _ => self.leave(kit),
        }
        let p = self.fit(kit);
        match *on {
            Act::Item(i) => self.hold(i, at, (ctrl, shift), many, &p, kit),
            Act::List => {
                self.focus = Focus::List;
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
            Act::Bar | Act::SideBar => {
                let (all, roll) = self.bar(*on == Act::SideBar, &p);
                let mark = browse_view::mark(roll, &all, kit);
                let hold = if mark.contains(mark.x, at.1) { at.1 - mark.y } else { mark.h / 2.0 };
                self.grip = if *on == Act::Bar { Grip::Down(hold) } else { Grip::SideDown(hold) };
                self.moved(at, kit);
            }
            Act::Tab(id) => {
                self.act(Act::Tab(id), kit);
                self.strip.grab(id, at.0 - p.strip.x, kit.now);
                self.grip = Grip::Tab;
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
            _ => return false,
        }
        true
    }

    fn bar(&mut self, side: bool, p: &Parts) -> (RectF, &mut Roll) {
        if side { (p.side_down, &mut self.side_roll) } else { (p.down, &mut self.tab_mut().roll) }
    }

    /// Se aprieta en uno de la lista.
    fn hold(&mut self, i: usize, at: (f32, f32), keys: (bool, bool), many: u8, p: &Parts, kit: &Kit) {
        self.focus = Focus::List;
        let ((ctrl, shift), t) = (keys, self.tab());
        // Lo que se ve mientras se va a otra carpeta ya no es de donde se está.
        if t.is_stale() || i >= t.shown.all.len() {
            return;
        }
        if many == 2 && !ctrl && !shift {
            // Lo que se abra puede poner otra cosa debajo del ratón: lo siguiente vuelve a ser un clic.
            self.taps = Taps::default();
            self.choose().go(i, false, false);
            return self.act(Act::Open, kit);
        }
        let before = t.pick.clone();
        let is_on = before.has(i);
        let (x, y) = self.inside(at, p, kit);
        let drags = is_on || browse_view::name_place(self, i, p, kit).contains(x, y);
        match (ctrl, shift) {
            (_, true) => self.choose().go(i, ctrl, true),
            _ if is_on => {}
            (true, _) => self.choose().turn(i),
            _ => self.choose().go(i, false, false),
        }
        self.grip = Grip::Item { i, at, drags, later: is_on && !shift, ctrl, before };
    }

    /// Se mueve el ratón con el botón apretado.
    pub fn moved(&mut self, at: (f32, f32), kit: &Kit) {
        let p = self.fit(kit);
        match self.grip.clone() {
            Grip::None => {}
            Grip::Item { at: from, .. } if (at.0 - from.0).hypot(at.1 - from.1) <= NEAR => {}
            Grip::Item { drags: true, .. } => {
                self.let_go(kit);
                if self.can(&Act::Copy)
                    && let Some(paths) = self.usable(kit.now)
                {
                    self.asks.push(Ask::Drag(paths));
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
            Grip::Down(hold) | Grip::SideDown(hold) => {
                let (all, roll) = self.bar(matches!(self.grip, Grip::SideDown(_)), &p);
                let mark = browse_view::mark(roll, &all, kit);
                let part = (at.1 - hold - all.y) / (all.h - mark.h).max(1.0);
                roll.go(part * roll.most(), kit.now, 0.0);
            }
            Grip::Tab => {
                if let Some((from, to)) = self.strip.drag(at.0 - p.strip.x, kit.now) {
                    self.bring_tab(from, to);
                    self.lay_tabs(&p, kit);
                }
            }
            Grip::Edge { by, at: from, own, left: (left, wide) } => {
                // Lo que gana una lo pierde la de al lado, y la raya va con el ratón.
                let least = if left == By::Name { NAME } else { WIDE.0 };
                let by_so = (at.0 - from).min(own - WIDE.0).max(least - wide).max(own - WIDE.1);
                self.prefs.columns.change(by, |c| c.wide = own - by_so);
                self.prefs.columns.change(left, |c| c.wide = wide + by_so);
            }
            Grip::SideEdge(hold) => self.prefs.wide(at.0 - hold),
            Grip::Field(field) => {
                let r = browse_view::line(self, field, &p, kit);
                self.edit(kit, |pad, t| pad.drag(within(&r, at), t));
            }
        }
    }

    /// Elige lo que toca el recuadro.
    fn sweep(&mut self, p: &Parts, kit: &Kit) {
        let Grip::Sweep { from, start, ctrl, to, since } = std::mem::take(&mut self.grip) else { return };
        let own = (to.0.clamp(p.list.x, p.list.right()), to.1.clamp(p.list.y, p.list.bottom()));
        let r = swept(from, self.inside(own, p, kit));
        let touched = self.tab().spread.touching(r);
        self.choose().sweep(&start, &touched, ctrl);
        self.grip = Grip::Sweep { from, start, ctrl, to, since };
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
        self.awake = kit.now;
        match self.grip.clone() {
            Grip::Item { i, later: true, ctrl, .. } => {
                let pick = self.choose();
                if ctrl { pick.turn(i) } else { pick.go(i, false, false) }
            }
            Grip::Edge { .. } | Grip::SideEdge(_) => self.asks.push(Ask::Prefs),
            Grip::Field(_) => self.edit(kit, |pad, t| _ = pad.release(copy, t)),
            _ => {}
        }
        self.let_go(kit);
    }

    /// Suelta lo que se tuviera cogido, sin hacer nada con ello.
    pub(crate) fn let_go(&mut self, kit: &Kit) {
        match std::mem::take(&mut self.grip) {
            Grip::Tab => self.strip.release(kit.now, kit.seconds(SLIDE)),
            Grip::Field(field) => {
                if let Some(pad) = self.pad_mut(field) {
                    pad.let_go();
                }
            }
            _ => {}
        }
        if let Some((turn, got)) = self.held.take() {
            self.read(turn, got, kit);
        }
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
                if let Some(path) = t.path(*i).filter(|_| is_folder) {
                    self.act(Act::Beside(Place::Folder(path)), kit);
                }
            }
            _ => {}
        }
    }

    /// El botón derecho. Lo que esté debajo queda elegido. Devuelve qué menú sale.
    pub fn aim(&mut self, on: &Act, at: (f32, f32), kit: &Kit) -> Option<Menu> {
        self.awake = kit.now;
        self.let_go(kit);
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
                self.focus = Focus::List;
                if !self.tab().pick.has(*i) {
                    self.choose().go(*i, false, false);
                }
                Menu::Items
            }
            Act::List => {
                self.focus = Focus::List;
                self.choose().none();
                Menu::Folder
            }
            Act::Tab(id) | Act::Close(Some(id)) => Menu::Tab(*id),
            Act::To(place) => Menu::Place(place.clone()),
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
            Focus::Side(at) => match self.spots().swap_remove(at).act {
                Act::To(place) => Some(Menu::Place(place)),
                _ => None,
            },
            Focus::List if self.tab().is_stale() => None,
            Focus::List if self.tab().pick.many() > 0 => Some(Menu::Items),
            Focus::List => Some(Menu::Folder),
        }
    }

    /// La rueda, hacia delante en positivo. `lines` son los renglones que mueve cada muesca.
    pub fn wheel(&mut self, turns: f32, lines: f32, ctrl: bool, at: (f32, f32), kit: &Kit) {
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
        self.settle(false, kit);
        let is_side = p.side.contains(at.0, at.1);
        let roll = if is_side { &mut self.side_roll } else { &mut self.tab_mut().roll };
        roll.wheel(turns, lines, kit.now, kit.moves);
        self.sweep(&p, kit);
    }

    /// Qué puntero toca encima de algo, o con algo cogido.
    pub fn hover(&mut self, on: Option<&Act>, at: (f32, f32), kit: &Kit) -> Hover {
        let field = match (&self.grip, on) {
            (Grip::Edge { .. } | Grip::SideEdge(_), _) => return Hover::Sides,
            (Grip::Field(field), _) => *field,
            (Grip::None, Some(Act::Edge(_) | Act::SideEdge)) => return Hover::Sides,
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
