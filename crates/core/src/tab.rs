//! Una pestaña del explorador: qué enseña, por dónde va, lo que hay elegido y de dónde se viene.
//!
//! Las carpetas las lee otro hilo. Aquí se recoge lo que haya leído, y lo que se estaba mirando no se mueve
//! de su sitio.

use crate::folder::{Clock, Group, Listing, Order, Show, Shown};
use crate::pick::Pick;
use crate::roll::Roll;
use crate::route;
use crate::spread::Spread;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Lo que miden una fila, el título de un grupo y una tarjeta del inicio, en puntos.
pub const ROW: f32 = 30.0;
pub const HEAD: f32 = 36.0;
pub const CARD: (f32, f32) = (236.0, 68.0);
/// Lo que queda libre entre dos iconos, y debajo de todo: ahí se pulsa en la carpeta y no en lo que tiene.
const GAP: f32 = 4.0;
const END: f32 = 24.0;
/// Al ir a otra carpeta, la de antes se sigue viendo este rato, en segundos, para que no parpadee. Si tarda
/// más, se dice.
const BLANK: f64 = 0.1;
const SLOW: f64 = 0.4;
/// Los sitios que se recuerdan para volver, y los elegidos de cada uno.
const PAST: usize = 100;
const PICKED: usize = 1000;

/// Lo que enseña.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Las carpetas ancladas, las unidades y lo último que se ha usado.
    #[default]
    Home,
    Folder(String),
}

impl Place {
    pub fn path(&self) -> Option<&str> {
        match self {
            Place::Home => None,
            Place::Folder(path) => Some(path),
        }
    }

    /// Es el mismo sitio, aunque esté escrito de otra manera.
    pub fn is(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Folder(a), Place::Folder(b)) => route::is_same(a, b),
            _ => self == other,
        }
    }

    /// El de encima. El de una unidad es el inicio.
    pub fn up(&self) -> Option<Place> {
        let path = self.path()?;
        Some(route::parent(path).map_or(Place::Home, |p| Place::Folder(p.into())))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    /// En filas, con sus detalles.
    #[default]
    Rows,
    /// En iconos de tantos puntos de lado.
    Icons(u16),
}

/// Cómo se ve una carpeta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Form {
    pub view: View,
    pub order: Order,
}

/// Lo que se ha leído de un sitio.
#[derive(Debug, Default)]
pub struct Contents {
    pub list: Listing,
    /// Si ya viene en su orden y en sus grupos: el inicio.
    pub parts: Vec<Group>,
    /// Las carpetas del camino hasta ella que Windows llama de otra manera, y cómo.
    pub given: Vec<(String, String)>,
}

impl From<Listing> for Contents {
    fn from(list: Listing) -> Self {
        Self { list, ..Self::default() }
    }
}

impl Contents {
    /// Lo que distingue a uno: en el inicio, la misma carpeta puede estar en dos grupos.
    fn key(&self, i: u32) -> (&str, &str) {
        let part = self.parts.partition_point(|p| p.from <= i as usize).checked_sub(1);
        (part.map_or("", |p| &self.parts[p].title), self.list.name(i))
    }
}

/// Por qué no se puede enseñar una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No está.
    Missing,
    /// No dejan verla.
    Denied,
    /// La red no contesta.
    Away,
    /// No es una carpeta.
    File,
    Other(String),
}

/// Lo que hay que hacer después de leer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// La carpeta ya no está: se sigue en otra, con [`Tab::fall`].
    Fall(Place),
    /// Se ha ido a un archivo. Se sigue donde se estaba si se puede, con [`Tab::undo`].
    File(String),
}

/// Con qué se mira una carpeta.
pub struct Sight<'a> {
    pub show: Show,
    pub clock: Clock<'a>,
    pub spanish: bool,
}

/// Cómo estaba un sitio al irse de él, que es como hay que dejarlo al volver.
#[derive(Clone, Debug, Default)]
struct Stay {
    place: Place,
    /// Lo que había subido la lista. Si no se sabe, lo justo para que se vea lo elegido.
    by: Option<f32>,
    focus: Option<String>,
    picked: Vec<String>,
    filter: String,
}

/// Un sitio al que se está yendo.
#[derive(Clone, Debug)]
struct Coming {
    since: f64,
    form: Form,
    stay: Stay,
    /// Se busca una carpeta que aún esté.
    falls: bool,
}

pub struct Tab {
    pub id: u64,
    /// Qué lectura espera: la da quien la pide.
    pub turn: u64,
    pub place: Place,
    pub form: Form,
    pub filter: String,
    pub list: Listing,
    parts: Vec<Group>,
    pub shown: Shown,
    pub pick: Pick,
    pub spread: Spread,
    pub roll: Roll,
    pub trouble: Option<Trouble>,
    coming: Option<Coming>,
    /// De qué sitio es la lista que se ve.
    seen: Option<Place>,
    /// Los que hay que elegir en cuanto estén todos o, con `any`, los que haya en lo próximo que se lea.
    wants: Vec<String>,
    any: bool,
    /// Las veces que se ha elegido algo, o que se ha dicho lo que hay que elegir.
    pub picks: u64,
    back: Vec<Stay>,
    on: Vec<Stay>,
    /// El hueco en el que se ve la lista.
    room: (f32, f32),
}

/// Lo que ocupa un icono con su nombre debajo, en dos renglones.
fn cell(side: u16) -> (f32, f32) {
    let side = f32::from(side);
    ((side + 36.0).max(96.0), side + 52.0)
}

impl Tab {
    pub fn new(id: u64, place: Place, form: Form, now: f64) -> Self {
        let mut t = Self {
            id,
            turn: 0,
            place: Place::Home,
            form,
            filter: String::new(),
            list: Listing::default(),
            parts: vec![],
            shown: Shown::default(),
            pick: Pick::new(0),
            spread: Spread::rows(0, (0.0, ROW), &[], HEAD),
            roll: Roll::default(),
            trouble: None,
            coming: None,
            seen: None,
            wants: vec![],
            any: false,
            picks: 0,
            back: vec![],
            on: vec![],
            room: (0.0, 0.0),
        };
        t.arrive(Stay { place, by: Some(0.0), ..Stay::default() }, form, now, false);
        t
    }

    // ------------------------------------------------------------------- ir y venir

    fn arrive(&mut self, stay: Stay, form: Form, now: f64, falls: bool) {
        self.place = stay.place.clone();
        self.wants.clear();
        self.trouble = None;
        self.coming = Some(Coming { since: now, form, stay, falls });
    }

    /// Cómo está lo que se ve. Si aún no había llegado, cómo iba a quedar.
    fn stay(&self) -> Stay {
        if let Some(c) = &self.coming {
            return c.stay.clone();
        }
        let name = |i: usize| self.name(i).to_string();
        let picked = if self.pick.many() > PICKED { vec![] } else { self.pick.all().map(name).collect() };
        let focus = self.pick.focus().map(name);
        Stay { place: self.place.clone(), by: Some(self.roll.goal()), focus, picked, filter: self.filter.clone() }
    }

    /// Va a otro sitio, que se verá con esa forma. Si ya está en él, no hace nada.
    pub fn go(&mut self, place: Place, form: Form, now: f64) -> bool {
        if self.place.is(&place) {
            return false;
        }
        // Al subir queda elegida la carpeta de la que se viene.
        let from = self.place.path().and_then(|path| match &place {
            Place::Home => Some(path.to_string()),
            Place::Folder(to) if route::is_in(path, to) => {
                let rest = path.get(to.len()..)?.trim_start_matches('\\');
                rest.split('\\').next().map(String::from)
            }
            Place::Folder(_) => None,
        });
        self.back.push(self.stay());
        if self.back.len() > PAST {
            self.back.remove(0);
        }
        self.on.clear();
        let by = from.is_none().then_some(0.0);
        let stay = Stay { place, by, focus: from.clone(), picked: from.into_iter().collect(), filter: String::new() };
        self.arrive(stay, form, now, false);
        true
    }

    /// Hay a dónde volver o, con `on`, a dónde seguir.
    pub fn can(&self, on: bool) -> bool {
        !if on { &self.on } else { &self.back }.is_empty()
    }

    /// Los sitios por los que se ha pasado, el último primero.
    pub fn past(&self, on: bool) -> impl Iterator<Item = &Place> {
        if on { &self.on } else { &self.back }.iter().rev().map(|s| &s.place)
    }

    /// Vuelve al sitio de antes o, con `on`, al de después.
    pub fn back(&mut self, on: bool, form: impl FnOnce(&Place) -> Form, now: f64) -> bool {
        let here = self.stay();
        let (from, to) = if on { (&mut self.on, &mut self.back) } else { (&mut self.back, &mut self.on) };
        let Some(stay) = from.pop() else { return false };
        to.push(here);
        let form = form(&stay.place);
        self.arrive(stay, form, now, false);
        true
    }

    /// Sigue en otra porque la que se veía ya no está. No es un sitio al que volver.
    pub fn fall(&mut self, place: Place, form: Form, now: f64) {
        self.arrive(Stay { place, by: Some(0.0), ..Stay::default() }, form, now, true);
    }

    /// Se queda donde estaba antes de lo último. Falso si no estaba en ningún sitio.
    pub fn undo(&mut self, now: f64) -> bool {
        let Some(stay) = self.back.pop() else { return false };
        if self.seen.as_ref().is_some_and(|seen| seen.is(&stay.place)) {
            (self.place, self.coming) = (stay.place, None);
        } else {
            self.arrive(stay, self.form, now, false);
        }
        true
    }

    /// Deja de ocupar memoria. Al volver a leerla queda como estaba.
    pub fn sleep(&mut self, now: f64) {
        let stay = self.stay();
        self.arrive(stay, self.form, now, false);
        self.seen = None;
        self.fill(Contents::default(), Shown::default());
    }

    // ------------------------------------------------------------------- lo que se lee

    /// Se empieza a leer ahora, aunque se pidiera antes.
    pub fn wait(&mut self, now: f64) {
        if let Some(c) = &mut self.coming {
            c.since = now;
        }
    }

    /// Lo que se ve no es de donde se está: aún se está leyendo.
    pub fn is_stale(&self) -> bool {
        self.coming.is_some()
    }

    /// De dónde es lo que se ve.
    pub fn source(&self) -> &Place {
        self.seen.as_ref().unwrap_or(&self.place)
    }

    /// Ya no se enseña ni lo de antes.
    pub fn is_blank(&self, now: f64) -> bool {
        self.coming.as_ref().is_some_and(|c| self.seen.is_none() || now >= c.since + BLANK)
    }

    /// Tarda, y hay que decirlo.
    pub fn is_slow(&self, now: f64) -> bool {
        self.coming.as_ref().is_some_and(|c| now >= c.since + SLOW)
    }

    /// Cuándo cambia algo de lo anterior.
    pub fn due(&self, now: f64) -> Option<f64> {
        let since = self.coming.as_ref()?.since;
        let blank = self.seen.as_ref().map(|_| since + BLANK);
        [blank, Some(since + SLOW)].into_iter().flatten().find(|t| *t > now)
    }

    /// Ha llegado lo que se había pedido leer, sea la primera vez o porque ha cambiado algo.
    pub fn read(&mut self, got: Result<Contents, Trouble>, sight: &Sight, now: f64) -> Next {
        let is_new = self.coming.is_some() || self.trouble.is_some();
        let got = match got {
            Ok(got) => got,
            Err(why) => return self.fail(why),
        };
        self.trouble = None;
        if !is_new {
            let shown = arranged(&got.list, &got.parts, &self.form, &self.filter, sight);
            let new: HashMap<_, usize> = shown.all.iter().zip(0..).map(|(i, n)| (got.key(*i), n)).collect();
            let (list, parts) = (std::mem::take(&mut self.list), std::mem::take(&mut self.parts));
            let old = Contents { list, parts, ..Contents::default() };
            let to: Vec<_> = self.shown.all.iter().map(|i| new.get(&old.key(*i)).copied()).collect();
            (self.list, self.parts) = (got.list, got.parts);
            self.change(shown, &to, now);
        } else {
            let coming = self.coming.take();
            let stay = coming.map(|c| {
                self.form = c.form;
                self.filter.clone_from(&c.stay.filter);
                c.stay
            });
            let shown = arranged(&got.list, &got.parts, &self.form, &self.filter, sight);
            self.seen = Some(self.place.clone());
            self.fill(got, shown);
            if let Some(stay) = stay {
                self.pick_all(&stay.picked, stay.focus.as_deref());
                match (stay.by, self.pick.focus()) {
                    (Some(by), _) => self.roll.go(by, now, 0.0),
                    (None, Some(focus)) => self.reveal(focus, now, false),
                    (None, None) => {}
                }
            }
        }
        self.meet(now);
        Next::Nothing
    }

    fn fail(&mut self, why: Trouble) -> Next {
        // La que se veía ya no está, o en su sitio hay ahora un archivo.
        let is_gone = self.trouble.is_none() && matches!(why, Trouble::Missing | Trouble::File);
        let falls = self.coming.as_ref().map_or(is_gone, |c| c.falls);
        if let Some(up) = self.place.up().filter(|_| falls) {
            return Next::Fall(up);
        }
        if let (Trouble::File, Some(_), Some(path)) = (&why, &self.coming, self.place.path()) {
            return Next::File(path.into());
        }
        (self.coming, self.seen) = (None, None);
        self.trouble = Some(why);
        self.fill(Contents::default(), Shown::default());
        Next::Nothing
    }

    /// Enseña algo que no tiene que ver con lo que había.
    fn fill(&mut self, got: Contents, shown: Shown) {
        (self.list, self.parts) = (got.list, got.parts);
        self.pick = Pick::new(shown.all.len());
        self.shown = shown;
        self.roll = Roll::default();
        self.lay();
    }

    // ------------------------------------------------------------------- cómo se ve

    /// Dónde va cada cosa, con lo que haya y en el hueco que haya.
    fn lay(&mut self) {
        let firsts: Vec<usize> = self.shown.groups.iter().map(|g| g.from).collect();
        let (many, wide) = (self.shown.all.len(), self.room.0);
        self.spread = match (self.form.view, self.source()) {
            (_, Place::Home) => Spread::grid(many, wide, CARD, 2.0 * GAP, &firsts, HEAD),
            (View::Rows, _) => Spread::rows(many, (wide, ROW), &firsts, HEAD),
            (View::Icons(side), _) => Spread::grid(many, wide, cell(side), GAP, &firsts, HEAD),
        };
        self.roll.fit(self.spread.long() + END, self.room.1);
    }

    /// Lo primero que se ve, y lo que le falta por arriba. Ninguno si la lista está arriba del todo.
    fn top(&self) -> Option<(usize, f32)> {
        let by = self.roll.goal();
        let first = self.spread.between(by, self.room.1).start;
        (by > 0.0 && first < self.shown.all.len()).then(|| (first, by - self.spread.place(first).y))
    }

    /// Deja donde estaba lo primero que se veía, que ahora es otro.
    fn back_to(&mut self, top: Option<(usize, f32)>, now: f64) {
        if let Some((i, off)) = top {
            self.roll.go(self.spread.place(i).y + off, now, 0.0);
        }
    }

    /// Enseña otra cosa en la que `to` dice dónde está cada uno de los de ahora, si sigue.
    fn change(&mut self, shown: Shown, to: &[Option<usize>], now: f64) {
        let top = self.top().and_then(|(i, off)| Some((to[i..].iter().find_map(|to| *to)?, off)));
        self.pick = self.pick.follow(shown.all.len(), |i| to[i]);
        self.shown = shown;
        self.lay();
        self.back_to(top, now);
    }

    /// Lo que mide el hueco de la lista.
    pub fn fit(&mut self, room: (f32, f32), now: f64) {
        if room != self.room {
            let top = self.top();
            self.room = room;
            self.lay();
            self.back_to(top, now);
        }
    }

    pub fn look(&mut self, view: View, now: f64) {
        let top = self.top();
        self.form.view = view;
        self.lay();
        self.back_to(top, now);
    }

    /// Lo mismo con otras opciones: cada cosa se queda donde estaba.
    pub fn arrange(&mut self, sight: &Sight, now: f64) {
        let shown = arranged(&self.list, &self.parts, &self.form, &self.filter, sight);
        let mut new = vec![None; self.list.len()];
        shown.all.iter().enumerate().for_each(|(n, i)| new[*i as usize] = Some(n));
        let to: Vec<_> = self.shown.all.iter().map(|i| new[*i as usize]).collect();
        self.change(shown, &to, now);
    }

    /// Se ve lo elegido, si hay algo, o el principio.
    pub fn sort(&mut self, order: Order, sight: &Sight, now: f64) {
        self.form.order = order;
        self.arrange(sight, now);
        self.roll.go(0.0, now, 0.0);
        if let Some(focus) = self.pick.focus().filter(|i| self.pick.has(*i)) {
            self.reveal(focus, now, false);
        }
    }

    /// Lo que se busca en el sitio en el que se está, aunque aún no se vea.
    pub fn sought(&self) -> &str {
        self.coming.as_ref().map_or(&self.filter, |c| &c.stay.filter)
    }

    /// Enseña solo lo que lleve eso en el nombre, desde el principio. Sin nada, todo, por donde lo elegido.
    pub fn sift(&mut self, filter: &str, sight: &Sight, now: f64) {
        if let Some(c) = &mut self.coming {
            // Es para lo que está por llegar.
            (c.stay.filter, c.stay.by) = (filter.into(), Some(0.0));
            return;
        }
        self.filter = filter.into();
        self.sort(self.form.order, sight, now);
        if !filter.is_empty() {
            self.roll.go(0.0, now, 0.0);
        }
    }

    /// Mueve la lista lo justo para que se vea uno.
    pub fn reveal(&mut self, i: usize, now: f64, animated: bool) {
        let (top, bottom) = self.spread.whole(i);
        // Si no cabe con su título, sin él.
        let top = if bottom - top > self.room.1 - END { self.spread.place(i).y } else { top };
        self.roll.reveal(top, bottom, now, animated);
    }

    // ------------------------------------------------------------------- lo elegido

    /// Para elegir a mano: lo que se esperaba elegir ya no hace falta.
    pub fn choose(&mut self) -> &mut Pick {
        self.wants.clear();
        self.picks += 1;
        &mut self.pick
    }

    /// De lo próximo que se lea, elige los que haya de estos, y los enseña. Si no hay ninguno, todo sigue como esté.
    pub fn expect(&mut self, names: Vec<String>) {
        (self.wants, self.any) = (names, true);
    }

    /// Elige estos en cuanto estén todos, y los enseña.
    pub fn want(&mut self, names: Vec<String>, now: f64) {
        (self.wants, self.any) = (names, false);
        self.picks += 1;
        if self.coming.is_none() {
            self.meet(now);
        }
    }

    fn meet(&mut self, now: f64) {
        let names = std::mem::take(&mut self.wants);
        let found = self.find(&names);
        if !self.any && found.contains(&None) {
            self.wants = names;
            return;
        }
        let mut all: Vec<usize> = found.into_iter().flatten().collect();
        if self.any {
            // Vienen en cualquier orden.
            all.sort_unstable();
        }
        let Some(&first) = all.first() else { return };
        self.pick.none();
        self.pick.look(first);
        all.into_iter().for_each(|i| self.pick.add(i));
        self.reveal(first, now, false);
    }

    /// Dónde está cada uno. Windows no distingue las mayúsculas, pero puede haber dos que solo se
    /// distingan en eso.
    fn find(&self, names: &[String]) -> Vec<Option<usize>> {
        if names.is_empty() {
            return vec![];
        }
        // El primero de los que se llaman igual.
        let all = (0..self.shown.all.len()).rev();
        let own: HashMap<&str, usize> = all.clone().map(|i| (self.name(i), i)).collect();
        let mut like: Option<HashMap<String, usize>> = None;
        let mut find_like = |name: &String| {
            let like = like.get_or_insert_with(|| all.clone().map(|i| (route::key(self.name(i)), i)).collect());
            like.get(&route::key(name)).copied()
        };
        names.iter().map(|n| own.get(n.as_str()).copied().or_else(|| find_like(n))).collect()
    }

    /// Elige estos, si están, en una lista en la que aún no se ha elegido nada.
    fn pick_all(&mut self, names: &[String], focus: Option<&str>) {
        if let Some(focus) = focus.and_then(|f| self.find(&[f.into()])[0]) {
            self.pick.look(focus);
        }
        for i in self.find(names).into_iter().flatten() {
            self.pick.add(i);
        }
    }

    /// Cómo se llama de verdad. En el inicio, su ruta entera.
    pub fn name(&self, i: usize) -> &str {
        self.list.name(self.shown.all[i])
    }

    pub fn path(&self, i: usize) -> Option<String> {
        let name = self.list.name(*self.shown.all.get(i)?);
        Some(self.source().path().map_or_else(|| name.into(), |folder| route::join(folder, name)))
    }

    /// Las rutas de lo elegido.
    pub fn picked(&self) -> Vec<String> {
        self.pick.all().filter_map(|i| self.path(i)).collect()
    }
}

fn arranged(list: &Listing, parts: &[Group], form: &Form, filter: &str, sight: &Sight) -> Shown {
    if parts.is_empty() {
        list.shown(form.order, sight.show, filter, &sight.clock, sight.spanish)
    } else {
        list.parted(parts, filter)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::folder::tests::{ALL, UP, clock, file, folder, listing, named};
    use crate::folder::{By, Draft, HIDDEN, Raw};
    use crate::text::tests::Dice;

    pub fn sight() -> Sight<'static> {
        Sight { show: ALL, clock: clock(), spanish: true }
    }

    /// En 90 puntos de alto caben tres filas.
    const ROOM: (f32, f32) = (300.0, 90.0);

    fn at(path: &str) -> Place {
        Place::Folder(path.into())
    }

    fn contents(names: &str) -> Contents {
        let one = |n: &'static str| n.strip_suffix('/').map_or_else(|| file(n), folder);
        let names: &'static str = String::from(names).leak();
        listing(&names.split_whitespace().map(one).collect::<Vec<_>>()).into()
    }

    /// Una pestaña que enseña eso. Las carpetas acaban en «/».
    fn open(path: &str, names: &str) -> Tab {
        let mut t = Tab::new(1, at(path), Form::default(), 0.0);
        t.fit(ROOM, 0.0);
        assert_eq!(read(&mut t, names), Next::Nothing);
        t
    }

    fn read(t: &mut Tab, names: &str) -> Next {
        t.read(Ok(contents(names)), &sight(), 0.0)
    }

    fn go(t: &mut Tab, path: &str, names: &str) {
        assert!(t.go(at(path), Form::default(), 0.0));
        assert_eq!(read(t, names), Next::Nothing);
    }

    /// Por dónde va la lista. Aquí nada se desliza: ya está ahí.
    fn top(t: &Tab) -> f32 {
        assert_eq!(t.roll.at(0.0, 1.0), t.roll.goal().round());
        t.roll.goal()
    }

    /// Todos, con los elegidos entre corchetes y el borde con un asterisco.
    pub fn says(t: &Tab) -> String {
        let one = |i: usize| {
            let (name, edge) = (t.name(i), if t.pick.focus() == Some(i) { "*" } else { "" });
            if t.pick.has(i) { format!("[{name}{edge}]") } else { format!("{name}{edge}") }
        };
        (0..t.shown.all.len()).map(one).collect::<Vec<_>>().join(" ")
    }

    const TEN: &str = "a0 a1 a2 a3 a4 a5 a6 a7 a8 a9";

    #[test]
    fn va_y_vuelve_y_cada_sitio_sigue_como_estaba() {
        let mut t = open(r"C:\uno", TEN);
        assert_eq!((says(&t).as_str(), t.can(false), t.can(true)), (TEN, false, false));
        t.choose().go(5, false, false);
        t.choose().turn(7);
        t.roll.go(100.0, 0.0, 0.0);
        go(&mut t, r"C:\dos", "b0 b1");
        assert_eq!((says(&t).as_str(), top(&t), t.can(false), t.can(true)), ("b0 b1", 0.0, true, false));
        t.choose().go(1, false, false);

        let back = |t: &mut Tab, on, names| {
            assert!(t.back(on, |_| Form::default(), 0.0));
            assert_eq!(read(t, names), Next::Nothing);
        };
        back(&mut t, false, TEN);
        assert_eq!(says(&t), "a0 a1 a2 a3 a4 [a5] a6 [a7*] a8 a9");
        assert_eq!((&t.place, top(&t), t.can(false), t.can(true)), (&at(r"C:\uno"), 100.0, false, true));
        assert!(!t.back(false, |_| Form::default(), 0.0));
        back(&mut t, true, "b0 b1");
        assert_eq!((says(&t).as_str(), t.can(false), t.can(true)), ("b0 [b1*]", true, false));
        // Lo que ya no está no sale, y si se va a otro sitio no hay a dónde ir hacia delante.
        back(&mut t, false, "a0 a7");
        assert_eq!((says(&t).as_str(), top(&t)), ("a0 [a7*]", 0.0));
        go(&mut t, r"C:\tres", "");
        assert!(!t.can(true) && t.can(false));
        assert_eq!(t.past(false).collect::<Vec<_>>(), [&at(r"C:\uno")]);
        // Ir a donde ya se está no es ir a ningún sitio.
        assert!(!t.go(at(r"c:\TRES"), Form::default(), 0.0));
        assert_eq!((t.past(false).count(), t.is_stale()), (1, false));
    }

    #[test]
    fn al_volver_tambien_lo_que_se_buscaba() {
        let mut t = open(r"C:\uno", "pan queso vino");
        t.sift("n", &sight(), 0.0);
        assert_eq!(says(&t), "pan vino");
        t.choose().go(1, false, false);
        go(&mut t, r"C:\uno\pan", "miga");
        assert_eq!((says(&t).as_str(), t.filter.as_str()), ("miga", ""));
        assert!(t.back(false, |_| Form::default(), 0.0));
        read(&mut t, "pan queso vino");
        assert_eq!((says(&t).as_str(), t.filter.as_str()), ("pan [vino*]", "n"));
    }

    #[test]
    fn al_subir_queda_elegida_la_de_la_que_se_viene() {
        let mut t = open(r"C:\uno\dos\tres", "x");
        go(&mut t, r"C:\uno\dos", "dos/ dos2/ tres/ uno/");
        assert_eq!(says(&t), "dos dos2 [tres*] uno");
        go(&mut t, r"C:\", "a/ b/ c/ d/ e/ uno/ z");
        assert_eq!(says(&t), "a b c d e [uno*] z");
        // Y se ve.
        let row = t.spread.place(5);
        assert!(top(&t) > 0.0 && top(&t) <= row.y && row.bottom() <= top(&t) + ROOM.1);
        assert_eq!(t.roll.at(0.0, 1.0), top(&t), "sin deslizarse");
        assert_eq!(at(r"C:\uno").up(), Some(at(r"C:\")));
        assert_eq!((at(r"C:\").up(), Place::Home.up()), (Some(Place::Home), None));
        // En el inicio, la unidad.
        assert!(t.go(Place::Home, Form::default(), 0.0));
        t.read(Ok(home()), &sight(), 0.0);
        assert_eq!(says(&t), r"C:\z [C:\*] D:\ C:\z\a.txt");
    }

    /// Una carpeta anclada, dos unidades y un archivo de los últimos.
    fn home() -> Contents {
        let mut d = Draft::new("Carpeta de archivos");
        let disk = |name, given| Raw { given: Some(given), ..folder(name) };
        let all = [folder(r"C:\z"), disk(r"C:\", "Windows (C:)"), disk(r"D:\", "Datos (D:)"), file(r"C:\z\a.txt")];
        all.iter().for_each(|r| d.add(*r));
        let part = |title: &str, from| Group { title: title.into(), from };
        let parts = vec![part("Ancladas", 0), part("Unidades", 1), part("Recientes", 3)];
        Contents { list: d.as_is(named), parts, given: vec![] }
    }

    #[test]
    fn el_inicio() {
        let mut t = Tab::new(1, Place::Home, Form::default(), 0.0);
        t.fit((500.0, 400.0), 0.0);
        assert_eq!(t.read(Ok(home()), &sight(), 0.0), Next::Nothing);
        let titles = |t: &Tab| t.shown.groups.iter().map(|g| g.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&t), ["Ancladas", "Unidades", "Recientes"]);
        // Caben dos tarjetas a lo ancho.
        let (c, d) = (t.spread.place(1), t.spread.place(2));
        assert!(c.y == d.y && d.x > c.right() && c.h > ROW);
        assert_eq!(t.path(2).as_deref(), Some(r"D:\"));
        t.sift("datos", &sight(), 0.0);
        assert_eq!((says(&t).as_str(), titles(&t)), (r"D:\", vec!["Unidades".to_string()]));
        // La misma puede estar en dos grupos: al releer, cada una en el suyo.
        let twice = |pinned: bool| {
            let mut d = Draft::new("Carpeta de archivos");
            let part = |title: &str, from| Group { title: title.into(), from };
            let pin = usize::from(pinned);
            (0..1 + pin).for_each(|_| d.add(folder(r"D:\")));
            let mut parts = vec![part("Ancladas", 0), part("Unidades", pin)];
            parts.drain(..1 - pin);
            Ok(Contents { list: d.as_is(named), parts, given: vec![] })
        };
        t.sift("", &sight(), 0.0);
        t.read(twice(true), &sight(), 0.0);
        for i in 0..2 {
            t.choose().go(i, false, false);
            t.read(twice(true), &sight(), 0.0);
            assert_eq!(t.pick.all().collect::<Vec<_>>(), [i]);
        }
        t.read(twice(false), &sight(), 0.0);
        assert_eq!(says(&t), r"[D:\*]");
        t.read(Ok(home()), &sight(), 0.0);
        // Ordenarlo no es lo suyo.
        t.sort(Order { up: false, ..UP }, &sight(), 0.0);
        assert_eq!(says(&t), r"C:\z C:\ [D:\*] C:\z\a.txt");
    }

    #[test]
    fn al_releer_no_se_mueve_lo_que_se_mira() {
        let mut t = open(r"C:\uno", TEN);
        t.choose().go(4, false, false);
        t.roll.go(100.0, 0.0, 0.0);
        // Arriba está a3, a medias.
        assert_eq!(t.spread.place(3).y, 90.0);
        read(&mut t, &format!("a a00 {TEN}"));
        assert_eq!((says(&t).as_str(), top(&t)), ("a a0 a00 a1 a2 a3 [a4*] a5 a6 a7 a8 a9", 160.0));
        read(&mut t, TEN);
        assert_eq!(top(&t), 100.0);
        // Si el de arriba ya no está, el siguiente.
        read(&mut t, "a0 a1 a2 a4 a5 a6 a7 a8 a9");
        assert_eq!((says(&t).as_str(), top(&t)), ("a0 a1 a2 [a4*] a5 a6 a7 a8 a9", 100.0));
        // Al final no queda un hueco.
        t.roll.go(1000.0, 0.0, 0.0);
        read(&mut t, "a0 a1 a2 a4 a5");
        assert_eq!(top(&t), t.roll.most());
        // Arriba del todo, lo nuevo se ve.
        t.roll.go(0.0, 0.0, 0.0);
        read(&mut t, "A a0 a1 a2 a4 a5");
        assert_eq!(top(&t), 0.0);
        assert_eq!(says(&t), "A a0 a1 a2 [a4*] a5");
    }

    #[test]
    fn mientras_se_lee() {
        let mut t = Tab::new(1, at(r"C:\uno"), Form::default(), 5.0);
        t.fit(ROOM, 5.0);
        assert!(t.is_stale() && t.is_blank(5.0) && !t.is_slow(5.39) && t.is_slow(5.4), "no hay nada de antes");
        assert_eq!((t.due(5.0), t.due(5.4)), (Some(5.4), None));
        t.read(Ok(contents("a b")), &sight(), 6.0);
        assert!(!t.is_stale() && !t.is_blank(6.0) && !t.is_slow(9.0));
        assert_eq!(t.due(6.0), None);
        // Una que se abre detrás no empieza a leerse hasta que se enseña.
        let mut behind = Tab::new(2, at(r"C:\dos"), Form::default(), 5.0);
        behind.wait(9.0);
        assert!(behind.is_blank(9.0) && !behind.is_slow(9.39) && behind.is_slow(9.4));
        t.wait(9.0);
        assert!(!t.is_stale());
        // Al ir a otra, lo de antes se ve un momento.
        let icons = Form { view: View::Icons(96), ..Form::default() };
        assert!(t.go(at(r"C:\dos"), icons, 7.0));
        assert_eq!((says(&t).as_str(), t.form.view, &t.place), ("a b", View::Rows, &at(r"C:\dos")));
        assert_eq!((t.source(), t.path(0).as_deref()), (&at(r"C:\uno"), Some(r"C:\uno\a")));
        assert!(t.is_stale() && !t.is_blank(7.05) && t.is_blank(7.1) && !t.is_slow(7.3) && t.is_slow(7.4));
        assert_eq!([7.0, 7.2, 7.4].map(|now| t.due(now)), [Some(7.1), Some(7.4), None]);
        t.read(Ok(contents("c")), &sight(), 7.5);
        assert_eq!((says(&t).as_str(), t.form.view, t.is_stale()), ("c", View::Icons(96), false));
        // Releer la misma no la quita de la vista.
        t.read(Ok(contents("c d")), &sight(), 8.0);
        assert!(!t.is_stale());
        // Si se va a otra sin haber visto la de en medio, también se vuelve a ella.
        t.go(at(r"C:\tres"), Form::default(), 9.0);
        t.go(at(r"C:\cuatro"), Form::default(), 9.0);
        assert_eq!(t.past(false).collect::<Vec<_>>(), [&at(r"C:\tres"), &at(r"C:\dos"), &at(r"C:\uno")]);
    }

    #[test]
    fn lo_que_no_se_puede_ver() {
        let mut t = open(r"C:\uno", "a b");
        t.go(at(r"C:\dos"), Form::default(), 0.0);
        assert_eq!(t.read(Err(Trouble::Denied), &sight(), 0.0), Next::Nothing);
        assert_eq!((says(&t).as_str(), &t.trouble, t.is_stale()), ("", &Some(Trouble::Denied), false));
        // No se va de ahí por volver a mirar, ni aunque ya no esté.
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Nothing);
        assert_eq!((&t.trouble, &t.place), (&Some(Trouble::Missing), &at(r"C:\dos")));
        read(&mut t, "x");
        assert_eq!((says(&t).as_str(), &t.trouble), ("x", &None));
        t.go(at(r"C:\mal"), Form::default(), 0.0);
        t.read(Err(Trouble::Other("raro".into())), &sight(), 0.0);
        assert!(t.back(false, |_| Form::default(), 0.0));
        assert_eq!((&t.trouble, t.is_stale()), (&None, true));
        // Si desde ahí se va a un archivo, al quedarse hay que volver a decir por qué no se ve.
        let mut t = Tab::new(1, at(r"C:\mal"), Form::default(), 0.0);
        t.read(Err(Trouble::Denied), &sight(), 0.0);
        t.go(at(r"C:\a.txt"), Form::default(), 0.0);
        t.read(Err(Trouble::File), &sight(), 0.0);
        assert!(t.undo(0.0) && t.is_stale());
        t.read(Err(Trouble::Denied), &sight(), 0.0);
        assert_eq!((&t.trouble, &t.place), (&Some(Trouble::Denied), &at(r"C:\mal")));
    }

    #[test]
    fn si_la_borran_se_sigue_en_la_de_encima() {
        let mut t = open(r"C:\uno\dos\tres", "a b");
        go(&mut t, r"C:\otra", "x");
        assert!(t.back(false, |_| Form::default(), 0.0));
        read(&mut t, "a b");
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Fall(at(r"C:\uno\dos")));
        t.fall(at(r"C:\uno\dos"), Form::default(), 0.0);
        assert_eq!((&t.place, t.is_stale()), (&at(r"C:\uno\dos"), true));
        // Tampoco está, ni se puede ver la siguiente.
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Fall(at(r"C:\uno")));
        t.fall(at(r"C:\uno"), Form::default(), 0.0);
        assert_eq!(t.read(Err(Trouble::Denied), &sight(), 0.0), Next::Fall(at(r"C:\")));
        t.fall(at(r"C:\"), Form::default(), 0.0);
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Fall(Place::Home));
        t.fall(Place::Home, Form::default(), 0.0);
        assert_eq!(t.read(Ok(home()), &sight(), 0.0), Next::Nothing);
        // La que ya no está no es un sitio al que volver, y lo de hacia delante sigue.
        assert_eq!((t.can(false), t.past(true).collect::<Vec<_>>()), (false, vec![&at(r"C:\otra")]));
        // Que la red no conteste, o que ya no dejen, no es que no esté.
        for why in [Trouble::Away, Trouble::Denied] {
            let mut t = open(r"C:\uno", "a b");
            assert_eq!(t.read(Err(why.clone()), &sight(), 0.0), Next::Nothing);
            assert_eq!((says(&t).as_str(), &t.trouble), ("", &Some(why)));
        }
        // Que en su sitio haya ahora un archivo sí lo es.
        let mut t = open(r"C:\uno\dos", "a");
        assert_eq!(t.read(Err(Trouble::File), &sight(), 0.0), Next::Fall(at(r"C:\uno")));
    }

    #[test]
    fn volver_a_lo_que_ya_no_esta() {
        let why = |t: &Tab| (t.place.clone(), t.trouble.clone());
        let gone = (at(r"C:\uno"), Some(Trouble::Missing));
        // Una que se borró mientras se estaba en otra: se dice, y no se va a ningún sitio.
        let mut t = open(r"C:\uno", "a");
        go(&mut t, r"C:\dos", "b");
        assert!(t.back(false, |_| Form::default(), 0.0));
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Nothing);
        assert_eq!(why(&t), gone);
        // Lo mismo con la de una pestaña cerrada.
        let mut t = open(r"C:\uno", "a");
        t.sleep(0.0);
        assert!(t.is_blank(0.0));
        assert_eq!(t.read(Err(Trouble::Missing), &sight(), 0.0), Next::Nothing);
        assert_eq!(why(&t), gone);
        // Al subir, si la de la que se viene ya no está, se ve desde el principio.
        let mut t = open(r"C:\uno\dos", TEN);
        t.roll.go(100.0, 0.0, 0.0);
        go(&mut t, r"C:\uno", TEN);
        assert_eq!((says(&t).as_str(), top(&t)), (TEN, 0.0));
    }

    #[test]
    fn un_sitio_nuevo_se_ve_desde_el_principio() {
        let mut t = open(r"C:\uno\dos", TEN);
        assert_eq!(top(&t), 0.0);
        t.roll.go(100.0, 0.0, 0.0);
        go(&mut t, r"C:\otra", TEN);
        assert_eq!(top(&t), 0.0);
        // Aunque sea porque la de antes ya no está, o porque se busca antes de que llegue.
        t.roll.go(100.0, 0.0, 0.0);
        t.fall(at(r"C:\"), Form::default(), 0.0);
        read(&mut t, TEN);
        assert_eq!(top(&t), 0.0);
        t.roll.go(100.0, 0.0, 0.0);
        go(&mut t, r"C:\uno", "a");
        assert!(t.back(false, |_| Form::default(), 0.0));
        t.sift("a", &sight(), 0.0);
        read(&mut t, TEN);
        assert_eq!((says(&t).as_str(), top(&t)), (TEN, 0.0));
    }

    /// El primero de un grupo se ve con su título, si caben los dos.
    #[test]
    fn se_ve_con_su_titulo() {
        let mut t = open(r"C:\uno", TEN);
        t.fit((ROOM.0, HEAD + ROW + END), 0.0);
        t.sort(Order { group: Some(By::Name), ..UP }, &sight(), 0.0);
        let mut to = |room: f32| {
            t.fit((ROOM.0, room), 0.0);
            t.reveal(9, 0.0, false);
            t.reveal(0, 0.0, false);
            top(&t)
        };
        assert_eq!(to(HEAD + ROW + END), 0.0);
        let less = to(HEAD + ROW + END - 1.0);
        assert!(less > 0.0 && less <= HEAD, "{less}");
    }

    #[test]
    fn se_recuerdan_cien_sitios() {
        let mut t = open(r"C:\0", "a");
        (1..=105).for_each(|i| go(&mut t, &format!(r"C:\{i}"), "a"));
        assert_eq!((t.past(false).count(), t.past(false).last()), (100, Some(&at(r"C:\5"))));
    }

    #[test]
    fn un_archivo_donde_iba_una_carpeta() {
        let mut t = open(r"C:\uno", "a.txt b");
        t.choose().go(1, false, false);
        t.go(at(r"C:\uno\a.txt"), Form::default(), 0.0);
        assert_eq!(t.read(Err(Trouble::File), &sight(), 0.0), Next::File(r"C:\uno\a.txt".into()));
        // Se sigue donde se estaba, sin nada que volver a leer.
        assert!(t.undo(0.0));
        assert_eq!(
            (says(&t).as_str(), &t.place, t.is_stale(), t.can(false)),
            ("a.txt [b*]", &at(r"C:\uno"), false, false)
        );
        // Si no se había llegado a ver, aún hay que leerla.
        t.go(at(r"C:\dos"), Form::default(), 0.0);
        t.go(at(r"C:\dos\a.txt"), Form::default(), 0.0);
        t.read(Err(Trouble::File), &sight(), 0.0);
        assert!(t.undo(0.0));
        assert_eq!((&t.place, t.is_stale(), t.past(false).count()), (&at(r"C:\dos"), true, 1));
        // En una pestaña nueva no hay dónde.
        let mut t = Tab::new(1, at(r"C:\uno\a.txt"), Form::default(), 0.0);
        assert_eq!(t.read(Err(Trouble::File), &sight(), 0.0), Next::File(r"C:\uno\a.txt".into()));
        assert!(!t.undo(0.0));
    }

    #[test]
    fn ordenar_y_buscar() {
        let mut t = open(r"C:\uno", TEN);
        t.choose().go(2, false, false);
        t.roll.go(60.0, 0.0, 0.0);
        t.sort(Order { up: false, ..UP }, &sight(), 0.0);
        assert_eq!(says(&t), "a9 a8 a7 a6 a5 a4 a3 [a2*] a1 a0");
        // Lo elegido se sigue viendo.
        let row = t.spread.place(7);
        assert!(top(&t) <= row.y && row.bottom() <= top(&t) + ROOM.1, "{}", top(&t));
        assert!(!t.form.order.up);
        // Si no hay nada elegido, se empieza por arriba.
        t.choose().none();
        t.sort(UP, &sight(), 0.0);
        assert_eq!((says(&t).as_str(), top(&t)), ("a0 a1 a2* a3 a4 a5 a6 a7 a8 a9", 0.0));

        t.choose().go(8, false, false);
        t.choose().turn(3);
        t.roll.go(200.0, 0.0, 0.0);
        t.sift("8", &sight(), 0.0);
        assert_eq!((says(&t).as_str(), top(&t), t.filter.as_str()), ("[a8*]", 0.0, "8"));
        // Lo que se busca se ve desde el principio, esté donde esté lo elegido.
        t.sift("a", &sight(), 0.0);
        assert_eq!((says(&t).as_str(), top(&t)), ("a0 a1 a2 a3 a4 a5 a6 a7 [a8*] a9", 0.0));
        // Al quitarlo se vuelve a donde está lo elegido.
        t.sift("", &sight(), 0.0);
        assert_eq!(says(&t), "a0 a1 a2 a3 a4 a5 a6 a7 [a8*] a9");
        let row = t.spread.place(8);
        assert!(top(&t) <= row.y && row.bottom() <= top(&t) + ROOM.1, "{}", top(&t));
        // Con otras opciones, cada cosa en su sitio.
        let bits = |name, bits| Raw { bits, ..file(name) };
        let all = [bits("a", 0), bits("b", HIDDEN), bits("c", 0), bits("d", 0), bits("e", 0), bits("f", 0)];
        let mut t = Tab::new(1, at(r"C:\"), Form::default(), 0.0);
        t.fit(ROOM, 0.0);
        t.read(Ok(listing(&all).into()), &sight(), 0.0);
        t.choose().go(3, false, false);
        t.roll.go(70.0, 0.0, 0.0);
        let less = Sight { show: Show { hidden: false, ..ALL }, ..sight() };
        t.arrange(&less, 0.0);
        assert_eq!((says(&t).as_str(), top(&t)), ("a c [d*] e f", 40.0));
        t.arrange(&sight(), 0.0);
        assert_eq!((says(&t).as_str(), top(&t)), ("a b c [d*] e f", 70.0));
    }

    #[test]
    fn filas_iconos_y_el_ancho() {
        let mut t = open(r"C:\uno", TEN);
        assert_eq!((t.spread.place(1).h, t.spread.place(1).w), (ROW, ROOM.0));
        t.roll.go(120.0, 0.0, 0.0);
        // El primero que se veía, a4, sigue siéndolo.
        t.look(View::Icons(48), 0.0);
        assert_eq!(t.form.view, View::Icons(48));
        let many = (0..10).filter(|i| t.spread.place(*i).y == t.spread.place(0).y).count();
        assert_eq!((many, t.spread.at(t.spread.place(4).x + 1.0, top(&t) + 5.0)), (3, Some(4)));
        // Más ancho caben más en cada fila.
        t.fit((600.0, 90.0), 0.0);
        let many = (0..10).filter(|i| t.spread.place(*i).y == t.spread.place(0).y).count();
        assert!(many == 6 && t.spread.place(4).y == 0.0 + t.spread.place(0).y && top(&t) < 5.0, "{many}");
        // Los grandes ocupan más.
        let small = t.spread.place(0);
        t.look(View::Icons(256), 0.0);
        let big = t.spread.place(0);
        assert!(small.w >= 48.0 && small.h >= 48.0 + 34.0 && big.w >= 256.0 && big.h >= 256.0 + 34.0);
        // Con grupos hay títulos.
        t.look(View::Rows, 0.0);
        t.sort(Order { group: Some(By::Name), ..UP }, &sight(), 0.0);
        assert_eq!((t.spread.heads().count(), t.spread.place(0).y), (1, HEAD));
        // Debajo de todo queda dónde pulsar.
        assert!(t.roll.most() > t.spread.long() - 90.0);
    }

    #[test]
    fn lo_nuevo_queda_elegido_cuando_esta() {
        let mut t = open(r"C:\uno", TEN);
        t.choose().go(1, false, false);
        t.want(vec!["a8".into()], 0.0);
        assert_eq!(says(&t), "a0 a1 a2 a3 a4 a5 a6 a7 [a8*] a9", "ya estaba");
        let row = t.spread.place(8);
        assert!(row.bottom() <= top(&t) + ROOM.1);
        t.want(vec!["n1".into(), "n2".into()], 0.0);
        read(&mut t, &format!("{TEN} n1"));
        assert_eq!(says(&t), "a0 a1 a2 a3 a4 a5 a6 a7 [a8*] a9 n1", "falta uno");
        read(&mut t, &format!("{TEN} n1 n2"));
        assert_eq!(says(&t), "a0 a1 a2 a3 a4 a5 a6 a7 a8 a9 [n1*] [n2]");
        // Una vez elegidos, no se vuelve a hacer.
        t.choose().go(0, false, false);
        read(&mut t, &format!("{TEN} n1 n2 n3"));
        assert_eq!(says(&t), "[a0*] a1 a2 a3 a4 a5 a6 a7 a8 a9 n1 n2 n3");
        // Si entretanto se elige otra cosa, se deja estar.
        t.want(vec!["n4".into()], 0.0);
        t.choose().go(2, false, false);
        read(&mut t, &format!("{TEN} n4"));
        assert_eq!(says(&t), "a0 a1 [a2*] a3 a4 a5 a6 a7 a8 a9 n4");
        // Y vale para una que aún no se ha abierto. Las mayúsculas no importan.
        let mut t = Tab::new(1, at(r"C:\dos"), Form::default(), 0.0);
        t.fit(ROOM, 0.0);
        t.want(vec!["B.TXT".into()], 0.0);
        read(&mut t, "a b.txt c");
        assert_eq!(says(&t), "a [b.txt*] c");
        // Si se va a otra, tampoco.
        t.want(vec!["x".into()], 0.0);
        go(&mut t, r"C:\tres", "x y");
        assert_eq!(says(&t), "x y");
    }

    /// Lo que deja un encargo: basta con lo que haya de ello en lo próximo que se lea.
    #[test]
    fn lo_que_llega_queda_elegido() {
        let mut t = open(r"C:\uno", "a b c");
        t.choose().go(0, false, false);
        t.expect(vec!["z".into(), "no".into(), "X".into()]);
        assert_eq!(says(&t), "[a*] b c");
        read(&mut t, "a b c w0 w1 w2 w3 x z");
        assert_eq!(says(&t), "a b c w0 w1 w2 w3 [x*] [z]");
        // Se ve el primero.
        let row = t.spread.place(7);
        assert!(top(&t) > 0.0 && row.y >= top(&t) && row.bottom() <= top(&t) + ROOM.1);
        // Si entonces no hay ninguno, todo sigue como estaba y ya no se espera.
        t.expect(vec!["n".into()]);
        read(&mut t, "a b x z");
        assert_eq!(says(&t), "a b [x*] [z]");
        read(&mut t, "a b n x z");
        assert_eq!(says(&t), "a b n [x*] [z]");
        // Quita lo que se esperaba de antes, y si se elige otra cosa se deja estar.
        t.want(vec!["m".into()], 0.0);
        t.expect(vec![]);
        read(&mut t, "a b m x z");
        assert_eq!(says(&t), "a b m [x*] [z]");
        t.expect(vec!["n".into()]);
        t.choose().go(1, false, false);
        read(&mut t, "a b n x z");
        assert_eq!(says(&t), "a [b*] n x z");
        // Y lo que se quiere elegir después se espera hasta que esté.
        t.expect(vec!["m".into()]);
        t.want(vec!["o".into(), "p".into()], 0.0);
        read(&mut t, "a b m o");
        assert_eq!(says(&t), "a [b*] m o");
        read(&mut t, "a b m o p");
        assert_eq!(says(&t), "a b m [o*] [p]");
    }

    /// Lo que acaba más tarde no toca lo elegido si entretanto se ha elegido otra cosa.
    #[test]
    fn se_sabe_si_se_ha_elegido_algo() {
        let mut t = open(r"C:\uno", "a b c");
        let was = t.picks;
        read(&mut t, "a b c d");
        t.expect(vec!["b".into()]);
        read(&mut t, "a b c");
        t.sort(Order { up: false, ..UP }, &sight(), 0.0);
        assert_eq!((says(&t).as_str(), t.picks), ("c [b*] a", was));
        t.choose();
        assert_ne!(t.picks, was);
        let was = t.picks;
        t.want(vec!["a".into()], 0.0);
        assert_ne!(t.picks, was);
    }

    /// Muchos de una vez, sin que se vea ninguno.
    #[test]
    fn se_espera_a_muchos() {
        let names = |from: usize| (0..20_000).map(|i| format!("a{}", from + i)).collect::<Vec<_>>();
        let mut t = open(r"C:\uno", &names(0).join(" "));
        let start = std::time::Instant::now();
        t.expect(names(20_000));
        t.meet(0.0);
        assert!(start.elapsed().as_secs_f32() < 1.0, "{:?}", start.elapsed());
        assert_eq!(t.pick.many(), 0);
    }

    #[test]
    fn rutas_y_cuentas() {
        let mut t = open(r"C:\uno", "dir/ a.txt");
        assert_eq!(
            (t.path(0).as_deref(), t.path(1).as_deref(), t.path(2)),
            (Some(r"C:\uno\dir"), Some(r"C:\uno\a.txt"), None)
        );
        assert_eq!(t.picked(), Vec::<String>::new());
        t.choose().every();
        assert_eq!(t.picked(), [r"C:\uno\dir", r"C:\uno\a.txt"]);
        go(&mut t, r"C:\", "x");
        assert_eq!(t.path(0).as_deref(), Some(r"C:\x"));
    }

    #[test]
    fn una_cerrada_no_ocupa_y_vuelve_como_estaba() {
        let mut t = open(r"C:\uno", TEN);
        t.choose().go(6, false, false);
        t.roll.go(100.0, 0.0, 0.0);
        t.sleep(0.0);
        assert_eq!((t.list.len(), t.shown.all.len(), t.is_stale()), (0, 0, true));
        read(&mut t, TEN);
        assert_eq!((says(&t).as_str(), top(&t)), ("a0 a1 a2 a3 a4 a5 [a6*] a7 a8 a9", 100.0));
    }

    /// Mil paseos al azar: volver y seguir hacen lo que haría una lista de sitios con un dedo puesto.
    #[test]
    fn al_azar() {
        for seed in 0..1000 {
            let mut d = Dice::new(seed);
            let names = |n: u64| (0..n % 17).map(|i| format!("a{i}")).collect::<Vec<_>>().join(" ");
            let mut t = open(r"C:\0", &names(seed));
            let (mut all, mut here) = (vec![at(r"C:\0")], 0usize);
            for _ in 0..30 {
                match d.below(10) {
                    0..=2 => {
                        let to = at(&format!(r"C:\{}", d.below(4)));
                        assert_eq!(t.go(to.clone(), Form::default(), 0.0), to != all[here]);
                        if to != all[here] {
                            all.truncate(here + 1);
                            all.push(to);
                            here += 1;
                        }
                    }
                    n @ 3..=5 => {
                        let on = n == 5;
                        let can = if on { here + 1 < all.len() } else { here > 0 };
                        assert_eq!((t.can(on), t.back(on, |_| Form::default(), 0.0)), (can, can));
                        here = if !can {
                            here
                        } else if on {
                            here + 1
                        } else {
                            here - 1
                        };
                    }
                    6 => t.look([View::Rows, View::Icons(48), View::Icons(128)][d.below(3)], 0.0),
                    7 => t.fit((100.0 + d.below(900) as f32, 30.0 + d.below(400) as f32), 0.0),
                    8 => t.sift(["", "1", "a", "zz"][d.below(4)], &sight(), 0.0),
                    _ => {
                        let up = d.below(2) == 0;
                        t.sort(Order { up, group: (d.below(2) == 0).then_some(By::Name), ..UP }, &sight(), 0.0);
                    }
                }
                if d.below(3) > 0 {
                    assert_eq!(read(&mut t, &names(d.below(40) as u64)), Next::Nothing);
                }
                let len = t.shown.all.len();
                if len > 0 {
                    let i = d.below(len);
                    if d.below(2) == 0 {
                        t.choose().turn(i)
                    } else {
                        t.choose().go(i, false, false)
                    }
                    t.reveal(i, 0.0, false);
                    let row = t.spread.place(i);
                    let (top, high) = (top(&t), t.room.1);
                    assert!(
                        row.y >= top - 0.01 && (row.bottom() <= top + high + 0.01 || row.h > high - 20.0),
                        "{seed}"
                    );
                }
                assert_eq!(t.place, all[here], "{seed}");
                assert_eq!((t.can(false), t.can(true)), (here > 0, here + 1 < all.len()), "{seed}");
                assert!(t.pick.all().all(|i| i < len) && t.pick.focus().is_none_or(|i| i < len), "{seed}");
                assert!((0.0..=t.roll.most()).contains(&top(&t)), "{seed}");
                assert_eq!(t.spread.long() == 0.0, len == 0, "{seed}");
            }
        }
    }
}
