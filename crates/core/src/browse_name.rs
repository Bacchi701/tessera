//! El explorador de archivos: cambiar el nombre de lo elegido. Mientras Windows lo hace y se vuelve a leer la carpeta,
//! cada uno se ve ya con el nuevo, y lo que se pida de él va con ese.

use crate::browse::{Browse, Focus, Kit, blank, is_whole, said};
use crate::browse_menu::Field;
use crate::browse_work::No;
use crate::deeds::{Job, Outcome, Trail, ends, nearest};
use crate::folder::Listing;
use crate::pad::Pad;
use crate::renames::{self, One, Typed};
use crate::route::{self, Wrong};
use crate::tab::{Renamed, is_deep};
use crate::text::Text;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Los nombres que se están cambiando. Se escribe en uno, y los demás cambian con él.
pub(crate) struct Naming {
    pub pad: Pad,
    /// El nombre con el que se ha empezado, que puede que Windows no le haya llegado a poner, y su extensión, si no se
    /// enseña.
    base: String,
    tail: String,
    /// Todos, por el orden en que se ven, y cuál es ese.
    all: Vec<Named>,
    own: usize,
    /// El puesto de cada uno, por el nombre que lleva en la lista.
    places: HashMap<String, usize>,
    /// Los nombres que ya son de otros. Si solo se cambia uno, no se miran hasta el final.
    taken: HashSet<String>,
    /// Cuántos cambian con lo que se ha escrito.
    pub changed: usize,
    /// Se están mirando los demás, y el que se escribe puede no verse.
    pub is_away: bool,
}

/// Lo que le pasa a uno de los que se cambian a la vez, si no es que cambia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    Stays,
    /// No se puede llamar así.
    Bad,
}

/// Uno de ellos.
struct Named {
    /// El que lleva en la lista, y el que tiene ahora. De uno de las carpetas de dentro, por dónde se va hasta él.
    name: String,
    old: String,
    is_folder: bool,
    /// Cómo se llamaría, sin decir dónde está.
    new: String,
}

impl Named {
    fn one(&self) -> One<'_> {
        let name = route::last(&self.old);
        One { name, folder: &self.old[..self.old.len() - name.len()], is_folder: self.is_folder }
    }

    fn changes(&self) -> bool {
        self.new != route::last(&self.old)
    }

    fn to(&self) -> String {
        route::beside(&self.old, &self.new)
    }
}

impl Naming {
    /// El que lleva en la lista el que se escribe.
    pub fn name(&self) -> &str {
        &self.all[self.own].name
    }

    /// Cómo se llamaría ese de la lista, si es uno de ellos.
    pub fn next(&self, name: &str) -> Option<&str> {
        self.places.get(name).map(|i| self.all[*i].new.as_str())
    }

    pub fn many(&self) -> usize {
        self.all.len()
    }

    /// Qué hay que decir de ese de la lista.
    pub fn fate(&self, name: &str) -> Option<Fate> {
        let one = self.places.get(name).filter(|_| self.many() > 1 && self.changed > 0).map(|i| &self.all[*i])?;
        match one.changes() {
            false => Some(Fate::Stays),
            true => route::wrong(&one.new).map(|_| Fate::Bad),
        }
    }

    /// Todavía no se ha cambiado nada de lo escrito.
    pub fn is_same(&self) -> bool {
        self.pad.writer.changes().is_empty()
    }

    /// Cómo queda el que se escribe, si no es lo que se ha escrito.
    pub fn other(&self) -> Option<&str> {
        let one = &self.all[self.own];
        let new = one.new.strip_suffix(self.tail.as_str()).unwrap_or(&one.new);
        (one.changes() && new != route::tidy(&said(&self.pad))).then_some(new)
    }

    /// Todos, y delante el que se escribe.
    fn led(&self) -> impl Iterator<Item = &Named> {
        let others = self.all.iter().enumerate().filter(|(i, _)| *i != self.own);
        std::iter::once(&self.all[self.own]).chain(others.map(|(_, one)| one))
    }

    /// Cómo se llamarían con lo que se ha escrito.
    pub fn spread(&mut self) {
        let own = said(&self.pad);
        if let [one] = &mut self.all[..] {
            let (name, old) = (route::tidy(&own), route::last(&one.old));
            // Si no queda nada, o no se ha tocado, como estaba.
            let is_same = name.is_empty() || format!("{own}{}", self.tail) == old;
            one.new = if is_same { old.into() } else { format!("{name}{}", self.tail) };
            return;
        }
        let (new, changes) = (format!("{own}{}", self.tail), self.pad.writer.changes());
        let is_taken = |folder: &str, name: &str| self.taken.contains(&route::key(&format!("{folder}{name}")));
        let mut all: Vec<_> = self.all.iter().map(Named::one).collect();
        all[self.own].name = &self.base;
        let names = renames::names(&all, &Typed { own: self.own, new: &new, changes: &changes }, is_taken);
        self.all.iter_mut().zip(names).for_each(|(one, new)| one.new = new);
        self.changed = self.all.iter().filter(|one| one.changes()).count();
    }
}

impl Browse {
    /// Ese de la lista se sigue llamando así.
    pub(crate) fn is_as_read(&self, name: &str) -> bool {
        !self.tab().renamed.contains_key(name)
    }

    /// El nombre que se le acaba de poner a uno, mientras no se vuelva a leer.
    pub(crate) fn new_name(&self, i: usize) -> Option<&str> {
        let t = self.tab();
        t.renamed.get(t.list.name(*t.shown.all.get(i)?)).map(|r| r.new.as_str())
    }

    /// Empieza a cambiar el nombre de lo elegido. Se escribe en el que tiene el borde.
    pub(crate) fn rename(&mut self, kit: &Kit) {
        // Los raros se pueden cambiar, salvo si no se han podido leer enteros.
        let can = |i: &usize| is_whole(self.tab().name(*i)) || !self.is_odd(*i);
        let (all, bad): (Vec<usize>, Vec<_>) = self.tab().pick.all().partition(can);
        if let Some(i) = bad.first() {
            self.refuses(*i, kit.now);
        }
        let edge = self.tab().pick.focus();
        let own = all.iter().position(|i| Some(*i) == edge).unwrap_or(0);
        let Some(&i) = all.get(own) else { return };
        self.choose();
        let (t, show) = (self.tab(), self.show());
        let named = |i: usize| {
            let (name, is_folder) = (t.name(i), t.list.is_folder(t.shown.all[i]));
            let old = self.new_name(i).unwrap_or(name);
            Named { name: name.into(), old: old.into(), is_folder, new: route::last(old).into() }
        };
        let all: Vec<_> = all.into_iter().map(named).collect();
        let base = all[own].new.clone();
        // Si no se le ve la extensión, se queda la que tiene.
        let long = if t.list.hides(t.shown.all[i], show) { route::stem(&base) } else { base.len() };
        let (text, tail) = base.split_at(long);
        let picked = if all[own].is_folder { text.len() } else { route::stem(text) };
        let (mut pad, tail) = (blank(), tail.into());
        pad.load(Text::new(text.into()));
        pad.pick(0..picked, kit.field);
        let (places, taken) = (HashMap::new(), HashSet::new());
        self.name(Naming { pad, base, tail, all, own, places, taken, changed: 0, is_away: false });
        self.focus = Focus::Field(Field::Name);
        self.tab_mut().reveal(i, kit.now, false);
    }

    /// Mira cuáles son y qué nombres tienen ya los demás.
    fn name(&mut self, mut n: Naming) {
        let t = self.tab();
        n.places = n.all.iter().zip(0..).map(|(one, i)| (one.name.clone(), i)).collect();
        if n.all.len() > 1 {
            let others = (0..t.list.len() as u32).map(|i| t.list.name(i)).filter(|name| !n.places.contains_key(*name));
            let now = |name| t.renamed.get(name).map_or(name, |r| r.new.as_str());
            n.taken = others.map(|name| route::key(now(name))).collect();
        }
        self.naming = Some(n);
    }

    /// Si se están cambiando varios, se pueden mirar los demás sin dejar de escribir.
    pub(crate) fn look_away(&mut self) -> bool {
        let several = self.naming.as_mut().filter(|n| n.many() > 1);
        several.map(|n| n.is_away = true).is_some()
    }

    /// Da por buenos los nombres. Si alguno no vale se dice por qué y, con `stays`, se sigue escribiendo. Devuelve si se
    /// ha acabado.
    pub(crate) fn settle(&mut self, stays: bool, kit: &Kit) -> bool {
        let Some(n) = self.naming.take() else { return true };
        self.focus = Focus::List;
        let new = || n.all.iter().filter(|one| one.changes());
        if let Some(why) = new().find_map(|one| self.no_name(one, n.all.len() == 1)) {
            self.tell(why, None, kit.now);
            if stays {
                (self.naming, self.focus) = (Some(n), Focus::Field(Field::Name));
            }
            return !stays;
        }
        let Some(folder) = self.tab().place.path().map(String::from).filter(|_| new().next().is_some()) else {
            return true;
        };
        let whole = |path: &str| route::join(&folder, path);
        let pairs = n.all.iter().map(|one| (one.old.clone(), one.to())).collect();
        let steps = renames::steps(pairs, |path| n.taken.contains(&route::key(path)));
        let steps = steps.into_iter().map(|(from, to)| (whole(&from), whole(&to))).collect();
        self.tab_mut().follow_names(n.led().map(Named::to).collect());
        let id = self.start(Job::Put(steps), kit.now);
        if let Some(w) = self.works.last_mut().filter(|w| Some(w.id) == id) {
            w.names = n.led().map(|one| whole(&one.old)).collect();
        }
        for one in new() {
            let r = Renamed { new: one.to(), from: whole(&one.old), id, is_done: false };
            self.tab_mut().renamed.insert(one.name.clone(), r);
        }
        true
    }

    /// Por qué uno no se puede llamar así. Si se cambian varios, ya se sabe que no es el de otro.
    fn no_name(&self, one: &Named, is_alone: bool) -> Option<String> {
        let new = &one.new;
        match (route::wrong(new), self.here.spanish) {
            (Some(Wrong::Taken), true) => Some(format!("Windows se reserva el nombre «{new}»")),
            (Some(Wrong::Taken), false) => Some(format!("Windows keeps the name “{new}” for itself")),
            (Some(_), _) => Some(self.why_not(No::Long, new)),
            (None, _) => (is_alone && self.is_taken(&one.to(), &one.name)).then(|| self.why_not(No::There, new)),
        }
    }

    /// Si ya hay otro con ese nombre. `own` es el que lleva en la lista el que se quiere llamar así.
    pub(crate) fn is_taken(&self, new: &str, own: &str) -> bool {
        let t = self.tab();
        let mut changed = t.renamed.iter().filter(|(name, _)| *name != own);
        let is_there = t.list.find(new).map(|n| t.list.name(n)).is_some_and(|n| n != own && self.is_as_read(n));
        is_there || changed.any(|(_, r)| route::is_same(&r.new, new))
    }

    /// Lo da por bueno y pasa a cambiar el del siguiente, o el del anterior. Si son varios, se acaba.
    pub(crate) fn next_name(&mut self, on: bool, kit: &Kit) {
        let at = self.naming.as_ref().filter(|n| n.all.len() == 1).and_then(|n| self.find(n.name()));
        if !self.settle(true, kit) {
            return;
        }
        let len = self.tab().shown.all.len();
        let to = at.and_then(|at| if on { at.checked_add(1) } else { at.checked_sub(1) }).filter(|i| *i < len);
        if let Some(to) = to {
            self.choose().go(to, false, false);
            self.rename(kit);
        }
    }

    /// Se ha vuelto a leer la carpeta de una pestaña. Si se les está cambiando el nombre otra vez a unos que ya lo llevan
    /// nuevo en ella, se les sigue por ese.
    pub(crate) fn names_read(&mut self, i: usize, got: &Listing) {
        let t = &mut self.tabs[i];
        let is_own = i == self.at && !t.renamed.is_empty();
        let Some(n) = self.naming.as_mut().filter(|_| is_own) else { return };
        let there: HashSet<&str> = (0..got.len() as u32).map(|n| got.name(n)).collect();
        let mut is_other = false;
        for one in &mut n.all {
            let is_new = |r: &&Renamed| r.is_done || !there.contains(one.name.as_str());
            if let Some(r) = t.renamed.get(&one.name).filter(is_new) {
                one.name.clone_from(&r.new);
                is_other = true;
            }
        }
        if is_other {
            t.expect_led(n.led().map(|one| one.name.clone()).collect());
        }
    }

    /// La lista es otra. Los que ya no estén en ella no cambian de nombre, y si falta el que se escribe se deja.
    pub(crate) fn check_naming(&mut self) {
        let Some(mut n) = self.naming.take() else { return };
        let t = self.tab();
        let places: HashMap<&str, usize> = (0..t.shown.all.len()).map(|i| (t.name(i), i)).collect();
        if t.is_stale() || !places.contains_key(n.name()) {
            return self.focus = Focus::List;
        }
        let own = n.name().to_string();
        n.all.retain(|one| places.contains_key(one.name.as_str()));
        n.all.sort_by_key(|one| places[one.name.as_str()]);
        n.own = n.all.iter().position(|one| one.name == own).unwrap_or(0);
        self.name(n);
        self.naming.as_mut().map(Naming::spread);
    }

    /// Windows ha acabado de cambiar unos nombres: cada uno se llama como haya quedado, que puede ser como antes.
    pub(crate) fn names_put(&mut self, id: u64, out: &Outcome) {
        let ends = ends(&out.steps);
        for t in &mut self.tabs {
            for r in t.renamed.values_mut().filter(|r| r.id == Some(id)) {
                let now = nearest(&r.from, |key| ends.get(key)).flatten();
                r.new = route::beside(&r.new, route::name(now.as_ref().unwrap_or(&r.from)));
                r.is_done = true;
            }
        }
        let renamed = &self.tabs[self.at].renamed;
        for one in self.naming.iter_mut().flat_map(|n| &mut n.all) {
            if let Some(r) = renamed.get(&one.name).filter(|r| r.id == Some(id)) {
                one.old.clone_from(&r.new);
            }
        }
    }

    /// Los nombres que se están cambiando, o que Windows está poniendo, siguen a su carpeta. Los que ya están puestos se
    /// ven en la lista.
    pub(crate) fn rename_deep(&mut self, id: u64, job: &Job, out: &Outcome) {
        for (i, t) in self.tabs.iter_mut().enumerate() {
            let naming = self.naming.as_mut().filter(|_| i == self.at);
            let mut named: Vec<_> = naming.into_iter().flat_map(|n| &mut n.all).filter(|n| is_deep(&n.name)).collect();
            let Some(folder) = t.source().path() else { continue };
            // Casi nunca hay ninguno.
            if named.is_empty() && !t.renamed.keys().any(|name| is_deep(name)) {
                continue;
            }
            let trail = Trail::new(folder, job, out);
            let now = |name: &str| trail.of(name).map(Cow::into_owned);
            for one in &mut named {
                let Some(name) = now(&one.name) else { continue };
                let by = t.renamed.get(&one.name).filter(|r| r.id != Some(id));
                one.old = by.map_or_else(|| name.clone(), |r| route::beside(&name, route::last(&r.new)));
                one.name = name;
            }
            let follow = |(name, mut r): (String, Renamed)| {
                if !is_deep(&name) {
                    return Some((name, r));
                }
                let name = now(&name).filter(|_| r.id != Some(id))?;
                r.new = route::beside(&name, route::last(&r.new));
                (r.new != name).then_some((name, r))
            };
            t.renamed = std::mem::take(&mut t.renamed).into_iter().filter_map(follow).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Ask;
    use crate::browse::tests::{Desk, Thing, all, at, binned, put, renamed};
    use crate::browse_menu::Act;
    use crate::folder::HIDDEN;

    #[test]
    fn cambiar_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "dos.x/ a.txt b.tar.gz c");
        // Se elige sin la extensión. Una carpeta no tiene.
        for (letter, then) in [("a", "[a].txt"), ("b", "[b.tar].gz"), ("c", "[c]"), ("d", "[dos.x]")] {
            d.wait(2.0);
            d.write(letter);
            d.key("f2");
            assert_eq!((d.field(Field::Name), d.b.focus), (then.into(), Focus::Field(Field::Name)));
            // Sin tocarlo no se hace nada.
            d.key("enter");
            assert_eq!((d.asks(), d.b.focus, d.field(Field::Name)), (vec![], Focus::List, "-".into()));
        }
        d.wait(2.0);
        d.write("a");
        d.key("f2");
        d.write("nuevo");
        assert_eq!(d.field(Field::Name), "nuevo.txt");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "nuevo.txt")]);
        assert_eq!((d.says(), d.b.focus), ("dos.x b.tar.gz c [nuevo.txt*]".into(), Focus::List));
        // Con Esc se deja como estaba, y borrándolo todo, también.
        for keys in ["delete esc", "ctrl+a delete enter", "ctrl+a space enter"] {
            d.key("f2");
            d.keys(keys);
            assert_eq!((d.asks(), d.says()), (vec![], "dos.x b.tar.gz c [nuevo.txt*]".into()), "{keys}");
        }
        // Los puntos y los espacios de detrás no cuentan. Solo cambiar las mayúsculas vale.
        d.key("f2");
        d.key("ctrl+a");
        d.write(" NUEVO.txt. ");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\nuevo.txt", "NUEVO.txt")]);
        // Sin nada elegido no hay a qué cambiárselo.
        d.act(Act::Unpick);
        d.key("f2");
        assert_eq!(d.b.focus, Focus::List);
    }

    #[test]
    fn de_varios_se_escribe_en_el_que_tiene_el_borde() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("down shift+down shift+down f2");
        assert_eq!(d.field(Field::Name), "[c]");
        // Si no está elegido, el primero de los que sí.
        d.keys("esc ctrl+down f2");
        assert_eq!(d.field(Field::Name), "[a]");
    }

    /// Lo que se lee de cada uno, por el orden en que están.
    fn labels(d: &Desk) -> String {
        (0..d.b.tab().shown.all.len()).map(|i| d.b.label(i)).collect::<Vec<_>>().join(", ")
    }

    /// Se ve al momento cómo quedarían todos, y se cambian y se deshacen de una vez.
    #[test]
    fn varios_a_la_vez() {
        let mut d = Desk::new(r"C:\uno", "a.jpg b.jpg c.png d.txt");
        d.keys("home shift+down shift+down f2");
        assert_eq!((d.field(Field::Name), labels(&d)), ("[c].png".into(), "a.jpg, b.jpg, c.png, d.txt".into()));
        d.write("x");
        assert_eq!(labels(&d), "x (1).jpg, x (2).jpg, x (3).png, d.txt");
        d.write(" #");
        assert_eq!(labels(&d), "x 1.jpg, x 2.jpg, x 3.png, d.txt");
        // Todavía se llaman como antes, y con Esc se quedan así.
        assert_eq!(d.b.path(0).unwrap(), r"C:\uno\a.jpg");
        d.key("esc");
        assert_eq!(
            (labels(&d), d.says()),
            ("a.jpg, b.jpg, c.png, d.txt".into(), "[a.jpg] [b.jpg] [c.png*] d.txt".into())
        );
        // Si no se cambia nada, tampoco.
        d.keys("f2 enter");
        assert_eq!((d.asks(), d.b.focus, d.field(Field::Name)), (vec![], Focus::List, "-".into()));
        d.key("f2");
        d.write("x");
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "a.jpg>x (1).jpg, b.jpg>x (2).jpg, c.png>x (3).png")]);
        // Siguen elegidos, con el borde en el que se ha escrito.
        assert_eq!((d.says(), d.b.focus), ("d.txt [x (1).jpg] [x (2).jpg] [x (3).png*]".into(), Focus::List));
        assert_eq!(d.told(), "Se ha cambiado el nombre de 3 elementos | Deshacer");
        d.key("ctrl+z");
        assert_eq!(d.says(), "[a.jpg*] [b.jpg] [c.png] d.txt");
        d.key("ctrl+y");
        assert_eq!(d.says(), "d.txt [x (1).jpg*] [x (2).jpg] [x (3).png]");
    }

    /// Los que no cambian no se tocan, pero siguen elegidos.
    #[test]
    fn de_varios_solo_cambian_algunos() {
        let mut d = Desk::new(r"C:\uno", "IMG_1 IMG_2 VID_3 z");
        d.keys("end shift+home f2");
        assert_eq!(d.field(Field::Name), "[IMG_1]");
        d.keys("home delete delete delete");
        d.write("Foto");
        assert_eq!(labels(&d), "Foto_1, Foto_2, VID_3, z");
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "IMG_1>Foto_1, IMG_2>Foto_2")]);
        assert_eq!(d.says(), "[Foto_1*] [Foto_2] [VID_3] [z]");
        // Lo que se añade detrás es para todos.
        d.keys("f2 end");
        d.write("x");
        d.key("enter");
        assert_eq!(d.says(), "[Foto_1x*] [Foto_2x] [VID_3x] [zx]");
    }

    /// Ninguno se queda con el nombre de otro de la carpeta, ni con el de uno que no se ve o el que se le acaba de poner
    /// a otro.
    #[test]
    fn varios_no_pisan_a_los_demas() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.put(r"C:\uno\X (2)", Thing { bits: HIDDEN, ..Thing::default() });
        d.arrive();
        d.slow = true;
        d.keys("end f2");
        d.write("x (1)");
        d.keys("enter home shift+down f2");
        assert_eq!((d.field(Field::Name), labels(&d)), ("[b]".into(), "a, b, x (1)".into()));
        d.write("x");
        assert_eq!(labels(&d), "x (3), x (4), x (1)");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\c", "x (1)"), put(r"C:\uno", "a>x (3), b>x (4)")]);
        // Otra vez, sin esperar a que se lean: desde el que tienen ahora.
        d.key("f2");
        assert_eq!((d.field(Field::Name), labels(&d)), ("[x (4)]".into(), "x (3), x (4), x (1)".into()));
        d.write("y");
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "x (3)>y (1), x (4)>y (2)")]);
        d.arrive();
        assert_eq!(d.says(), "x (1) [y (1)] [y (2)*]");
        // El que deja uno se lo puede quedar otro.
        let mut d = Desk::new(r"C:\uno", "a.md a.txt c.txt");
        d.slow = true;
        d.keys("end f2");
        d.write("z");
        d.keys("enter home shift+down f2");
        d.write("c");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\c.txt", "z.txt"), put(r"C:\uno", "a.md>c.md, a.txt>c.txt")]);
    }

    /// Dos que se cambian el nombre. Mientras Windows va por la mitad no se hace caso de lo que se lea, que uno se llama
    /// ya como se llamaba el otro.
    #[test]
    fn varios_que_se_quedan_con_el_de_otro() {
        let mut d = Desk::new(r"C:\uno", "a1 a2 a3 b");
        d.act(Act::Rising(false));
        d.frozen = true;
        d.keys("end shift+up shift+up f2");
        assert_eq!((d.field(Field::Name), d.says()), ("[a3]".into(), "b [a3*] [a2] [a1]".into()));
        d.write("a#");
        assert_eq!(labels(&d), "b, a1, a2, a3");
        d.asks();
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "a3>a3 (2), a1>a3, a3 (2)>a1")]);
        let own = d.files.clone();
        for way in ["a3>a3 (2)", "a1>a3"] {
            let (from, to) = way.split_once('>').unwrap();
            d.take(&route::join(r"C:\uno", from));
            d.put(&route::join(r"C:\uno", to), Thing::default());
            d.arrive();
            assert_eq!((labels(&d), d.says()), ("b, a1, a2, a3".into(), "b [a3*] [a2] [a1]".into()), "{way}");
            assert_eq!(d.b.path(1).unwrap(), r"C:\uno\a1");
        }
        d.files = own;
        d.finish();
        assert_eq!((labels(&d), d.says()), ("b, a3, a2, a1".into(), "b [a3] [a2] [a1*]".into()));
        assert_eq!(d.note(), "Se ha cambiado el nombre de 2 elementos");
        d.key("ctrl+z");
        d.finish();
        assert_eq!(d.note(), "Deshecho: cambiar el nombre de 2 elementos");
        assert_eq!(d.says(), "b [a3*] a2 [a1]");
    }

    /// Lo que haya quedado de verdad, y elegidos todos.
    #[test]
    fn alguno_no_se_ha_podido_cambiar() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home shift+end f2");
        d.write("x");
        d.key("enter");
        d.slow = true;
        d.put(r"C:\uno\x (2)", Thing { is_folder: true, ..Thing::default() });
        d.finish();
        assert_eq!(labels(&d), "x (1), b, x (3)");
        assert_eq!(d.note(), "Se ha cambiado el nombre de 2 elementos");
        d.arrive();
        assert_eq!(d.says(), "x (2) [b] [x (1)] [x (3)*]");
        // Si no se ha hecho nada, se queda todo como estaba.
        d.key("f2");
        d.write("y");
        d.key("enter");
        assert_eq!(labels(&d), "x (2), y (1), y (2), y (3)");
        d.refuse(No::Name);
        assert_eq!(labels(&d), "x (2), b, x (1), x (3)");
    }

    /// La lista con los nombres nuevos puede llegar antes de que Windows acabe, y con solo unos cuantos.
    #[test]
    fn llega_la_lista_con_unos_cuantos() {
        let mut d = Desk::new(r"C:\uno", "a b z");
        d.frozen = true;
        d.keys("home shift+down f2");
        d.write("x");
        d.key("enter");
        let own = d.files.clone();
        d.take(r"C:\uno\a");
        d.put(r"C:\uno\x (1)", Thing::default());
        d.arrive();
        // El que ya lo tiene está en su sitio, y el otro donde estaba. Siguen elegidos los dos.
        assert_eq!((labels(&d), d.says()), ("x (2), x (1), z".into(), "[b*] [x (1)] z".into()));
        d.files = own;
        d.finish();
        assert_eq!(d.says(), "[x (1)] [x (2)*] z");
    }

    /// Se elige uno mientras dos se cambian el nombre. Sigue elegido ese, y no el que se llama ahora como se llamaba él.
    #[test]
    fn se_elige_un_archivo_y_no_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "a1 a2 b");
        d.act(Act::Rising(false));
        d.frozen = true;
        d.keys("end shift+up f2");
        d.write("a#");
        d.key("enter");
        assert_eq!(labels(&d), "b, a1, a2");
        d.keys("home down");
        assert_eq!(d.says(), "b [a2*] a1");
        d.finish();
        assert_eq!((labels(&d), d.says()), ("b, a2, a1".into(), "b a2 [a1*]".into()));
    }

    #[test]
    fn la_carpeta_cambia_mientras_se_escribe_el_de_varios() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("home shift+down shift+down f2");
        d.write("x");
        assert_eq!(labels(&d), "x (1), x (2), x (3), d");
        // Llega uno que se llama como uno de ellos.
        d.put(r"C:\uno\x (1)", Thing::default());
        d.add(r"C:\uno", "0");
        d.arrive();
        assert_eq!((labels(&d), d.field(Field::Name)), ("0, x (2), x (3), x (4), d, x (1)".into(), "x".into()));
        // Uno se va.
        d.take(r"C:\uno\a");
        d.arrive();
        assert_eq!(labels(&d), "0, x (2), x (3), d, x (1)");
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "b>x (2), c>x (3)")]);
        // Si se va en el que se escribe, se deja.
        d.key("f2");
        d.write("y");
        d.take(r"C:\uno\x (3)");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        assert_eq!(d.says(), "0 d x (1) [x (2)*]");
    }

    /// Se les está cambiando otra vez cuando llega la lista con los nombres nuevos.
    #[test]
    fn a_varios_se_les_sigue_por_su_nombre() {
        let mut d = Desk::new(r"C:\uno", "a1 a2 c");
        d.slow = true;
        d.act(Act::Rising(false));
        d.keys("home down shift+down");
        assert_eq!(d.says(), "c [a2] [a1*]");
        d.keys("f2 end backspace");
        // Uno se queda con el que tenía el otro.
        d.write("#");
        assert_eq!(labels(&d), "c, a1, a2");
        d.keys("enter f2");
        assert_eq!((d.field(Field::Name), labels(&d)), ("[a2]".into(), "c, a1, a2".into()));
        d.write("y");
        d.arrive();
        assert_eq!((d.field(Field::Name), labels(&d)), ("y".into(), "c, y (1), y (2)".into()));
        assert_eq!(d.says(), "c [a2*] [a1]");
        d.asks();
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "a2>y (1), a1>y (2)")]);
    }

    /// Lo mismo, si Windows ya los ha cambiado y aún no lo ha dicho.
    #[test]
    fn a_varios_se_les_sigue_antes_de_que_lo_diga_windows() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home shift+down f2");
        d.write("x");
        d.keys("enter f2");
        d.write("y");
        // De los dos solo ha llegado a uno.
        let [(_, thing)] = d.take(r"C:\uno\a").try_into().unwrap();
        d.put(r"C:\uno\x (1)", thing);
        d.arrive();
        assert_eq!((d.field(Field::Name), labels(&d).as_str()), ("y".into(), "y (1), c, y (2)"));
        // El que se llama ahora como se iba a llamar el otro lo ha hecho alguien.
        d.put(r"C:\uno\x (2)", thing);
        d.arrive();
        assert_eq!(labels(&d), "y (1), c, y (2), x (2)");
    }

    /// Se les está cambiando otra vez cuando Windows dice que no a lo primero. Vale lo que se ha escrito, aunque el nombre
    /// en el que se escribía ya no sea de nadie.
    #[test]
    fn a_varios_se_les_vuelve_a_cambiar_y_lo_primero_falla() {
        for (keys, then) in [
            ("end x", "viaje (1)x, bx"),
            ("ctrl+a x", "x (1), x (2)"),
            ("home delete delete delete delete delete", "(1), b"),
            ("", "viaje (1), b"),
        ] {
            let mut d = Desk::new(r"C:\uno", "a b");
            d.frozen = true;
            d.keys("ctrl+a f2");
            d.write("viaje");
            d.keys("enter f2");
            assert_eq!((d.field(Field::Name), labels(&d)), ("[viaje (1)]".into(), "viaje (1), viaje (2)".into()));
            for key in keys.split_whitespace() {
                if key == "x" { d.write(key) } else { d.key(key) }
            }
            d.asks();
            d.refuse(No::Name);
            assert_eq!(labels(&d), then, "{keys}");
            d.key("enter");
            assert_eq!(d.b.focus, Focus::List);
        }
    }

    /// Los que no valen se dicen, y se sigue escribiendo. Con Tab se acaba: no hay siguiente.
    #[test]
    fn varios_nombres_que_no_valen() {
        let mut d = Desk::new(r"C:\uno", "a.md a.txt b.txt");
        d.keys("home shift+down f2");
        assert_eq!(d.field(Field::Name), "[a].txt");
        for key in ["enter", "tab"] {
            d.key("ctrl+a");
            d.write("con");
            d.key(key);
            assert_eq!((d.asks(), d.b.focus), (vec![], Focus::Field(Field::Name)), "{key}");
            assert_eq!(
                (d.note(), labels(&d).as_str()),
                ("Windows se reserva el nombre «con.md»", "con.md, con.txt, b.txt")
            );
        }
        // Un nombre cogido no es para quejarse: se numeran.
        d.key("ctrl+a");
        d.write("b");
        d.key("tab");
        assert_eq!(d.asks(), [put(r"C:\uno", "a.md>b (2).md, a.txt>b (2).txt")]);
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        // Si se va a otra parte con uno que no vale, se quedan los de antes.
        d.key("f2");
        d.write("nul");
        d.key("ctrl+f");
        assert_eq!((d.asks(), d.field(Field::Name)), (vec![], "-".into()));
        assert_eq!(d.says(), "[b (2).md] [b (2).txt*] b.txt");
        // Y borrándolo todo, también.
        d.keys("esc f2 delete enter");
        assert_eq!((d.asks(), d.b.focus), (vec![], Focus::List));
    }

    /// De los que no se han podido leer enteros no se sabe cómo se llaman: se dice, y se cambia el de los demás.
    #[test]
    fn varios_y_uno_que_no_se_ha_podido_leer() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.put("C:\\uno\\0\u{FFFD}", Thing { odd: true, ..Thing::default() });
        d.put(r"C:\uno\c.", Thing { odd: true, ..Thing::default() });
        d.arrive();
        let bad = "Windows no admite el nombre de «0\u{FFFD}», y no se puede hacer nada con él";
        d.keys("ctrl+a f2");
        assert_eq!((d.field(Field::Name), d.note()), ("[a]".into(), bad));
        d.write("x");
        d.key("enter");
        // Los demás raros sí.
        assert_eq!(d.asks(), [put(r"C:\uno", "a>x (1), b>x (2), c.>x (3)")]);
        // Él solo, no.
        d.b.note = None;
        d.keys("home f2");
        assert_eq!((d.field(Field::Name), d.note()), ("-".into(), bad));
        // Si solo queda otro, se le cambia a él.
        d.keys("shift+down f2");
        assert_eq!(d.field(Field::Name), "[x (1)]");
        d.write("x (2)");
        d.key("enter");
        assert_eq!((d.asks(), d.note()), (vec![], "Ya hay otro que se llama «x (2)» en la misma carpeta"));
    }

    /// Con las extensiones escondidas cada uno se queda la suya.
    #[test]
    fn varios_con_la_extension_escondida() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.jpg c.txt");
        d.act(Act::Exts);
        d.asks();
        d.keys("home shift+end f2");
        assert_eq!(d.field(Field::Name), "[c]");
        d.write("x.y");
        assert_eq!(labels(&d), "x.y (1), x.y (2), x.y (3)");
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", "a.txt>x.y (1).txt, b.jpg>x.y (2).jpg, c.txt>x.y (3).txt")]);
    }

    /// Con varias pestañas en la misma carpeta, en la otra se ven como estaban hasta que se lea.
    #[test]
    fn varios_en_dos_pestanas() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.frozen = true;
        d.keys("ctrl+a f2");
        d.write("x");
        d.key("enter");
        d.act(Act::Twin(d.id(0)));
        assert_eq!((d.b.at(), labels(&d)), (1, "a, b".into()));
        d.key("ctrl+1");
        assert_eq!(labels(&d), "x (1), x (2)");
        // Al cerrarla no queda nada de ella.
        d.act(Act::Close(None));
        assert_eq!((d.b.at(), d.b.tabs[0].renamed.len()), (0, 0));
        d.finish();
        assert_eq!(d.says(), "x (1) x (2)");
    }

    #[test]
    fn el_nombre_nuevo_se_ve_al_momento() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("down f2");
        d.write("z");
        d.key("enter");
        // Windows aún no lo ha hecho.
        assert_eq!((d.b.label(0), d.b.label(1), d.says().as_str()), ("z", "b", "[a*] b c"));
        d.refuse(No::Name);
        assert_eq!((d.b.label(0), d.note()), ("a", "Windows no admite el nombre «z»"));
        // Ni se elige si acaba saliendo uno con ese nombre.
        d.key("down");
        d.add(r"C:\uno", "z");
        d.arrive();
        assert_eq!(d.says(), "a [b*] c z");

        // En otra pestaña con la misma carpeta sigue el de antes hasta que se lea.
        d.keys("home f2");
        d.write("y");
        d.key("enter");
        assert_eq!(d.b.label(0), "y");
        d.act(Act::Twin(d.id(0)));
        assert_eq!((d.b.at(), d.b.label(0)), (1, "a"));
        // Al volver a leer se ve lo que haya, si Windows ya ha acabado.
        d.key("ctrl+1");
        assert_eq!(d.b.label(0), "y");
        d.finish();
        assert_eq!(d.says(), "b c [y*] z");
    }

    /// Se le está cambiando otra vez cuando llega la lista con los nombres nuevos: se le sigue a él, y no a otro.
    #[test]
    fn a_cada_uno_se_le_sigue_por_su_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.slow = true;
        d.keys("home f2");
        d.write("x");
        d.keys("enter down f2");
        d.write("y");
        d.keys("enter f2");
        assert_eq!(d.field(Field::Name), "[y]");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("[y]".into(), "c x [y*]".into()));
        d.key("tab");
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
    }

    /// Mientras no se vuelve a leer la carpeta, lo que se pida de él va con el nombre nuevo.
    #[test]
    fn lo_que_se_pide_de_uno_recien_cambiado() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt c/");
        d.slow = true;
        d.keys("end f2");
        d.write("z");
        d.keys("enter ctrl+c");
        d.act(Act::CopyPaths);
        let z = || all(&[r"C:\uno\z.txt"]);
        let copied = Ask::Files { paths: z(), cut: false };
        assert_eq!(d.asks(), [renamed(r"C:\uno\b.txt", "z.txt"), copied, Ask::Text("\"C:\\uno\\z.txt\"".into())]);
        // Otra vez, sin esperar.
        d.key("f2");
        assert_eq!(d.field(Field::Name), "[z].txt");
        d.write("y");
        d.key("enter");
        d.act(Act::Exts);
        assert_eq!((d.asks(), d.b.label(2)), (vec![renamed(r"C:\uno\z.txt", "y.txt"), Ask::Prefs], "y"));
        // De varios seguidos, cada uno con el suyo. El que se acaba de poner a uno ya está cogido.
        d.keys("up f2");
        d.write("y");
        d.key("tab");
        assert_eq!((d.asks(), d.note()), (vec![], "Ya hay otro que se llama «y.txt» en la misma carpeta"));
        d.write("x");
        d.key("tab");
        d.key("esc");
        d.keys("ctrl+a delete");
        let gone = binned(&[r"C:\uno\c", r"C:\uno\yx.txt", r"C:\uno\y.txt"]);
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "yx.txt"), gone]);
        // Se puede volver al de antes, y ponerle a otro el que se ha quedado libre.
        let mut d = Desk::new(r"C:\uno", "a b");
        d.slow = true;
        for (key, name, then) in [
            ("home", "c", Some(renamed(r"C:\uno\a", "c"))),
            ("home", "A", Some(renamed(r"C:\uno\c", "A"))),
            ("home", "c", Some(renamed(r"C:\uno\A", "c"))),
            ("end", "a", Some(renamed(r"C:\uno\b", "a"))),
            ("end", "C", None),
        ] {
            d.keys(key);
            d.key("f2");
            d.write(name);
            d.key("enter");
            assert_eq!(d.asks(), then.into_iter().collect::<Vec<_>>(), "{name}");
        }
        assert_eq!(d.note(), "Ya hay otro que se llama «C» en la misma carpeta");
        // Una carpeta se abre por el nuevo.
        let mut d = Desk::new(r"C:\uno", "c/");
        d.slow = true;
        d.keys("home f2");
        d.write("d");
        d.keys("enter enter");
        assert_eq!((d.path(), d.lost.len()), (r"C:\uno\d".into(), 0));
    }

    #[test]
    fn los_nombres_que_no_valen() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.keys("down f2 ctrl+a");
        d.write("b");
        assert_eq!((d.field(Field::Name), d.note()), ("b".into(), ""));
        // Los signos que Windows no admite no se llegan a escribir.
        d.write(":");
        assert_eq!(d.field(Field::Name), "b");
        assert_eq!(d.note(), "Un nombre no puede llevar \\ / : * ? \" < > |");
        d.b.paste("?.t<x>t\n", &d.kit());
        assert_eq!(d.field(Field::Name), "b.txt");
        // Uno que ya está, uno de los de Windows y uno demasiado largo: se dice, y se sigue escribiendo.
        let long = "x".repeat(300);
        let bad = [
            ("B.TXT", "Ya hay otro que se llama «B.TXT» en la misma carpeta"),
            ("con", "Windows se reserva el nombre «con»"),
            (&long, "El nombre es demasiado largo"),
        ];
        for (name, why) in bad {
            d.key("ctrl+a");
            d.write(name);
            d.key("enter");
            assert_eq!((d.asks(), d.note(), d.b.focus), (vec![], why, Focus::Field(Field::Name)), "{name}");
            assert_eq!(d.field(Field::Name), name);
            d.key("tab");
            assert_eq!((d.asks(), d.b.focus), (vec![], Focus::Field(Field::Name)));
        }
        // Si se va a otra parte se queda el de antes.
        d.key("ctrl+a");
        d.write("nul");
        d.key("ctrl+f");
        assert_eq!((d.asks(), d.says(), d.field(Field::Name)), (vec![], "[a.txt*] b.txt".into(), "-".into()));
        assert_eq!(d.note(), "Windows se reserva el nombre «nul»");
    }

    #[test]
    fn irse_a_otra_parte_lo_da_por_bueno() {
        let ways: [fn(&mut Desk); 8] = [
            |d| d.key("ctrl+l"),
            |d| d.key("ctrl+f"),
            |d| d.key("ctrl+t"),
            |d| d.key("f10"),
            |d| d.go(r"C:\"),
            |d| d.click(Act::Item(1)),
            |d| d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit()),
            |d| d.act(Act::Properties(None)),
        ];
        for (n, way) in ways.into_iter().enumerate() {
            let mut d = Desk::new(r"C:\uno", "a b");
            d.keys("down f2");
            d.write("z");
            way(&mut d);
            d.serve();
            assert!(d.asks().contains(&renamed(r"C:\uno\a", "z")), "{n}");
            assert_eq!(d.field(Field::Name), "-", "{n}");
        }
    }

    #[test]
    fn con_la_extension_escondida_se_queda_la_que_tiene() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt c.jpg");
        d.key("ctrl+h");
        d.act(Act::Exts);
        assert_eq!((d.b.label(0), d.b.label(2)), ("a", "c"));
        d.asks();
        d.keys("down f2");
        assert_eq!(d.field(Field::Name), "[a]");
        d.write("b");
        d.key("enter");
        assert_eq!((d.asks(), d.note()), (vec![], "Ya hay otro que se llama «b.txt» en la misma carpeta"));
        d.key("ctrl+a");
        d.write("c.jpg");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "c.jpg.txt")]);
        assert_eq!(d.says(), "b.txt c.jpg [c.jpg.txt*]");
    }

    #[test]
    fn con_tab_se_pasa_al_siguiente() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("down f2");
        d.write("a1");
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name)), (vec![renamed(r"C:\uno\a", "a1")], "[b]".into()));
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name), d.says()), (vec![], "[c]".into(), "a1 b [c*]".into()));
        d.key("shift+tab");
        assert_eq!(d.field(Field::Name), "[b]");
        // En los extremos se acaba.
        d.keys("tab tab");
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.keys("home f2 shift+tab");
        assert_eq!((d.field(Field::Name), d.b.focus, d.asks()), ("-".into(), Focus::List, vec![]));
        // Si ese nombre lo cambia de puesto, el siguiente es el que lo era.
        d.keys("home f2");
        d.write("z");
        d.key("tab");
        assert_eq!((d.field(Field::Name), d.says()), ("[b]".into(), "[b*] c z".into()));
    }

    /// Borrarlo entero y dar a Entrar no hace nada, y tampoco es para quejarse.
    #[test]
    fn sin_ningun_nombre_se_queda_el_que_tenia() {
        for hides in [false, true] {
            let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
            if hides {
                d.act(Act::Exts);
                d.asks();
            }
            for name in ["", "  "] {
                d.keys("home f2 ctrl+a delete");
                d.write(name);
                d.key("enter");
                let now = (d.asks(), d.note().to_string(), d.says(), d.b.focus);
                assert_eq!(now, (vec![], String::new(), "[a.txt*] b.txt".into(), Focus::List), "{hides} «{name}»");
            }
        }
    }

    /// La lista con el nombre nuevo puede llegar antes de que Windows diga que ha acabado.
    #[test]
    fn el_del_nombre_nuevo_sigue_elegido() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home f2");
        d.write("z");
        d.key("enter");
        d.drop(r"C:\uno\a");
        d.add(r"C:\uno", "z");
        d.arrive();
        assert_eq!(d.says(), "b c [z*]");
    }

    /// Lo que estaba a punto de quedar elegido no quita del que se está nombrando.
    #[test]
    fn mientras_se_nombra_uno_no_se_elige_otro() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.key("home");
        d.b.open(at(r"C:\uno"), vec!["c".into()], &d.kit());
        d.serve();
        d.key("f2");
        d.add(r"C:\uno", "c");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("[a]".into(), "[a*] b c".into()));
    }

    /// El que se está poniendo en otra pestaña no está cogido aquí.
    #[test]
    fn el_mismo_nombre_en_dos_pestanas() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.add(r"C:\dos", "b");
        d.frozen = true;
        d.keys("home f2");
        d.write("x");
        d.keys("enter ctrl+t");
        d.go(r"C:\dos");
        d.keys("home f2");
        d.write("x");
        d.key("enter");
        assert_eq!((d.asks(), d.note()), (vec![renamed(r"C:\uno\a", "x"), renamed(r"C:\dos\b", "x")], ""));
    }

    /// Lo que se lea para la de al lado no cambia el nombre que se está escribiendo en esta.
    #[test]
    fn un_nombre_cambia_en_otra_pestana() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.add(r"C:\dos", "a");
        d.slow = true;
        d.keys("home f2");
        d.write("x");
        d.key("enter");
        let (turn, place) = d.watched.clone().unwrap();
        d.slow = false;
        d.key("ctrl+t");
        d.go(r"C:\dos");
        d.keys("home f2");
        d.write("n");
        d.asks();
        d.b.read(turn, d.list_of(&place), &d.kit());
        d.arrive();
        assert_eq!(d.field(Field::Name), "n");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\dos\a", "n")]);
    }

    /// Con varios cambiados sin que se hayan vuelto a leer, los demás siguen contando.
    #[test]
    fn dos_no_se_llaman_igual_aunque_otro_haya_cambiado() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.slow = true;
        d.keys("home f2");
        d.write("z");
        d.keys("enter down f2");
        d.write("c");
        d.key("enter");
        assert_eq!(
            (d.asks(), d.note()),
            (vec![renamed(r"C:\uno\a", "z")], "Ya hay otro que se llama «c» en la misma carpeta")
        );
    }

    #[test]
    fn con_tab_en_el_ultimo_se_acaba() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.keys("end f2");
        d.write("c");
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name)), (vec![renamed(r"C:\uno\b", "c")], "-".into()));
        assert_eq!((d.says(), d.b.focus), ("a [c*]".into(), Focus::List));
    }

    /// En iconos se ve entero, y no solo el renglón en el que se escribe.
    #[test]
    fn el_que_se_nombra_se_ve_entero() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.keys("ctrl+shift+1 home");
        d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit());
        assert!(d.b.tab().roll.goal() > 0.0);
        d.moves = true;
        d.key("f2");
        // De una vez: ya se está escribiendo en él.
        let roll = &d.b.tab().roll;
        assert_eq!((roll.goal(), roll.moves(d.now)), (0.0, false));
    }

    #[test]
    fn la_carpeta_cambia_mientras_se_escribe_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("end f2");
        d.write("nue");
        d.add(r"C:\uno", "0 1 2");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("nue".into(), "0 1 2 a b [c*]".into()));
        d.write("vo");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\c", "nuevo")]);
        // Si lo borran, no hay nada que cambiar.
        d.keys("home f2");
        d.write("x");
        d.take(r"C:\uno\0");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.key("enter");
        assert!(!d.asks().iter().any(|a| matches!(a, Ask::Do(_, Job::Put(_)))));
        // Tampoco si se va la carpeta entera: el nombre no es para nada de la de encima.
        d.keys("home f2");
        d.write("x");
        d.slow = true;
        d.take(r"C:\uno");
        d.answer();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.serve();
        assert_eq!(d.path(), r"C:\");
        d.key("enter");
        d.arrive();
        assert_eq!((d.asks(), d.path()), (vec![], r"C:\".into()));
    }
}
