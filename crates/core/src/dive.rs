//! Buscar por el nombre en todas las carpetas que hay dentro de una: por cuál se sigue, qué vale y cada cuánto se cuenta
//! lo encontrado. Leer cada una le toca a quien lo usa.

use crate::folder::{Draft, Raw};
use crate::tab::{Sought, Stage};

/// Lo más que se encuentra. Con más no se puede hacer nada a mano.
const MOST: usize = 10_000;
/// Los segundos que pasan hasta contar lo primero. Después cada vez son el doble, hasta [`LATE`]: con mucho encontrado,
/// ponerlo en su orden ya cuesta.
const SOON: f64 = 0.05;
const LATE: f64 = 0.5;

/// Un recorrido. En cada carpeta en la que se entra hay que decir lo que se ve y, al acabar, que se sale.
pub struct Dive {
    what: Sought,
    /// Cómo se llama el tipo de las carpetas.
    kind: String,
    /// Aquellas en las que se entra, en su orden, y sus nombres, uno detrás de otro. La primera es la de partida.
    folders: Vec<Folder>,
    names: String,
    /// En cuántas se ha entrado.
    entered: usize,
    /// Lo que cuenta de lo que hay en la última.
    here: Vec<Seen>,
    /// Lo encontrado que aún no se ha contado, cuánto va en total y cuánto iba la última vez.
    found: Draft,
    many: usize,
    told: usize,
    is_full: bool,
    /// Desde cuándo se puede contar, y lo que se ha esperado para eso.
    at: f64,
    pause: f64,
}

#[derive(Default)]
struct Folder {
    /// En cuál está.
    up: u32,
    /// Dónde empieza su nombre.
    name: u32,
    long: u16,
}

struct Seen {
    name: String,
    given: Option<String>,
    /// Lo demás que se sabe de él.
    raw: Raw<'static>,
    fits: bool,
    /// Se va a entrar en ella.
    is_open: bool,
}

impl Dive {
    /// `kind`, cómo se llama el tipo de las carpetas.
    pub fn new(what: Sought, kind: &str) -> Self {
        Self {
            what,
            kind: kind.into(),
            folders: vec![Folder::default()],
            names: String::new(),
            entered: 0,
            here: vec![],
            found: Draft::new(kind),
            many: 0,
            told: 0,
            is_full: false,
            at: SOON,
            pause: SOON,
        }
    }

    /// Entra en la siguiente carpeta y da su ruta desde la de partida, que es la primera. Ninguna si no quedan, o si ya se
    /// ha encontrado demasiado.
    pub fn enter(&mut self) -> Option<String> {
        if self.is_full || self.entered == self.folders.len() {
            return None;
        }
        self.entered += 1;
        Some(self.way())
    }

    /// Por dónde se va a la carpeta en la que se está.
    fn way(&self) -> String {
        let mut names = vec![];
        let mut at = self.entered - 1;
        while at != 0 {
            let f = &self.folders[at];
            names.push(&self.names[f.name as usize..][..f.long as usize]);
            at = f.up as usize;
        }
        names.reverse();
        names.join("\\")
    }

    /// Algo que hay en ella. `is_shut`, si es una carpeta en la que no se puede entrar. Dice si hay que seguir mirando.
    pub fn see(&mut self, r: Raw, is_shut: bool) -> bool {
        if !self.what.sees(r.bits) {
            return true;
        }
        // Lo de la de partida ya se ve en la lista.
        let fits = self.entered > 1 && r.fits(&self.what.text);
        let is_open = r.folder && !r.odd && !is_shut;
        if fits && self.many == MOST {
            self.is_full = true;
            return false;
        }
        if fits || is_open {
            self.many += usize::from(fits);
            let Raw { name, given, odd, folder, bits, size, changed, made } = r;
            let raw = Raw { name: "", given: None, odd, folder, bits, size, changed, made };
            self.here.push(Seen { name: name.into(), given: given.map(String::from), raw, fits, is_open });
        }
        true
    }

    /// Ya se ha visto todo lo que hay en ella. `key`, como en [`Draft::finish`].
    pub fn leave(&mut self, key: impl Fn(&str, &mut Vec<u8>)) {
        let mut here = std::mem::take(&mut self.here);
        here.sort_by_cached_key(|s| {
            let mut by = vec![];
            key(s.given.as_ref().unwrap_or(&s.name), &mut by);
            (!s.raw.folder, by)
        });
        let way = self.way();
        for s in here {
            if s.fits {
                let name = format!(r"{way}\{}", s.name);
                self.found.add(Raw { name: &name, given: s.given.as_deref(), ..s.raw });
            }
            if s.is_open {
                let (up, name, long) = (self.entered as u32 - 1, self.names.len() as u32, s.name.len() as u16);
                self.names.push_str(&s.name);
                self.folders.push(Folder { up, name, long });
            }
        }
    }

    /// Lo encontrado desde la última vez, si ya toca contarlo. `now`, los segundos que se lleva buscando.
    pub fn batch(&mut self, now: f64) -> Option<Draft> {
        if now < self.at || self.many == self.told {
            return None;
        }
        self.pause = (self.pause * 2.0).min(LATE);
        (self.at, self.told) = (now + self.pause, self.many);
        Some(std::mem::replace(&mut self.found, Draft::new(&self.kind)))
    }

    /// Lo que falta por contar, y cómo ha acabado.
    pub fn end(self) -> (Draft, Stage) {
        (self.found, if self.is_full { Stage::Full } else { Stage::Done })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::tests::{ALL, UP, clock, file, folder, key, named};
    use crate::folder::{HIDDEN, Listing, SYSTEM, Show, Wanted};
    use crate::route;
    use crate::text::tests::Dice;
    use std::collections::{BTreeMap, HashMap};

    /// Lo que hay en cada carpeta, por su ruta desde la de partida, y si no se puede entrar.
    type Disk<'a> = BTreeMap<String, Vec<(Raw<'a>, bool)>>;

    /// Cada carpeta con lo que tiene. Las de dentro acaban en «/».
    fn disk<'a>(all: &[(&str, &'a str)]) -> Disk<'a> {
        let raw = |name: &'a str| (name.strip_suffix('/').map_or(file(name), folder), false);
        all.iter().map(|(path, names)| (path.to_string(), names.split(' ').map(raw).collect())).collect()
    }

    /// Los de una carpeta, para cambiarles algo.
    fn at<'d, 'a>(d: &'d mut Disk<'a>, folder: &str, name: &str) -> &'d mut (Raw<'a>, bool) {
        d.get_mut(folder).unwrap().iter_mut().find(|r| r.0.name == name).unwrap()
    }

    fn what(text: &str) -> Sought {
        Sought { text: Wanted::new(text), hidden: false, guarded: false }
    }

    /// Por dónde se pasa, lo que se encuentra y cómo acaba.
    fn dive(d: &Disk, what: &Sought) -> (Vec<String>, Listing, Stage) {
        let (mut dive, mut ways) = (Dive::new(what.clone(), "Carpeta"), vec![]);
        while let Some(way) = dive.enter() {
            let all = d.get(&way).unwrap_or_else(|| panic!("no hay ninguna «{way}»"));
            let _ = all.iter().all(|(r, is_shut)| dive.see(*r, *is_shut));
            dive.leave(key);
            ways.push(way);
        }
        let (found, stage) = dive.end();
        (ways, found.found(named, key), stage)
    }

    fn names(l: &Listing) -> Vec<&str> {
        (0..l.len() as u32).map(|i| l.name(i)).collect()
    }

    fn finds(d: &Disk, text: &str) -> String {
        names(&dive(d, &what(text)).1).join(" ")
    }

    #[test]
    fn primero_las_mas_cercanas() {
        let d = disk(&[
            ("", "nota.txt b/ a10/ a2/"),
            ("a10", "nota20.txt nota3.txt pan"),
            ("a2", "c/ nota1.txt pan nota/"),
            (r"a2\c", "Nota7.txt"),
            (r"a2\nota", "otra"),
            ("b", "nota5.txt"),
        ]);
        let (ways, found, stage) = dive(&d, &what("nota"));
        assert_eq!(ways, ["", "a2", "a10", "b", r"a2\c", r"a2\nota"]);
        // Las de cada una, como se ven en ella. Las de la carpeta de partida ya están en la lista.
        let all = [r"a2\nota", r"a2\nota1.txt", r"a10\nota3.txt", r"a10\nota20.txt", r"b\nota5.txt", r"a2\c\Nota7.txt"];
        assert_eq!((names(&found), stage), (all.to_vec(), Stage::Done));
        assert!(found.is_folder(0) && !found.is_folder(1) && found.is_deep(0));
        assert_eq!((found.kind(0).name.as_str(), found.kind(1).name.as_str()), ("Carpeta", "Documento de texto"));
        assert_eq!(dive(&disk(&[("", "nota.txt")]), &what("nota")).1.len(), 0);
    }

    #[test]
    fn donde_no_se_entra() {
        let mut d = disk(&[("", "a/ b/ c/ d/ e/"), ("a", "x"), ("b", "x"), ("c", "x"), ("d", "x x2/"), (r"d\x2", "x")]);
        // En un acceso que lleva a otro sitio, o en lo que está solo en la nube.
        at(&mut d, "", "a").1 = true;
        // En las que Windows no encontraría por su nombre.
        at(&mut d, "", "b").0.odd = true;
        at(&mut d, "", "c").0.bits = HIDDEN;
        at(&mut d, "", "e").0.bits = HIDDEN | SYSTEM;
        (at(&mut d, "d", "x2").0.odd, at(&mut d, "d", "x").0.bits) = (true, HIDDEN);
        d.insert("e".into(), vec![(file("x"), false)]);
        // Pero salen si se buscan.
        assert_eq!(finds(&d, "x"), r"d\x2");
        let with = |hidden, guarded| names(&dive(&d, &Sought { hidden, guarded, ..what("x") }).1).join(" ");
        assert_eq!([with(true, false), with(true, true)], [r"c\x d\x2 d\x", r"c\x d\x2 d\x e\x"]);
        assert_eq!(with(false, true), r"d\x2");
    }

    #[test]
    fn lo_que_se_apunta_de_cada_uno() {
        let mut d = disk(&[("", "a/"), ("a", "Users/ f.txt")]);
        at(&mut d, "a", "Users").0.given = Some("Usuarios");
        at(&mut d, "a", "f.txt").0 = Raw { odd: true, bits: SYSTEM, size: 7, changed: 8, made: 9, ..file("f.txt") };
        d.insert(r"a\Users".into(), vec![]);
        // Por cualquiera de sus dos nombres.
        for text in ["user", "usua"] {
            let (_, found, _) = dive(&d, &what(text));
            assert_eq!((names(&found), found.label(0, ALL)), (vec![r"a\Users"], "Usuarios"));
        }
        let (_, found, _) = dive(&d, &what("f"));
        let f = found.at(0);
        assert_eq!((f.odd, f.bits, f.size, f.changed, f.made), (true, SYSTEM, 7, 8, 9));
        // Se ordenan por el que se lee.
        let d = [("", folder("a")), ("a", Raw { given: Some("Z"), ..folder("a x") }), ("a", folder("b x"))];
        let mut all = Disk::new();
        d.into_iter().for_each(|(path, r)| all.entry(path.into()).or_default().push((r, false)));
        [r"a\a x", r"a\b x"].iter().for_each(|p| _ = all.insert(p.to_string(), vec![]));
        assert_eq!(dive(&all, &what("x")).0, ["", "a", r"a\b x", r"a\a x"]);
    }

    #[test]
    fn hasta_que_hay_demasiado() {
        let many = |n: usize| (0..n).map(|n| format!("{n}")).collect::<Vec<_>>();
        let (first, second) = (many(6000), many(4000));
        let with = |more: &[&'static str]| {
            let mut d = disk(&[("", "a/ b/ c/"), ("c", "otra/"), (r"c\otra", "nada")]);
            let files = |all: &[String]| -> Vec<(Raw<'static>, bool)> {
                all.iter().map(|n| (file(String::leak(n.clone())), false)).collect()
            };
            d.insert("a".into(), files(&first));
            d.insert("b".into(), files(&second));
            d.get_mut("b").unwrap().extend(more.iter().map(|n| (file(n), false)));
            d
        };
        // Justo los que caben.
        let any = what("*");
        let mut d = with(&[]);
        d.get_mut("c").unwrap().clear();
        let (ways, found, stage) = dive(&d, &any);
        assert_eq!((ways.join(" "), found.len(), stage), (" a b c".into(), 10_000, Stage::Done));
        // Con uno más ya no se mira en ningún sitio, aunque estuviera en otra carpeta.
        let (ways, found, stage) = dive(&with(&["z", "zz"]), &any);
        assert_eq!((ways.join(" "), found.len(), stage), (" a b".into(), 10_000, Stage::Full));
        let (ways, found, stage) = dive(&with(&[]), &any);
        assert_eq!((ways.join(" "), found.len(), stage), (" a b c".into(), 10_000, Stage::Full));
        // Lo que no vale no cuenta.
        let (ways, found, stage) = dive(&with(&["z"]), &what("nad"));
        assert_eq!((ways.len(), found.len(), stage), (5, 1, Stage::Done));
        let mut d = Dive::new(any, "");
        assert_eq!((d.enter(), d.see(folder("a"), false)), (Some(String::new()), true));
        d.leave(key);
        assert_eq!(d.enter().as_deref(), Some("a"));
        assert!((0..10_000).all(|_| d.see(file("x"), false)) && !d.see(file("x"), false));
    }

    #[test]
    fn cada_cuanto_se_cuenta() {
        let mut d = Dive::new(what("x"), "Carpeta");
        d.enter();
        (0..9).for_each(|n| _ = d.see(folder(["a", "b", "c", "d", "e", "f", "g", "h", "i"][n]), false));
        d.leave(key);
        assert_eq!(d.batch(9.0).map(|b| b.found(named, key).len()), None, "nada que contar");
        // Mira en otra, y dice si después toca contarlo.
        let mut look = |names: &[&str], now: f64| {
            d.enter().unwrap();
            names.iter().for_each(|n| _ = d.see(file(n), false));
            d.leave(key);
            d.batch(now).map(|b| b.found(named, key).len())
        };
        assert_eq!(look(&["x"], 0.049), None);
        assert_eq!(look(&["x", "no"], 0.05), Some(2));
        assert_eq!(look(&["x"], 0.149), None);
        // Cada vez se espera más.
        assert_eq!(look(&[], 0.151), Some(1));
        assert_eq!(look(&["x"], 0.35), None);
        assert_eq!(look(&["x"], 0.352), Some(2));
        // Hasta medio segundo. Si no se encuentra nada en mucho rato, lo primero se cuenta al momento.
        assert_eq!(look(&[], 5.0), None);
        assert_eq!(look(&["x"], 5.0), Some(1));
        assert_eq!(look(&["x"], 5.499), None);
        assert_eq!(d.batch(5.501).map(|b| b.found(named, key).len()), Some(1));
        assert_eq!(d.end().0.found(named, key).len(), 0);
    }

    /// Encuentra lo mismo que se vería si se pusiera todo en la lista.
    #[test]
    fn al_azar() {
        let pool = ["a", "B", "a.txt", "nota", "Ñu", "x\u{202E}fdp.exe", "10", "2", "z.lnk", "aux", "o."];
        for seed in 0..300 {
            let mut dice = Dice::new(seed);
            let (mut d, mut rest) = (Disk::new(), vec![String::new()]);
            while let Some(path) = rest.pop() {
                let mut all: Vec<(Raw, bool)> = vec![];
                for name in pool {
                    if dice.below(2) == 0 {
                        continue;
                    }
                    let raw = Raw {
                        name,
                        given: [None, None, None, Some("Otro nombre")][dice.below(4)],
                        odd: dice.below(5) == 0,
                        folder: dice.below(3) > 0,
                        bits: [0, 0, 0, HIDDEN, SYSTEM, HIDDEN | SYSTEM][dice.below(6)],
                        ..Raw::default()
                    };
                    all.push((raw, dice.below(5) == 0));
                }
                for (r, _) in &all {
                    if r.folder && d.len() + rest.len() < 60 {
                        rest.push(if path.is_empty() { r.name.into() } else { format!(r"{path}\{}", r.name) });
                    }
                }
                d.insert(path, all);
            }
            let text = ["a", "o", "nota", "xfdp", "*.txt", "otro", "n", "1", "nada", "a n"][dice.below(10)];
            let what = Sought { hidden: dice.below(2) == 0, guarded: dice.below(2) == 0, ..what(text) };
            // Las que se quedaron sin llenar están vacías.
            let open = |path: &str, r: &Raw| {
                let is_seen = r.bits & HIDDEN == 0 || what.hidden && (r.bits & SYSTEM == 0 || what.guarded);
                let mut ways = vec![];
                (is_seen && r.folder && !r.odd).then(|| ways.push(path.to_string()));
                ways
            };
            let mut paths: Vec<(String, Raw)> = vec![];
            let (mut ways, mut n) = (vec![String::new()], 0);
            while n < ways.len() {
                let path = ways[n].clone();
                n += 1;
                for (r, is_shut) in d.entry(path.clone()).or_default() {
                    let own = if path.is_empty() { r.name.into() } else { format!(r"{path}\{}", r.name) };
                    if !*is_shut {
                        ways.extend(open(&own, r));
                    }
                    if !path.is_empty() {
                        paths.push((own, *r));
                    }
                }
            }
            let (mut passed, found, stage) = dive(&d, &what);
            assert_eq!(stage, Stage::Done);
            let mut all = Draft::new("Carpeta");
            paths.iter().for_each(|(name, r)| all.add(Raw { name, ..*r }));
            let mut l = Listing::default();
            l.append(&all.found(named, key), &mut HashMap::new());
            let show = Show { hidden: what.hidden, guarded: what.guarded, exts: true };
            let shown = l.shown(UP, show, text, &clock(), true);
            let mut want: Vec<&str> = shown.all.iter().map(|i| l.name(*i)).collect();
            let mut got = names(&found);
            // De más cerca a más lejos.
            let deep = |path: &&str| path.matches('\\').count();
            assert!(got.is_sorted_by_key(deep));
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(got, want, "semilla {seed}: «{text}»");
            passed.sort_unstable();
            ways.sort_unstable();
            assert_eq!(passed, ways, "semilla {seed}");
            assert!(got.iter().all(|p| route::last(p) != *p));
        }
    }
}
