//! El explorador de archivos: lo que se lleva con el ratón por encima de él, a dónde iría si se soltara, y cómo se
//! llega a otra carpeta sin soltarlo.

use crate::browse::{Ask, BIN, Browse, Kit};
use crate::browse_hand::{LATE, NEAR};
use crate::browse_menu::{Act, Field, Menu};
use crate::browse_view::Parts;
use crate::deeds::is_binned;
use crate::drag::{Fate, Held, Load};
use crate::route;
use crate::tab::{Place, Tab};
use crate::ui::RectF;
use std::collections::HashSet;

/// Lo que hay que esperar encima de una carpeta para que se abra sola, y encima de una pestaña, en segundos.
const OPENS: f64 = 1.0;
const TURNS: f64 = 0.5;
/// Lo cerca que hay que estar de un borde para que corra la lista, en puntos, y lo que se espera, en segundos.
const EDGE: f32 = 28.0;
const STAY: f64 = 0.25;
/// Los puntos que corre en un segundo: lo menos, y lo más.
const RUNS: (f32, f32) = (60.0, 900.0);

/// Lo que se lleva por encima de la ventana.
pub(crate) struct Over {
    pub load: Load,
    about: About,
    /// Lo que hay debajo del puntero, dónde está, y desde cuándo está encima de ello.
    on: Option<Act>,
    at: (f32, f32),
    since: f64,
    /// Dónde estaba el puntero cuando algo se abrió solo. Hasta que se mueva, lo que le haya quedado debajo no cuenta.
    still: Option<(f32, f32)>,
    edge: Option<Edge>,
    /// Dónde caería, si se puede.
    goal: Option<Goal>,
}

/// El borde del que se está cerca.
#[derive(Clone, Copy, PartialEq)]
struct Edge {
    is_side: bool,
    is_top: bool,
    since: f64,
    /// Cuándo corrió la lista por última vez.
    last: f64,
}

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    /// La carpeta que se ve.
    Here(String),
    /// Otra, que es la que está debajo del puntero.
    There(String),
    Bin,
}

/// Lo que hace falta saber de unas rutas. Pueden ser miles, y se pregunta cada vez que se mueve el ratón.
#[derive(Default)]
struct About {
    /// La carpeta en la que están todas, y si están en la misma unidad.
    folder: Option<String>,
    is_one_root: bool,
    /// Alguna es una unidad entera, o ya está en la Papelera.
    has_root: bool,
    has_binned: bool,
    keys: HashSet<String>,
}

impl About {
    fn new(paths: &[String]) -> Self {
        let Some(first) = paths.first() else { return Self::default() };
        let folder = route::parent(first).filter(|f| paths.iter().all(|p| is_from(p, f)));
        Self {
            folder: folder.map(String::from),
            is_one_root: paths.iter().all(|p| route::is_same_root(p, first)),
            has_root: paths.iter().any(|p| route::is_root(p)),
            has_binned: paths.iter().any(|p| is_binned(p)),
            keys: paths.iter().map(|p| route::key(p)).collect(),
        }
    }

    /// Es una de ellas, o está dentro de alguna.
    fn holds(&self, path: &str) -> bool {
        std::iter::successors(Some(path), |p| route::parent(p)).any(|p| self.keys.contains(&route::key(p)))
    }
}

/// Está en esa carpeta, sin contar lo que hay en las de dentro.
fn is_from(path: &str, folder: &str) -> bool {
    route::parent(path).is_some_and(|up| route::is_same(up, folder))
}

/// Lo que se ha soltado con el botón derecho, mientras no se diga qué hacer con ello.
pub(crate) struct Landed {
    n: u64,
    own: Over,
}

impl Landed {
    /// Se puede copiar o, con `moves`, mover.
    pub fn can(&self, moves: bool) -> bool {
        let ways = self.own.goal.as_ref().map(|g| self.own.ways(g));
        ways.is_some_and(|w| if moves { w.1 } else { w.0 })
    }
}

impl Over {
    /// Si ahí se puede copiar, y si se puede mover.
    fn ways(&self, goal: &Goal) -> (bool, bool) {
        let (l, a) = (&self.load, &self.about);
        match goal {
            Goal::Bin if l.is_loose => (false, false),
            // Quien los trae no se los quita después: solo se mueven si no hay otra manera.
            _ if l.is_loose => (l.copies, l.moves && !l.copies),
            _ if l.paths.is_empty() || a.has_root => (false, false),
            Goal::Bin => (false, l.moves && !a.has_binned),
            Goal::Here(to) | Goal::There(to) if a.holds(to) => (false, false),
            Goal::Here(to) | Goal::There(to) => (l.copies, l.moves && !self.is_there(to)),
        }
    }

    /// Ya están todas en esa carpeta.
    fn is_there(&self, folder: &str) -> bool {
        self.about.folder.as_ref().is_some_and(|f| route::is_same(f, folder))
    }

    /// Si se moverían o se copiarían, si se puede.
    fn way(&self, goal: &Goal, held: Held) -> Option<bool> {
        let ways = self.ways(goal);
        let (copies, moves) = (ways.0.then_some(false), ways.1.then_some(true));
        let to = match goal {
            Goal::Bin => return moves,
            Goal::Here(to) | Goal::There(to) => to,
        };
        let is_near = self.about.is_one_root && self.load.paths.first().is_some_and(|p| route::is_same_root(p, to));
        let usual = if is_near { moves.or(copies) } else { copies.or(moves) };
        match held {
            _ if self.load.asks => usual,
            // Con estas Windows haría un acceso directo.
            Held { alt: true, .. } | Held { ctrl: true, shift: true, .. } => None,
            Held { ctrl: true, .. } => copies,
            Held { shift: true, .. } => moves,
            _ if self.is_there(to) => None,
            _ => usual,
        }
    }
}

impl Browse {
    /// Unos archivos entran en la ventana.
    pub fn enter(&mut self, load: Load) {
        let (about, on, at) = (About::new(&load.paths), None, (0.0, 0.0));
        self.over = Some(Over { load, about, on, at, since: 0.0, still: None, edge: None, goal: None });
    }

    /// Pasan por un sitio de la ventana, encima de algo. Devuelve qué pasaría si se soltaran, si se puede.
    pub fn over(&mut self, on: Option<&Act>, at: (f32, f32), held: Held, kit: &Kit) -> Option<Fate> {
        let p = self.fit(kit);
        let o = self.over.as_mut()?;
        if o.still.is_some_and(|from| (at.0 - from.0).hypot(at.1 - from.1) > NEAR) {
            o.still = None;
        }
        // La «x» de una pestaña es también la pestaña.
        let on = match on {
            _ if o.still.is_some() => Some(Act::List),
            Some(Act::Close(Some(id))) => Some(Act::Tab(*id)),
            on => on.cloned(),
        };
        if o.on != on {
            (o.on, o.since) = (on, kit.now);
        }
        o.at = at;
        self.near(&p, kit.now);
        let goal = self.goal();
        let o = self.over.as_mut()?;
        let moves = goal.as_ref().and_then(|g| o.way(g, held));
        o.goal = goal.filter(|_| moves.is_some());
        let (goal, moves) = (o.goal.clone()?, moves?);
        let (says, name) = match goal {
            Goal::Bin => (self.say("Mover a la %1", "Move to %1"), self.say("Papelera", "Recycle Bin").into()),
            Goal::Here(to) | Goal::There(to) => {
                let says =
                    if moves { self.say("Mover a %1", "Move to %1") } else { self.say("Copiar en %1", "Copy to %1") };
                (says, self.called(&Place::Folder(to)))
            }
        };
        Some(Fate { moves, says, name })
    }

    /// A dónde lleva lo que hay debajo del puntero.
    fn goal(&self) -> Option<Goal> {
        let t = self.tab();
        let own = |t: &Tab| t.place.path().filter(|_| t.trouble.is_none()).map(String::from);
        match self.over.as_ref()?.on.as_ref()? {
            // Lo que se ve mientras se abre otra es de la de antes.
            Act::Item(i) if !t.is_stale() && self.is_folder(*i) => {
                self.path(*i).filter(|_| !self.is_odd(*i)).map(Goal::There)
            }
            Act::Item(_) | Act::List | Act::Sort(_) | Act::Edge(_) | Act::Bar | Act::Blank => own(t).map(Goal::Here),
            Act::Field(Field::Name) => own(t).map(Goal::Here),
            Act::Tab(id) => self.tabs().iter().find(|t| t.id == *id).and_then(own).map(Goal::There),
            Act::To(place) => place.path().map(|p| Goal::There(p.into())),
            Act::Windows(what) if what == BIN => Some(Goal::Bin),
            _ => None,
        }
    }

    /// Hay uno ahí, y es una carpeta.
    fn is_folder(&self, i: usize) -> bool {
        let t = self.tab();
        t.shown.all.get(i).is_some_and(|n| t.list.is_folder(*n))
    }

    /// Lo que se abrirá solo si el puntero se queda donde está, y cuándo.
    fn opens(&self) -> Option<(f64, Act)> {
        let o = self.over.as_ref().filter(|o| o.still.is_none() && (o.load.copies || o.load.moves))?;
        let place = match o.on.as_ref()? {
            Act::Tab(id) => return (*id != self.tab().id).then_some((o.since + TURNS, Act::Tab(*id))),
            Act::To(place) => place.clone(),
            Act::Item(_) => match self.goal()? {
                Goal::There(path) => Place::Folder(path),
                _ => return None,
            },
            _ => return None,
        };
        let is_carried = place.path().is_some_and(|p| o.about.holds(p));
        (!is_carried && !place.is(&self.tab().place)).then_some((o.since + OPENS, Act::To(place)))
    }

    /// Abre lo que se lleve un rato señalando.
    pub(crate) fn spring(&mut self, kit: &Kit) {
        let Some((_, act)) = self.opens().filter(|(when, _)| kit.now >= *when) else { return };
        self.act(act, kit);
        if let Some(o) = &mut self.over {
            // Lo que quede ahora debajo no lo ha señalado nadie.
            (o.on, o.still, o.since) = (Some(Act::List), Some(o.at), kit.now);
        }
    }

    /// Mira si el puntero está cerca de un borde. Lo que hay encima y debajo de la lista también cuenta.
    fn near(&mut self, p: &Parts, now: f64) {
        let Some(o) = &mut self.over else { return };
        let is_side = o.at.0 < p.side.right();
        let is_top = past(p, o.at, is_side) < 0.0;
        o.edge = match o.edge {
            _ if past(p, o.at, is_side) == 0.0 => None,
            Some(e) if (e.is_side, e.is_top) == (is_side, is_top) => Some(e),
            _ => Some(Edge { is_side, is_top, since: now, last: now }),
        };
    }

    /// Corre la lista si se lleva un rato cerca de un borde. Devuelve si aún le queda.
    pub(crate) fn drift(&mut self, p: &Parts, kit: &Kit) -> bool {
        let is_stale = self.tab().is_stale();
        let Some(o) = &mut self.over else { return false };
        let Some(e) = o.edge.as_mut().filter(|e| kit.now >= e.since + STAY && (e.is_side || !is_stale)) else {
            return false;
        };
        let long = (kit.now - e.last.max(e.since + STAY)).clamp(0.0, LATE) as f32;
        e.last = kit.now;
        let (is_side, past) = (e.is_side, past(p, o.at, e.is_side));
        let part = (past.abs() / EDGE).min(1.0);
        let by = (RUNS.0 + (RUNS.1 - RUNS.0) * part * part) * past.signum() * long;
        let roll = if is_side { &mut self.side_roll } else { &mut self.tab_mut().roll };
        let from = roll.goal();
        roll.go(from + by, kit.now, 0.0);
        let goes_on = if past < 0.0 { roll.goal() > 0.0 } else { roll.goal() < roll.most() };
        if roll.goal() != from
            && let Some(o) = &mut self.over
        {
            // Lo que pasa por debajo del puntero no se abre.
            o.since = kit.now;
        }
        goes_on
    }

    /// Cuándo se abrirá algo, o empezará a correr la lista.
    pub(crate) fn due_over(&self, now: f64) -> Option<f64> {
        let edge = self.over.as_ref()?.edge.filter(|e| self.has_more(e)).map(|e| e.since + STAY);
        self.opens().map(|o| o.0).into_iter().chain(edge.filter(|t| *t > now)).min_by(f64::total_cmp)
    }

    /// Por ese lado hay algo que no se ve.
    fn has_more(&self, e: &Edge) -> bool {
        let roll = if e.is_side { &self.side_roll } else { &self.tab().roll };
        if e.is_top { roll.goal() > 0.0 } else { roll.goal() < roll.most() }
    }

    /// Se van sin que se hayan soltado.
    pub fn off(&mut self, kit: &Kit) {
        self.over = None;
        self.catch_up(kit);
    }

    /// Se sueltan. Las rutas pueden no ser las del principio. Devuelve un número para [`Browse::is_landing`].
    pub fn land(&mut self, paths: Vec<String>, on: Option<&Act>, at: (f32, f32), held: Held, kit: &Kit) -> Option<u64> {
        let o = self.over.as_mut()?;
        if o.load.paths != paths {
            (o.about, o.load.paths, o.load.is_loose) = (About::new(&paths), paths, false);
        }
        let fate = self.over(on, at, held, kit);
        let o = self.over.take()?;
        self.catch_up(kit);
        let (moves, n) = (fate?.moves, self.number());
        let landed = Landed { n, own: o };
        if landed.own.load.asks {
            self.landed = Some(landed);
            self.asks.push(Ask::Menu(Menu::Land));
            return Some(n);
        }
        self.send(landed, moves, kit).then_some(n)
    }

    /// Lleva lo que se ha soltado, si hay algo que llevar.
    fn send(&mut self, l: Landed, moves: bool, kit: &Kit) -> bool {
        let (goal, Load { paths, is_loose, .. }) = (l.own.goal, l.own.load);
        if matches!(goal, Some(Goal::Here(_))) {
            // Es como pulsar en la lista.
            self.leave(kit);
        }
        let work = match goal {
            Some(Goal::Bin) => self.throw(paths, false, kit.now),
            Some(Goal::Here(to) | Goal::There(to)) if is_loose => self.bring_in(to, moves, None, kit),
            Some(Goal::Here(to) | Goal::There(to)) => self.drop_in(to, paths, moves, kit),
            None => None,
        };
        let work = work.and_then(|id| self.works.iter_mut().find(|w| w.id == id));
        work.map(|w| w.land = Some(l.n)).is_some()
    }

    /// Se ha contestado qué hacer con lo que se soltó: moverlo, copiarlo o dejarlo estar.
    pub(crate) fn settle_landed(&mut self, how: Option<bool>, kit: &Kit) {
        if let (Some(l), Some(moves)) = (self.landed.take(), how) {
            self.send(l, moves, kit);
        }
    }

    /// Lo que se soltó sigue sin estar en su sitio: se está llevando, o no se sabe aún qué hacer con ello.
    pub fn is_landing(&self, n: u64) -> bool {
        self.landed.as_ref().is_some_and(|l| l.n == n) || self.works.iter().any(|w| w.land == Some(n))
    }

    /// Se ha cerrado el menú sin elegir nada, o se ha hecho otra cosa.
    pub fn forget(&mut self) {
        self.landed = None;
    }

    /// Lo que está encima o, si se ha soltado con el botón derecho, lo que espera a que se diga qué hacer.
    fn aimed(&self) -> Option<&Over> {
        self.over.as_ref().or(self.landed.as_ref().map(|l| &l.own))
    }

    /// Caería en eso, y el puntero está encima.
    pub(crate) fn is_aimed(&self, a: &Act, r: &RectF) -> bool {
        let Some(o) = self.aimed().filter(|o| o.on.as_ref() == Some(a) && r.contains(o.at.0, o.at.1)) else {
            return false;
        };
        match (&o.goal, a) {
            // Mientras se contesta, la lista puede cambiar.
            (Some(Goal::There(to)), Act::Item(i)) => self.path(*i).is_some_and(|own| route::is_same(&own, to)),
            (goal, _) => matches!(goal, Some(Goal::There(_) | Goal::Bin)),
        }
    }

    /// Caería en la carpeta que se ve.
    pub(crate) fn is_aimed_here(&self) -> bool {
        self.aimed().is_some_and(|o| matches!(o.goal, Some(Goal::Here(_))))
    }
}

/// Lo que se ha acercado el puntero a un borde, que es negativo si es el de arriba. Cero si está en medio.
fn past(p: &Parts, at: (f32, f32), is_side: bool) -> f32 {
    // Lo que corre, y hasta dónde cuenta estar cerca.
    let (r, top, bottom) = match is_side {
        true => (p.side, p.side.y, p.side.bottom()),
        false => (p.list, p.heads.y, p.status.bottom()),
    };
    let is_off = p.facts.w > 0.0 && at.0 >= p.facts.x;
    if is_off || at.1 < top || at.1 > bottom {
        return 0.0;
    }
    let near = EDGE.min(r.h / 4.0);
    (at.1 - r.y - near).min(0.0) + (at.1 - r.bottom() + near).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::{Desk, Thing, all, at};
    use crate::browse::{Ask, Focus};
    use crate::browse_menu::{Field, Menu};
    use crate::deeds::Job;
    use crate::folder::By;
    use crate::tab::Trouble;
    use crate::ui::{Op, RectF};

    fn load(paths: &[&str]) -> Load {
        Load { paths: all(paths), copies: true, moves: true, ..Load::default() }
    }

    /// Trae eso, que aún no son archivos: una imagen de una página, algo de dentro de un comprimido.
    fn loose(d: &mut Desk, names: &[&str], copies: bool, moves: bool) {
        d.loose = all(names);
        d.b.enter(Load { is_loose: true, copies, moves, ..Load::default() });
    }

    fn held(keys: &str) -> Held {
        let has = |k| keys.contains(k);
        Held { ctrl: has("ctrl"), shift: has("shift"), alt: has("alt") }
    }

    /// Lleva lo que sea a un sitio de la ventana. Cuenta lo que pasaría al soltarlo.
    fn over(d: &mut Desk, to: (f32, f32), keys: &str) -> String {
        let on = d.on(to);
        let fate = d.b.over(on.as_ref(), to, held(keys), &d.kit());
        d.serve();
        fate.map_or("no".into(), |f| {
            assert_eq!(f.moves, f.says.starts_with("Mover"), "{f:?}");
            f.says.replace("%1", &f.name)
        })
    }

    /// Lo mismo, encima de lo que hace eso.
    fn on(d: &mut Desk, a: &Act, keys: &str) -> String {
        let to = d.place(a);
        over(d, to, keys)
    }

    fn on_tab(d: &mut Desk, i: usize, keys: &str) -> String {
        let a = Act::Tab(d.id(i));
        on(d, &a, keys)
    }

    /// Trae unas rutas y pasa con ellas por encima de algo.
    fn with(d: &mut Desk, paths: &[&str], a: &Act, keys: &str) -> String {
        d.b.enter(load(paths));
        on(d, a, keys)
    }

    /// Las suelta donde estén. Devuelve su número.
    fn drop(d: &mut Desk, paths: &[&str], to: (f32, f32), keys: &str) -> Option<u64> {
        let on = d.on(to);
        let n = d.b.land(all(paths), on.as_ref(), to, held(keys), &d.kit());
        d.serve();
        n
    }

    fn drop_on(d: &mut Desk, paths: &[&str], a: &Act) -> Option<u64> {
        let to = d.place(a);
        drop(d, paths, to, "")
    }

    /// Un hueco de la lista, debajo de todo.
    const BELOW: (f32, f32) = (600.0, 560.0);

    fn to(path: &str) -> Act {
        Act::To(at(path))
    }

    fn trash() -> Act {
        Act::Windows("shell:RecycleBinFolder".into())
    }

    /// Lo que se ha pedido hacer con los archivos.
    fn jobs(d: &mut Desk) -> Vec<Job> {
        d.asks().into_iter().filter_map(|a| if let Ask::Do(_, job) = a { Some(job) } else { None }).collect()
    }

    // ---------------------------------------------------------------- a dónde, y qué

    #[test]
    fn a_donde_irian() {
        let mut d = Desk::new(r"C:\uno\dos", "tres/ a.txt");
        d.add(r"C:\otra", "x");
        d.b.enter(load(&[r"C:\otra\x"]));
        for a in [
            Act::Item(1),
            Act::Sort(By::Size),
            Act::Edge(By::Size),
            Act::Blank,
            Act::Tab(d.id(0)),
            Act::Close(Some(d.id(0))),
        ] {
            assert_eq!(on(&mut d, &a, ""), "Mover a dos", "{a:?}");
        }
        assert_eq!(over(&mut d, BELOW, ""), "Mover a dos");
        assert_eq!(on(&mut d, &Act::Item(0), ""), "Mover a tres");
        // La de encima, en la dirección.
        assert_eq!(on(&mut d, &to(r"C:\uno"), ""), "Mover a uno");
        // En el panel de al lado.
        assert_eq!(on(&mut d, &to(r"C:\Users\yo\Downloads"), ""), "Mover a Descargas");
        assert_eq!(on(&mut d, &to(r"D:\"), ""), "Copiar en Datos (D:)");
        assert_eq!(on(&mut d, &trash(), ""), "Mover a la Papelera");
        for a in [
            to(""),
            Act::Windows("shell:NetworkPlacesFolder".into()),
            Act::New,
            Act::Again,
            Act::Menu(Menu::New),
            Act::Field(Field::Seek),
        ] {
            assert_eq!(on(&mut d, &a, ""), "no", "{a:?}");
        }
        // Encima de nada.
        assert_eq!(over(&mut d, (500.0, 636.0), ""), "no");
        // En la otra lengua.
        d.b.here.spanish = false;
        let fate = |d: &mut Desk, a: &Act| {
            let to = d.place(a);
            d.b.over(Some(a), to, Held::default(), &d.kit()).unwrap()
        };
        let own = fate(&mut d, &to(r"D:\"));
        assert_eq!((own.says, own.name.as_str()), ("Copy to %1", "Datos (D:)"));
        let own = fate(&mut d, &trash());
        assert_eq!((own.says, own.name.as_str(), own.moves), ("Move to %1", "Recycle Bin", true));
        // Sin haber traído nada, nada.
        d.b.off(&d.kit());
        assert_eq!(on(&mut d, &Act::Item(0), ""), "no");
        assert_eq!((drop_on(&mut d, &[r"C:\otra\x"], &Act::Item(0)), jobs(&mut d)), (None, vec![]));
    }

    #[test]
    fn en_el_inicio() {
        let mut d = Desk::home();
        d.recent = vec![r"C:\Users\yo\Documents\a.txt".into()];
        d.put(r"C:\Users\yo\Documents\a.txt", Thing::default());
        d.arrive();
        d.b.enter(load(&[r"C:\otra\x"]));
        assert_eq!(on(&mut d, &Act::Item(0), ""), "Mover a Descargas");
        assert_eq!(on(&mut d, &Act::Item(3), ""), "Copiar en Datos (D:)");
        // El inicio no es una carpeta, y uno de los últimos archivos tampoco.
        assert_eq!(on(&mut d, &Act::Item(4), ""), "no");
        assert_eq!(over(&mut d, BELOW, ""), "no");
        assert_eq!(on_tab(&mut d, 0, ""), "no");
    }

    #[test]
    fn copiar_o_mover() {
        let mut d = Desk::new(r"C:\uno", "dos/");
        let own = |copies, moves| Load { copies, moves, ..load(&[r"C:\otra\x"]) };
        let far = |copies, moves| Load { copies, moves, ..load(&[r"D:\x"]) };
        let cases = [
            // En la misma unidad se mueve, y de otra se copia, como en Windows.
            (own(true, true), ["Mover a dos", "Copiar en dos", "Mover a dos"]),
            (far(true, true), ["Copiar en dos", "Copiar en dos", "Mover a dos"]),
            // Si quien lo trae solo deja una cosa, es esa.
            (own(true, false), ["Copiar en dos", "Copiar en dos", "no"]),
            (far(false, true), ["Mover a dos", "no", "Mover a dos"]),
            (own(false, false), ["no", "no", "no"]),
        ];
        for (load, says) in cases {
            d.b.enter(load.clone());
            assert_eq!(["", "ctrl", "shift"].map(|keys| on(&mut d, &Act::Item(0), keys)), says, "{load:?}");
            // Con estas Windows haría un acceso directo.
            assert_eq!(["alt", "ctrl+shift", "shift+alt"].map(|k| on(&mut d, &Act::Item(0), k)), ["no"; 3]);
            // A la Papelera se va o no se va, y nunca para siempre.
            let bin = if load.moves { "Mover a la Papelera" } else { "no" };
            assert_eq!(["", "ctrl", "shift", "alt"].map(|k| on(&mut d, &trash(), k)), [bin; 4], "{load:?}");
        }
        // De varios sitios a la vez, se copia.
        assert_eq!(with(&mut d, &[r"C:\otra\x", r"D:\y"], &Act::Item(0), ""), "Copiar en dos");
        assert_eq!(with(&mut d, &[r"\\nas\a\x", r"\\nas\a\b\y"], &Act::Item(0), ""), "Copiar en dos");
    }

    #[test]
    fn a_donde_no_tiene_sentido() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/ a.txt");
        d.add(r"C:\uno\dos", "cuatro/");
        // Donde ya están, solo se copian si se pide.
        let own = [r"C:\uno\a.txt", r"C:\uno\dos"];
        assert_eq!(with(&mut d, &own, &Act::Item(2), ""), "no");
        assert_eq!(over(&mut d, BELOW, "shift"), "no");
        assert_eq!(over(&mut d, BELOW, "ctrl"), "Copiar en uno");
        assert_eq!(on_tab(&mut d, 0, ""), "no");
        // Aunque no se puedan mover.
        d.b.enter(Load { moves: false, ..load(&own) });
        assert_eq!(over(&mut d, BELOW, ""), "no");
        // Si alguno no está ahí, sí.
        assert_eq!(with(&mut d, &[r"C:\uno\a.txt", r"C:\x"], &Act::Item(2), ""), "Mover a uno");
        // Dentro de sí misma, ni en ella ni más adentro.
        for keys in ["", "ctrl"] {
            assert_eq!(with(&mut d, &own, &Act::Item(0), keys), "no");
            assert_eq!(
                on(&mut d, &Act::Item(1), keys),
                if keys.is_empty() { "Mover a tres" } else { "Copiar en tres" }
            );
        }
        d.act(Act::Beside(at(r"C:\uno\dos\cuatro")));
        d.b.enter(load(&[r"c:\UNO\dos"]));
        assert_eq!(on_tab(&mut d, 1, "ctrl"), "no");
        // Una unidad entera, a ningún sitio, aunque vaya con otras cosas.
        for own in [&[r"D:\"][..], &[r"D:\", r"C:\x"]] {
            assert_eq!(with(&mut d, own, &Act::Item(0), "ctrl"), "no");
            assert_eq!(on(&mut d, &trash(), ""), "no");
        }
        // Lo que ya está en la Papelera se puede sacar de ella.
        let binned = [r"C:\$Recycle.Bin\S-1\$R1.txt", r"C:\x"];
        assert_eq!(with(&mut d, &binned, &trash(), ""), "no");
        assert_eq!(on(&mut d, &Act::Item(0), ""), "Mover a dos");
    }

    #[test]
    fn a_donde_no_se_puede() {
        let mut d = Desk::new(r"C:\uno", "dos/");
        d.put(r"C:\uno\raro.", Thing { is_folder: true, odd: true, ..Thing::default() });
        d.broken.insert(r"C:\mal".into(), Trouble::Denied);
        d.put(r"C:\mal", Thing { is_folder: true, ..Thing::default() });
        d.arrive();
        // Windows la confundiría con otra.
        assert_eq!(with(&mut d, &[r"C:\x"], &Act::Item(1), ""), "no");
        d.go(r"C:\mal");
        assert_eq!(over(&mut d, BELOW, ""), "no");
        assert_eq!(on_tab(&mut d, 0, ""), "no");
        // Aunque aún se esté abriendo, ya se sabe a dónde se va. Lo que se ve es de la de antes.
        d.go(r"C:\uno");
        d.slow = true;
        d.go(r"C:\uno\dos");
        assert_eq!(on(&mut d, &Act::Item(1), ""), "Mover a dos");
        assert_eq!(over(&mut d, BELOW, ""), "Mover a dos");
    }

    // ---------------------------------------------------------------- soltarlo

    #[test]
    fn se_sueltan_en_una_carpeta() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.add(r"C:\otra", "x");
        d.asks();
        let own = [r"C:\uno\a.txt", r"C:\uno\b.txt"];
        with(&mut d, &own, &Act::Item(0), "");
        assert!(drop_on(&mut d, &own, &Act::Item(0)).is_some());
        assert_eq!(jobs(&mut d), [Job::Move { paths: all(&own), to: r"C:\uno\dos".into() }]);
        assert_eq!((d.says(), d.told()), ("dos".into(), "Se han movido 2 elementos a «dos» | Deshacer".into()));
        d.key("ctrl+z");
        assert_eq!(d.says(), "dos [a.txt*] [b.txt]");
        // En la que se ve quedan elegidos, y no hace falta decirlo.
        with(&mut d, &[r"C:\otra\x"], &Act::Item(2), "ctrl");
        d.key("esc");
        d.asks();
        drop(&mut d, &[r"C:\otra\x"], BELOW, "ctrl");
        assert_eq!(jobs(&mut d), [Job::Copy { paths: all(&[r"C:\otra\x"]), to: r"C:\uno".into() }]);
        assert_eq!((d.says(), d.told()), ("dos a.txt b.txt [x*]".into(), "".into()));
        // A la Papelera.
        with(&mut d, &own[..1], &trash(), "");
        drop_on(&mut d, &own[..1], &trash());
        assert_eq!(jobs(&mut d), [Job::Bin(all(&own[..1]))]);
        assert_eq!((d.says(), d.note()), ("dos b.txt [x*]".into(), "«a.txt» está en la Papelera"));
        // Donde no se puede no pasa nada.
        with(&mut d, &own[1..], &Act::Item(1), "");
        assert_eq!((drop(&mut d, &own[1..], BELOW, ""), jobs(&mut d)), (None, vec![]));
    }

    /// 7-Zip, mientras se arrastra, enseña la carpeta en la que va a dejar los archivos. Los de verdad los dice al
    /// soltarlos.
    #[test]
    fn al_soltarlos_pueden_ser_otros() {
        let mut d = Desk::new(r"C:\uno", "dos/");
        d.add(r"C:\Temp\7z1", "a.txt");
        assert_eq!(with(&mut d, &[r"C:\Temp\7z1"], &Act::Item(0), ""), "Mover a dos");
        drop_on(&mut d, &[r"C:\Temp\7z1\a.txt"], &Act::Item(0));
        assert_eq!(jobs(&mut d), [Job::Move { paths: all(&[r"C:\Temp\7z1\a.txt"]), to: r"C:\uno\dos".into() }]);
        // Si resulta que esos ya están ahí, no se tocan.
        with(&mut d, &[r"C:\Temp\7z1"], &Act::Item(0), "");
        assert_eq!(drop_on(&mut d, &[r"C:\uno\dos\a.txt"], &Act::Item(0)), None);
        with(&mut d, &[r"C:\Temp\7z1"], &Act::Item(0), "");
        assert_eq!((drop_on(&mut d, &[], &Act::Item(0)), jobs(&mut d)), (None, vec![]));
    }

    // ---------------------------------------------------------------- lo que aún no es un archivo

    #[test]
    fn lo_que_aun_no_es_un_archivo() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        let cases = [
            // Mejor copiarlo: quien lo trae no siempre lo da más de una vez.
            ((true, true), ["Copiar en dos", "Copiar en dos", "no"]),
            ((true, false), ["Copiar en dos", "Copiar en dos", "no"]),
            // La Papelera de Windows solo deja sacarlo.
            ((false, true), ["Mover a dos", "no", "Mover a dos"]),
            ((false, false), ["no", "no", "no"]),
        ];
        for ((copies, moves), says) in cases {
            loose(&mut d, &["foto.png"], copies, moves);
            assert_eq!(["", "ctrl", "shift"].map(|k| on(&mut d, &Act::Item(0), k)), says, "{copies} {moves}");
            assert_eq!(["alt", "ctrl+shift"].map(|k| on(&mut d, &Act::Item(0), k)), ["no"; 2]);
            assert_eq!(on(&mut d, &trash(), ""), "no");
        }
        // Se llega a otra carpeta como con los demás.
        loose(&mut d, &["foto.png"], true, false);
        on(&mut d, &Act::Item(0), "");
        d.wait(1.1);
        assert_eq!((d.path(), over(&mut d, BELOW, "")), (r"C:\uno\dos".into(), "Copiar en dos".into()));
        d.asks();
        assert!(drop(&mut d, &[], BELOW, "").is_some());
        let take = |to: &str, moves| Job::Take { to: to.into(), moves, clip: None };
        assert_eq!(jobs(&mut d), [take(r"C:\uno\dos", false)]);
        // Lo que ha llegado queda elegido, y se puede quitar.
        assert_eq!((d.says(), d.told()), ("[foto.png*]".into(), "".into()));
        d.key("ctrl+z");
        assert_eq!((d.says(), d.told()), ("".into(), "Deshecho: copiar «foto.png» | Rehacer".into()));
        d.key("ctrl+y");
        assert_eq!(d.says(), "[foto.png*]");
        // En otra se dice.
        d.go(r"C:\uno");
        loose(&mut d, &["b", "a.txt", "foto.png"], true, true);
        on(&mut d, &Act::Item(0), "");
        assert!(drop_on(&mut d, &[], &Act::Item(0)).is_some());
        assert_eq!(d.told(), "Se han copiado 3 elementos en «dos» | Deshacer");
        d.wait(7.0);
        // Encima de uno que ya estaba no se puede volver atrás. Se deja de buscar, para que se vea.
        d.key("ctrl+f");
        d.write("dos");
        assert_eq!(d.says(), "[dos*]");
        loose(&mut d, &["a.txt"], true, true);
        over(&mut d, BELOW, "");
        assert!(drop(&mut d, &[], BELOW, "").is_some());
        assert_eq!((d.says(), d.told(), d.b.tab().sought()), ("dos [a.txt*]".into(), "".into(), ""));
        d.key("ctrl+z");
        assert_eq!(d.told(), "Deshecho: copiar 3 elementos | Rehacer");
    }

    /// De la Papelera de Windows sale con su nombre, y al deshacerlo vuelve a ella.
    #[test]
    fn lo_que_sale_de_la_papelera_de_windows() {
        let mut d = Desk::new(r"C:\uno", "dos/");
        loose(&mut d, &["tres.txt"], false, true);
        over(&mut d, BELOW, "");
        assert!(drop(&mut d, &[], BELOW, "").is_some());
        assert_eq!(d.says(), "dos [tres.txt*]");
        d.asks();
        d.key("ctrl+z");
        assert_eq!(jobs(&mut d), [Job::Bin(all(&[r"C:\uno\tres.txt"]))]);
        assert_eq!((d.says(), d.told()), ("dos*".into(), "Deshecho: mover «tres.txt» | Rehacer".into()));
    }

    /// Quien lo trae puede no darlo.
    #[test]
    fn lo_que_no_se_llega_a_traer() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        loose(&mut d, &["foto.png"], true, false);
        over(&mut d, BELOW, "");
        d.refuses = true;
        assert!(drop(&mut d, &[], BELOW, "").is_some());
        assert_eq!((d.says(), d.told()), ("a.txt".into(), "No se ha podido copiar «foto.png»".into()));
        assert!(!d.b.can(&Act::Undo));
        // Al final puede traer archivos de verdad.
        d.add(r"C:\otra", "x");
        loose(&mut d, &["foto.png"], true, false);
        over(&mut d, BELOW, "");
        d.asks();
        drop(&mut d, &[r"C:\otra\x"], BELOW, "");
        assert_eq!(jobs(&mut d), [Job::Copy { paths: all(&[r"C:\otra\x"]), to: r"C:\uno".into() }]);
        // O al revés, y entonces no hay nada que traer.
        d.b.enter(load(&[r"C:\otra\x"]));
        over(&mut d, BELOW, "");
        assert_eq!((drop(&mut d, &[], BELOW, ""), jobs(&mut d)), (None, vec![]));
    }

    #[test]
    fn lo_que_aun_no_es_un_archivo_con_el_boton_derecho() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        for (moves, says) in [(false, "Copiar en uno"), (true, "Mover a uno")] {
            loose(&mut d, &["foto.png"], !moves, moves);
            d.b.over.as_mut().unwrap().load.asks = true;
            assert_eq!(over(&mut d, BELOW, "alt"), says);
            d.asks();
            let n = drop(&mut d, &[], BELOW, "").unwrap();
            assert_eq!(d.asks(), [Ask::Menu(Menu::Land)]);
            let can = [Some(false), Some(true), None].map(|how| d.b.can(&Act::Land(how)));
            assert_eq!(can, [!moves, moves, true]);
            assert!(d.b.is_landing(n));
            d.act(Act::Land(Some(moves)));
            assert_eq!(jobs(&mut d), [Job::Take { to: r"C:\uno".into(), moves, clip: None }]);
            assert_eq!((d.says(), d.b.is_landing(n)), ("a.txt [foto.png*]".into(), false));
            d.key("ctrl+z");
        }
    }

    /// En cuanto está todo en el disco, quien lo ha traído puede seguir con lo suyo aunque Windows aún pregunte.
    #[test]
    fn a_quien_lo_trae_se_le_suelta_antes() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        d.frozen = true;
        let bring = |d: &mut Desk| {
            loose(d, &["foto.png"], true, false);
            over(d, BELOW, "");
            drop(d, &[], BELOW, "").unwrap()
        };
        let both = [bring(&mut d), bring(&mut d)];
        let lands = |d: &Desk| both.map(|n| d.b.is_landing(n));
        let first = d.b.works[0].id;
        d.b.taken(first);
        assert_eq!(lands(&d), [false, true]);
        d.b.taken(first + 99);
        assert_eq!(lands(&d), [false, true]);
        d.finish();
        d.finish();
        assert_eq!((lands(&d), d.says()), ([false; 2], "a.txt [foto.png*]".into()));
    }

    #[test]
    fn se_sabe_cuando_han_llegado() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.frozen = true;
        with(&mut d, &[r"C:\uno\a.txt"], &Act::Item(0), "");
        let first = drop_on(&mut d, &[r"C:\uno\a.txt"], &Act::Item(0)).unwrap();
        with(&mut d, &[r"C:\uno\b.txt"], &trash(), "");
        let second = drop_on(&mut d, &[r"C:\uno\b.txt"], &trash()).unwrap();
        // Los que ya se están llevando no se llevan otra vez.
        with(&mut d, &[r"C:\uno\b.txt"], &trash(), "");
        assert_eq!(drop_on(&mut d, &[r"C:\uno\b.txt"], &trash()), None);
        let lands = |d: &Desk| [first, second].map(|n| d.b.is_landing(n));
        assert_eq!(lands(&d), [true, true]);
        d.finish();
        assert_eq!(lands(&d), [false, true]);
        d.finish();
        assert_eq!(lands(&d), [false, false]);
        assert_eq!(d.says(), "dos");
    }

    #[test]
    fn con_el_boton_derecho_se_pregunta() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        let own = [r"C:\uno\a.txt"];
        let bring = |d: &mut Desk, a: &Act| {
            d.b.enter(Load { asks: true, ..load(&own) });
            let says = on(d, a, "");
            // Las teclas dan igual.
            assert_eq!(on(d, a, "alt+ctrl"), says);
            says
        };
        assert_eq!(bring(&mut d, &Act::Item(0)), "Mover a dos");
        let n = drop_on(&mut d, &own, &Act::Item(0)).unwrap();
        assert_eq!(d.asks(), [Ask::Menu(Menu::Land)]);
        let menu = |d: &Desk| -> Vec<(String, bool)> {
            let all = d.menu(&Menu::Land);
            all.into_iter().map(|i| (i.text.clone(), i.active())).filter(|i| !i.0.is_empty()).collect()
        };
        let is = |copies, moves| {
            vec![("Copiar aquí".to_string(), copies), ("Mover aquí".into(), moves), ("Cancelar".into(), true)]
        };
        assert_eq!((menu(&d), d.b.is_landing(n)), (is(true, true), true));
        d.frozen = true;
        d.act(Act::Land(Some(false)));
        assert_eq!(jobs(&mut d), [Job::Copy { paths: all(&own), to: r"C:\uno\dos".into() }]);
        assert!(d.b.is_landing(n));
        d.finish();
        d.frozen = false;
        assert!(!d.b.is_landing(n));
        // Otra vez no hay nada que hacer.
        d.act(Act::Land(Some(true)));
        assert_eq!(jobs(&mut d), []);

        // Donde ya está solo se puede copiar.
        assert_eq!(bring(&mut d, &Act::Item(1)), "Copiar en uno");
        drop_on(&mut d, &own, &Act::Item(1));
        assert_eq!(menu(&d), is(true, false));
        d.act(Act::Land(Some(false)));
        assert_eq!(d.says(), "dos [a (2).txt*] a.txt");

        // Se deja estar: con el menú, sin él, o haciendo otra cosa.
        let ways: [fn(&mut Desk); 4] =
            [|d| d.act(Act::Land(None)), |d| d.b.forget(), |d| d.key("esc"), |d| d.click(Act::Item(1))];
        for (i, way) in ways.into_iter().enumerate() {
            d.asks();
            assert_eq!(bring(&mut d, &trash()), "Mover a la Papelera");
            let n = drop_on(&mut d, &own, &trash()).unwrap();
            assert_eq!((menu(&d), d.b.is_landing(n)), (is(false, true), true), "{i}");
            way(&mut d);
            assert!(!d.b.is_landing(n), "{i}");
            d.act(Act::Land(Some(true)));
            assert_eq!(jobs(&mut d), [], "{i}");
        }
        // En la otra lengua.
        d.b.here.spanish = false;
        let texts: Vec<_> = menu(&d).into_iter().map(|i| i.0).collect();
        assert_eq!(texts, ["Copy here", "Move here", "Cancel"]);
    }

    /// Hacer otra cosa sin contestar es dejarlos donde estaban.
    #[test]
    fn hacer_otra_cosa_es_no_contestar() {
        let ways: [fn(&mut Desk); 4] = [
            |d| d.key("down"),
            |d| d.act(Act::All),
            |d| d.click_at(BELOW, false, false),
            |d| _ = d.b.aim(&Act::List, BELOW, &d.kit()),
        ];
        for (i, way) in ways.into_iter().enumerate() {
            let mut d = Desk::new(r"C:\uno", "a.txt");
            d.add(r"C:\otra", "x");
            d.b.enter(Load { asks: true, ..load(&[r"C:\otra\x"]) });
            let n = drop(&mut d, &[r"C:\otra\x"], BELOW, "").unwrap();
            assert!(d.b.is_landing(n) && d.b.can(&Act::Land(Some(false))));
            way(&mut d);
            assert!(!d.b.is_landing(n) && !d.b.can(&Act::Land(Some(false))), "{i}");
            d.act(Act::Land(Some(false)));
            assert_eq!(jobs(&mut d), [], "{i}");
        }
    }

    /// Soltarlos en la carpeta que se ve es como pulsar en ella: se deja de escribir, y se sigue en la lista.
    #[test]
    fn al_soltarlos_aqui_se_sigue_en_la_lista() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.add(r"C:\otra", "x y z");
        d.keys("end f2");
        d.write("b");
        // En otra se sigue con lo que se estaba escribiendo.
        with(&mut d, &[r"C:\otra\x"], &Act::Item(0), "");
        drop_on(&mut d, &[r"C:\otra\x"], &Act::Item(0));
        assert_eq!((d.b.focus, d.field(Field::Name).as_str()), (Focus::Field(Field::Name), "b.txt"));
        // Donde no se puede, también.
        d.b.enter(load(&[r"C:\uno\a.txt"]));
        drop(&mut d, &[r"C:\uno\a.txt"], BELOW, "");
        assert_eq!(d.b.focus, Focus::Field(Field::Name));
        with(&mut d, &[r"C:\otra\y"], &Act::Item(1), "");
        drop(&mut d, &[r"C:\otra\y"], BELOW, "");
        assert_eq!((d.b.focus, d.says().as_str()), (Focus::List, "dos b.txt [y*]"));
        // Con el botón derecho, cuando se contesta.
        d.key("tab");
        d.b.enter(Load { asks: true, ..load(&[r"C:\otra\z"]) });
        drop(&mut d, &[r"C:\otra\z"], BELOW, "");
        assert!(matches!(d.b.focus, Focus::Side(_)));
        d.act(Act::Land(Some(false)));
        assert_eq!((d.b.focus, d.says().as_str()), (Focus::List, "dos b.txt y [z*]"));
    }

    /// Al soltarlos puede que haya que hacer otra cosa a la vez: se espera a lo que se ha soltado, y no a ella.
    #[test]
    fn se_sabe_cual_de_los_encargos_es() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.add(r"C:\otra", "x");
        d.key("ctrl+f");
        d.write("a");
        d.keys("enter f2");
        d.write("c");
        d.frozen = true;
        // La pestaña de la carpeta que se ve.
        let tab = Act::Tab(d.id(0));
        with(&mut d, &[r"C:\otra\x"], &tab, "");
        let n = drop_on(&mut d, &[r"C:\otra\x"], &tab).unwrap();
        let own = jobs(&mut d);
        let which = own.iter().position(|j| matches!(j, Job::Move { .. })).unwrap();
        assert_eq!((own.len(), d.b.is_landing(n)), (2, true), "{own:?}");
        d.end_one(which, None);
        assert!(!d.b.is_landing(n));
    }

    // ---------------------------------------------------------------- llegar a otra carpeta

    #[test]
    fn se_abre_sola() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.add(r"C:\uno\dos", "tres/ cuatro/");
        d.add(r"C:\otra", "x");
        with(&mut d, &[r"C:\otra\x"], &Act::Item(0), "");
        let at = d.place(&Act::Item(0));
        assert_eq!(d.b.due(d.now), Some(d.now + 1.0));
        d.wait(0.9);
        assert_eq!(d.path(), r"C:\uno");
        d.wait(0.2);
        assert_eq!(d.path(), r"C:\uno\dos");
        // Lo que ha quedado debajo del ratón no lo ha elegido nadie: sigue yendo a la misma.
        assert_eq!(d.on(at), Some(Act::Item(0)));
        assert_eq!(over(&mut d, (at.0 + 3.0, at.1), ""), "Mover a dos");
        assert_eq!(d.b.due(d.now), None);
        d.wait(3.0);
        assert_eq!(d.path(), r"C:\uno\dos");
        // En cuanto se mueve, sí.
        assert_eq!(over(&mut d, (at.0 + 5.0, at.1), ""), "Mover a cuatro");
        assert_eq!(over(&mut d, at, ""), "Mover a cuatro");
        // Cada cosa empieza a contar cuando se llega a ella.
        d.wait(0.9);
        assert_eq!(on(&mut d, &Act::Item(1), ""), "Mover a tres");
        d.wait(0.9);
        assert_eq!(d.path(), r"C:\uno\dos");
        d.b.off(&d.kit());
        d.wait(2.0);
        assert_eq!((d.path(), d.b.due(d.now)), (r"C:\uno\dos".into(), None));
    }

    #[test]
    fn tambien_los_sitios_y_las_pestañas() {
        let mut d = Desk::new(r"C:\uno\dos", "a.txt");
        d.add(r"C:\uno", "b.txt");
        d.act(Act::Beside(at(r"D:\")));
        let own = [r"C:\uno\dos\a.txt"];
        // La de encima, el inicio y una unidad.
        for (a, there) in [(to(r"C:\uno"), r"C:\uno"), (to(""), "inicio"), (to(r"D:\"), r"D:\")] {
            with(&mut d, &own, &a, "");
            d.wait(1.1);
            assert_eq!(d.path(), there);
        }
        // Una pestaña tarda menos, también si se está en su «x».
        for (i, there) in [(1, r"D:\"), (0, r"D:\")] {
            let id = d.id(i);
            on(&mut d, &if i == 1 { Act::Tab(id) } else { Act::Close(Some(id)) }, "");
            assert_eq!(d.b.due(d.now), Some(d.now + 0.5));
            d.wait(0.6);
            assert_eq!((d.b.tab().id, d.path()), (id, there.into()));
        }
        assert_eq!(d.b.tabs().len(), 2);
    }

    #[test]
    fn lo_que_no_se_abre_solo() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/ a.txt");
        d.act(Act::Beside(at(r"C:\uno\dos")));
        let id = d.id(0);
        // Ni la que se lleva, ni donde ya se está, ni lo que no es un sitio.
        d.b.enter(load(&[r"C:\uno\dos"]));
        for a in [Act::Item(0), Act::Item(2), Act::Tab(id), Act::New, trash(), Act::Blank] {
            on(&mut d, &a, "");
            assert_eq!(d.b.due(d.now), None, "{a:?}");
            d.wait(1.5);
            assert_eq!((d.path(), d.names()), (r"C:\uno".into(), "[uno] dos".into()), "{a:?}");
        }
        // Si no se puede soltar en ningún sitio, tampoco.
        d.b.enter(Load { copies: false, moves: false, ..load(&[r"C:\x"]) });
        on(&mut d, &Act::Item(1), "");
        d.wait(1.5);
        assert_eq!(d.path(), r"C:\uno");
        // Con poder copiarlos o moverlos basta.
        for (copies, moves) in [(true, false), (false, true)] {
            d.b.enter(Load { copies, moves, ..load(&[r"C:\x"]) });
            on(&mut d, &Act::Item(1), "");
            assert_eq!(d.b.due(d.now), Some(d.now + 1.0));
        }
        // La otra pestaña sí, aunque sea de la que se lleva: allí se puede seguir a otro sitio.
        d.b.enter(load(&[r"C:\uno\dos"]));
        assert_eq!(on_tab(&mut d, 1, ""), "no");
        d.wait(0.6);
        assert_eq!(d.path(), r"C:\uno\dos");
    }

    fn many(n: usize) -> Desk {
        let names: Vec<_> = (10..10 + n).map(|i| format!("{i}/")).collect();
        Desk::new(r"C:\uno", &names.join(" "))
    }

    #[test]
    fn cerca_del_borde_corre_la_lista() {
        let mut d = many(60);
        d.b.enter(load(&[r"C:\otra\x"]));
        let p = d.b.fit(&d.kit());
        let (x, roll) = (p.list.x + 300.0, |d: &Desk| d.b.tab().roll.goal());
        // En medio no se mueve, y al llegar al borde espera un poco, por si solo va de paso.
        over(&mut d, (x, p.list.y + 200.0), "");
        d.wait(0.3);
        assert_eq!(roll(&d), 0.0);
        over(&mut d, (x, p.list.bottom() - 27.0), "");
        assert_eq!(d.b.due(d.now), Some(d.now + 0.25));
        d.wait(0.2);
        assert_eq!((roll(&d), d.step()), (0.0, false));
        // Empieza despacio, sin dar un salto por lo que ha esperado.
        d.wait(0.06);
        assert!((0.1..2.0).contains(&roll(&d)), "{}", roll(&d));
        d.wait(0.99);
        let slow = roll(&d);
        assert!((50.0..75.0).contains(&slow), "{slow}");
        assert!(d.step());
        // Se ve correr con el tiempo y no va por detrás.
        assert!((d.b.tab().roll.at(d.now, 1.0) - slow).abs() < 1.0);
        // Cuanto más cerca, más deprisa. Lo de debajo de la lista también cuenta.
        for y in [p.list.bottom() - 0.5, p.status.bottom() - 2.0] {
            let was = roll(&d);
            over(&mut d, (x, y), "");
            d.wait(0.5);
            let fast = roll(&d) - was;
            assert!((400.0..460.0).contains(&fast), "{y}: {fast}");
        }
        // Mientras corre no se abre nada.
        assert_eq!(d.path(), r"C:\uno");
        // Encima de los títulos, donde la dirección y las pestañas, ya no.
        let was = roll(&d);
        for y in [p.heads.y - 1.0, p.path.y + 5.0, p.strip.y + 5.0] {
            over(&mut d, (x, y), "");
            d.wait(0.45);
            assert_eq!((roll(&d), d.step()), (was, false), "{y}");
        }
        // Hacia arriba, desde los títulos.
        over(&mut d, (x, p.heads.y + 1.0), "");
        assert_eq!(d.b.due(d.now), Some(d.now + 0.25));
        d.wait(0.5);
        let was = roll(&d);
        assert!(d.step());
        d.wait(0.3);
        assert!(roll(&d) < was - 200.0);
        d.wait(9.0);
        assert_eq!((roll(&d), d.step()), (0.0, false), "ya no le queda");
        // Arriba del todo no hay nada que esperar.
        over(&mut d, (x, p.list.y + 200.0), "");
        over(&mut d, (x, p.heads.y + 1.0), "");
        assert_eq!(d.b.due(d.now), None);
        // Al salir se para.
        over(&mut d, (x, p.list.bottom() - 1.0), "");
        d.wait(0.5);
        d.b.off(&d.kit());
        let was = roll(&d);
        assert!(was > 100.0);
        d.wait(1.0);
        assert_eq!((roll(&d), d.step()), (was, false));
    }

    /// Al final de la lista ya no corre, y la de debajo del ratón se abre.
    #[test]
    fn al_llegar_al_final_se_abre() {
        let mut d = many(20);
        d.b.enter(load(&[r"C:\otra\x"]));
        let p = d.b.fit(&d.kit());
        let (place, mut ends) = ((p.list.x + 300.0, p.list.bottom() - 26.0), None);
        while d.path() == r"C:\uno" && d.now < 60.0 {
            d.wait(0.1);
            over(&mut d, place, "");
            let roll = &d.b.tab().roll;
            ends = ends.or((roll.goal() == roll.most()).then_some(d.now));
        }
        assert_eq!(d.path(), r"C:\uno\29");
        let long = d.now - ends.unwrap();
        assert!((0.8..1.3).contains(&long), "{long}");
    }

    /// En una lista muy baja, en medio se sigue pudiendo soltar sin que corra.
    #[test]
    fn en_una_lista_baja_queda_sitio_en_medio() {
        let mut d = many(60);
        d.room.1 -= d.b.fit(&d.kit()).list.h - 40.0;
        let r = d.b.fit(&d.kit()).list;
        assert_eq!(r.h, 40.0);
        d.b.enter(load(&[r"C:\otra\x"]));
        for (y, due) in [(20.0, false), (29.0, false), (31.0, true)] {
            over(&mut d, (r.x + 300.0, r.y + y), "");
            assert_eq!(d.b.due(d.now) == Some(d.now + 0.25), due, "{y}");
        }
    }

    #[test]
    fn tambien_corre_el_panel() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        d.room.1 = 330.0;
        d.b.enter(load(&[r"C:\uno\a.txt"]));
        let p = d.b.fit(&d.kit());
        assert!(d.b.side_roll.most() > 60.0);
        over(&mut d, (60.0, p.side.bottom() - 2.0), "");
        d.wait(2.0);
        assert_eq!(d.b.side_roll.goal(), d.b.side_roll.most());
        assert_eq!(d.b.tab().roll.goal(), 0.0);
        // Ya se ve la Papelera.
        assert_eq!(on(&mut d, &trash(), ""), "Mover a la Papelera");
        over(&mut d, (60.0, p.side.y + 2.0), "");
        d.wait(2.0);
        assert_eq!(d.b.side_roll.goal(), 0.0);
    }

    /// En el panel de detalles no se puede soltar nada, y desde él no corre la lista.
    #[test]
    fn el_panel_de_detalles_no_recibe_nada() {
        let mut d = many(60);
        d.b.prefs.facts = true;
        d.b.enter(load(&[r"C:\otra\x"]));
        let p = d.b.fit(&d.kit());
        for y in [p.facts.y + 2.0, p.facts.y + 200.0, p.facts.bottom() - 2.0] {
            for x in [p.facts.x + 6.0, p.facts.right() - 40.0] {
                assert_eq!(over(&mut d, (x, y), ""), "no");
                d.wait(1.0);
                assert_eq!((d.b.tab().roll.goal(), d.b.due(d.now), d.path().as_str()), (0.0, None, r"C:\uno"));
            }
        }
        // Al lado, sí.
        over(&mut d, (p.down.x - 20.0, p.list.bottom() - 2.0), "");
        d.wait(1.0);
        assert!(d.b.tab().roll.goal() > 100.0);
    }

    // ---------------------------------------------------------------- mientras tanto

    #[test]
    fn la_lista_no_cambia_debajo_del_raton() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/");
        d.add(r"C:\otra", "x");
        d.b.enter(load(&[r"C:\otra\x"]));
        d.add(r"C:\uno", "0/");
        d.arrive();
        assert_eq!(d.says(), "dos tres");
        assert_eq!(on(&mut d, &Act::Item(0), ""), "Mover a dos");
        drop_on(&mut d, &[r"C:\otra\x"], &Act::Item(0));
        assert_eq!(jobs(&mut d), [Job::Move { paths: all(&[r"C:\otra\x"]), to: r"C:\uno\dos".into() }]);
        assert_eq!(d.says(), "0 dos tres");
        // Si se va sin soltar, también.
        d.b.enter(load(&[r"C:\uno\dos\x"]));
        d.add(r"C:\uno", "1/");
        d.arrive();
        assert_eq!(d.says(), "0 dos tres");
        d.b.off(&d.kit());
        d.serve();
        assert_eq!(d.says(), "0 1 dos tres");
        // Y si se sueltan donde no pasa nada.
        d.b.enter(load(&[r"C:\uno\dos\x"]));
        d.add(r"C:\uno", "2/");
        d.arrive();
        assert_eq!(d.says(), "0 1 dos tres");
        assert_eq!(drop_on(&mut d, &[r"C:\uno\dos\x"], &Act::New), None);
        assert_eq!(d.says(), "0 1 2 dos tres");
        // Lo que se abre mientras sí se lee.
        d.b.enter(load(&[r"C:\otra\y"]));
        on(&mut d, &Act::Item(3), "");
        d.wait(1.1);
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), "x".into()));
    }

    /// El borde de color, y dónde.
    fn marks(d: &mut Desk) -> Vec<RectF> {
        let color = d.look.accent.faded(0.7);
        let of = |o: &Op| match o {
            Op::Edge { rect, line, light, .. } if light[0] == color => Some((*rect, *line)),
            _ => None,
        };
        let all: Vec<_> = d.draw().0.ops.iter().filter_map(of).collect();
        assert!(all.iter().all(|m| m.1 == 1.0), "{all:?}");
        all.into_iter().map(|m| m.0).collect()
    }

    /// Lo que se tiñe por dentro. Con lo que ya está elegido, también eso.
    fn stains(d: &mut Desk) -> Vec<RectF> {
        let own = d.look.accent.faded(0.28);
        let of = |o: &Op| match o {
            Op::Rect { rect, color, .. } if *color == own => Some(*rect),
            _ => None,
        };
        d.draw().0.ops.iter().filter_map(of).collect()
    }

    /// Con el botón derecho se sigue viendo hasta que se contesta.
    #[test]
    fn se_ve_donde_se_han_soltado() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/ a.txt");
        d.add(r"C:\otra", "x");
        let own = [r"C:\otra\x"];
        let asks = |d: &mut Desk, to: (f32, f32)| {
            d.b.enter(Load { asks: true, ..load(&own) });
            over(d, to, "");
            assert!(drop(d, &own, to, "").is_some());
        };
        let folder = d.place(&Act::Item(1));
        asks(&mut d, folder);
        let r = d.find(&Act::Item(1)).unwrap();
        assert_eq!((marks(&mut d), stains(&mut d)), (vec![r], vec![r]));
        // Si entretanto queda otra en su sitio, no es esa.
        d.add(r"C:\uno", "eco/");
        d.arrive();
        assert_eq!((d.says(), marks(&mut d)), ("dos eco tres a.txt".into(), vec![]));
        d.drop(r"C:\uno\eco");
        d.arrive();
        assert_eq!(marks(&mut d), [r]);
        d.act(Act::Land(None));
        assert_eq!(marks(&mut d), []);
        // En la que se ve, y sin contestar.
        asks(&mut d, BELOW);
        let list = d.b.fit(&d.kit()).list;
        assert_eq!(marks(&mut d), [list.inset(1.0)]);
        d.b.forget();
        assert_eq!(marks(&mut d), []);
    }

    #[test]
    fn se_ve_donde_caeran() {
        let mut d = Desk::new(r"C:\Users\yo\Downloads\dos", "tres/ a.txt");
        assert_eq!(marks(&mut d), []);
        d.b.enter(load(&[r"C:\otra\x"]));
        assert_eq!(marks(&mut d), []);
        // La carpeta, la pestaña, un sitio del panel.
        let own = [Act::Item(0), Act::Tab(d.id(0)), to(r"C:\Users\yo\Documents"), trash()];
        for a in own {
            on(&mut d, &a, "");
            let r = d.find(&a).unwrap();
            assert_eq!((marks(&mut d), stains(&mut d)), (vec![r], vec![r]), "{a:?}");
        }
        // Descargas está en el panel y en la dirección: solo donde está el ratón.
        let a = to(r"C:\Users\yo\Downloads");
        let (s, acts) = d.draw();
        let is_it = |c: &crate::command::Command| matches!(c, crate::command::Command::Pick(n) if acts[*n] == a);
        let both: Vec<_> = s.hits.iter().filter(|h| is_it(&h.command)).map(|h| h.seen().unwrap()).collect();
        assert_eq!(both.len(), 2);
        for r in both {
            over(&mut d, (r.x + 5.0, r.y + 5.0), "");
            assert_eq!(marks(&mut d), [r]);
        }
        // La que se ve, alrededor de la lista.
        let p = d.b.fit(&d.kit());
        let blank = (p.path.right() - 8.0, p.path.y + 10.0);
        assert_eq!(d.on(blank), Some(Act::Blank));
        for place in [BELOW, d.place(&Act::Item(1)), d.place(&Act::Sort(By::Name)), blank] {
            over(&mut d, place, "");
            let [r] = marks(&mut d)[..] else { panic!("{place:?}") };
            assert_eq!((r, stains(&mut d)), (p.list.inset(1.0), vec![]));
        }
        // Donde no se puede, nada.
        over(&mut d, BELOW, "alt");
        assert_eq!(marks(&mut d), []);
        on(&mut d, &to(""), "");
        assert_eq!(marks(&mut d), []);
        // Lo que se abre solo deja de estar debajo del ratón.
        on(&mut d, &Act::Item(0), "");
        d.wait(1.1);
        d.add(r"C:\Users\yo\Downloads\dos\tres", "cuatro/");
        d.arrive();
        let place = d.b.over.as_ref().unwrap().at;
        over(&mut d, place, "");
        let [r] = marks(&mut d)[..] else { panic!() };
        assert!(r.contains(BELOW.0, BELOW.1));
        d.b.off(&d.kit());
        assert_eq!(marks(&mut d), []);
    }

    /// Al traer algo no se deja de escribir, ni se elige otra cosa.
    #[test]
    fn no_estorba() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.keys("end f2");
        d.write("b");
        with(&mut d, &[r"C:\otra\x"], &Act::Item(0), "");
        d.b.off(&d.kit());
        assert_eq!((d.b.focus, d.says().as_str()), (Focus::Field(Field::Name), "dos [a.txt*]"));
        assert_eq!(d.field(Field::Name), "b.txt");
        assert_eq!(jobs(&mut d), []);
        // Encima del campo es encima de la lista.
        d.b.enter(load(&[r"C:\otra\x"]));
        assert_eq!(on(&mut d, &Act::Field(Field::Name), ""), "Mover a uno");
    }
}
