//! El explorador de archivos: lo que se hace con los archivos. De hacerlo se encarga Windows. Aquí se decide qué se
//! le pide y, cuando acaba, qué queda elegido, qué se dice y qué se puede deshacer.

use crate::browse::{Ask, Browse, Kit};
use crate::browse_menu::Act;
use crate::deeds::{Ended, Job, Outcome, ends, nearest};
use crate::folder::Wanted;
use crate::route;
use crate::tab::is_deep;
use std::collections::HashSet;

/// Por qué no se le ha podido poner un nombre a algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// Ya hay otro que se llama así.
    There,
    /// Windows no lo admite.
    Name,
    Long,
}

/// Un encargo que se está haciendo.
pub(crate) struct Work {
    pub id: u64,
    /// La pestaña en la que se ha pedido, y las veces que se había elegido algo en ella.
    tab: u64,
    picks: u64,
    /// Lo que se lleva de donde está, y lo que crea.
    away: HashSet<String>,
    makes: Option<String>,
    /// Los que cambian de nombre, y los elegidos con ellos: dónde estaban. El primero es el que se ha escrito.
    pub names: Vec<String>,
    /// Si es de algo que se ha soltado, el número que se le ha dado.
    pub land: Option<u64>,
}

impl Browse {
    /// Le encarga algo a Windows. Devuelve su número, si hay algo que hacer.
    pub(crate) fn start(&mut self, job: Job, now: f64) -> Option<u64> {
        let job = job.tidy()?;
        let id = self.deeds.start(job.name(self.here.spanish), job.clone(), now);
        self.run(id, job);
        Some(id)
    }

    fn run(&mut self, id: u64, job: Job) {
        let t = self.tab();
        let (away, names) = (HashSet::new(), vec![]);
        let mut work = Work { id, tab: t.id, picks: t.picks, away, makes: None, names, land: None };
        match &job {
            Job::Bin(paths) | Job::Erase(paths) | Job::Move { paths, .. } => {
                work.away = paths.iter().map(|p| route::key(p)).collect();
            }
            Job::Make { path, .. } => work.makes = Some(path.clone()),
            _ => {}
        }
        self.works.push(work);
        self.asks.push(Ask::Do(id, job));
    }

    /// Sigue con lo que se haya pedido deshacer o volver a hacer, si ya toca.
    pub(crate) fn go_back(&mut self, now: f64) {
        if let Some((id, job)) = self.deeds.next(now) {
            self.run(id, job);
        }
    }

    /// Manda lo elegido a la Papelera o, con `erase`, lo borra para siempre.
    pub(crate) fn toss(&mut self, erase: bool, kit: &Kit) {
        if let Some(paths) = self.usable(kit.now) {
            self.throw(paths, erase, kit.now);
        }
    }

    pub(crate) fn throw(&mut self, mut paths: Vec<String>, erase: bool, now: f64) -> Option<u64> {
        paths.retain(|p| !self.is_going(p));
        self.start(if erase { Job::Erase(paths) } else { Job::Bin(paths) }, now)
    }

    /// Lleva unos archivos a una carpeta: los que se pegan y los que se sueltan en ella. Devuelve el número del
    /// encargo, si hay algo que hacer.
    pub fn drop_in(&mut self, to: String, mut paths: Vec<String>, moves: bool, kit: &Kit) -> Option<u64> {
        if moves {
            paths.retain(|p| !self.is_going(p));
        }
        let is_here = self.is_here(&to);
        self.receive(if moves { Job::Move { paths, to } } else { Job::Copy { paths, to } }, is_here, kit)
    }

    /// Lleva a una carpeta lo que trae otro programa y aún no son archivos: lo que hay en el portapapeles con ese número
    /// o, sin él, lo que se acaba de soltar.
    pub fn bring_in(&mut self, to: String, moves: bool, clip: Option<u32>, kit: &Kit) -> Option<u64> {
        let is_here = self.is_here(&to);
        self.receive(Job::Take { to, moves, clip }, is_here, kit)
    }

    /// Empieza algo que va a dejar algo en una carpeta. `is_here` es que es la que se ve.
    pub(crate) fn receive(&mut self, job: Job, is_here: bool, kit: &Kit) -> Option<u64> {
        let id = self.start(job, kit.now)?;
        if is_here && !self.tab().sought().is_empty() {
            // Con lo que se busca puede que no se viera.
            self.act(Act::Unseek, kit);
        }
        Some(id)
    }

    /// Lo que lleva ese encargo ya está todo en el disco: a quien lo trajo no le hace falta esperar a que acabe.
    pub fn taken(&mut self, id: u64) {
        self.works.iter_mut().filter(|w| w.id == id).for_each(|w| w.land = None);
    }

    /// Es la carpeta que se ve.
    fn is_here(&self, folder: &str) -> bool {
        self.tab().place.path().is_some_and(|here| route::is_same(here, folder))
    }

    /// Está en la carpeta que se ve.
    pub(crate) fn is_seen_in(&self, path: &str) -> bool {
        route::parent(path).is_some_and(|folder| self.is_here(folder))
    }

    /// Un encargo ha acabado. `why` es por qué no se ha podido poner un nombre, si se sabe. Después hay que volver a
    /// leer lo que se ve.
    pub fn ended(&mut self, id: u64, out: &Outcome, why: Option<No>, kit: &Kit) {
        self.deeds.meet(id, out, self.here.spanish);
        let Some(Ended { deed, way, is_kept }) = self.deeds.end(id, out) else { return };
        // Lo que se haya leído antes ya no vale.
        self.held = None;
        if let Job::Put(_) = &deed.job {
            self.names_put(id, out);
        }
        if let Some(i) = self.works.iter().position(|w| w.id == id) {
            let w = self.works.remove(i);
            let is_born = |path: &String| self.born.as_deref() == Some(route::name(path));
            if w.tab == self.tab().id && w.makes.as_ref().is_some_and(is_born) {
                // Puede que Windows le haya puesto otro nombre.
                self.born = out.steps.first().map(|s| route::name(&s.1).into());
            }
            if let (Job::Pack(_), [(_, zip)]) = (&deed.job, &out.steps[..])
                && self.is_seen_in(zip)
                && (w.tab, w.picks) == (self.tab().id, self.tab().picks)
            {
                // Su nombre es el de lo primero que lleva. Si se sigue con ello, se puede escribir otro.
                self.born = Some(route::name(zip).into());
            }
            // Si entretanto no se ha elegido otra cosa, queda elegido lo que haya dejado.
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == w.tab && t.picks == w.picks) {
                let folder = t.place.path().unwrap_or_default();
                let (ends, own) = (ends(&out.steps), |path: &String| route::below(path, folder).map(String::from));
                let now = |path: &String| nearest(path, |key| ends.get(key)).unwrap_or_else(|| Some(path.clone()));
                let mut names: Vec<_> = match &deed.job {
                    Job::Put(_) if w.names.is_empty() => {
                        ends.values().flatten().chain(&out.over).filter_map(own).collect()
                    }
                    Job::Put(_) => w.names.iter().filter_map(now).filter_map(|path| own(&path)).collect(),
                    _ => out.landed(folder),
                };
                // Los que se vean. De las carpetas de dentro solo se ve lo que se busca.
                let sought = Wanted::new(t.sought());
                names.retain(|name| if sought.is_nothing() { !is_deep(name) } else { sought.fits(route::last(name)) });
                if w.names.is_empty() { t.expect(names) } else { t.expect_led(names) }
            }
        }
        self.trace(id, &deed.job, out, kit);
        // Un botón de antes haría ahora otra cosa.
        let was = self.note.as_ref().and_then(|n| n.act.as_ref()).map(|a| a.1.clone());
        if let Some(a @ (Act::Undo | Act::Redo)) = was
            && (is_kept || way.is_some() || !self.deeds.has(a == Act::Redo))
        {
            self.note = None;
        }
        // Lo que se dice es de los que no se ha podido, y no de los que se podrían deshacer.
        let fails = matches!(deed.job, Job::Unpack(_)) && !out.left.is_empty() && !out.stopped;
        let is_whole = out.gone.is_empty() && out.odd.is_empty() && !fails;
        let is_seen = way.is_none() && is_whole && !out.stopped;
        let text = match (&deed.job, why) {
            (job, Some(no)) => job.new_name().map(|name| self.why_not(no, name)),
            // Ya se ve.
            (Job::Copy { to, .. } | Job::Move { to, .. }, _) if is_seen && self.is_here(to) => None,
            (Job::Unpack(_) | Job::Pack(_), _) if is_seen && out.steps.iter().all(|s| self.is_seen_in(&s.1)) => None,
            _ => deed.told(way, out, self.here.spanish),
        };
        if let Some(text) = text {
            let back = match way {
                Some(false) => (self.say("Rehacer", "Redo"), Act::Redo),
                _ => (self.say("Deshacer", "Undo"), Act::Undo),
            };
            self.tell(text, (is_kept && is_whole && why.is_none()).then_some(back), kit.now);
        }
    }

    /// Ya se lo están llevando de donde está, solo o con la carpeta en la que está.
    pub(crate) fn is_going(&self, path: &str) -> bool {
        let key = route::key(path);
        let mut all = std::iter::successors(Some(key.as_str()), |path| route::parent(path));
        all.any(|path| self.works.iter().any(|w| w.away.contains(path)))
    }

    /// Se está creando.
    pub(crate) fn is_coming(&self, path: &str) -> bool {
        self.works.iter().filter_map(|w| w.makes.as_deref()).any(|p| route::is_same(p, path))
    }

    /// Por qué no se puede llamar así.
    pub(crate) fn why_not(&self, no: No, name: &str) -> String {
        match (no, self.here.spanish) {
            (No::There, true) => format!("Ya hay otro que se llama «{name}» en la misma carpeta"),
            (No::There, false) => format!("There is already another one called “{name}” in the same folder"),
            (No::Name, true) => format!("Windows no admite el nombre «{name}»"),
            (No::Name, false) => format!("Windows does not accept the name “{name}”"),
            (No::Long, true) => "El nombre es demasiado largo".into(),
            (No::Long, false) => "The name is too long".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Focus;
    use crate::browse::tests::{Desk, Thing, all, at, binned, made, renamed};
    use crate::browse_menu::{Act, Field, Menu};
    use crate::browse_prefs::Prefs;
    use crate::folder::HIDDEN;
    use crate::tab::{Luggage, Trouble};

    /// Lo que se ve y lo que se dice.
    fn now(d: &Desk) -> (String, String) {
        (d.says(), d.told())
    }

    fn is(list: &str, note: &str) -> (String, String) {
        (list.into(), note.into())
    }

    fn put(from: &str, to: &str) -> Ask {
        Ask::Do(0, Job::Put(vec![(from.into(), to.into())]))
    }

    fn call(d: &mut Desk, key: &str, name: &str) {
        d.keys(&format!("{key} f2"));
        d.write(name);
        d.key("enter");
    }

    #[test]
    fn borrar_y_deshacerlo() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt c.txt");
        d.write("a");
        d.keys("shift+down delete");
        assert_eq!(now(&d), is("dos c.txt*", "2 elementos están en la Papelera | Deshacer"));
        // Vuelven los dos, y quedan elegidos.
        d.key("ctrl+z");
        assert_eq!(now(&d), is("dos [a.txt*] [b.txt] c.txt", "Deshecho: borrar 2 elementos | Rehacer"));
        d.key("ctrl+y");
        assert_eq!(now(&d), is("dos c.txt*", "Hecho otra vez: borrar 2 elementos | Deshacer"));
        d.click(Act::Undo);
        assert_eq!(now(&d), is("dos [a.txt*] [b.txt] c.txt", "Deshecho: borrar 2 elementos | Rehacer"));
        // Lo que se borra para siempre no se puede deshacer, y lo deshecho antes ya no se puede volver a hacer.
        d.key("shift+delete");
        assert_eq!(now(&d), is("dos c.txt*", ""));
        assert!(!d.b.can(&Act::Undo) && !d.b.can(&Act::Redo));
        // En la otra lengua.
        d.b.here.spanish = false;
        d.keys("end delete");
        assert_eq!(now(&d), is("dos*", "“c.txt” is in the Recycle Bin | Undo"));
        d.key("ctrl+z");
        assert_eq!(now(&d), is("dos [c.txt*]", "Undone: delete “c.txt” | Redo"));
    }

    #[test]
    fn cambiar_un_nombre_y_deshacerlo() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        call(&mut d, "home", "z");
        assert_eq!(now(&d), is("b.txt [z.txt*]", ""), "ya se ve");
        d.asks();
        d.key("ctrl+z");
        assert_eq!(d.asks(), [renamed(r"C:\uno\z.txt", "a.txt")]);
        assert_eq!(now(&d), is("[a.txt*] b.txt", "Deshecho: cambiar el nombre de «a.txt» | Rehacer"));
        d.key("ctrl+y");
        assert_eq!(now(&d), is("b.txt [z.txt*]", "Hecho otra vez: cambiar el nombre de «a.txt» | Deshacer"));
        assert_eq!(d.menu(&Menu::Folder).iter().filter(|i| i.text.contains("«a.txt»")).count(), 1);
    }

    #[test]
    fn crear_y_deshacerlo() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.keys("ctrl+shift+n esc ctrl+z");
        // Va a la Papelera: puede que ya tenga algo dentro.
        assert_eq!(d.asks(), [made(r"C:\uno", "Nueva carpeta", true), binned(&[r"C:\uno\Nueva carpeta"])]);
        assert_eq!(now(&d), is("a*", "Deshecho: crear «Nueva carpeta» | Rehacer"));
        d.key("ctrl+y");
        assert_eq!(d.says(), "[Nueva carpeta*] a");
        assert_eq!((d.b.focus, d.field(Field::Name)), (Focus::List, "-".into()), "ya tiene nombre");
    }

    /// Cómo se llama se dice en el asistente de Windows, y hasta que acaba no se sabe.
    #[test]
    fn un_acceso_directo() {
        let mut d = Desk::new(r"C:\uno", "a.txt z.txt");
        d.frozen = true;
        d.keys("end");
        d.act(Act::Link);
        let link = || Ask::Do(0, Job::Link(r"C:\uno".into()));
        assert_eq!((d.asks(), now(&d)), (vec![link()], is("a.txt [z.txt*]", "")));
        d.finish();
        assert_eq!((now(&d), d.b.focus), (is("a.txt [Acceso.lnk*] z.txt", ""), Focus::List), "ya tiene nombre");
        d.frozen = false;
        d.key("ctrl+z");
        assert_eq!(now(&d), is("a.txt z.txt*", "Deshecho: crear «Acceso.lnk» | Rehacer"));
        d.key("ctrl+y");
        assert_eq!(now(&d), is("a.txt [Acceso.lnk*] z.txt", "Hecho otra vez: crear «Acceso.lnk» | Deshacer"));
        // Si se cancela, todo sigue como estaba.
        d.wait(10.0);
        d.keys("end");
        d.refuses = true;
        d.act(Act::Link);
        assert_eq!(now(&d), is("a.txt Acceso.lnk [z.txt*]", ""));
        assert_eq!(d.b.deeds.name(false), Some("crear «Acceso.lnk»"));
        // Y si entretanto se ha elegido otra cosa, se queda elegida.
        d.frozen = true;
        d.act(Act::Link);
        d.keys("home");
        d.finish();
        assert_eq!(d.says(), "[a.txt*] Acceso (2).lnk Acceso.lnk z.txt");
        // Con lo que se busca puede que no se viera.
        d.frozen = false;
        d.key("ctrl+f");
        d.write("z");
        assert_eq!(d.says(), "z.txt*");
        d.act(Act::Link);
        assert_eq!(d.says(), "a.txt Acceso (2).lnk [Acceso (3).lnk*] Acceso.lnk z.txt");
    }

    /// Lo que sale de un comprimido queda a su lado, y él sigue como estaba.
    #[test]
    fn extraer_y_deshacerlo() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.zip c.7z");
        d.keys("home down");
        d.act(Act::Unpack);
        assert_eq!(d.asks(), [Ask::Do(0, Job::Unpack(all(&[r"C:\uno\b.zip"])))]);
        // Aquí ya se ve, y no hace falta decirlo.
        assert_eq!(now(&d), is("[b*] a.txt b.zip c.7z", ""));
        d.key("ctrl+z");
        assert_eq!(now(&d), is("a.txt* b.zip c.7z", "Deshecho: extraer «b.zip» | Rehacer"));
        // Varios de una vez.
        d.keys("end shift+up");
        d.act(Act::Unpack);
        assert_eq!(d.says(), "[b*] [c] a.txt b.zip c.7z");
        assert_eq!(d.b.deeds.name(false), Some("extraer 2 elementos"));
        // De alguno no ha salido nada: eso es lo que se dice, y con «Deshacer» al lado se entendería otra cosa.
        d.wait(10.0);
        d.keys("end shift+up");
        d.broken.insert(r"C:\uno\b.zip".into(), Trouble::Missing);
        d.act(Act::Unpack);
        assert_eq!(now(&d), is("b c [c (2)*] a.txt b.zip c.7z", "No se ha podido sacar nada de «b.zip»"));
        assert_eq!(d.b.deeds.name(false), Some("extraer «c.7z»"));
        // Si se para antes de acabar, se puede deshacer lo que haya.
        d.stops = true;
        d.keys("end");
        d.act(Act::Unpack);
        assert_eq!(d.told(), "Se ha quedado a medias: extraer «c.7z» | Deshacer");
        // Y si no llega a sacar nada, ya lo sabe quien lo ha parado.
        d.wait(10.0);
        d.keys("end");
        (d.stops, d.refuses) = (true, true);
        d.act(Act::Unpack);
        assert_eq!(now(&d), is("b c c (2) c (3) a.txt b.zip [c.7z*]", ""));
    }

    /// Lo que no queda en la carpeta que se ve se dice dónde está.
    #[test]
    fn extraer_lo_que_esta_en_otra_carpeta() {
        let files = [(r"C:\uno", "dos/ b.zip"), (r"C:\uno\dos", "b.zip")];
        let mut d = Desk::with(Prefs::default(), &files, &[r"C:\uno"]);
        d.key("ctrl+f");
        d.write("b");
        d.wait(0.5);
        assert_eq!(d.says(), r"b.zip dos\b.zip");
        d.keys("enter end");
        d.act(Act::Unpack);
        // Se sigue buscando.
        assert_eq!(d.told(), "Se ha extraído «b.zip» en «dos» | Deshacer");
        assert_eq!(d.b.tab().sought(), "b");
        d.wait(0.5);
        assert_eq!(d.says(), r"b.zip [dos\b.zip*] dos\b");
        // Los dos: cada uno, a su lado.
        d.keys("home shift+down");
        d.act(Act::Unpack);
        assert_eq!(d.told(), "Se han extraído 2 elementos, cada uno en su carpeta | Deshacer");
        // Si es de la carpeta que se ve, se deja de buscar: así se ve.
        d.wait(10.0);
        d.keys("home down");
        d.act(Act::Unpack);
        assert_eq!(now(&d), is("b [b (2)*] dos b.zip", ""));
        // Desde el inicio.
        let mut d = Desk::home();
        d.add(r"C:\uno", "b.zip");
        d.recent = vec![r"C:\uno\b.zip".into()];
        d.act(Act::Again);
        d.key("end");
        d.act(Act::Unpack);
        assert_eq!(d.told(), "Se ha extraído «b.zip» en «uno» | Deshacer");
    }

    /// Un comprimido nuevo queda listo para escribirle otro nombre, como una carpeta nueva.
    #[test]
    fn comprimir_y_deshacerlo() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.keys("home shift+end");
        d.act(Act::Pack);
        // El nombre lo pone el que tiene el borde, que es en el que se abre el menú.
        assert_eq!(d.asks(), [Ask::Do(0, Job::Pack(all(&[r"C:\uno\b.txt", r"C:\uno\dos", r"C:\uno\a.txt"])))]);
        assert_eq!(now(&d), is("dos a.txt b.txt [b.zip*]", ""));
        assert_eq!((d.b.focus, d.field(Field::Name)), (Focus::Field(Field::Name), "[b].zip".into()));
        d.write("todo");
        d.key("enter");
        assert_eq!(now(&d), is("dos a.txt b.txt [todo.zip*]", ""));
        d.keys("ctrl+z ctrl+z");
        assert_eq!(now(&d), is("dos a.txt b.txt*", "Deshecho: comprimir 3 elementos | Rehacer"));
        // De una carpeta, el suyo entero.
        d.keys("home");
        d.act(Act::Pack);
        assert_eq!((d.says(), d.field(Field::Name)), ("dos a.txt b.txt [dos.zip*]".into(), "[dos].zip".into()));
        d.key("esc");
        // Con lo que se busca puede que no se viera.
        d.key("ctrl+f");
        d.write("a");
        d.key("down");
        assert_eq!(d.says(), "[a.txt*]");
        d.act(Act::Pack);
        assert_eq!(d.says(), "dos a.txt [a.zip*] b.txt dos.zip");
        d.key("esc");
        // Si se cancela, todo sigue como estaba.
        d.key("home");
        (d.stops, d.refuses) = (true, true);
        d.act(Act::Pack);
        assert_eq!(now(&d), is("[dos*] a.txt a.zip b.txt dos.zip", ""));
        assert_eq!(d.b.focus, Focus::List);
        // El borde puede estar en uno que ya no está elegido.
        let mut d = Desk::new(r"C:\uno", "a b.zip c");
        d.keys("home shift+end ctrl+space");
        assert_eq!(d.says(), "[a] [b.zip] c*");
        d.act(Act::Pack);
        assert_eq!(d.asks(), [Ask::Do(0, Job::Pack(all(&[r"C:\uno\a", r"C:\uno\b.zip"])))]);
        // Sin nada elegido no hay nada que comprimir ni que extraer.
        let d = Desk::new(r"C:\uno", "a.zip");
        assert!(![Act::Pack, Act::Unpack].iter().any(|a| d.b.can(a)));
    }

    /// Uno grande tarda, y mientras se hace otra cosa.
    #[test]
    fn comprimir_y_no_esperar() {
        let start = || {
            let mut d =
                Desk::with(Prefs::default(), &[(r"C:\uno", "dos/ a.txt b.txt"), (r"C:\uno\dos", "")], &[r"C:\uno"]);
            d.frozen = true;
            d.key("end");
            d.act(Act::Pack);
            d
        };
        let state = |d: &Desk| (d.says(), d.told(), d.b.focus);
        // Se ha elegido otro.
        let mut d = start();
        d.keys("home");
        d.finish();
        assert_eq!(state(&d), ("[dos*] a.txt b.txt b.zip".into(), "".into(), Focus::List));
        // Se ha ido a otra carpeta, o a otra pestaña.
        for (keys, list) in [("alt+up", "uno"), ("ctrl+t", "Inicio")] {
            let mut d = start();
            d.keys(keys);
            d.finish();
            let (says, told, focus) = state(&d);
            assert!(!says.contains("b.zip"), "{list}: {says}");
            assert_eq!((told, focus), ("Se ha creado «b.zip» en «uno» | Deshacer".into(), Focus::List));
        }
        // Se está escribiendo en otra parte: no se le quita el teclado.
        let mut d = start();
        d.keys("ctrl+l");
        d.finish();
        assert_eq!(state(&d), ("dos a.txt b.txt [b.zip*]".into(), "".into(), Focus::Field(Field::Address)));
    }

    #[test]
    fn copiar_y_pegar() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.write("a");
        d.keys("ctrl+c ctrl+v");
        // Aquí ya se ve, y no hace falta decirlo.
        assert_eq!(now(&d), is("dos [a (2).txt*] a.txt b.txt", ""));
        d.key("ctrl+z");
        assert_eq!(now(&d), is("dos a.txt* b.txt", "Deshecho: copiar «a.txt» | Rehacer"));
        // En una de las que se ven, sin entrar en ella.
        d.keys("end shift+up ctrl+c home");
        d.act(Act::PasteIn);
        assert_eq!(now(&d), is("[dos*] a.txt b.txt", "Se han copiado 2 elementos en «dos» | Deshacer"));
        d.key("enter");
        assert_eq!(d.says(), "a.txt b.txt");
        d.key("ctrl+z");
        assert_eq!(now(&d), is("", "Deshecho: copiar 2 elementos | Rehacer"));
        d.key("ctrl+y");
        assert_eq!(now(&d), is("[a.txt*] [b.txt]", "Hecho otra vez: copiar 2 elementos | Deshacer"));
    }

    #[test]
    fn cortar_y_pegar() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.write("a");
        d.key("ctrl+x");
        assert!(d.b.is_cut(1) && !d.b.is_cut(2));
        d.go(r"C:\uno\dos");
        d.key("ctrl+v");
        assert_eq!(now(&d), is("[a.txt*]", ""));
        // Ya no hay nada cortado.
        d.asks();
        d.key("ctrl+v");
        assert_eq!((d.asks(), d.b.can(&Act::Paste)), (vec![], false));
        d.key("alt+up");
        assert_eq!(d.says(), "[dos*] b.txt");
        d.key("ctrl+z");
        assert_eq!(now(&d), is("dos [a.txt*] b.txt", "Deshecho: mover «a.txt» | Rehacer"));
        // A la carpeta en la que está no hay a dónde moverlo: deja de estar cortado, y nada más.
        d.keys("ctrl+x ctrl+v");
        let cut = Ask::Files { paths: all(&[r"C:\uno\a.txt"]), cut: true };
        let undone = put(r"C:\uno\dos\a.txt", r"C:\uno\a.txt");
        assert_eq!(d.asks(), [undone, cut, Ask::Paste(r"C:\uno".into())]);
        assert!(!d.b.is_cut(1) && !d.b.can(&Act::Paste));
        assert!(d.b.can(&Act::Redo), "no se ha hecho nada");
    }

    /// Mientras se lo llevan no se lleva otra vez.
    #[test]
    fn lo_cortado_no_se_lleva_dos_veces() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.frozen = true;
        d.write("a");
        d.key("ctrl+x");
        d.act(Act::To(at(r"C:\uno\dos")));
        d.keys("ctrl+v ctrl+v");
        let moves = |a: &Ask| matches!(a, Ask::Do(_, Job::Move { .. }));
        assert_eq!(d.asks().iter().filter(|a| moves(a)).count(), 1);
        d.finish();
        assert_eq!(now(&d), is("[a.txt*]", ""));
    }

    #[test]
    fn al_acabar_no_se_quita_lo_que_se_haya_elegido() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home ctrl+c ctrl+v end");
        d.finish();
        assert_eq!(d.says(), "a a (2) b [c*]");
        // Ni lo que se haya pedido elegir.
        d.keys("home delete");
        d.b.open(at(r"C:\uno"), all(&["b"]), &d.kit());
        d.serve();
        d.finish();
        assert_eq!(now(&d), is("a (2) [b*] c", "«a» está en la Papelera | Deshacer"));
    }

    /// Lo que se pega en una pestaña se elige en ella, aunque al acabar se esté en otra.
    #[test]
    fn se_elige_en_su_pestaña() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.add(r"C:\dos", "a x");
        d.frozen = true;
        d.keys("home ctrl+c");
        d.go(r"C:\dos");
        d.key("ctrl+v");
        d.act(Act::Twin(d.id(0)));
        d.key("end");
        d.finish();
        // Aquí también se ve lo que ha llegado, pero no se ha pedido desde ella.
        assert_eq!((d.b.at(), now(&d)), (1, is("a [x*]", "")));
        d.key("ctrl+1");
        assert_eq!(d.says(), "[a*] x");
        // Si allí se ha cerrado, no pasa nada.
        d.key("ctrl+shift+n");
        d.keys("ctrl+w");
        d.finish();
        assert_eq!((d.names().as_str(), d.says().as_str()), ("[dos]", "Nueva carpeta a [x*]"));
    }

    #[test]
    fn deshacer_espera_a_lo_que_se_acaba_de_pedir() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home delete");
        d.asks();
        // Aunque no haya nada más que deshacer.
        d.key("ctrl+z");
        assert_eq!((d.asks(), d.says()), (vec![], "[a*] b c".into()));
        d.finish();
        assert_eq!(d.asks().len(), 1);
        d.finish();
        assert_eq!(now(&d), is("[a*] b c", "Deshecho: borrar «a» | Rehacer"));
        // Lo que tarda no deja parado lo demás: a los dos segundos se deshace lo de antes.
        call(&mut d, "home", "x");
        d.finish();
        d.keys("home delete");
        d.asks();
        d.key("ctrl+z");
        assert_eq!((d.asks(), d.b.due(d.now)), (vec![], Some(d.now + 2.0)));
        d.wait(2.1);
        assert_eq!(d.asks(), [renamed(r"C:\uno\x", "a")]);
        assert_eq!(d.b.due(d.now), None);
        // Sin nada que deshacer ni nada en marcha, no se guarda para después.
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.key("ctrl+z");
        d.keys("home delete");
        assert_eq!(now(&d), is("b* c", "«a» está en la Papelera | Deshacer"));
    }

    #[test]
    fn lo_que_se_esta_llevando_se_ve_apagado() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        let faint = |d: &Desk| (0..3).map(|i| d.b.is_cut(i)).collect::<Vec<_>>();
        d.keys("home shift+down");
        for key in ["delete", "shift+delete"] {
            d.key(key);
            assert_eq!((d.asks().len(), faint(&d)), (1, vec![true, true, false]), "{key}");
            // Otra vez no hace falta.
            d.keys("delete shift+delete");
            assert_eq!(d.asks(), []);
            d.refuses = true;
            d.finish();
            assert_eq!((now(&d), faint(&d)), (is("[a] [b*] c", ""), vec![false; 3]), "{key}");
        }
        // Con más, solo los demás.
        d.keys("delete shift+down delete");
        assert_eq!(d.asks(), [binned(&[r"C:\uno\a", r"C:\uno\b"]), binned(&[r"C:\uno\c"])]);
    }

    #[test]
    fn por_que_no_se_puede_poner_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.frozen = true;
        for (no, es, en) in [
            (
                No::There,
                "Ya hay otro que se llama «z» en la misma carpeta",
                "There is already another one called “z” in the same folder",
            ),
            (No::Name, "Windows no admite el nombre «z»", "Windows does not accept the name “z”"),
            (No::Long, "El nombre es demasiado largo", "The name is too long"),
        ] {
            for (spanish, text) in [(true, es), (false, en)] {
                d.b.here.spanish = spanish;
                call(&mut d, "home", "z");
                assert_eq!(d.b.label(0), "z");
                d.refuse(no);
                assert_eq!((now(&d), d.b.label(0)), (is("[a*] b", text), "a"));
            }
        }
        // Lo mismo al crear.
        d.b.here.spanish = true;
        d.key("ctrl+shift+n");
        d.refuse(No::There);
        assert_eq!(now(&d), is("[a*] b", "Ya hay otro que se llama «Nueva carpeta» en la misma carpeta"));
        d.add(r"C:\uno", "Nueva_carpeta/");
        d.arrive();
        assert_eq!(d.field(Field::Name), "-");
    }

    /// Al parar una copia, lo que haya llegado se ve, y parece que está todo.
    #[test]
    fn se_dice_que_se_ha_quedado_a_medias() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.stops = true;
        d.keys("home ctrl+c ctrl+v");
        assert_eq!(now(&d), is("a [a (2)*]", "Se ha quedado a medias: copiar «a» | Deshacer"));
        d.key("ctrl+z");
        assert_eq!(now(&d), is("a*", "Deshecho: copiar «a» | Rehacer"));
    }

    /// Su botón haría otra cosa de la que dice.
    #[test]
    fn un_aviso_de_antes_se_va() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("home delete");
        assert_eq!(d.told(), "«a» está en la Papelera | Deshacer");
        call(&mut d, "home", "x");
        assert_eq!(now(&d), is("c d [x*]", ""));
        // Si no se ha hecho nada, sigue valiendo.
        d.keys("home delete");
        d.refuses = true;
        d.keys("home delete");
        assert_eq!(d.told(), "«c» está en la Papelera | Deshacer");
        // Al borrar algo para siempre ya no se puede rehacer lo de antes.
        d.key("ctrl+z");
        assert_eq!(d.told(), "Deshecho: borrar «c» | Rehacer");
        d.keys("end shift+delete");
        assert_eq!(now(&d), is("c d*", ""));
        // Los que no ofrecen eso no se van.
        d.b.tell("Otra cosa".into(), None, d.now);
        d.keys("end shift+delete");
        assert_eq!(d.told(), "Otra cosa");
    }

    /// La carpeta se vuelve a leer por otra cosa cuando Windows aún no ha cambiado el nombre.
    #[test]
    fn el_nombre_nuevo_se_ve_hasta_que_acaba() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.frozen = true;
        call(&mut d, "home", "z");
        d.add(r"C:\uno", "0");
        d.arrive();
        let labels = |d: &Desk| (0..d.b.tab().shown.all.len()).map(|i| d.b.label(i).into()).collect::<Vec<String>>();
        assert_eq!((labels(&d), d.says().as_str()), (all(&["0", "z", "b"]), "0 [a*] b"));
        d.finish();
        assert_eq!((labels(&d), d.says().as_str()), (all(&["0", "b", "z"]), "0 b [z*]"));
        assert!(d.b.tab().renamed.is_empty() && d.b.works.is_empty());
        // Si lo ha hecho y aún no lo ha dicho, el que sale ahora con el nombre de antes es otro.
        call(&mut d, "home", "y");
        d.take(r"C:\uno\0");
        d.add(r"C:\uno", "y");
        d.arrive();
        assert_eq!(labels(&d), ["b", "y", "z"]);
        d.add(r"C:\uno", "0");
        d.arrive();
        assert_eq!(labels(&d), ["0", "b", "y", "z"]);
    }

    /// Se vuelve a cambiar antes de que se lea con el primero.
    #[test]
    fn un_nombre_detras_de_otro() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.slow = true;
        call(&mut d, "home", "x");
        d.key("f2");
        d.write("y");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says().as_str()), ("y".into(), "b [x*]"));
        d.key("enter");
        d.arrive();
        assert_eq!(d.says(), "b [y*]");
        assert_eq!(d.asks(), [renamed(r"C:\uno\a", "x"), renamed(r"C:\uno\x", "y")]);
    }

    /// A los que Windows no entiende tal cual lo único que se les puede hacer es ponerles otro nombre.
    #[test]
    fn los_nombres_raros_se_pueden_cambiar() {
        let mut d = Desk::new(r"C:\uno", "a");
        let odd = |d: &mut Desk, name: &str| d.put(&format!(r"C:\uno\{name}"), Thing { odd: true, ..Thing::default() });
        odd(&mut d, "raro.");
        d.arrive();
        d.keys("end delete");
        let why = "Windows no admite el nombre de «raro.». Cámbiaselo para poder usarlo";
        assert_eq!((d.asks(), d.told().as_str()), (vec![], why));
        // Sin tocarlo no se le cambia, y con lo que se escriba, sí.
        d.keys("f2 enter");
        assert_eq!((d.asks(), d.b.focus), (vec![], Focus::List));
        d.key("f2");
        assert_eq!(d.field(Field::Name), "[raro.]");
        d.write("raro");
        d.frozen = true;
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\raro.", "raro")]);
        // Y ya se puede usar.
        d.keys("ctrl+c");
        assert_eq!(d.asks(), [Ask::Files { paths: all(&[r"C:\uno\raro"]), cut: false }]);
        // Con el que no se puede leer entero, ni eso.
        odd(&mut d, "x\u{FFFD}");
        d.arrive();
        d.b.here.spanish = false;
        d.keys("end f2");
        assert_eq!((d.b.focus, d.asks()), (Focus::List, vec![]));
        assert_eq!(d.told(), "Windows does not accept the name “x\u{FFFD}”, so nothing can be done with it");
    }

    #[test]
    fn entre_lo_pegado_hay_uno_oculto() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.put(r"C:\dos\x", Thing { bits: HIDDEN, ..Thing::default() });
        d.add(r"C:\dos", "y");
        d.clip = Some((all(&[r"C:\dos\x", r"C:\dos\y"]), false));
        d.b.set_copied(&[], true);
        d.key("ctrl+v");
        assert_eq!(now(&d), is("a [y*]", ""));
    }

    #[test]
    fn lo_que_ya_no_esta() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("home shift+down");
        d.drop(r"C:\uno\b");
        d.key("delete");
        assert_eq!(now(&d), is("c*", "«b» ya no está donde estaba"));
        d.key("ctrl+z");
        assert_eq!(d.says(), "[a*] c");
        // Tampoco lo que se iba a pegar, aunque sea aquí.
        d.key("ctrl+c");
        d.drop(r"C:\uno\a");
        d.key("ctrl+v");
        assert_eq!(now(&d), is("c*", "«a» ya no está donde estaba"));
    }

    #[test]
    fn dos_carpetas_nuevas_seguidas() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.frozen = true;
        d.keys("ctrl+shift+n ctrl+shift+n");
        assert_eq!(d.asks(), [made(r"C:\uno", "Nueva carpeta", true), made(r"C:\uno", "Nueva carpeta (2)", true)]);
        d.finish();
        assert_eq!(d.field(Field::Name), "-", "se espera a la última");
        d.finish();
        assert_eq!(d.field(Field::Name), "[Nueva carpeta (2)]");
    }

    /// Llega mientras se elige con el ratón, y antes de soltarlo se pide otra cosa.
    #[test]
    fn el_nombre_de_lo_nuevo_no_se_mete_en_medio() {
        let tree = [(r"C:\uno", "a"), (r"C:\dos", "b")];
        let start = || {
            let mut d = Desk::with(Prefs::default(), &tree, &[r"C:\uno"]);
            d.frozen = true;
            d.key("ctrl+shift+n");
            let r = d.find(&Act::Item(0)).unwrap();
            d.down((r.x + 200.0, r.bottom() + 100.0), false, true);
            d.finish();
            assert_eq!((d.says().as_str(), d.b.naming.is_some()), ("a", false));
            d
        };
        let sees = |d: &Desk| (d.b.naming.is_some(), d.b.focus, d.names());
        let mut d = start();
        d.up();
        assert_eq!(sees(&d), (true, Focus::Field(Field::Name), "[uno]".into()));
        for (act, field) in [(Act::Address, Field::Address), (Act::Seek, Field::Seek)] {
            let mut d = start();
            d.act(act);
            assert_eq!(sees(&d), (false, Focus::Field(field), "[uno]".into()));
        }
        let mut d = start();
        d.b.open(at(r"C:\dos"), vec![], &d.kit());
        assert_eq!(sees(&d), (false, Focus::List, "uno [dos]".into()));
        let mut d = start();
        d.b.adopt(Luggage::default(), (0.0, 20.0), &d.kit());
        assert_eq!(sees(&d), (false, Focus::List, "[Inicio] uno".into()));
    }

    /// Ya había una que no se había visto, y Windows le pone otro nombre.
    #[test]
    fn se_nombra_la_que_se_ha_creado() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.put(r"C:\uno\Nueva carpeta", Thing { is_folder: true, ..Thing::default() });
        d.key("ctrl+shift+n");
        assert_eq!(d.says(), "Nueva carpeta [Nueva carpeta (2)*] a");
        assert_eq!(d.field(Field::Name), "[Nueva carpeta (2)]");
    }

    /// Lo que se pega se tiene que ver.
    #[test]
    fn pegar_deja_de_buscar() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.keys("home ctrl+c ctrl+f");
        d.write("b");
        d.keys("enter ctrl+v");
        assert_eq!((d.says().as_str(), d.field(Field::Seek).as_str()), ("a [a (2)*] b", ""));
        // Si es en otra carpeta, no.
        d.add(r"C:\uno", "bis/");
        d.arrive();
        d.key("ctrl+f");
        d.write("b");
        d.keys("enter home");
        d.act(Act::PasteIn);
        assert_eq!(d.says(), "[bis*] b");
        assert_eq!((d.told().as_str(), d.field(Field::Seek).as_str()), ("Se ha copiado «a» en «bis» | Deshacer", "b"));
    }

    /// Con lo que hay leído de antes mientras se tenía algo cogido no se hace nada: ya no vale.
    #[test]
    fn lo_leido_antes_de_acabar_no_cuenta() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.frozen = true;
        d.keys("home ctrl+c ctrl+v");
        let r = d.find(&Act::Item(1)).unwrap();
        d.down((r.x + 200.0, r.bottom() + 20.0), false, false);
        d.to((r.x + 180.0, r.bottom() + 40.0));
        d.arrive();
        assert!(d.b.held.is_some());
        d.slow = true;
        d.finish();
        assert!(d.b.held.is_none());
    }
}
