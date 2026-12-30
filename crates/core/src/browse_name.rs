//! El explorador de archivos: cambiar el nombre de lo elegido. Mientras Windows lo hace y se vuelve a leer la carpeta,
//! cada uno se ve ya con el nuevo, y lo que se pida de él va con ese.

use crate::browse::{Browse, Focus, Kit, blank, is_whole, said};
use crate::browse_menu::Field;
use crate::browse_work::No;
use crate::deeds::{Job, Outcome, Trail};
use crate::folder::Listing;
use crate::pad::Pad;
use crate::route::{self, Wrong};
use crate::tab::is_deep;
use crate::text::Text;
use std::borrow::Cow;
use std::cell::LazyCell;

/// El nombre que se está cambiando.
pub(crate) struct Naming {
    /// El que lleva en la lista, y el que tiene ahora. De uno de las carpetas de dentro, por dónde se va hasta él.
    pub name: String,
    pub old: String,
    pub pad: Pad,
    /// Su extensión, si no se enseña.
    tail: String,
}

/// Un nombre que se ha cambiado, mientras no se vuelva a leer la carpeta.
pub(crate) struct Renamed {
    pub tab: u64,
    /// El que lleva en la lista, y el que tiene ahora. De uno de las carpetas de dentro, por dónde se va hasta él.
    pub old: String,
    pub new: String,
    /// El encargo que se lo está poniendo, si no ha acabado.
    pub work: Option<u64>,
}

impl Browse {
    /// Ese de la lista se sigue llamando así.
    pub(crate) fn is_as_read(&self, name: &str) -> bool {
        !self.renamed.iter().any(|r| r.tab == self.tab().id && r.old == name)
    }

    /// El nombre que se le acaba de poner a uno, mientras no se vuelva a leer.
    pub(crate) fn new_name(&self, i: usize) -> Option<&str> {
        let t = self.tab();
        self.renamed.iter().find(|r| r.tab == t.id && r.old == t.name(i)).map(|r| r.new.as_str())
    }

    /// Empieza a cambiar el nombre de lo elegido.
    pub(crate) fn rename(&mut self, kit: &Kit) {
        let show = self.show();
        let t = self.tab();
        let on = t.pick.focus().filter(|i| t.pick.has(*i)).or_else(|| t.pick.all().next());
        let Some(i) = on else { return };
        // Los raros se pueden cambiar, salvo si no se han podido leer enteros.
        if !is_whole(self.tab().name(i)) && self.refuses(i, kit.now) {
            return;
        }
        self.choose();
        let t = self.tab();
        let (n, old) = (t.shown.all[i], self.new_name(i).unwrap_or(t.name(i)));
        let name = route::last(old);
        // Si no se le ve la extensión, se queda la que tiene.
        let own = if t.list.hides(n, show) { route::stem(name) } else { name.len() };
        let (text, tail) = name.split_at(own);
        let picked = if t.list.is_folder(n) { text.len() } else { route::stem(text) };
        let mut pad = blank();
        pad.load(Text::new(text.into()));
        pad.pick(0..picked, kit.field);
        self.naming = Some(Naming { name: t.name(i).into(), old: old.into(), pad, tail: tail.into() });
        self.focus = Focus::Field(Field::Name);
        self.tab_mut().reveal(i, kit.now, false);
    }

    /// Da por bueno el nombre que se ha escrito. Si no vale se dice por qué y, con `stays`, se sigue
    /// escribiendo. Devuelve si se ha acabado.
    pub(crate) fn settle(&mut self, stays: bool, kit: &Kit) -> bool {
        let Some(n) = self.naming.take() else { return true };
        self.focus = Focus::List;
        let t = self.tab();
        let own = said(&n.pad);
        let (old, new) = (route::last(&n.old), format!("{}{}", route::tidy(&own), n.tail));
        if route::tidy(&own).is_empty() || new == old || format!("{own}{}", n.tail) == old {
            return true;
        }
        let to = route::beside(&n.old, &new);
        let is_taken = self.is_taken(&to, &n.name);
        let why = match (route::wrong(&new), self.here.spanish) {
            (Some(Wrong::Taken), true) => Some(format!("Windows se reserva el nombre «{new}»")),
            (Some(Wrong::Taken), false) => Some(format!("Windows keeps the name “{new}” for itself")),
            (Some(_), _) => Some(self.why_not(No::Long, &new)),
            (None, _) => is_taken.then(|| self.why_not(No::There, &new)),
        };
        if let Some(why) = why {
            self.tell(why, None, kit.now);
            if stays {
                (self.naming, self.focus) = (Some(n), Focus::Field(Field::Name));
            }
            return !stays;
        }
        let Some(folder) = t.place.path() else { return true };
        let (tab, step) = (t.id, (route::join(folder, &n.old), route::join(folder, &to)));
        self.renamed.retain(|r| r.tab != tab || r.old != n.name);
        self.tab_mut().want(vec![to.clone()], kit.now);
        let work = self.start(Job::Put(vec![step]), kit.now);
        self.renamed.push(Renamed { tab, old: n.name, new: to, work });
        true
    }

    /// Si ya hay otro con ese nombre. `own` es el que lleva en la lista el que se quiere llamar así.
    pub(crate) fn is_taken(&self, new: &str, own: &str) -> bool {
        let t = self.tab();
        let mut changed = self.renamed.iter().filter(|r| r.tab == t.id && r.old != own);
        let is_there = t.list.find(new).map(|n| t.list.name(n)).is_some_and(|n| n != own && self.is_as_read(n));
        is_there || changed.any(|r| route::is_same(&r.new, new))
    }

    /// Lo da por bueno y pasa a cambiar el del siguiente, o el del anterior.
    pub(crate) fn next_name(&mut self, on: bool, kit: &Kit) {
        let at = self.naming.as_ref().and_then(|n| self.find(&n.name));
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

    /// Se ha vuelto a leer la carpeta de una pestaña: los nombres nuevos ya están en ella, salvo los que Windows aún esté
    /// poniendo.
    pub(crate) fn names_read(&mut self, i: usize, got: Option<&Listing>) {
        let t = &mut self.tabs[i];
        let has = |name: &str| got.is_some_and(|list| list.find(name).is_some_and(|n| list.name(n) == name));
        let is_same = !t.is_stale();
        let named = self.naming.as_mut().filter(|n| i == self.at && !has(&n.name));
        let follows = named.and_then(|n| {
            let r = self.renamed.iter().find(|r| r.tab == t.id && r.old == n.name && has(&r.new))?;
            n.name.clone_from(&r.new);
            Some(r.new.clone())
        });
        let is_there = |r: &Renamed| r.work.is_some() && (is_deep(&r.old) || has(&r.old));
        self.renamed.retain(|r| r.tab != t.id || is_same && is_there(r));
        if let Some(new) = follows {
            t.expect(vec![new]);
        }
    }

    /// La lista es otra: si el que se está nombrando ya no está en ella, se deja.
    pub(crate) fn check_naming(&mut self) {
        let is_stale = self.tab().is_stale();
        if self.naming.as_ref().is_some_and(|n| is_stale || self.find(&n.name).is_none()) {
            (self.naming, self.focus) = (None, Focus::List);
        }
    }

    /// Windows ha acabado de cambiar unos nombres: cada uno se llama como haya quedado, que puede ser como antes.
    pub(crate) fn names_put(&mut self, work: u64, all: &[(String, String)], out: &Outcome) {
        let now = out.steps.first().map(|s| &s.1).or(all.first().map(|a| &a.0));
        for r in self.renamed.iter_mut().filter(|r| r.work == Some(work)) {
            (r.new, r.work) = (route::beside(&r.new, now.map_or("", |p| route::name(p))), None);
        }
    }

    /// Los nombres que se están cambiando, o que Windows está poniendo, siguen a su carpeta. Los que ya están puestos se
    /// ven en la lista.
    pub(crate) fn rename_deep(&mut self, job: &Job, out: &Outcome) {
        let shown = self.tab().id;
        for t in &self.tabs {
            let Some(folder) = t.source().path() else { continue };
            // Casi nunca hay ninguno.
            let trail = LazyCell::new(|| Trail::new(folder, job, out));
            let follow = |name: &mut String| trail.of(name).map(Cow::into_owned).map(|new| *name = new).is_some();
            if let Some(n) = self.naming.as_mut().filter(|n| t.id == shown && is_deep(&n.name)) {
                _ = follow(&mut n.name) && follow(&mut n.old);
            }
            let is_other = |r: &Renamed| r.tab != t.id || !is_deep(&r.old);
            self.renamed.retain_mut(|r| is_other(r) || follow(&mut r.old) && follow(&mut r.new) && r.old != r.new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Ask;
    use crate::browse::tests::{Desk, Thing, all, at, binned, renamed};
    use crate::browse_menu::Act;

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
    fn de_varios_se_cambia_el_que_tiene_el_borde() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("down shift+down shift+down f2");
        assert_eq!(d.field(Field::Name), "[c]");
        // Si no está elegido, el primero de los que sí.
        d.keys("esc ctrl+down f2");
        assert_eq!(d.field(Field::Name), "[a]");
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
