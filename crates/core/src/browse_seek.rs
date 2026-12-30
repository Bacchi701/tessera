//! El explorador de archivos: buscar. Al escribir se ve al momento lo que lleva eso en el nombre en la carpeta que se
//! ve, y además se busca en las que tiene dentro. De recorrerlas se encarga quien lo usa, con [`Ask::Search`], y va
//! contando lo que encuentra.

use crate::browse::{Ask, Browse, Kit};
use crate::deeds::{Job, Outcome, Trail};
use crate::folder::{Listing, Wanted};
use crate::tab::{Sought, Stage};

/// Lo que se espera a que se siga escribiendo antes de empezar a buscar, en segundos.
const TYPED: f64 = 0.2;

/// Algo que hay que buscar en las carpetas que hay dentro de una.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    /// Con qué número hay que contar lo que se encuentre.
    pub turn: u64,
    pub folder: String,
    pub what: Sought,
}

/// Lo que se está buscando.
pub(crate) struct Hunt {
    pub tab: u64,
    pub search: Search,
    /// Cuándo se empieza, si aún no se ha empezado.
    pub at: Option<f64>,
}

/// Algo que ha pasado mientras el ratón tenía algo cogido o llevaba algo.
pub(crate) enum Late {
    /// Se ha encontrado algo.
    Found(u64, Listing, Stage),
    /// Ha acabado un encargo.
    Done(u64, Job, Outcome),
}

impl Browse {
    /// Busca en las carpetas de dentro lo que se haya escrito, si lo que ya se ha encontrado no basta. Con `waits`, cuando
    /// se deje de escribir.
    pub(crate) fn hunt(&mut self, waits: bool, kit: &Kit) {
        let (show, t) = (self.show(), self.tab());
        let what = Sought { text: Wanted::new(t.sought()), hidden: show.hidden, guarded: show.guarded };
        let (tab, is_stale) = (t.id, t.is_stale());
        let is_off = is_stale || t.trouble.is_some() || what.text.is_nothing();
        let folder = t.place.path().filter(|_| !is_off).map(String::from);
        // Una que aún no ha empezado no vale para otra cosa, aunque lleve más.
        let is_other = |h: &Hunt| h.tab != tab || h.at.is_some() && h.search.what != what;
        if folder.is_none() || self.hunt.as_ref().is_some_and(is_other) {
            self.rest();
        }
        let Some(folder) = folder else {
            if !is_stale {
                let sight = self.sight(kit);
                self.tab_mut().unhunt(&sight, kit.now);
            }
            return;
        };
        if self.tab().covers(&what) {
            return;
        }
        self.rest();
        let turn = self.number();
        self.tab_mut().hunt(turn, what.clone(), kit.now);
        let at = if waits { kit.now + TYPED } else { kit.now };
        self.hunt = Some(Hunt { tab, search: Search { turn, folder, what }, at: Some(at) });
    }

    /// Empieza a buscar si ya toca.
    pub(crate) fn set_off(&mut self, now: f64) {
        if let Some(h) = self.hunt.as_mut().filter(|h| h.at.is_some_and(|at| now >= at)) {
            h.at = None;
            let search = h.search.clone();
            self.asks.retain(|a| !matches!(a, Ask::Search(_)));
            self.asks.push(Ask::Search(Some(search)));
        }
    }

    /// Cuándo toca.
    pub(crate) fn due_hunt(&self) -> Option<f64> {
        self.hunt.as_ref().and_then(|h| h.at)
    }

    /// Deja lo que se esté buscando.
    pub(crate) fn rest(&mut self) {
        let Some(h) = self.hunt.take() else { return };
        if h.at.is_none() {
            self.asks.push(Ask::Search(None));
        }
        self.tabs.iter_mut().filter(|t| t.id == h.tab).for_each(|t| t.doubt());
    }

    /// Algo de lo que se busca en las carpetas de dentro.
    pub fn found(&mut self, turn: u64, got: Listing, stage: Stage, kit: &Kit) {
        if self.hunt.as_ref().is_none_or(|h| h.at.is_some() || h.search.turn != turn) {
            return;
        }
        if self.is_held() {
            return self.late.push(Late::Found(turn, got, stage));
        }
        if stage != Stage::Going {
            self.hunt = None;
        }
        let sight = self.sight(kit);
        self.tab_mut().found(turn, &got, stage, &sight, kit.now);
        self.arrived(kit);
    }

    /// Lo que ha hecho un encargo, en lo que se ha encontrado en las carpetas de dentro.
    pub(crate) fn trace(&mut self, id: u64, job: &Job, out: &Outcome, kit: &Kit) {
        if self.is_held() {
            return self.late.push(Late::Done(id, job.clone(), out.clone()));
        }
        let sight = self.sight(kit);
        for t in &mut self.tabs {
            t.follow(|folder| Trail::new(folder, job, out), &sight, kit.now);
        }
        self.rename_deep(id, job, out);
        self.arrived(kit);
    }

    /// Lo que ha pasado mientras la lista no podía cambiar.
    pub(crate) fn catch_up(&mut self, kit: &Kit) {
        for late in std::mem::take(&mut self.late) {
            match late {
                Late::Found(turn, got, stage) => self.found(turn, got, stage, kit),
                Late::Done(id, job, out) => self.trace(id, &job, &out, kit),
            }
        }
        if let Some((turn, got)) = self.held.take() {
            self.read(turn, got, kit);
        }
    }

    /// Vuelve a mirar la carpeta y las que tiene dentro.
    pub(crate) fn again(&mut self) {
        self.rest();
        self.tab_mut().doubt();
        self.load(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Focus;
    use crate::browse::tests::{Desk, Thing, all, at, binned, put, renamed};
    use crate::browse_menu::{Act, Field};
    use crate::browse_prefs::Prefs;
    use crate::browse_work::No;
    use crate::folder::HIDDEN;
    use crate::tab::Trouble;

    /// En una carpeta con otras dentro.
    fn desk() -> Desk {
        let files =
            [(r"C:\uno", "dos/ nota.txt"), (r"C:\uno\dos", "tres/ nota2.txt otra"), (r"C:\uno\dos\tres", "notas/ pan")];
        Desk::with(Prefs::default(), &files, &[r"C:\uno"])
    }

    /// Lo mismo, y ya se ha buscado eso.
    fn sought(text: &str) -> Desk {
        let mut d = desk();
        seek(&mut d, text);
        assert_eq!(d.hunts(), [hunt(text)]);
        d
    }

    /// Lo escribe y espera a que se busque.
    fn seek(d: &mut Desk, text: &str) {
        d.key("ctrl+f");
        d.write(text);
        d.wait(0.3);
    }

    fn hunt(text: &str) -> Option<Search> {
        let what = Sought { text: Wanted::new(text), hidden: false, guarded: false };
        Some(Search { turn: 0, folder: r"C:\uno".into(), what })
    }

    fn finds(d: &mut Desk, names: &[&str], stage: Stage) {
        d.finds(&all(names), stage);
    }

    #[test]
    fn tambien_en_las_carpetas_de_dentro() {
        let mut d = desk();
        d.key("ctrl+f");
        d.write("no");
        // Lo de la carpeta se ve al momento. Lo de dentro se busca cuando se deja de escribir.
        assert_eq!((d.says(), d.hunts(), d.b.due(d.now)), ("nota.txt".into(), vec![], Some(d.now + 0.2)));
        d.wait(0.1);
        assert_eq!(d.hunts(), []);
        d.wait(0.15);
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![hunt("no")]));
        // Con lo que se ha encontrado basta para lo que lleve más.
        d.write("ta2");
        assert_eq!(d.says(), r"dos\nota2.txt");
        d.wait(1.0);
        d.keys("backspace backspace backspace");
        d.wait(1.0);
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![]));
        // Para lo que lleva menos, no. Lo que ya se ve se queda en su sitio.
        d.key("backspace");
        d.wait(0.3);
        assert_eq!(
            (d.says(), d.hunts()),
            (r"nota.txt dos\nota2.txt dos\tres\notas dos\tres\pan".into(), vec![hunt("n")])
        );
        // Al quitarlo se ve la carpeta, sin nada de lo de dentro.
        d.key("esc");
        d.wait(1.0);
        assert_eq!((d.says(), d.hunts()), ("dos nota.txt".into(), vec![]));
        assert!(!d.b.tab().list.has_deep());
        // Con espacios nada más no se busca nada.
        seek(&mut d, "  ");
        assert_eq!((d.says(), d.hunts()), ("dos nota.txt".into(), vec![]));
    }

    #[test]
    fn solo_se_busca_lo_ultimo() {
        let mut d = desk();
        d.slow = true;
        d.key("ctrl+f");
        d.write("n");
        d.wait(0.15);
        d.write("o");
        d.wait(0.15);
        assert_eq!(d.hunts(), []);
        d.wait(0.1);
        assert_eq!(d.hunts(), [hunt("no")]);
        // Lo que lleva más sale de lo que ya se está buscando.
        d.write("t");
        d.wait(1.0);
        assert_eq!(d.hunts(), []);
        // Con otra cosa, lo que se buscaba se deja al momento.
        let late = d.hunted.clone();
        d.key("ctrl+a");
        d.write("p");
        assert_eq!(d.hunts(), [None]);
        d.wait(0.3);
        assert_eq!(d.hunts(), [hunt("p")]);
        // Lo que aún llegue de lo de antes no cuenta.
        let last = std::mem::replace(&mut d.hunted, late);
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Done);
        d.hunted = last;
        finds(&mut d, &[r"dos\tres\pan"], Stage::Going);
        assert_eq!((d.says(), d.b.tab().stage(d.now + 1.0)), (r"dos\tres\pan".into(), Stage::Going));
        d.key("esc");
        d.wait(1.0);
        assert_eq!(d.hunts(), [None]);
        // Si aún no se había empezado, no hay nada que dejar.
        d.key("ctrl+f");
        d.write("p");
        d.key("esc");
        d.wait(1.0);
        assert_eq!(d.hunts(), []);
    }

    #[test]
    fn se_ve_segun_llega() {
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "no");
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Going);
        assert_eq!((d.says(), d.b.tab().stage(d.now)), (r"nota.txt dos\nota2.txt".into(), Stage::Begun));
        let late = d.hunted.clone();
        finds(&mut d, &[r"dos\tres\notas"], Stage::Done);
        assert_eq!((d.says(), d.b.tab().stage(d.now)), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), Stage::Done));
        // Lo que llega cuando ya se ha acabado no cuenta.
        d.hunted = late;
        finds(&mut d, &[r"dos\nota9"], Stage::Going);
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![hunt("no")]));
    }

    /// Si no cabe todo, para lo que lleve más hay que volver a buscar.
    #[test]
    fn si_hay_demasiados() {
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "n");
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Full);
        d.hunts();
        d.wait(1.0);
        assert_eq!((d.hunts(), d.b.tab().stage(d.now)), (vec![], Stage::Full));
        d.write("o");
        d.wait(0.3);
        assert_eq!(d.hunts(), [hunt("no")]);
        // También si se ha escrito mientras se buscaba.
        d.write("t");
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Full);
        assert_eq!(d.hunts(), [hunt("not")]);
    }

    #[test]
    fn cada_pestaña_busca_lo_suyo() {
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "no");
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Going);
        d.hunts();
        // Solo se busca en la que se ve.
        d.key("ctrl+t");
        d.arrive();
        assert_eq!(d.hunts(), [None]);
        d.key("ctrl+tab");
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt".into(), vec![hunt("no")]));
        d.seek();
        assert_eq!(d.says(), r"nota.txt dos\nota2.txt dos\tres\notas");
        // Si había acabado, no hace falta otra vez.
        d.keys("ctrl+tab ctrl+tab");
        d.arrive();
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![]));
        // Al cerrarla se deja.
        seek(&mut d, "p");
        d.hunts();
        d.key("ctrl+w");
        assert_eq!((d.path(), d.hunts()), ("inicio".into(), vec![None]));
        // En el inicio no hay carpetas de dentro.
        d.arrive();
        seek(&mut d, "d");
        assert_eq!((d.hunts(), d.says()), (vec![], r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\ D:\".into()));
    }

    #[test]
    fn al_volver_se_ve_lo_encontrado() {
        let mut d = sought("no");
        d.keys("enter end enter");
        assert_eq!((d.path(), d.says(), d.hunts()), (r"C:\uno\dos\tres\notas".into(), "".into(), vec![]));
        d.slow = true;
        d.key("alt+left");
        assert_eq!(d.hunts(), []);
        d.take(r"C:\uno\dos\nota2.txt");
        d.arrive();
        // Al momento, como estaba, y se busca otra vez.
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt [dos\tres\notas*]".into(), vec![hunt("no")]));
        d.seek();
        assert_eq!(d.says(), r"nota.txt [dos\tres\notas*]");
        // Mientras se va a otra ya no se busca en esta.
        seek(&mut d, "n");
        d.hunts();
        d.go(r"D:\");
        assert_eq!(d.hunts(), [None]);
        // Si no se puede abrir, tampoco se busca.
        d.broken.insert(r"C:\uno".into(), Trouble::Denied);
        d.key("alt+left");
        d.arrive();
        d.wait(1.0);
        assert_eq!((d.path(), d.says(), d.hunts()), (r"C:\uno".into(), "".into(), vec![]));
        d.broken.clear();
        d.key("f5");
        d.arrive();
        assert_eq!(d.hunts(), [hunt("n")]);
    }

    /// Lo que cambian otros programas en las de dentro se ve al buscar otra vez.
    #[test]
    fn volver_a_mirar_es_buscar_otra_vez() {
        let mut d = sought("no");
        d.add(r"C:\uno\dos", "nota3.txt");
        d.take(r"C:\uno\dos\nota2.txt");
        d.add(r"C:\uno", "nota1.txt");
        d.arrive();
        d.wait(1.0);
        assert_eq!((d.says(), d.hunts()), (r"nota1.txt nota.txt dos\nota2.txt dos\tres\notas".into(), vec![]));
        d.key("f5");
        let list = r"nota1.txt nota.txt dos\tres\notas dos\nota3.txt";
        assert_eq!((d.says().as_str(), d.hunts()), (list, vec![hunt("no")]));
        // Escribir otra vez dónde se está es lo mismo.
        d.keys("ctrl+l enter");
        assert_eq!(d.hunts(), [hunt("no")]);
        // A medias, se empieza de nuevo.
        d.slow = true;
        d.keys("f5");
        d.arrive();
        d.hunts();
        d.key("f5");
        assert_eq!((d.says().as_str(), d.hunts()), (list, vec![None]));
        d.arrive();
        assert_eq!(d.hunts(), [hunt("no")]);
    }

    #[test]
    fn lo_escondido_se_busca_si_se_ve() {
        let mut d = desk();
        d.put(r"C:\uno\.git", Thing { is_folder: true, bits: HIDDEN, ..Thing::default() });
        d.add(r"C:\uno\.git", "nota7");
        d.put(r"C:\uno\dos\nota8", Thing { bits: HIDDEN, ..Thing::default() });
        seek(&mut d, "no");
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![hunt("no")]));
        d.act(Act::Hidden);
        let mut wide = hunt("no");
        wide.as_mut().unwrap().what.hidden = true;
        assert_eq!(
            (d.says(), d.hunts()),
            (r"nota.txt dos\nota2.txt dos\tres\notas .git\nota7 dos\nota8".into(), vec![wide])
        );
        // Lo de una escondida deja de verse, aunque ello no lo esté.
        d.act(Act::Hidden);
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\nota2.txt dos\tres\notas".into(), vec![hunt("no")]));
    }

    /// Mientras el ratón tiene algo cogido o lleva algo, la lista no se mueve.
    #[test]
    fn con_el_raton_ocupado_se_espera() {
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "no");
        let own = d.place(&Act::Item(0));
        d.down(own, false, false);
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Going);
        finds(&mut d, &[r"dos\tres\notas"], Stage::Done);
        assert_eq!(d.says(), "[nota.txt*]");
        d.up();
        assert_eq!(
            (d.says(), d.b.tab().stage(d.now)),
            (r"[nota.txt*] dos\nota2.txt dos\tres\notas".into(), Stage::Done)
        );
        // También mientras algo pasa por encima.
        d.key("f5");
        d.arrive();
        d.b.enter(crate::drag::Load { paths: all(&[r"D:\x"]), copies: true, ..Default::default() });
        d.add(r"C:\uno\dos", "nota3");
        d.seek();
        assert_eq!(d.says(), r"[nota.txt*] dos\nota2.txt dos\tres\notas");
        d.b.off(&d.kit());
        assert_eq!(d.says(), r"[nota.txt*] dos\nota2.txt dos\tres\notas dos\nota3");
    }

    // ---------------------------------------------------------------- lo que se hace con lo encontrado

    #[test]
    fn borrar_uno_y_deshacerlo() {
        let mut d = sought("no");
        d.keys("enter down delete");
        assert_eq!(d.asks(), [binned(&[r"C:\uno\dos\nota2.txt"])]);
        // Se va al momento, sin buscar otra vez.
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\tres\notas*".into(), vec![]));
        assert_eq!(d.told(), "«nota2.txt» está en la Papelera | Deshacer");
        // Al volver hay que encontrarlo, y queda elegido.
        d.key("ctrl+z");
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\tres\notas [dos\nota2.txt*]".into(), vec![hunt("no")]));
        // Con todo lo que lleva una carpeta.
        d.keys("ctrl+f ctrl+a");
        seek(&mut d, "t");
        assert_eq!(d.says(), r"nota.txt dos\tres\notas [dos\nota2.txt*] dos\otra dos\tres");
        d.keys("enter end delete");
        assert_eq!(d.says(), r"nota.txt dos\nota2.txt dos\otra*");
    }

    /// De lo que vuelve queda elegido lo que se vea, aunque lo demás no lleve lo que ahora se busca.
    #[test]
    fn deshacer_lo_que_solo_se_ve_en_parte() {
        let mut d = sought("no");
        d.keys("enter home shift+down delete");
        assert_eq!(d.says(), r"dos\tres\notas*");
        seek(&mut d, "a.t");
        assert_eq!(d.says(), "");
        d.keys("enter ctrl+z");
        assert_eq!(d.says(), "[nota.txt*]");
    }

    #[test]
    fn cambiar_el_nombre_de_uno() {
        let mut d = sought("no");
        d.frozen = true;
        d.keys("enter down f2");
        // Solo se escribe el nombre. La carpeta en la que está no se toca.
        assert_eq!(d.field(Field::Name), "[nota2].txt");
        d.write("nota5");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\dos\nota2.txt", "nota5.txt")]);
        // Se lee al momento, aunque Windows aún no haya acabado y se vuelva a leer la carpeta.
        d.arrive();
        assert_eq!((d.b.label(1), d.b.path(1).unwrap()), ("nota5.txt", r"C:\uno\dos\nota5.txt".into()));
        // Al acabar no hace falta leerla otra vez.
        d.slow = true;
        d.finish();
        assert_eq!((d.says(), d.b.label(1)), (r"nota.txt [dos\nota5.txt*] dos\tres\notas".into(), "nota5.txt"));
        assert_eq!((d.hunts(), d.b.tab().renamed.len(), d.note()), (vec![], 0, ""));
        d.slow = false;
        d.key("ctrl+z");
        d.finish();
        assert_eq!((d.says(), d.hunts()), (r"nota.txt [dos\nota2.txt*] dos\tres\notas".into(), vec![]));
        // Si deja de llevar lo que se busca, se va.
        call(&mut d, "f2", "z");
        assert_eq!((d.says(), d.b.label(1)), (r"nota.txt [dos\nota2.txt*] dos\tres\notas".into(), "z.txt"));
        d.finish();
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\tres\notas*".into(), vec![]));
    }

    fn call(d: &mut Desk, keys: &str, name: &str) {
        d.keys(keys);
        d.write(name);
        d.key("enter");
    }

    /// Varios, cada uno en su carpeta. Siguen elegidos los que se vean.
    #[test]
    fn cambiar_el_nombre_de_varios() {
        let mut d = sought("no");
        d.keys("enter home shift+end f2 home");
        d.write("mi ");
        d.key("enter");
        let own = r"dos\tres\notas>dos\tres\mi notas, dos\nota2.txt>dos\mi nota2.txt, nota.txt>mi nota.txt";
        assert_eq!(d.asks(), [put(r"C:\uno", own)]);
        let list = r"[mi nota.txt] [dos\mi nota2.txt] [dos\tres\mi notas*]";
        assert_eq!((d.says().as_str(), d.hunts()), (list, vec![]));
        d.key("ctrl+z");
        assert_eq!((d.says().as_str(), d.hunts()), (r"[nota.txt*] [dos\nota2.txt] [dos\tres\notas]", vec![]));
        // Dos dejan de llevar lo que se busca.
        d.keys("ctrl+down f2 home shift+right shift+right shift+right shift+right");
        assert_eq!(d.field(Field::Name), "[nota]2.txt");
        d.write("casa");
        d.key("enter");
        assert_eq!(d.asks().pop(), Some(put(r"C:\uno", r"dos\nota2.txt>dos\casa2.txt, nota.txt>casa.txt")));
        assert_eq!((d.says().as_str(), d.hunts()), (r"[dos\tres\notas*]", vec![]));
        d.key("ctrl+z");
        assert_eq!((d.says().as_str(), d.hunts()), (r"[nota.txt*] [dos\nota2.txt] dos\tres\notas", vec![]));
        d.key("ctrl+y");
        assert_eq!((d.says().as_str(), d.hunts()), (r"dos\tres\notas*", vec![]));
    }

    /// Una carpeta y lo que tiene dentro, a la vez: primero lo de dentro, que después está en otra ruta.
    #[test]
    fn cambiar_el_nombre_de_una_carpeta_y_de_lo_de_dentro() {
        let mut d = sought("o");
        d.keys("enter end shift+home f2 home");
        d.write("x");
        d.frozen = true;
        d.key("enter");
        let own = [
            r"dos\tres\notas>dos\tres\xnotas, dos\nota2.txt>dos\xnota2.txt, dos\otra>dos\xotra",
            "dos>xdos, nota.txt>xnota.txt",
        ];
        assert_eq!(d.asks(), [put(r"C:\uno", &own.join(", "))]);
        // Mientras tanto se le empieza a cambiar otra vez a uno de los de dentro.
        d.keys("end f2");
        assert_eq!(d.field(Field::Name), "[xnotas]");
        d.write("nota9");
        d.finish();
        let list = r"xdos xnota.txt xdos\xnota2.txt xdos\xotra [xdos\tres\xnotas*]";
        assert_eq!((d.says().as_str(), d.field(Field::Name), d.hunts()), (list, "nota9".into(), vec![]));
        d.key("enter");
        assert_eq!(d.asks(), [put(r"C:\uno", r"xdos\tres\xnotas>xdos\tres\nota9")]);
        d.finish();
        d.keys("ctrl+z");
        d.finish();
        d.keys("ctrl+z");
        d.finish();
        let list = r"[dos*] [nota.txt] [dos\nota2.txt] [dos\otra] [dos\tres\notas]";
        assert_eq!((d.says().as_str(), d.hunts()), (list, vec![]));
        d.keys("ctrl+y");
        d.finish();
        let list = r"[xdos*] [xnota.txt] [xdos\xnota2.txt] [xdos\xotra] [xdos\tres\xnotas]";
        assert_eq!((d.says().as_str(), d.hunts()), (list, vec![]));
    }

    /// Lo que no se puede poner sigue como estaba.
    #[test]
    fn el_que_no_se_puede_cambiar() {
        let mut d = sought("o");
        d.frozen = true;
        let taken = |name: &str| format!("Ya hay otro que se llama «{name}» en la misma carpeta");
        // Lo que se ve en la suya ya se sabe. En otra puede haber uno igual.
        call(&mut d, "enter end up f2", "nota2.txt");
        assert_eq!((d.asks(), d.note()), (vec![], taken("nota2.txt").as_str()));
        d.key("esc");
        call(&mut d, "end f2", "nota2.txt");
        assert_eq!((d.asks(), d.b.label(4)), (vec![renamed(r"C:\uno\dos\tres\notas", "nota2.txt")], "nota2.txt"));
        d.finish();
        // Lo demás lo dice Windows.
        call(&mut d, "f2", "pan");
        d.refuse(No::There);
        let list = r"dos nota.txt dos\nota2.txt dos\otra [dos\tres\nota2.txt*]";
        assert_eq!((d.says().as_str(), d.b.label(4), d.b.tab().renamed.len()), (list, "nota2.txt", 0));
        assert_eq!(d.note(), taken("pan"));
        d.b.note = None;
        call(&mut d, "f2 ctrl+a", "con");
        assert_eq!(d.note(), "Windows se reserva el nombre «con»");
        d.key("esc");
        // De uno raro se dice solo cómo se llama.
        d.put(r"C:\uno\dos\otro.", Thing { odd: true, ..Thing::default() });
        d.key("f5");
        d.keys("end enter");
        assert_eq!(d.note(), "Windows no admite el nombre de «otro.». Cámbiaselo para poder usarlo");
    }

    /// Lo encontrado sigue a su carpeta, y también lo que se le estuviera haciendo.
    #[test]
    fn cambiar_el_nombre_de_su_carpeta() {
        let mut d = sought("o");
        assert_eq!(d.says(), r"dos nota.txt dos\nota2.txt dos\otra dos\tres\notas");
        d.frozen = true;
        call(&mut d, "enter f2", "mas");
        call(&mut d, "down down f2", "nota4");
        d.keys("end f2");
        d.write("nuevo");
        d.finish();
        assert_eq!((d.b.label(1), d.b.path(1).unwrap()), ("nota4.txt", r"C:\uno\mas\nota4.txt".into()));
        assert_eq!((d.field(Field::Name), d.b.tab().renamed.len()), ("nuevo".into(), 1));
        d.asks();
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\mas\tres\notas", "nuevo")]);
        // Cuando le ha tocado ya no estaba donde se había dicho.
        d.finish();
        assert_eq!((d.b.label(1), d.b.path(1).unwrap()), ("nota2.txt", r"C:\uno\mas\nota2.txt".into()));
        d.finish();
        assert_eq!((d.says(), d.hunts()), (r"nota.txt mas\nota2.txt mas\otra [mas\tres\nuevo*]".into(), vec![]));
        assert_eq!(d.b.tab().renamed.len(), 0);
        // Si se borra, se deja de escribir.
        d.key("f2");
        d.b.throw(all(&[r"C:\uno\mas\tres"]), false, d.now);
        d.serve();
        d.finish();
        assert_eq!((d.says(), d.b.focus), (r"nota.txt mas\nota2.txt mas\otra*".into(), Focus::List));
    }

    /// Lo de dentro que aún no lleva su nombre nuevo cuando ya ha cambiado el de su carpeta.
    #[test]
    fn uno_que_no_ha_cambiado_y_su_carpeta_si() {
        for again in [false, true] {
            let mut d = sought("o");
            d.frozen = true;
            call(&mut d, "enter f2", "mas");
            call(&mut d, "down down f2", "nota4");
            if again {
                d.key("f2");
            }
            d.finish();
            assert_eq!((d.b.label(1), d.b.path(1).unwrap()), ("nota4.txt", r"C:\uno\mas\nota4.txt".into()));
            // Ya se llama así: no hay nada que cambiar.
            d.asks();
            if again {
                d.key("enter");
            }
            assert_eq!(d.asks(), []);
        }
    }

    /// Lo que pasa en la carpeta de otra pestaña no es de la que se ve, aunque dentro se llamen igual.
    #[test]
    fn dos_que_se_llaman_igual() {
        let mut d = sought("o");
        d.add(r"D:\otra", "dos/");
        d.add(r"D:\otra\dos", "nota2.txt");
        d.frozen = true;
        call(&mut d, "enter f2", "mas");
        d.asks();
        d.key("ctrl+t");
        d.go(r"D:\otra");
        seek(&mut d, "nota2");
        d.keys("enter f2");
        d.finish();
        d.write("x");
        d.key("enter");
        assert_eq!(
            (d.says(), d.asks().pop()),
            (r"[dos\nota2.txt*]".into(), Some(renamed(r"D:\otra\dos\nota2.txt", "x.txt")))
        );
        // Tampoco el que se está poniendo.
        d.key("ctrl+tab");
        d.b.throw(all(&[r"C:\uno\dos"]), false, d.now);
        d.serve();
        d.end_one(1, None);
        d.key("ctrl+tab");
        assert_eq!(d.b.label(0), "x.txt");
    }

    /// Lo que ahora está en otra de las de dentro hay que encontrarlo.
    #[test]
    fn mover_a_una_de_dentro() {
        let mut d = sought("no");
        d.b.drop_in(r"C:\uno\dos\tres".into(), all(&[r"C:\uno\nota.txt"]), true, &d.kit());
        d.serve();
        assert_eq!((d.says(), d.hunts()), (r"dos\nota2.txt dos\tres\notas dos\tres\nota.txt".into(), vec![hunt("no")]));
        // De una de dentro a otra, no.
        d.b.drop_in(r"C:\uno\dos\tres".into(), all(&[r"C:\uno\dos\nota2.txt"]), true, &d.kit());
        d.serve();
        assert_eq!((d.says(), d.hunts()), (r"dos\tres\nota2.txt dos\tres\notas dos\tres\nota.txt".into(), vec![]));
        // Y a la propia, se ve en ella. Lo que se buscaba se quita, por si no se viera.
        d.b.drop_in(r"C:\uno".into(), all(&[r"C:\uno\dos\tres\nota.txt"]), true, &d.kit());
        d.serve();
        assert_eq!((d.says(), d.hunts()), ("dos [nota.txt*]".into(), vec![]));
    }

    /// Lo que se hace en una pestaña se ve en las demás.
    #[test]
    fn en_otra_pestaña() {
        let mut d = sought("no");
        d.act(Act::Beside(at(r"C:\uno\dos")));
        d.key("ctrl+tab");
        d.keys("home down delete");
        assert_eq!(d.asks(), [binned(&[r"C:\uno\dos\nota2.txt"])]);
        d.key("ctrl+tab");
        assert_eq!((d.says(), d.hunts()), (r"nota.txt dos\tres\notas".into(), vec![]));
        // También lo que se verá al volver.
        d.keys("enter end enter ctrl+tab");
        d.keys("home f2");
        d.write("cuatro");
        d.key("enter");
        d.key("ctrl+tab");
        // La carpeta en la que se estaba ya no está.
        assert_eq!(d.path(), r"C:\uno\dos");
        d.slow = true;
        d.key("alt+left");
        d.arrive();
        assert_eq!(d.says(), r"nota.txt dos\cuatro\notas");
    }

    /// Si cambia algo mientras se busca, se busca otra vez: puede que ya se hubiera pasado por ahí.
    #[test]
    fn un_encargo_mientras_se_busca() {
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "no");
        finds(&mut d, &[r"dos\nota2.txt"], Stage::Going);
        d.hunts();
        d.keys("enter end delete");
        assert_eq!((d.says(), d.hunts()), ("nota.txt*".into(), vec![hunt("no")]));
        d.arrive();
        d.seek();
        assert_eq!((d.says(), d.hunts()), (r"nota.txt* dos\tres\notas".into(), vec![]));
        // Lo que acaba mientras el ratón tiene algo cogido espera.
        d.frozen = true;
        d.keys("end delete");
        let own = d.place(&Act::Item(0));
        d.down(own, false, false);
        d.finish();
        assert_eq!(d.says(), r"[nota.txt*] dos\tres\notas");
        d.up();
        assert_eq!(d.says(), "[nota.txt*]");
        // Aunque aún no se hubiera encontrado nada.
        let mut d = desk();
        d.slow = true;
        seek(&mut d, "no");
        d.hunts();
        d.keys("enter delete");
        assert_eq!(d.hunts(), [hunt("no")]);
    }

    /// Lo de dentro de una que se está llevando va con ella.
    #[test]
    fn lo_que_va_con_su_carpeta_se_ve_apagado() {
        let mut d = sought("o");
        d.frozen = true;
        d.keys("enter delete");
        let faint: Vec<_> = (0..5).map(|i| d.b.is_cut(i)).collect();
        assert_eq!(
            (d.says().as_str(), faint),
            (r"[dos*] nota.txt dos\nota2.txt dos\otra dos\tres\notas", vec![true, false, true, true, true])
        );
        d.asks();
        // Y no se borra otra vez.
        d.keys("end delete");
        assert_eq!((d.asks(), d.b.focus), (vec![], Focus::List));
    }
}
