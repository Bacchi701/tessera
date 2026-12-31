//! Lo que se hace con los archivos: qué se encarga, qué ha pasado de verdad y cómo se deshace.
//!
//! Lo hace Windows, y aquí se decide a partir de lo que va contando. Nada de lo que se deshace se borra: lo que
//! sobra va a la Papelera.

use crate::folder::turns;
use crate::route;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Lo que se recuerda para deshacerlo: tantas cosas y, entre todas, tantos archivos.
const DEEDS: usize = 50;
const FILES: usize = 20_000;
/// Lo que se espera a que acabe lo último que se ha pedido antes de deshacer lo de antes.
const SOON: f64 = 2.0;

/// Un encargo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Job {
    /// Estos, a una carpeta.
    Copy {
        paths: Vec<String>,
        to: String,
    },
    Move {
        paths: Vec<String>,
        to: String,
    },
    /// Cada uno a su sitio y con su nombre. Sin de dónde, es una carpeta que hay que hacer si falta; sin a dónde, una
    /// que hay que quitar si está vacía.
    Put(Vec<(String, String)>),
    /// A la Papelera, o para siempre.
    Bin(Vec<String>),
    Erase(Vec<String>),
    /// Algo nuevo.
    Make {
        path: String,
        seed: Seed,
    },
    /// A una carpeta, lo que trae otro programa y aún no es ningún archivo: lo que haya en el portapapeles con ese
    /// número o, si no lleva ninguno, lo que se acaba de soltar.
    Take {
        to: String,
        moves: bool,
        clip: Option<u32>,
    },
    /// Un acceso directo en esa carpeta. A dónde lleva y cómo se llama se dice en el asistente de Windows.
    Link(String),
    /// Lo que llevan dentro esos comprimidos, cada uno a su lado: en una carpeta nueva que se llama como él o, si solo
    /// lleva una cosa, tal cual.
    Unpack(Vec<String>),
    /// Esos, que están en la misma carpeta, en un comprimido nuevo que queda con ellos. El nombre lo pone el primero.
    Pack(Vec<String>),
}

/// Con qué empieza lo que se crea.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seed {
    /// Es una carpeta.
    Folder,
    /// Un archivo sin nada dentro.
    Empty,
    /// Con eso.
    Bytes(Vec<u8>),
    /// Con lo mismo que ese otro archivo.
    Like(String),
}

/// En qué ha quedado un encargo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// Lo que se puede deshacer: dónde estaba cada cosa y dónde está. Si se ha creado, lo primero está vacío, y si es
    /// una carpeta que ya no está porque se ha juntado con otra, lo segundo. Lo de dentro de una que ha ido entera no
    /// se cuenta aparte.
    pub steps: Vec<(String, String)>,
    /// Dónde han quedado los pedidos que se han puesto encima de otro que ya estaba.
    pub over: Vec<String>,
    /// Los pedidos que se han quedado como estaban, porque se ha parado antes.
    pub left: Vec<String>,
    /// Los que ya no estaban.
    pub gone: Vec<String>,
    /// Y los que Windows confundiría con otros, por acabar en punto o en espacio.
    pub odd: Vec<String>,
    /// La persona no ha dejado que siguiera. De una carpeta que ha ido puede faltar algo.
    pub stopped: bool,
}

impl Outcome {
    /// Con lo que ha pasado después.
    pub fn then(mut self, next: Self) -> Self {
        self.steps.extend(next.steps);
        self.over.extend(next.over);
        self.left.extend(next.left);
        self.gone.extend(next.gone);
        self.odd.extend(next.odd);
        self.stopped |= next.stopped;
        self
    }

    /// Cómo se llama en esa carpeta lo que se había pedido llevar a ella.
    pub fn landed(&self, folder: &str) -> Vec<String> {
        let all = self.steps.iter().map(|s| &s.1).chain(&self.over).filter(|p| !p.is_empty());
        let own = all.filter(|p| route::parent(p).is_some_and(|f| route::is_same(f, folder)));
        own.map(|p| route::name(p).into()).collect()
    }

    fn is_nothing(&self) -> bool {
        self.steps.is_empty() && self.over.is_empty()
    }
}

/// Dónde está ahora lo que había en las carpetas de dentro de una, después de un encargo. Todo son rutas desde ella.
#[derive(Default)]
pub struct Trail {
    /// Dónde está lo que ha cambiado de sitio, si sigue dentro.
    to: HashMap<String, Option<String>>,
    /// Hay algo en ellas que antes no estaba.
    pub brings: bool,
}

impl Trail {
    pub fn new(folder: &str, job: &Job, out: &Outcome) -> Self {
        let is_deep = |path: &str| route::below(path, folder).is_some_and(|rest| rest.contains('\\'));
        // De lo que se copia y de los comprimidos, lo de antes sigue donde estaba.
        let keeps = matches!(job, Job::Copy { .. } | Job::Unpack(_));
        let is_new = |(from, to): &(String, String)| is_deep(to) && (keeps || !is_deep(from));
        let brings = out.stopped || out.steps.iter().any(is_new) || out.over.iter().any(|to| is_deep(to));
        let stays: HashSet<_> = out.left.iter().chain(&out.odd).collect();
        // Lo que se ha borrado sin pasar por la Papelera no lo dice nadie.
        let gone = match job {
            Job::Bin(paths) | Job::Erase(paths) => paths.as_slice(),
            _ => &[],
        };
        let gone = gone.iter().filter(|p| !stays.contains(p)).chain(&out.gone);
        let steps = if keeps { &[] } else { out.steps.as_slice() };
        let mut all = ends(steps);
        gone.for_each(|p| _ = all.entry(route::key(p)).or_default());
        let own = |(from, to): (&String, &Option<String>)| {
            let from = route::below(from, folder).filter(|rest| !rest.is_empty())?;
            Some((from.into(), to.as_ref().and_then(|to| route::below(to, folder)).map(String::from)))
        };
        Self { to: all.iter().filter_map(own).collect(), brings }
    }

    /// Todo sigue donde estaba.
    pub fn is_empty(&self) -> bool {
        self.to.is_empty()
    }

    /// Dónde está ahora uno de los de dentro, si sigue en alguna de ellas.
    pub fn of<'a>(&self, name: &'a str) -> Option<Cow<'a, str>> {
        nearest(name, |key| self.to.get(key)).map_or(Some(name.into()), |new| {
            let new = new.filter(|new| new.contains('\\'))?;
            Some(new.into())
        })
    }
}

/// A dónde ha ido a parar uno: lo que haya pasado con él o, si no, con la carpeta más cercana que lo lleva. `at` dice a
/// dónde ha ido cada cosa, si es que ha ido a alguna parte.
pub(crate) fn nearest<'a>(path: &str, at: impl Fn(&str) -> Option<&'a Option<String>>) -> Option<Option<String>> {
    let key = route::key(path);
    let ends = |text: &str| text.match_indices('\\').map(|(i, _)| i).chain([text.len()]).collect::<Vec<_>>();
    let mut all = ends(&key).into_iter().zip(ends(path)).rev();
    all.find_map(|(end, own)| Some(at(&key[..end])?.as_ref().map(|to| format!("{to}{}", &path[own..]))))
}

/// Dónde acaba lo que había en cada sitio, después de todos esos pasos. Uno puede ir a donde estaba otro antes.
pub(crate) fn ends(steps: &[(String, String)]) -> BTreeMap<String, Option<String>> {
    let mut all: BTreeMap<String, Option<String>> = BTreeMap::new();
    // Se empieza por el último, y así ya se sabe qué pasa después con lo que mueve cada uno.
    for (from, to) in steps.iter().rev().filter(|s| !s.0.is_empty()) {
        let (key, new) = (route::key(from), route::key(to));
        let end =
            if to.is_empty() { None } else { nearest(to, |key| all.get(key)).unwrap_or_else(|| Some(to.clone())) };
        // Lo de dentro que se mueve después lo hace con otra ruta.
        let inner = all.range(format!("{new}\\")..).map(|(path, _)| path);
        let inner: Vec<_> = inner.take_while(|path| path[..].starts_with(&new)).cloned().collect();
        for path in inner {
            let end = all.remove(&path).flatten();
            all.insert(format!("{key}{}", &path[new.len()..]), end);
        }
        all.remove(&new);
        all.insert(key, end);
    }
    all
}

/// Cuántas cosas cambian de sitio en esos pasos. Una puede hacerlo en más de uno.
fn moved(steps: &[(String, String)]) -> usize {
    let mut new = HashSet::new();
    let mut is_first = |(from, to): &&(String, String)| {
        let is_first = !new.remove(&route::key(from));
        new.insert(route::key(to));
        is_first
    };
    steps.iter().filter(|s| is_first(s)).count()
}

/// La carpeta en la que ha quedado todo, si es la misma.
fn common(steps: &[(String, String)]) -> Option<&str> {
    let mut all = steps.iter().filter_map(|(_, to)| route::parent(to));
    let first = all.next()?;
    all.all(|f| route::is_same(f, first)).then_some(first)
}

/// Está en la Papelera de alguna unidad.
pub fn is_binned(path: &str) -> bool {
    path.split('\\').any(|part| part.eq_ignore_ascii_case("$Recycle.Bin"))
}

/// Lo que va dentro de otra de las que se han pedido ya va con ella.
fn outermost(paths: &mut Vec<String>) {
    let all: HashSet<String> = paths.iter().map(|p| route::key(p)).collect();
    paths.retain(|p| {
        let up = route::key(p);
        let mut above = std::iter::successors(route::parent(&up), |f| route::parent(f));
        !above.any(|f| all.contains(f))
    });
}

impl Job {
    /// Sin lo que no hace falta pedir. Si no queda nada, nada.
    pub fn tidy(mut self) -> Option<Self> {
        match &mut self {
            Job::Move { paths, to } => {
                paths.retain(|p| !route::parent(p).is_some_and(|f| route::is_same(f, to)));
                outermost(paths);
            }
            Job::Bin(paths) | Job::Erase(paths) => outermost(paths),
            _ => {}
        }
        (self.many() > 0).then_some(self)
    }

    fn many(&self) -> usize {
        match self {
            Job::Copy { paths, .. } | Job::Move { paths, .. } | Job::Bin(paths) | Job::Erase(paths) => paths.len(),
            Job::Unpack(paths) | Job::Pack(paths) => paths.len(),
            Job::Put(all) => all.len(),
            Job::Make { .. } | Job::Take { .. } | Job::Link(_) => 1,
        }
    }

    /// Lo que lo deshace, si queda algo que deshacer.
    pub fn reverse(&self, out: &Outcome) -> Option<Job> {
        let steps = &out.steps;
        let to_bin = match self {
            Job::Erase(_) | Job::Take { .. } => return None,
            // Aunque se acabe de copiar o de crear, puede que ya lleve algo más.
            Job::Copy { .. } | Job::Make { .. } | Job::Link(_) | Job::Unpack(_) | Job::Pack(_) => true,
            // Lo que había salido de la Papelera vuelve a ella, y no se mete en su carpeta a mano, que no se vería.
            Job::Put(_) | Job::Move { .. } => steps.iter().any(|(from, _)| is_binned(from)),
            Job::Bin(_) => false,
        };
        let job = if to_bin {
            Job::Bin(steps.iter().map(|(_, to)| to.clone()).filter(|to| !to.is_empty()).collect())
        } else {
            // Empezando por lo último, que puede haber acabado dentro de lo primero.
            Job::Put(steps.iter().rev().map(|(from, to)| (to.clone(), from.clone())).collect())
        };
        job.tidy()
    }

    /// El mismo, solo con estos.
    fn only(mut self, left: &[String]) -> Self {
        let left: HashSet<&String> = left.iter().collect();
        match &mut self {
            Job::Copy { paths, .. } | Job::Move { paths, .. } | Job::Bin(paths) | Job::Erase(paths) => {
                paths.retain(|p| left.contains(p));
            }
            Job::Put(all) => all.retain(|(from, _)| left.contains(from)),
            _ => {}
        }
        self
    }

    /// Lo que se cuenta si no se ha hecho nada.
    pub fn nothing(&self) -> Outcome {
        let left = match self {
            Job::Copy { paths, .. } | Job::Move { paths, .. } | Job::Bin(paths) | Job::Erase(paths) => paths.clone(),
            Job::Unpack(paths) => paths.clone(),
            Job::Put(all) => all.iter().map(|(from, _)| from.clone()).collect(),
            Job::Make { .. } | Job::Take { .. } | Job::Link(_) | Job::Pack(_) => vec![],
        };
        Outcome { left, ..Outcome::default() }
    }

    /// El nombre que pone, si no hace otra cosa.
    pub fn new_name(&self) -> Option<&str> {
        let path = match self {
            Job::Make { path, .. } => path,
            Job::Put(all) => match all.as_slice() {
                [(from, to)]
                    if route::parent(from).zip(route::parent(to)).is_some_and(|(a, b)| route::is_same(a, b)) =>
                {
                    to
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(route::name(path))
    }

    /// De lo que se ha pedido, cuánto se ha hecho, y lo primero, si pueden no ser todas las cosas. Con `back`, lo que
    /// tiene vuelta: lo que se ha copiado encima de otro, no.
    fn done<'a>(&'a self, out: &'a Outcome, back: bool) -> Option<(usize, &'a String)> {
        let (paths, to) = match self {
            Job::Copy { paths, to } | Job::Move { paths, to } => (paths, to.as_str()),
            Job::Bin(paths) | Job::Erase(paths) | Job::Unpack(paths) => (paths, ""),
            Job::Put(_) => return out.steps.first().map(|(from, _)| (moved(&out.steps), from)),
            Job::Link(_) => return out.steps.first().map(|(_, to)| (1, to)),
            Job::Pack(paths) => return out.steps.first().and_then(|_| Some((paths.len(), paths.first()?))),
            Job::Make { .. } | Job::Take { .. } => return None,
        };
        let asked: HashSet<_> = paths.iter().map(|p| route::key(p)).collect();
        // Lo que lleva una carpeta que se ha juntado con otra es de la carpeta. Y lo que trae otro programa se pide por
        // donde acaba.
        let step = |(from, to): &(String, String)| {
            let (from, to) = (route::key(from), route::key(to));
            let mut up = std::iter::successors(Some(from.as_str()), |path| route::parent(path));
            up.find_map(|path| asked.get(path)).or_else(|| asked.get(&to)).map(String::as_str)
        };
        let steps: HashSet<_> = out.steps.iter().filter_map(step).collect();
        let over: HashSet<_> = out.over.iter().filter(|_| !back).map(|p| route::key(p)).collect();
        let is_done = |path: &&String| {
            steps.contains(route::key(path).as_str()) || over.contains(&route::key(&route::join(to, route::name(path))))
        };
        let mut all = paths.iter().filter(is_done);
        let first = all.next()?;
        Some((1 + all.count(), first))
    }

    /// Cómo se llama en los menús, detrás de «Deshacer: ».
    pub fn name(&self, spanish: bool) -> String {
        let first = match self {
            Job::Copy { paths, .. } | Job::Move { paths, .. } | Job::Bin(paths) | Job::Erase(paths) => paths.first(),
            Job::Unpack(paths) | Job::Pack(paths) => paths.first(),
            Job::Put(all) => all.first().map(|(from, _)| from),
            Job::Make { path, .. } => Some(path),
            // Lo pone [`Deeds::meet`], cuando ya se sabe qué es.
            Job::Take { .. } | Job::Link(_) => return String::new(),
        };
        let many = if let Job::Put(all) = self { moved(all) } else { self.many() };
        self.named(many, first, spanish)
    }

    /// Lo mismo, si es de tantas cosas.
    fn named(&self, many: usize, first: Option<&String>, spanish: bool) -> String {
        let (es, en) = match self {
            Job::Copy { .. } | Job::Take { moves: false, .. } => ("copiar", "copy"),
            Job::Move { .. } | Job::Take { moves: true, .. } => ("mover", "move"),
            Job::Put(_) => ("cambiar el nombre de", "rename"),
            Job::Bin(_) | Job::Erase(_) => ("borrar", "delete"),
            Job::Make { .. } | Job::Link(_) => ("crear", "create"),
            Job::Unpack(_) => ("extraer", "extract"),
            Job::Pack(_) => ("comprimir", "compress"),
        };
        format!("{} {}", if spanish { es } else { en }, these(first, many, spanish))
    }
}

pub(crate) fn quoted(name: &str, spanish: bool) -> String {
    let name = name.replace(turns, "");
    if spanish { format!("«{name}»") } else { format!("“{name}”") }
}

/// Uno por su nombre, y varios por cuántos son.
pub(crate) fn these(first: Option<&String>, many: usize, spanish: bool) -> String {
    match first {
        Some(path) if many == 1 => quoted(route::name(path), spanish),
        _ => format!("{many} {}", if spanish { "elementos" } else { "items" }),
    }
}

// ------------------------------------------------------------------ lo que cuenta Windows

/// Cómo ha acabado una cosa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Hecha, y dónde está ahora si está en alguna parte.
    Done(Option<String>),
    /// Se ha dicho que esa no, o no se ha podido.
    Skipped,
    /// Se ha dicho que ninguna más.
    Stopped,
}

/// Va apuntando lo que Windows cuenta de un encargo: antes de cada cosa, a dónde va, y después, en qué ha quedado.
/// De una carpeta cuenta primero ella y luego lo que lleva dentro.
pub struct Tally {
    asked: Vec<String>,
    /// Los pedidos de los que aún no ha dicho nada.
    todo: HashSet<String>,
    /// Lo que se copia sigue donde estaba.
    copies: bool,
    /// Lo que ya hay donde va lo siguiente, y si es una carpeta.
    there: Option<(String, bool)>,
    /// La última que ha ido entera: de dónde y a dónde.
    whole: Option<(String, String)>,
    /// Las que se han juntado con otra al moverlas.
    merged: Vec<String>,
    out: Outcome,
}

impl Tally {
    pub fn new(asked: Vec<String>, copies: bool) -> Self {
        let todo = asked.iter().cloned().collect();
        Self { asked, todo, copies, there: None, whole: None, merged: vec![], out: Outcome::default() }
    }

    /// Va con la última carpeta que ha ido entera.
    fn goes_along(&self, from: &str, to: &str) -> bool {
        self.whole.as_ref().is_some_and(|(a, b)| route::is_in(from, a) && route::is_in(to, b))
    }

    /// Algo va a ir a esa ruta. `look` dice si ya hay algo en ella y, si lo hay, si es una carpeta.
    pub fn before(&mut self, from: &str, to: String, look: impl FnOnce(&str) -> Option<bool>) {
        // En una carpeta que acaba de llegar no puede haber nada, y al cambiar solo las mayúsculas del nombre el que
        // ya está es el mismo.
        let is_free = self.goes_along(from, &to) || route::is_same(from, &to);
        let there = if is_free { None } else { look(&to) };
        self.there = there.map(|is_folder| (to, is_folder));
    }

    pub fn after(&mut self, from: String, end: End) {
        let there = self.there.take();
        if end == End::Stopped {
            return;
        }
        let is_asked = self.todo.remove(&from);
        let End::Done(Some(to)) = end else { return };
        if self.goes_along(&from, &to) {
            return;
        }
        match there.filter(|(path, _)| route::is_same(path, &to)) {
            // Al juntarse con la que había, lo de dentro va uno a uno. Y de lo que se copia encima de otro no se
            // puede volver atrás: quitarlo dejaría la carpeta sin ninguno de los dos.
            Some((_, is_folder)) if is_folder || self.copies => {
                if !self.copies {
                    self.merged.push(from);
                }
                if is_asked {
                    self.out.over.push(to);
                }
            }
            _ => {
                self.whole = Some((from.clone(), to.clone()));
                self.out.steps.push((from, to));
            }
        }
    }

    /// Con esto acaba. `is_there` dice si una carpeta sigue estando: Windows quita las que se quedan sin nada al
    /// juntarlas con otra, y no lo cuenta.
    pub fn end(mut self, is_there: impl Fn(&str) -> bool) -> Outcome {
        self.out.left = self.asked.into_iter().filter(|p| self.todo.contains(p)).collect();
        // Las de dentro, antes que las que las llevan.
        let gone = self.merged.into_iter().rev().filter(|p| !is_there(p));
        self.out.steps.extend(gone.map(|p| (p, String::new())));
        self.out
    }
}

// ------------------------------------------------------------------ deshacer

/// Algo que se ha hecho: cómo se llama y con qué se vuelve atrás, o el encargo mientras se hace.
#[derive(Clone, Debug, PartialEq)]
pub struct Deed {
    pub name: String,
    pub job: Job,
}

/// Un encargo que ha acabado.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub deed: Deed,
    /// Con él se deshacía algo o, si es que sí, se volvía a hacer.
    pub way: Option<bool>,
    /// Se puede volver atrás.
    pub is_kept: bool,
}

struct Running {
    id: u64,
    since: f64,
    deed: Deed,
    /// Se está deshaciendo algo o, si es que sí, volviéndolo a hacer.
    way: Option<bool>,
    /// Cómo se llama lo que se podrá deshacer, si no se ha hecho todo lo que se había pedido.
    less: Option<String>,
}

/// Lo que se está haciendo, y lo que se puede deshacer y volver a hacer.
#[derive(Default)]
pub struct Deeds {
    last: u64,
    running: Vec<Running>,
    /// Primero lo que se puede deshacer. Lo último, al final.
    kept: [Vec<Deed>; 2],
    /// Lo que se ha pedido deshacer o rehacer y espera.
    waiting: VecDeque<bool>,
}

impl Deeds {
    /// Empieza un encargo nuevo. Devuelve su número, para [`Deeds::end`].
    pub fn start(&mut self, name: String, job: Job, now: f64) -> u64 {
        self.run(Deed { name, job }, None, now)
    }

    fn run(&mut self, deed: Deed, way: Option<bool>, now: f64) -> u64 {
        self.last += 1;
        self.running.push(Running { id: self.last, since: now, deed, way, less: None });
        self.last
    }

    /// Hay que deshacer lo último o, con `redo`, volver a hacerlo. Lo que toque hacer lo dice [`Deeds::next`].
    pub fn ask(&mut self, redo: bool) {
        self.waiting.push_back(redo);
    }

    /// El encargo con el que se deshace lo siguiente que se ha pedido, si ya se puede empezar.
    pub fn next(&mut self, now: f64) -> Option<(u64, Job)> {
        if self.running.iter().any(|r| r.way.is_some()) || self.due().is_some_and(|t| now < t) {
            return None;
        }
        while let Some(redo) = self.waiting.pop_front() {
            if let Some(deed) = self.kept[usize::from(redo)].pop() {
                let job = deed.job.clone();
                return Some((self.run(deed, Some(redo), now), job));
            }
        }
        None
    }

    /// Hasta cuándo se espera, si hay algo pedido, a que acabe lo que se acaba de encargar: lo normal es que lo que
    /// se quiera deshacer sea eso.
    pub fn due(&self) -> Option<f64> {
        let news = self.running.iter().filter(|r| r.way.is_none() && !self.waiting.is_empty());
        news.map(|r| r.since + SOON).max_by(f64::total_cmp)
    }

    /// Lo que se deshaga ahora será lo que se acaba de encargar, que aún se está haciendo.
    pub fn is_soon(&self, now: f64) -> bool {
        self.running.iter().any(|r| r.way.is_none() && now < r.since + SOON)
    }

    /// Ya se sabe qué ha pasado con ese encargo, y se llama por ello. Si no se sabía lo que traía, desde ahora es como
    /// copiarlo o moverlo.
    pub fn meet(&mut self, id: u64, out: &Outcome, spanish: bool) {
        let Some(r) = self.running.iter_mut().find(|r| r.id == id) else { return };
        let deed = &mut r.deed;
        let Job::Take { to, moves, .. } = &deed.job else {
            // Lo que se deshace o se vuelve a hacer ya tiene su nombre.
            let done = deed.job.done(out, true).filter(|_| r.way.is_none());
            r.less = done.map(|(many, first)| deed.job.named(many, Some(first), spanish));
            return;
        };
        let paths: Vec<_> = out.landed(to).iter().map(|name| route::join(to, name)).collect();
        if !paths.is_empty() {
            let to = to.clone();
            deed.job = if *moves { Job::Move { paths, to } } else { Job::Copy { paths, to } };
            deed.name = deed.job.name(spanish);
        }
    }

    /// Un encargo ha acabado.
    pub fn end(&mut self, id: u64, out: &Outcome) -> Option<Ended> {
        let r = self.running.swap_remove(self.running.iter().position(|r| r.id == id)?);
        let (deed, way) = (r.deed, r.way);
        let name = r.less.unwrap_or_else(|| deed.name.clone());
        let back = deed.job.reverse(out).map(|job| Deed { name, job });
        let is_kept = back.is_some();
        match way {
            None => {
                let is_final = matches!(deed.job, Job::Erase(_)) && out.left.is_empty();
                if is_final || !out.is_nothing() {
                    self.kept[1].clear();
                }
                self.keep(0, back);
            }
            Some(redo) => {
                self.keep(usize::from(!redo), back);
                if !out.left.is_empty() {
                    let rest = Deed { name: deed.name.clone(), job: deed.job.clone().only(&out.left) };
                    self.keep(usize::from(redo), Some(rest));
                    self.waiting.clear();
                }
            }
        }
        Some(Ended { deed, way, is_kept })
    }

    fn keep(&mut self, which: usize, deed: Option<Deed>) {
        let all = &mut self.kept[which];
        all.extend(deed);
        let mut files = 0;
        let fits = |d: &&Deed| {
            files += d.job.many();
            files <= FILES
        };
        let many = all.iter().rev().take(DEEDS).take_while(fits).count().max(1);
        all.drain(..all.len().saturating_sub(many));
    }

    /// Hay algo que deshacer o, con `redo`, que volver a hacer.
    pub fn has(&self, redo: bool) -> bool {
        !self.kept[usize::from(redo)].is_empty()
    }

    /// Qué se desharía ahora o, con `redo`, qué se volvería a hacer.
    pub fn name(&self, redo: bool) -> Option<&str> {
        self.kept[usize::from(redo)].last().map(|d| d.name.as_str())
    }

    /// Con eso que deshacer y eso que volver a hacer, si se dice algo.
    #[cfg(test)]
    pub fn fake(names: [&str; 2]) -> Self {
        let deed = |n: &str| Deed { name: n.into(), job: Job::Bin(vec![format!(r"C:\nada\{n}")]) };
        Self {
            kept: names.map(|n| Some(n).filter(|n| !n.is_empty()).map(deed).into_iter().collect()),
            ..Self::default()
        }
    }

    /// Ese es para deshacer algo, o para volver a hacerlo.
    #[cfg(test)]
    pub fn goes_back(&self, id: u64) -> bool {
        self.running.iter().any(|r| r.id == id && r.way.is_some())
    }
}

impl Deed {
    /// Qué se dice de un encargo que ha acabado, si hay algo que decir.
    pub fn told(&self, way: Option<bool>, out: &Outcome, spanish: bool) -> Option<String> {
        let say = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        if let Some(first) = out.gone.first() {
            let (what, one) = (these(Some(first), out.gone.len(), spanish), out.gone.len() == 1);
            let is = if one {
                say("ya no está donde estaba", "is no longer where it was")
            } else {
                say("ya no están donde estaban", "are no longer where they were")
            };
            return Some(format!("{what} {is}"));
        }
        if let Some(first) = out.odd.first() {
            let what = these(Some(first), out.odd.len(), spanish);
            let is = say("Windows no admite el nombre de", "Windows does not accept the name of");
            return Some(format!("{is} {what}"));
        }
        // Un comprimido que no se puede abrir no siempre lo dice Windows. Y no se sabe por qué ha sido.
        if let Some(first) = out.left.first().filter(|_| matches!(self.job, Job::Unpack(_)) && !out.stopped) {
            let what = these(Some(first), out.left.len(), spanish);
            let (es, en) = ("No se ha podido sacar nada de", "Nothing could be extracted from");
            return Some(format!("{} {what}", say(es, en)));
        }
        if out.is_nothing() {
            // Quien lo traía no lo ha dado, y nadie más lo va a decir.
            let Job::Take { moves, .. } = self.job else { return None };
            let first = out.left.first().filter(|_| !out.stopped)?;
            let what = these(Some(first), out.left.len(), spanish);
            let (es, en) = if moves { ("mover", "moved") } else { ("copiar", "copied") };
            let has = if out.left.len() == 1 { "ha" } else { "han" };
            return Some(say(&format!("No se {has} podido {es} {what}"), &format!("{what} could not be {en}")));
        }
        let has_parts = matches!(self.job, Job::Copy { .. } | Job::Move { .. } | Job::Put(_) | Job::Unpack(_));
        if out.stopped && (way.is_some() || has_parts) {
            return Some(format!("{}: {}", say("Se ha quedado a medias", "Only partly done"), self.name));
        }
        if let Some(redo) = way {
            let how = if redo { say("Hecho otra vez", "Done again") } else { say("Deshecho", "Undone") };
            return Some(format!("{how}: {}", self.name));
        }
        // Si se ha cambiado un nombre solo, ya se ve.
        if matches!(&self.job, Job::Put(all) if moved(all) < 2) {
            return None;
        }
        let (many, first) = self.job.done(out, false)?;
        let (what, one) = (these(Some(first), many, spanish), many == 1);
        let folder = |to: &str| quoted(route::name(to), spanish);
        Some(match (&self.job, spanish) {
            (Job::Bin(_), true) => format!("{what} {} en la Papelera", if one { "está" } else { "están" }),
            (Job::Bin(_), false) => format!("{what} {} in the Recycle Bin", if one { "is" } else { "are" }),
            (Job::Put(_), true) => format!("Se ha cambiado el nombre de {what}"),
            (Job::Put(_), false) => format!("{what} {} renamed", if one { "was" } else { "were" }),
            (Job::Copy { to, .. }, true) => {
                format!("{} {what} en {}", if one { "Se ha copiado" } else { "Se han copiado" }, folder(to))
            }
            (Job::Copy { to, .. }, false) => {
                format!("{what} {} copied to {}", if one { "was" } else { "were" }, folder(to))
            }
            (Job::Move { to, .. }, true) => {
                format!("{} {what} a {}", if one { "Se ha movido" } else { "Se han movido" }, folder(to))
            }
            (Job::Move { to, .. }, false) => {
                format!("{what} {} moved to {}", if one { "was" } else { "were" }, folder(to))
            }
            (Job::Unpack(_), true) => {
                let to = common(&out.steps).map(|to| format!(" en {}", folder(to)));
                let to = to.unwrap_or_else(|| ", cada uno en su carpeta".into());
                format!("{} {what}{to}", if one { "Se ha extraído" } else { "Se han extraído" })
            }
            (Job::Unpack(_), false) => {
                let to = common(&out.steps).map(|to| format!(" to {}", folder(to)));
                let to = to.unwrap_or_else(|| ", each to its own folder".into());
                format!("{what} {} extracted{to}", if one { "was" } else { "were" })
            }
            (Job::Pack(_), _) => {
                let zip = &out.steps.first()?.1;
                let (zip, to) = (quoted(route::name(zip), spanish), folder(route::parent(zip)?));
                if spanish { format!("Se ha creado {zip} en {to}") } else { format!("{zip} was created in {to}") }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn all(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    /// Dónde está ahora lo que había en las carpetas de dentro de una.
    #[test]
    fn a_donde_ha_ido_cada_cosa() {
        let paths = || all(&[r"C:\uno\a\x.txt", r"C:\uno\b"]);
        let of = |job: &Job, out: &Outcome, names: &[&str]| -> Vec<String> {
            let trail = Trail::new(r"c:\Uno", job, out);
            assert!(!trail.is_empty());
            names.iter().map(|n| trail.of(n).map_or("-".into(), |n| n.into_owned())).collect()
        };
        let put = |all: &[(&str, &str)]| (Job::Put(pairs(all)), Outcome { steps: pairs(all), ..Outcome::default() });
        // Otro nombre, y con una carpeta va lo que lleva dentro. No importan las mayúsculas.
        let (job, out) = put(&[(r"C:\uno\a", r"C:\uno\ñu"), (r"C:\uno\B\c", r"C:\uno\B\d e")]);
        let names = [r"a\x", r"A\y\z", r"ab\x", r"b\c", r"b\c\f", r"b\cd", "a"];
        assert_eq!(of(&job, &out, &names), [r"ñu\x", r"ñu\y\z", r"ab\x", r"B\d e", r"B\d e\f", r"b\cd", "-"]);
        // Manda lo más cercano: lo que ha ido aparte no va con su carpeta.
        let (job, out) = put(&[(r"C:\uno\a\b", r"C:\uno\y\b"), (r"C:\uno\a\c", ""), (r"C:\uno\a", r"C:\uno\z")]);
        assert_eq!(of(&job, &out, &[r"a\b\c", r"a\c", r"a\c\d", r"a\d"]), [r"y\b\c", "-", "-", r"z\d"]);
        // Es por pasos: el nombre que deja uno puede ser después de otro, y a veces se pasa por uno que no es de nadie.
        let (job, out) = put(&[(r"C:\uno\a\y", r"C:\uno\a\z"), (r"C:\uno\a\x", r"C:\uno\a\Y")]);
        assert_eq!(of(&job, &out, &[r"a\x\w", r"a\y", r"a\y\w"]), [r"a\Y\w", r"a\z", r"a\z\w"]);
        let turn = [(r"C:\uno\a\x", r"C:\uno\a\t"), (r"C:\uno\a\y", r"C:\uno\a\x"), (r"C:\uno\a\t", r"C:\uno\a\y")];
        let (job, out) = put(&turn);
        assert_eq!(of(&job, &out, &[r"a\x", r"a\y", r"a\y\w"]), [r"a\y", r"a\x", r"a\x\w"]);
        // Lo de dentro de una carpeta y después ella, y al revés.
        let (job, out) = put(&[(r"C:\uno\a\x", r"C:\uno\a\y"), (r"C:\uno\a", r"C:\uno\b")]);
        assert_eq!(of(&job, &out, &[r"a\x", r"a\x\w", r"a\z"]), [r"b\y", r"b\y\w", r"b\z"]);
        let (job, out) = put(&[(r"C:\uno\B", r"C:\uno\a"), (r"C:\uno\a\y", r"C:\uno\a\x"), (r"C:\uno\a\w\1", "")]);
        assert_eq!(
            of(&job, &out, &[r"b\y", r"b\y\w", r"b\z", r"b\w\1", r"b\w\2"]),
            [r"a\x", r"a\x\w", r"a\z", "-", r"a\w\2"]
        );
        // Lo que sale de ella, o queda suelto en ella, ya no es de las de dentro.
        let (job, out) = put(&[(r"C:\uno\a\b", r"C:\uno\b"), (r"C:\uno\a\c", r"D:\c")]);
        assert_eq!(of(&job, &out, &[r"a\b", r"a\b\x", r"a\c", r"a\c\x", r"a\d"]), ["-", r"b\x", "-", "-", r"a\d"]);
        // Lo que se borra para siempre no deja dicho a dónde ha ido. Lo que se queda, sí.
        for job in [Job::Bin(paths()), Job::Erase(paths())] {
            assert_eq!(of(&job, &Outcome::default(), &[r"a\x.txt", r"a\y", r"b\c"]), ["-", r"a\y", "-"]);
            let out = Outcome { left: all(&[r"C:\uno\b"]), ..Outcome::default() };
            assert_eq!(of(&job, &out, &[r"a\x.txt", r"b\c"]), ["-", r"b\c"]);
            let out = Outcome { odd: all(&[r"C:\uno\a\x.txt"]), ..Outcome::default() };
            assert_eq!(of(&job, &out, &[r"a\x.txt", r"b\c"]), [r"a\x.txt", "-"]);
        }
        let job = Job::Move { paths: paths(), to: r"D:\".into() };
        let gone = Outcome { gone: all(&[r"C:\uno\b"]), ..Outcome::default() };
        assert_eq!(of(&job, &gone, &[r"a\x.txt", r"b\c"]), [r"a\x.txt", "-"]);

        // Si ha llegado algo a las de dentro que antes no estaba en ellas, hay que volver a mirar.
        let comes = |from: &str, to: &str| {
            let (job, out) = put(&[(from, to)]);
            Trail::new(r"C:\uno", &job, &out).brings
        };
        for (from, to, is) in [
            (r"C:\uno\a\x", r"C:\uno\b\x", false),
            (r"C:\uno\a\x", r"C:\uno\x", false),
            (r"C:\uno\a", r"C:\uno\b", false),
            (r"C:\uno\a", r"C:\uno\b\a", true),
            (r"D:\a", r"C:\uno\b\a", true),
            (r"D:\a", r"C:\uno\a", false),
            ("", r"C:\uno\b\a", true),
            (r"C:\uno\a\x", "", false),
        ] {
            assert_eq!(comes(from, to), is, "de {from} a {to}");
        }
        let copy = Job::Copy { paths: paths(), to: r"D:\".into() };
        let elsewhere = Outcome { steps: pairs(&[(r"C:\uno\b", r"D:\b")]), ..Outcome::default() };
        assert!(Trail::new(r"C:\uno", &copy, &elsewhere).is_empty(), "lo que se copia sigue donde estaba");
        // Y donde llega hay algo más, aunque venga de otra de las de dentro. Igual con lo que sale de un comprimido.
        let deep = Outcome { steps: pairs(&[(r"C:\uno\b", r"C:\uno\c\b")]), ..Outcome::default() };
        let inner = Outcome { steps: pairs(&[(r"C:\uno\a\x.zip", r"C:\uno\a\x")]), ..Outcome::default() };
        let zips = Job::Unpack(all(&[r"C:\uno\a\x.zip"]));
        for (job, out) in [(&copy, &deep), (&copy, &inner), (&zips, &inner)] {
            let trail = Trail::new(r"C:\uno", job, out);
            assert!(trail.is_empty() && trail.brings, "{job:?}");
        }
        let near = Outcome { steps: pairs(&[(r"C:\uno\x.zip", r"C:\uno\x")]), ..Outcome::default() };
        assert!(!Trail::new(r"C:\uno", &zips, &near).brings);
        let over = Outcome { over: all(&[r"C:\uno\b\x.txt"]), ..Outcome::default() };
        assert!(Trail::new(r"C:\uno", &copy, &over).brings);
        // De una carpeta que se ha quedado a medias no se sabe qué hay dónde.
        let half = Outcome { stopped: true, ..Outcome::default() };
        assert!(Trail::new(r"C:\uno", &job, &half).brings);
        assert!(!Trail::new(r"C:\uno", &job, &Outcome::default()).brings);
    }

    /// Lo que cuenta Windows de un encargo: cada cosa, a dónde va, si ahí hay un archivo (`f`), una carpeta (`c`) o
    /// nada, y dónde acaba si no es eso.
    fn told(t: &mut Tally, log: &str) {
        for line in log.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let parts: Vec<_> = line.split(" | ").collect();
            let (from, to) = (parts[0], parts[1].to_string());
            let there = [None, Some(true), Some(false)]["-cf".find(parts[2]).unwrap()];
            t.before(from, to.clone(), |path| {
                assert_eq!(path, to);
                there
            });
            let end = match parts.get(3) {
                None => End::Done(Some(to)),
                Some(&"no") => End::Skipped,
                Some(&"para") => End::Stopped,
                Some(other) => End::Done((!other.is_empty()).then(|| other.to_string())),
            };
            t.after(from.into(), end);
        }
    }

    /// Visto en Windows: al copiar una carpeta cuenta también todo lo que lleva dentro, y al juntarla con otra que
    /// ya estaba no dice que lo haya hecho.
    #[test]
    fn lo_que_cuenta_windows_al_copiar() {
        let asked = all(&[r"C:\a\a.txt", r"C:\a\car"]);
        let mut t = Tally::new(asked.clone(), true);
        told(
            &mut t,
            r"C:\a\a.txt | C:\b\a.txt | -
              C:\a\car | C:\b\car | -
              C:\a\car\x.txt | C:\b\car\x.txt | -
              C:\a\car\sub | C:\b\car\sub | -
              C:\a\car\sub\y.txt | C:\b\car\sub\y.txt | -",
        );
        let steps = pairs(&[(r"C:\a\a.txt", r"C:\b\a.txt"), (r"C:\a\car", r"C:\b\car")]);
        assert_eq!(t.end(|_| true), Outcome { steps, ..Outcome::default() });

        // A una donde ya había de los dos: el archivo se sustituye y las carpetas se juntan.
        let mut t = Tally::new(asked.clone(), true);
        told(
            &mut t,
            r"C:\a\a.txt | C:\b\a.txt | f
              C:\a\car | C:\b\car | c
              C:\a\car\x.txt | C:\b\car\x.txt | f
              C:\a\car\sub | C:\b\car\sub | -
              C:\a\car\sub\y.txt | C:\b\car\sub\y.txt | -
              C:\a\car\z.txt | C:\b\car\z.txt | -",
        );
        // De lo que se ha sustituido no se puede volver atrás: quitarlo dejaría la carpeta sin ninguno de los dos.
        let steps = pairs(&[(r"C:\a\car\sub", r"C:\b\car\sub"), (r"C:\a\car\z.txt", r"C:\b\car\z.txt")]);
        let over = all(&[r"C:\b\a.txt", r"C:\b\car"]);
        assert_eq!(t.end(|_| true), Outcome { steps, over, ..Outcome::default() });

        // Dejar los dos, no copiar uno y parar en el siguiente.
        let mut t = Tally::new(all(&[r"C:\a\a.txt", r"C:\a\b.txt", r"C:\a\c.txt", r"C:\a\d.txt"]), true);
        told(
            &mut t,
            r"C:\a\a.txt | C:\b\a.txt | f | C:\b\a (2).txt
              C:\a\b.txt | C:\b\b.txt | f | no
              C:\a\c.txt | C:\b\c.txt | - | para",
        );
        let steps = pairs(&[(r"C:\a\a.txt", r"C:\b\a (2).txt")]);
        let left = all(&[r"C:\a\c.txt", r"C:\a\d.txt"]);
        assert_eq!(t.end(|_| true), Outcome { steps, left, ..Outcome::default() });
    }

    #[test]
    fn lo_que_cuenta_windows_al_mover_y_al_borrar() {
        let mut t = Tally::new(all(&[r"C:\a\a.txt", r"C:\a\car", r"C:\a\e"]), false);
        told(
            &mut t,
            r"C:\a\a.txt | C:\b\a.txt | f
              C:\a\car | C:\b\car | c
              C:\a\car\x.txt | C:\b\car\x.txt | f
              C:\a\car\sub | C:\b\car\sub | c
              C:\a\car\sub\y.txt | C:\b\car\sub\y.txt | -
              C:\a\car\otra | C:\b\car\otra | c
              C:\a\e | C:\b\e | -",
        );
        // Lo que se ha movido puede volver a su sitio, aunque se pusiera encima de otro. Y de las carpetas que se han
        // juntado con otra, las que se han quedado sin nada ya no están.
        let steps = pairs(&[
            (r"C:\a\a.txt", r"C:\b\a.txt"),
            (r"C:\a\car\x.txt", r"C:\b\car\x.txt"),
            (r"C:\a\car\sub\y.txt", r"C:\b\car\sub\y.txt"),
            (r"C:\a\e", r"C:\b\e"),
            (r"C:\a\car\otra", ""),
            (r"C:\a\car\sub", ""),
        ]);
        let out = t.end(|p| p == r"C:\a\car");
        assert_eq!(out, Outcome { steps, over: all(&[r"C:\b\car"]), ..Outcome::default() });
        assert_eq!(out.landed(r"C:\b"), ["a.txt", "e", "car"]);
        assert_eq!(out.landed(r"c:\B\car"), ["x.txt"]);

        // A la Papelera va con otro nombre. Lo que no ha ido a ella ya no tiene vuelta.
        let bin = r"C:\$Recycle.Bin\S-1\$RABC123.txt";
        let mut t = Tally::new(all(&[r"C:\a\a.txt", r"C:\a\b.txt"]), false);
        t.after(r"C:\a\a.txt".into(), End::Done(Some(bin.into())));
        t.after(r"C:\a\b.txt".into(), End::Done(None));
        assert_eq!(t.end(|_| false), Outcome { steps: pairs(&[(r"C:\a\a.txt", bin)]), ..Outcome::default() });
    }

    /// Con otras mayúsculas ya hay uno con ese nombre, y es él mismo.
    #[test]
    fn cambiar_solo_las_mayusculas() {
        let mut t = Tally::new(all(&[r"C:\a\car"]), false);
        told(&mut t, r"C:\a\car | C:\a\Car | c");
        let steps = pairs(&[(r"C:\a\car", r"C:\a\Car")]);
        assert_eq!(t.end(|_| true), Outcome { steps, ..Outcome::default() });
    }

    #[test]
    fn cada_cosa_se_deshace_a_su_manera() {
        let steps = pairs(&[(r"C:\a\x", r"C:\b\x"), (r"C:\a\y", r"C:\b\y (2)")]);
        let out = Outcome { steps, ..Outcome::default() };
        let (paths, to) = (all(&[r"C:\a\x", r"C:\a\y"]), r"C:\b".to_string());
        let back = Some(Job::Put(pairs(&[(r"C:\b\y (2)", r"C:\a\y"), (r"C:\b\x", r"C:\a\x")])));
        assert_eq!(Job::Move { paths: paths.clone(), to: to.clone() }.reverse(&out), back);
        assert_eq!(Job::Put(vec![]).reverse(&out), back);
        // Lo copiado no se borra: puede que se haya cambiado desde entonces.
        let binned = Some(Job::Bin(all(&[r"C:\b\x", r"C:\b\y (2)"])));
        assert_eq!(Job::Copy { paths: paths.clone(), to }.reverse(&out), binned);
        assert_eq!(Job::Erase(paths.clone()).reverse(&out), None);
        assert_eq!(Job::Bin(paths.clone()).reverse(&Outcome::default()), None);
        let made = Outcome { steps: pairs(&[("", r"C:\a\n")]), ..Outcome::default() };
        let make = Job::Make { path: r"C:\a\n".into(), seed: Seed::Folder };
        assert_eq!(make.reverse(&made), Some(Job::Bin(all(&[r"C:\a\n"]))));

        // De la Papelera se vuelve al sitio, y al rehacerlo se vuelve a ella.
        let kept = r"D:\$RECYCLE.BIN\S-1\$RABC123";
        let out = Outcome { steps: pairs(&[(r"D:\a\x", kept)]), ..Outcome::default() };
        let undo = Job::Bin(all(&[r"D:\a\x"])).reverse(&out).unwrap();
        assert_eq!(undo, Job::Put(pairs(&[(kept, r"D:\a\x")])));
        let out = Outcome { steps: pairs(&[(kept, r"D:\a\x")]), ..Outcome::default() };
        assert_eq!(undo.reverse(&out), Some(Job::Bin(all(&[r"D:\a\x"]))));
        // En ella no se mete nada a mano, que no se vería.
        let out = Outcome { steps: pairs(&[(r"D:\b\y", r"D:\a\y"), (kept, r"D:\a\x")]), ..Outcome::default() };
        assert_eq!(undo.reverse(&out), Some(Job::Bin(all(&[r"D:\a\y", r"D:\a\x"]))));
        // Da igual cómo se haya sacado.
        let shift = Job::Move { paths: all(&[r"D:\b\y", kept]), to: r"D:\a".into() };
        assert_eq!(shift.reverse(&out), Some(Job::Bin(all(&[r"D:\a\y", r"D:\a\x"]))));
        // De una carpeta que al volver se ha juntado con otra solo vuelve a la Papelera lo que llevaba.
        let out = Outcome { steps: pairs(&[(&format!(r"{kept}\y"), r"D:\a\x\y"), (kept, "")]), ..Outcome::default() };
        assert_eq!(undo.reverse(&out), Some(Job::Bin(all(&[r"D:\a\x\y"]))));
    }

    /// De lo que trae otro programa y aún no es un archivo no se sabe qué es hasta que llega.
    #[test]
    fn lo_que_no_se_sabe_hasta_que_llega() {
        /// Lo que se dice, y con qué se deshace.
        fn end(moves: bool, spanish: bool, out: &Outcome) -> (String, String) {
            let mut d = Deeds::default();
            let job = Job::Take { to: r"C:\Mis cosas".into(), moves, clip: None };
            assert_eq!((job.clone().tidy(), job.new_name()), (Some(job.clone()), None));
            let id = d.start(job.name(spanish), job, 0.0);
            d.meet(id, out, spanish);
            let Ended { deed, way, is_kept } = d.end(id, out).unwrap();
            assert_eq!((way, is_kept), (None, d.has(false)));
            let name = d.name(false).unwrap_or("-").to_string();
            d.ask(false);
            let back = d.next(0.0).map_or(name.clone(), |(_, job)| format!("{name}: {job:?}"));
            (deed.told(None, out, spanish).unwrap_or_default(), back)
        }
        let own = |name: &str| format!(r"C:\Mis cosas\{name}");
        let step = |name: &str| (name.to_string(), own(name));
        let is = |text: &str, back: &str| (text.to_string(), back.to_string());
        let bin = |names: &[&str]| format!("{:?}", Job::Bin(names.iter().map(|n| own(n)).collect()));

        let one = Outcome { steps: vec![step("foto.png")], ..Outcome::default() };
        let back = format!("copiar «foto.png»: {}", bin(&["foto.png"]));
        assert_eq!(end(false, true, &one), is("Se ha copiado «foto.png» en «Mis cosas»", &back));
        let back = format!("copy “foto.png”: {}", bin(&["foto.png"]));
        assert_eq!(end(false, false, &one), is("“foto.png” was copied to “Mis cosas”", &back));
        // Una carpeta que se junta con la que había es una de las que han llegado. Lo que lleva dentro, no.
        let steps = vec![step(r"sub\c.txt"), step("a.txt")];
        let two = Outcome { steps, over: vec![own("sub")], ..Outcome::default() };
        let back = format!("copiar 2 elementos: {}", bin(&[r"sub\c.txt", "a.txt"]));
        assert_eq!(end(false, true, &two), is("Se han copiado 2 elementos en «Mis cosas»", &back));
        // Lo que se saca de la Papelera vuelve a ella.
        let steps = vec![(r"C:\$Recycle.Bin\S-1\$R1.txt".into(), own("tres.txt"))];
        let binned = Outcome { steps, ..Outcome::default() };
        let back = format!("mover «tres.txt»: {}", bin(&["tres.txt"]));
        assert_eq!(end(true, true, &binned), is("Se ha movido «tres.txt» a «Mis cosas»", &back));
        // Y a donde no se puede volver, como a dentro de un comprimido, no se vuelve.
        let zipped = Outcome { over: vec![own("b.txt")], ..Outcome::default() };
        assert_eq!(end(true, true, &zipped), is("Se ha movido «b.txt» a «Mis cosas»", "-"));

        // Si se para, lo que haya llegado se puede quitar.
        let some = Outcome { left: all(&["b.png"]), stopped: true, ..one };
        let back = format!("copiar «foto.png»: {}", bin(&["foto.png"]));
        assert_eq!(end(false, true, &some), is("Se ha quedado a medias: copiar «foto.png»", &back));
        // Quien lo traía no lo ha dado.
        let none = |names: &[&str]| Outcome { left: all(names), ..Outcome::default() };
        assert_eq!(end(false, true, &none(&["a.png"])), is("No se ha podido copiar «a.png»", "-"));
        assert_eq!(end(false, false, &none(&["a.png"])), is("“a.png” could not be copied", "-"));
        assert_eq!(end(true, true, &none(&["a", "b"])), is("No se han podido mover 2 elementos", "-"));
        assert_eq!(end(true, false, &none(&["a", "b"])), is("2 items could not be moved", "-"));
        // Si lo ha parado la persona, ya lo sabe.
        assert_eq!(end(false, true, &Outcome { stopped: true, ..none(&["a.png"]) }), is("", "-"));
        assert_eq!(end(false, true, &Outcome::default()), is("", "-"));
        let gone = Outcome { gone: vec![r"C:\Mis cosas".into()], ..none(&["a.png"]) };
        assert_eq!(end(false, true, &gone), is("«Mis cosas» ya no está donde estaba", "-"));

        // De los demás ya se sabe qué son.
        let mut d = Deeds::default();
        let copy = Job::Copy { paths: all(&[r"C:\a\x"]), to: r"C:\b".into() };
        let id = d.start("x".into(), copy.clone(), 0.0);
        let out = Outcome { steps: pairs(&[(r"C:\a\x", r"C:\b\x (2)")]), ..Outcome::default() };
        d.meet(id, &out, true);
        d.meet(id + 1, &out, true);
        assert_eq!(d.end(id, &out).unwrap().deed, Deed { name: "x".into(), job: copy });
    }

    /// Lo que se dice de un encargo que acaba así, cómo se llama lo que lo deshace y qué es.
    fn end(job: &Job, spanish: bool, out: &Outcome) -> (String, String, Option<Job>) {
        let mut d = Deeds::default();
        assert_eq!((job.clone().tidy().as_ref(), job.new_name()), (Some(job), None));
        let id = d.start(job.name(spanish), job.clone(), 0.0);
        d.meet(id, out, spanish);
        let deed = d.end(id, out).unwrap().deed;
        let name = d.name(false).unwrap_or("-").to_string();
        d.ask(false);
        (deed.told(None, out, spanish).unwrap_or_default(), name, d.next(0.0).map(|(_, job)| job))
    }

    /// De un acceso directo no se sabe cómo se llama hasta que acaba el asistente. Si se cancela, no ha pasado nada.
    #[test]
    fn un_acceso_directo() {
        let job = Job::Link(r"C:\a".into());
        let end = |spanish, out: &Outcome| end(&job, spanish, out);
        assert_eq!(job.nothing(), Outcome::default());
        let path = r"C:\a\Bloc de notas.lnk";
        let (out, bin) = (Outcome { steps: pairs(&[("", path)]), ..Outcome::default() }, Job::Bin(all(&[path])));
        // Ya se ve.
        assert_eq!(end(true, &out), (String::new(), "crear «Bloc de notas.lnk»".into(), Some(bin.clone())));
        assert_eq!(end(false, &out), (String::new(), "create “Bloc de notas.lnk”".into(), Some(bin)));
        assert_eq!(end(true, &Outcome::default()), (String::new(), "-".into(), None));
        let gone = Outcome { gone: all(&[r"C:\a"]), ..Outcome::default() };
        assert_eq!(end(true, &gone), ("«a» ya no está donde estaba".into(), "-".into(), None));
    }

    /// Lo que sale de un comprimido queda a su lado, y él se queda como estaba.
    #[test]
    fn extraer() {
        let (a, b, c) = (r"C:\Mis cosas\a.zip", r"C:\Mis cosas\b.tar.gz", r"D:\c.7z");
        let is = |text: &str, name: &str, bin: &[&str]| {
            (text.to_string(), name.to_string(), (!bin.is_empty()).then(|| Job::Bin(all(bin))))
        };
        let steps = pairs(&[(a, r"C:\Mis cosas\a"), (b, r"C:\Mis cosas\b (2)"), (c, r"D:\una.txt")]);
        let out = |which: &[usize]| {
            let steps = which.iter().map(|i| steps[*i].clone()).collect();
            Outcome { steps, ..Outcome::default() }
        };
        let some = |paths: &[&str]| Job::Unpack(all(paths));
        assert_eq!(some(&[a, b]).nothing(), Outcome { left: all(&[a, b]), ..Outcome::default() });
        for (job, spanish, out, want) in [
            (
                some(&[a]),
                true,
                out(&[0]),
                is("Se ha extraído «a.zip» en «Mis cosas»", "extraer «a.zip»", &[r"C:\Mis cosas\a"]),
            ),
            (
                some(&[a]),
                false,
                out(&[0]),
                is("“a.zip” was extracted to “Mis cosas”", "extract “a.zip”", &[r"C:\Mis cosas\a"]),
            ),
            (
                some(&[a, b]),
                true,
                out(&[0, 1]),
                is(
                    "Se han extraído 2 elementos en «Mis cosas»",
                    "extraer 2 elementos",
                    &[r"C:\Mis cosas\a", r"C:\Mis cosas\b (2)"],
                ),
            ),
            (
                some(&[a, b]),
                false,
                out(&[0, 1]),
                is(
                    "2 items were extracted to “Mis cosas”",
                    "extract 2 items",
                    &[r"C:\Mis cosas\a", r"C:\Mis cosas\b (2)"],
                ),
            ),
            // Cada uno, junto a su comprimido.
            (
                some(&[a, c]),
                true,
                out(&[0, 2]),
                is(
                    "Se han extraído 2 elementos, cada uno en su carpeta",
                    "extraer 2 elementos",
                    &[r"C:\Mis cosas\a", r"D:\una.txt"],
                ),
            ),
            (
                some(&[a, c]),
                false,
                out(&[0, 2]),
                is(
                    "2 items were extracted, each to its own folder",
                    "extract 2 items",
                    &[r"C:\Mis cosas\a", r"D:\una.txt"],
                ),
            ),
        ] {
            assert_eq!(end(&job, spanish, &out), want);
        }
        // De los que no ha salido nada lo tiene que decir alguien. Los demás se pueden deshacer.
        let none = |paths: &[&str], which: &[usize]| Outcome { left: all(paths), ..out(which) };
        let want = is("No se ha podido sacar nada de «a.zip»", "-", &[]);
        assert_eq!(end(&some(&[a]), true, &none(&[a], &[])), want);
        let want = is("Nothing could be extracted from 2 items", "-", &[]);
        assert_eq!(end(&some(&[a, b]), false, &none(&[a, b], &[])), want);
        let want = is("No se ha podido sacar nada de «b.tar.gz»", "extraer «c.7z»", &[r"D:\una.txt"]);
        assert_eq!(end(&some(&[b, c]), true, &none(&[b], &[2])), want);
        // Si lo ha parado la persona, ya lo sabe. Puede faltar algo de lo que ha salido.
        let stop = |out: Outcome| Outcome { stopped: true, ..out };
        assert_eq!(end(&some(&[a]), true, &stop(none(&[a], &[]))), is("", "-", &[]));
        let want = is("Se ha quedado a medias: extraer 2 elementos", "extraer «a.zip»", &[r"C:\Mis cosas\a"]);
        assert_eq!(end(&some(&[a, b]), true, &stop(none(&[b], &[0]))), want);
    }

    /// Un comprimido nuevo. Si ya no se ve dónde ha quedado, se dice.
    #[test]
    fn comprimir() {
        let zip = r"C:\Mis cosas\a.zip";
        let (made, back) = (Outcome { steps: pairs(&[("", zip)]), ..Outcome::default() }, Some(Job::Bin(all(&[zip]))));
        let one = Job::Pack(all(&[r"C:\Mis cosas\a.txt"]));
        let two = Job::Pack(all(&[r"C:\Mis cosas\a.txt", r"C:\Mis cosas\b"]));
        let is = |text: &str, name: &str| (text.to_string(), name.to_string(), back.clone());
        assert_eq!(end(&one, true, &made), is("Se ha creado «a.zip» en «Mis cosas»", "comprimir «a.txt»"));
        assert_eq!(end(&one, false, &made), is("“a.zip” was created in “Mis cosas”", "compress “a.txt”"));
        assert_eq!(end(&two, true, &made), is("Se ha creado «a.zip» en «Mis cosas»", "comprimir 2 elementos"));
        assert_eq!(end(&two, false, &made), is("“a.zip” was created in “Mis cosas”", "compress 2 items"));
        // Si se cancela no queda nada.
        for job in [one, two] {
            assert_eq!(job.nothing(), Outcome::default());
            assert_eq!(end(&job, true, &Outcome::default()), (String::new(), "-".into(), None));
        }
    }

    #[test]
    fn no_se_pide_lo_que_no_hace_falta() {
        let shift = |paths: &[&str], to: &str| Job::Move { paths: all(paths), to: to.into() }.tidy();
        // Mover algo a la carpeta en la que está no es nada.
        assert_eq!(shift(&[r"C:\a\x", r"C:\A\y"], r"c:\a"), None);
        let want = Some(Job::Move { paths: all(&[r"C:\b\y"]), to: r"C:\a".into() });
        assert_eq!(shift(&[r"C:\a\x", r"C:\b\y"], r"C:\a"), want);
        // Lo que va dentro de otra ya va con ella.
        let job = Job::Bin(all(&[r"C:\a\car\x", r"C:\a\CAR", r"C:\a\car\sub\y", r"C:\a\car 2\z"]));
        assert_eq!(job.tidy(), Some(Job::Bin(all(&[r"C:\a\CAR", r"C:\a\car 2\z"]))));
        // «ß» en mayúscula son dos letras, pero Windows no la confunde con ellas.
        let job = Job::Bin(all(&[r"C:\a\straße", r"C:\a\STRASSE\x"]));
        assert_eq!(job.clone().tidy(), Some(job));
        let copy = Job::Copy { paths: all(&[r"C:\a\x", r"C:\a\x\y"]), to: r"C:\a".into() };
        assert_eq!(copy.clone().tidy(), Some(copy));
        assert_eq!(Job::Bin(vec![]).tidy(), None);
        assert_eq!(Job::Put(vec![]).tidy(), None);
    }

    /// Si no se puede, basta con decir por qué: Windows no tiene nada que preguntar.
    #[test]
    fn lo_que_solo_pone_un_nombre() {
        let put = |all: &[(&str, &str)]| Job::Put(pairs(all));
        let make = Job::Make { path: r"C:\a\Nueva".into(), seed: Seed::Folder };
        assert_eq!(make.new_name(), Some("Nueva"));
        assert_eq!(put(&[(r"C:\a\x", r"C:\A\y")]).new_name(), Some("y"));
        for job in [
            put(&[(r"C:\a\x", r"C:\b\x")]),
            put(&[("", r"C:\a\x")]),
            put(&[(r"C:\a\x", "")]),
            put(&[(r"C:\a\x", r"C:\a\y"), (r"C:\a\z", r"C:\a\w")]),
            Job::Move { paths: all(&[r"C:\a\x"]), to: r"C:\a".into() },
            Job::Bin(all(&[r"C:\a\x"])),
        ] {
            assert_eq!(job.new_name(), None, "{job:?}");
        }
    }

    /// Una cosa que ya se ha hecho, con ese nombre.
    fn did(d: &mut Deeds, name: &str) {
        let (from, to) = (format!(r"C:\a\{name}"), r"C:\b".to_string());
        let id = d.start(name.into(), Job::Move { paths: vec![from.clone()], to }, 0.0);
        let steps = vec![(from, format!(r"C:\b\{name}"))];
        let ended = d.end(id, &Outcome { steps, ..Outcome::default() }).unwrap();
        assert_eq!((ended.deed.name.as_str(), ended.way, ended.is_kept), (name, None, true));
    }

    /// Hace lo que toque como si saliera bien.
    fn obey(d: &mut Deeds, now: f64) -> Option<Job> {
        let (id, job) = d.next(now)?;
        let steps = match &job {
            Job::Put(all) => all.clone(),
            _ => vec![],
        };
        d.end(id, &Outcome { steps, ..Outcome::default() });
        Some(job)
    }

    fn names(d: &Deeds) -> String {
        [false, true].map(|redo| d.name(redo).unwrap_or("-")).join(" ")
    }

    #[test]
    fn se_deshace_lo_ultimo_y_se_puede_volver_a_hacer() {
        let mut d = Deeds::default();
        assert_eq!((names(&d), d.next(0.0)), ("- -".into(), None));
        d.ask(false);
        assert_eq!(d.next(0.0), None);
        did(&mut d, "uno");
        did(&mut d, "dos");
        // Lo que se pidió cuando no había nada que deshacer no vale para después.
        assert_eq!((names(&d), d.next(0.0)), ("dos -".into(), None));
        d.ask(false);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Put(pairs(&[(r"C:\b\dos", r"C:\a\dos")]))));
        assert_eq!(names(&d), "uno dos");
        d.ask(false);
        obey(&mut d, 0.0).unwrap();
        assert_eq!(names(&d), "- uno");
        d.ask(true);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Put(pairs(&[(r"C:\a\uno", r"C:\b\uno")]))));
        assert_eq!(names(&d), "uno dos");
        // Al hacer otra cosa, lo deshecho ya no se puede rehacer: puede que no tenga sentido.
        did(&mut d, "tres");
        assert_eq!(names(&d), "tres -");
        d.ask(true);
        assert_eq!(d.next(0.0), None);
    }

    /// Lo que se para a medias se puede seguir deshaciendo.
    #[test]
    fn lo_que_se_queda_a_medias_no_se_pierde() {
        let mut d = Deeds::default();
        let start = |d: &mut Deeds, job: Job| d.start("x".into(), job, 0.0);
        let id = start(&mut d, Job::Move { paths: all(&[r"C:\a\x", r"C:\a\y"]), to: r"C:\b".into() });
        let steps = pairs(&[(r"C:\a\x", r"C:\b\x"), (r"C:\a\y", r"C:\b\y")]);
        d.end(id, &Outcome { steps, ..Outcome::default() });
        d.ask(false);
        d.ask(false);
        let (id, _) = d.next(0.0).unwrap();
        // Ha vuelto uno, y se ha parado antes del otro. Lo demás que se había pedido ya no se hace.
        let (steps, left) = (pairs(&[(r"C:\b\x", r"C:\a\x")]), all(&[r"C:\b\y"]));
        let ended = d.end(id, &Outcome { steps, left, ..Outcome::default() }).unwrap();
        assert_eq!((ended.deed.name.as_str(), ended.way, ended.is_kept), ("x", Some(false), true));
        assert_eq!((names(&d), d.next(0.0)), ("x x".into(), None));
        // Si no se llega a hacer nada, no hay nada nuevo que volver a hacer.
        d.ask(false);
        let (id, _) = d.next(0.0).unwrap();
        let ended = d.end(id, &Outcome { left: all(&[r"C:\b\y"]), ..Outcome::default() }).unwrap();
        assert_eq!((names(&d), ended.is_kept), ("x x".into(), false));
        d.ask(false);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Put(pairs(&[(r"C:\b\y", r"C:\a\y")]))));
        assert_eq!(names(&d), "- x");
        d.ask(true);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Put(pairs(&[(r"C:\a\y", r"C:\b\y")]))));
        d.ask(true);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Put(pairs(&[(r"C:\a\x", r"C:\b\x")]))));
        assert_eq!(names(&d), "x -");

        // Si no se ha llegado a hacer nada, todo sigue igual: también lo que se podía rehacer.
        d.ask(false);
        obey(&mut d, 0.0).unwrap();
        let (one, left) = (|| all(&[r"C:\a\z"]), Outcome { left: all(&[r"C:\a\z"]), ..Outcome::default() });
        let copy = Job::Copy { paths: one(), to: r"C:\b".into() };
        for (job, out) in [(Job::Bin(one()), &left), (Job::Erase(one()), &left), (copy, &Outcome::default())] {
            let id = start(&mut d, job);
            let ended = d.end(id, out).unwrap();
            assert_eq!((ended.way, ended.is_kept, names(&d)), (None, false, "x x".into()));
        }
        // Lo que se borra para siempre no se deshace, y lo de antes sí.
        let id = start(&mut d, Job::Erase(one()));
        assert!(!d.end(id, &Outcome::default()).unwrap().is_kept);
        assert_eq!((names(&d), d.has(false), d.has(true)), ("x -".into(), true, false));
        assert!(d.end(id, &Outcome::default()).is_none() && d.end(99, &Outcome::default()).is_none());

        // Igual al quitar lo que se había copiado.
        let mut d = Deeds::default();
        let id = start(&mut d, Job::Copy { paths: all(&[r"C:\a\x", r"C:\a\y"]), to: r"C:\b".into() });
        let steps = pairs(&[(r"C:\a\x", r"C:\b\x"), (r"C:\a\y", r"C:\b\y")]);
        d.end(id, &Outcome { steps, ..Outcome::default() });
        d.ask(false);
        let (id, _) = d.next(0.0).unwrap();
        let (steps, left) = (pairs(&[(r"C:\b\x", r"C:\$Recycle.Bin\S-1\$R1")]), all(&[r"C:\b\y"]));
        d.end(id, &Outcome { steps, left, ..Outcome::default() });
        d.ask(false);
        assert_eq!(obey(&mut d, 0.0), Some(Job::Bin(all(&[r"C:\b\y"]))));
    }

    /// Borrar y deshacer enseguida deshace ese borrado, aunque aún se esté haciendo.
    #[test]
    fn se_espera_a_lo_que_se_acaba_de_pedir() {
        let mut d = Deeds::default();
        did(&mut d, "antes");
        let job = Job::Move { paths: all(&[r"C:\a\x"]), to: r"C:\b".into() };
        let done = Outcome { steps: pairs(&[(r"C:\a\x", r"C:\b\x")]), ..Outcome::default() };
        let id = d.start("ahora".into(), job.clone(), 10.0);
        assert!(d.is_soon(10.1));
        d.ask(false);
        assert_eq!((d.next(10.1), d.due()), (None, Some(10.0 + SOON)));
        d.end(id, &done);
        assert_eq!((names(&d), d.due(), d.is_soon(10.2)), ("ahora -".into(), None, false));
        assert_eq!(obey(&mut d, 10.2), Some(Job::Put(pairs(&[(r"C:\b\x", r"C:\a\x")]))));
        // Una copia larga no lo deja todo parado: se deshace lo de antes.
        let id = d.start("larga".into(), job, 20.0);
        d.ask(false);
        assert_eq!((d.next(21.9), d.is_soon(21.9), d.is_soon(20.0 + SOON)), (None, true, false));
        assert_eq!(obey(&mut d, 20.0 + SOON), Some(Job::Put(pairs(&[(r"C:\b\antes", r"C:\a\antes")]))));
        assert_eq!(d.due(), None);
        d.end(id, &done);
        assert_eq!(names(&d), "larga -");

        // De uno en uno, y por su orden: el segundo puede necesitar que el primero haya acabado.
        did(&mut d, "uno");
        d.ask(false);
        d.ask(false);
        let (id, first) = d.next(30.0).unwrap();
        assert_eq!((first, d.next(30.0)), (Job::Put(pairs(&[(r"C:\b\uno", r"C:\a\uno")])), None));
        assert!(!d.is_soon(30.0), "lo que se está haciendo ya es deshacer");
        d.end(id, &Outcome { steps: pairs(&[(r"C:\b\uno", r"C:\a\uno")]), ..Outcome::default() });
        assert_eq!(obey(&mut d, 30.0), Some(Job::Put(pairs(&[(r"C:\b\x", r"C:\a\x")]))));
        assert_eq!(names(&d), "- larga");
    }

    #[test]
    fn no_se_recuerda_todo_para_siempre() {
        let mut d = Deeds::default();
        (0..DEEDS + 10).for_each(|n| did(&mut d, &format!("n{n}")));
        let mut many = 0;
        d.ask(false);
        while obey(&mut d, 0.0).is_some() {
            many += 1;
            d.ask(false);
        }
        assert_eq!((many, names(&d)), (DEEDS, "- n10".into()));
        // De muchos archivos, menos. Lo último, siempre.
        for n in 0..3 {
            let steps: Vec<_> = (0..FILES * 2 / 3).map(|i| (format!(r"C:\a\{i}"), format!(r"C:\{n}\{i}"))).collect();
            let id = d.start(n.to_string(), Job::Move { paths: vec![], to: String::new() }, 0.0);
            d.end(id, &Outcome { steps, ..Outcome::default() });
        }
        assert_eq!((d.kept[0].len(), names(&d)), (1, "2 -".into()));
        // Justo hasta el límite, y uno más.
        for (many, kept) in [(FILES - 1, 1), (1, 2), (1, 2)] {
            let id = d.start(many.to_string(), Job::Put(vec![]), 0.0);
            d.end(id, &Outcome { steps: vec![Default::default(); many], ..Outcome::default() });
            assert_eq!(d.kept[0].len(), kept);
        }
        let steps = vec![Default::default(); FILES * 2];
        let id = d.start("todos".into(), Job::Put(vec![]), 0.0);
        d.end(id, &Outcome { steps, ..Outcome::default() });
        assert_eq!((d.kept[0].len(), names(&d)), (1, "todos -".into()));
    }

    #[test]
    fn se_dice_con_palabras() {
        let copy = |paths: &[&str]| Job::Copy { paths: all(paths), to: r"C:\Mis cosas".into() };
        let shift = |paths: &[&str]| Job::Move { paths: all(paths), to: r"D:\".into() };
        let rename = Job::Put(pairs(&[(r"C:\a\viejo.txt", r"C:\a\nuevo.txt")]));
        let make = Job::Make { path: r"C:\a\Nueva carpeta".into(), seed: Seed::Folder };
        let two = [r"C:\a\x.txt", r"C:\a\y.txt"];
        let done = |n: usize| Outcome {
            steps: two[..n].iter().map(|p| (p.to_string(), "b".into())).collect(),
            ..Outcome::default()
        };
        for (job, name, es, en_name, en) in [
            (
                copy(&two[..1]),
                "copiar «x.txt»",
                "Se ha copiado «x.txt» en «Mis cosas»",
                "copy “x.txt”",
                "“x.txt” was copied to “Mis cosas”",
            ),
            (
                copy(&two),
                "copiar 2 elementos",
                "Se han copiado 2 elementos en «Mis cosas»",
                "copy 2 items",
                "2 items were copied to “Mis cosas”",
            ),
            (
                shift(&two[..1]),
                "mover «x.txt»",
                "Se ha movido «x.txt» a «D:»",
                "move “x.txt”",
                "“x.txt” was moved to “D:”",
            ),
            (
                shift(&two),
                "mover 2 elementos",
                "Se han movido 2 elementos a «D:»",
                "move 2 items",
                "2 items were moved to “D:”",
            ),
            (
                Job::Bin(all(&two[..1])),
                "borrar «x.txt»",
                "«x.txt» está en la Papelera",
                "delete “x.txt”",
                "“x.txt” is in the Recycle Bin",
            ),
            (
                Job::Bin(all(&two)),
                "borrar 2 elementos",
                "2 elementos están en la Papelera",
                "delete 2 items",
                "2 items are in the Recycle Bin",
            ),
            (rename, "cambiar el nombre de «viejo.txt»", "", "rename “viejo.txt”", ""),
            (make, "crear «Nueva carpeta»", "", "create “Nueva carpeta”", ""),
        ] {
            assert_eq!((job.name(true).as_str(), job.name(false).as_str()), (name, en_name));
            let n = if name.contains('2') { 2 } else { 1 };
            let deed = |spanish| Deed { name: job.name(spanish), job: job.clone() };
            let say = |spanish| deed(spanish).told(None, &done(n), spanish).unwrap_or_default();
            assert_eq!((say(true).as_str(), say(false).as_str()), (es, en));
        }
        // De varios nombres se dice cuántos, sin contar dos veces el que pasa por otro.
        let turn = pairs(&[(r"C:\a", r"C:\t"), (r"C:\b", r"C:\A"), (r"C:\c", r"C:\d"), (r"C:\T", r"C:\b")]);
        let job = Job::Put(turn.clone());
        assert_eq!([job.name(true), job.name(false)], ["cambiar el nombre de 3 elementos", "rename 3 items"]);
        let told = |steps: &[_], stopped| {
            let out = Outcome { steps: steps.to_vec(), stopped, ..Outcome::default() };
            [true, false].map(|es| Deed { name: job.name(es), job: job.clone() }.told(None, &out, es).unwrap())
        };
        assert_eq!(told(&turn, false), ["Se ha cambiado el nombre de 3 elementos", "3 items were renamed"]);
        assert_eq!(told(&turn[1..3], false), ["Se ha cambiado el nombre de 2 elementos", "2 items were renamed"]);
        assert_eq!(told(&turn[1..2], false), ["Se ha cambiado el nombre de «b»", "“b” was renamed"]);
        let half = ["Se ha quedado a medias: cambiar el nombre de 3 elementos", "Only partly done: rename 3 items"];
        assert_eq!(told(&turn[..2], true), half);
        // Lo que le cambia el orden a lo que se lee no se enseña.
        assert_eq!(Job::Bin(all(&["C:\\a\\factura\u{202E}fdp.exe"])).name(true), "borrar «facturafdp.exe»");
    }

    /// Lo que se dice al deshacer, y cuando algo no ha salido como se pidió.
    #[test]
    fn se_dice_lo_que_ha_pasado() {
        let deed = |spanish| {
            let job = Job::Bin(all(&[r"C:\a\x", r"C:\a\y"]));
            Deed { name: job.name(spanish), job }
        };
        let one = || pairs(&[(r"C:\a\x", "b")]);
        let some = Outcome { steps: one(), ..Outcome::default() };
        let say = |way, out: &Outcome| [true, false].map(|es| deed(es).told(way, out, es).unwrap_or_default());
        // Se dice lo que se ha hecho de verdad, que puede ser menos de lo que se pidió.
        assert_eq!(say(None, &some), ["«x» está en la Papelera", "“x” is in the Recycle Bin"]);
        assert_eq!(say(Some(false), &some), ["Deshecho: borrar 2 elementos", "Undone: delete 2 items"]);
        assert_eq!(say(Some(true), &some), ["Hecho otra vez: borrar 2 elementos", "Done again: delete 2 items"]);
        // Si se ha dicho que no a la pregunta de Windows, ya se sabe.
        let left = Outcome { left: all(&[r"C:\a\x", r"C:\a\y"]), ..Outcome::default() };
        assert_eq!(say(None, &left), ["", ""]);
        assert_eq!(say(Some(false), &left), ["", ""]);
        let gone = |paths: &[&str]| Outcome { gone: all(paths), steps: one(), ..Outcome::default() };
        let want = ["«y» ya no está donde estaba", "“y” is no longer where it was"];
        assert_eq!(say(None, &gone(&[r"C:\a\y"])), want);
        assert_eq!(say(Some(false), &gone(&[r"C:\a\y"])), want);
        let want = ["2 elementos ya no están donde estaban", "2 items are no longer where they were"];
        assert_eq!(say(Some(true), &gone(&[r"C:\a\x", r"C:\a\y"])), want);
        // Con estos Windows haría lo que se le pidiera a otro archivo.
        let odd = |paths: &[&str]| Outcome { odd: all(paths), steps: one(), ..Outcome::default() };
        let want = ["Windows no admite el nombre de «y.»", "Windows does not accept the name of “y.”"];
        assert_eq!(say(None, &odd(&[r"C:\a\y."])), want);
        let want = ["Windows no admite el nombre de 2 elementos", "Windows does not accept the name of 2 items"];
        assert_eq!(say(None, &odd(&[r"C:\a\y.", r"C:\a\x "])), want);
    }

    /// Windows puede haberse dejado alguno, porque se le ha dicho o porque no ha podido. Se dicen los que se han hecho, y
    /// para deshacerlo, los que tienen vuelta.
    #[test]
    fn se_cuentan_los_que_se_han_hecho() {
        let end = |job: &Job, steps: &[(&str, &str)], over: &[&str]| {
            let out = Outcome { steps: pairs(steps), over: all(over), ..Outcome::default() };
            let mut d = Deeds::default();
            let id = d.start(job.name(true), job.clone(), 0.0);
            d.meet(id, &out, true);
            let deed = d.end(id, &out).unwrap().deed;
            (deed.told(None, &out, true).unwrap_or_default(), d.name(false).unwrap_or("-").to_string())
        };
        let is = |text: &str, back: &str| (text.to_string(), back.to_string());
        let (paths, to) = (all(&[r"C:\a\1", r"C:\a\2", r"C:\a\3"]), r"C:\b".to_string());
        let steps = [(r"C:\a\1", r"C:\b\1"), (r"C:\a\2", r"C:\b\2"), (r"C:\a\3", r"C:\b\3 (2)")];
        let copy = Job::Copy { paths: paths.clone(), to: to.clone() };
        assert_eq!(end(&copy, &steps, &[]), is("Se han copiado 3 elementos en «b»", "copiar 3 elementos"));
        assert_eq!(end(&copy, &steps[1..], &[]), is("Se han copiado 2 elementos en «b»", "copiar 2 elementos"));
        assert_eq!(end(&copy, &steps[2..], &[]), is("Se ha copiado «3» en «b»", "copiar «3»"));
        // Encima de otro también se ha copiado, pero quitarlo dejaría la carpeta sin ninguno de los dos.
        let over = is("Se han copiado 2 elementos en «b»", "copiar «3»");
        assert_eq!(end(&copy, &steps[2..], &[r"c:\B\1"]), over);
        assert_eq!(end(&copy, &[], &[r"C:\b\2"]), is("Se ha copiado «2» en «b»", "-"));
        // De una carpeta que se junta con la que había se cuenta ella, y tiene vuelta si ha llevado algo.
        let inner = [(r"C:\a\2\x\y", r"C:\b\2\x\y"), (r"C:\a\2\z", r"C:\b\2\z")];
        assert_eq!(end(&copy, &inner, &[r"C:\b\2"]), is("Se ha copiado «2» en «b»", "copiar «2»"));
        assert_eq!(end(&copy, &inner[..1], &[r"C:\b\2", r"C:\b\1"]).1, "copiar «2»");
        // Que otra empiece igual no quiere decir nada.
        assert_eq!(end(&copy, &[(r"C:\a\22", r"C:\b\22")], &[]).0, "");

        let shift = Job::Move { paths: paths.clone(), to };
        assert_eq!(end(&shift, &steps[..2], &[]), is("Se han movido 2 elementos a «b»", "mover 2 elementos"));
        let whole = [inner[0], inner[1], (r"C:\a\2\x", ""), (r"C:\a\2", "")];
        assert_eq!(end(&shift, &whole, &[r"C:\b\2"]), is("Se ha movido «2» a «b»", "mover «2»"));

        let bin = Job::Bin(paths);
        let binned = [(r"C:\a\1", r"C:\$Recycle.Bin\S-1\$R1"), (r"C:\a\3", r"C:\$Recycle.Bin\S-1\$R3")];
        assert_eq!(end(&bin, &binned, &[]), is("2 elementos están en la Papelera", "borrar 2 elementos"));
        assert_eq!(end(&bin, &binned[1..], &[]), is("«3» está en la Papelera", "borrar «3»"));

        // Uno que pasa por otro nombre cuenta una vez.
        let turn = [(r"C:\a", r"C:\t"), (r"C:\b", r"C:\a"), (r"C:\t", r"C:\b"), (r"C:\c", r"C:\d")];
        let rename = Job::Put(pairs(&turn));
        let three = is("Se ha cambiado el nombre de 3 elementos", "cambiar el nombre de 3 elementos");
        assert_eq!(end(&rename, &turn, &[]), three);
        let two = is("Se ha cambiado el nombre de 2 elementos", "cambiar el nombre de 2 elementos");
        assert_eq!(end(&rename, &turn[..3], &[]), two);
        assert_eq!(end(&rename, &turn[3..], &[]), is("Se ha cambiado el nombre de «c»", "cambiar el nombre de «c»"));
    }

    /// De una carpeta a la que se le ha dicho que pare no se sabe si ha ido entera.
    #[test]
    fn se_dice_que_se_ha_quedado_a_medias() {
        let (paths, to) = (all(&[r"C:\a\x"]), r"C:\b".to_string());
        let steps = pairs(&[(r"C:\a\x", r"C:\b\x")]);
        let out = |stopped| Outcome { steps: steps.clone(), stopped, ..Outcome::default() };
        let say = |job: &Job, way, out: &Outcome| {
            [true, false].map(|es| Deed { name: job.name(es), job: job.clone() }.told(way, out, es).unwrap_or_default())
        };
        let copy = Job::Copy { paths: paths.clone(), to: to.clone() };
        let shift = Job::Move { paths: paths.clone(), to };
        let bin = Job::Bin(paths);
        let copied = ["Se ha quedado a medias: copiar «x»", "Only partly done: copy “x”"];
        assert_eq!(say(&copy, None, &out(true)), copied);
        assert_eq!(say(&shift, None, &out(true)), ["Se ha quedado a medias: mover «x»", "Only partly done: move “x”"]);
        // Da igual en qué sentido se estuviera yendo.
        assert_eq!(say(&copy, Some(true), &out(true)), copied);
        assert_eq!(say(&copy, Some(false), &out(true)), copied);
        // Lo que va a la Papelera va entero o no va.
        assert_eq!(say(&bin, None, &out(true)), say(&bin, None, &out(false)));
        // Si no se ha llegado a hacer nada, ya se sabe.
        let none = Outcome { left: all(&[r"C:\a\x"]), stopped: true, ..Outcome::default() };
        assert_eq!([say(&copy, None, &none), say(&copy, Some(false), &none)], [["", ""], ["", ""]]);
    }

    /// Parte de un encargo se hace al momento, y lo demás después.
    #[test]
    fn lo_que_se_hace_en_dos_veces_se_cuenta_junto() {
        let one = |n: &str| {
            let at = |what: &str| format!(r"C:\{what}\{n}");
            Outcome {
                steps: vec![(at("a"), at("b"))],
                over: vec![at("over")],
                left: vec![at("left")],
                gone: vec![at("gone")],
                odd: vec![at("odd")],
                stopped: n == "1",
            }
        };
        let both = one("1").then(one("2"));
        assert_eq!(both.steps, pairs(&[(r"C:\a\1", r"C:\b\1"), (r"C:\a\2", r"C:\b\2")]));
        assert_eq!(both.over, [r"C:\over\1", r"C:\over\2"]);
        assert_eq!(both.left, [r"C:\left\1", r"C:\left\2"]);
        assert_eq!(both.gone, [r"C:\gone\1", r"C:\gone\2"]);
        assert_eq!(both.odd, [r"C:\odd\1", r"C:\odd\2"]);
        assert!(both.stopped && one("2").then(one("1")).stopped && !one("2").then(one("3")).stopped);
    }

    // ---------------------------------------------------------------- un Windows de mentira

    /// Las rutas de un disco, con lo que lleva cada archivo. Las carpetas no llevan nada.
    #[derive(Clone, Default)]
    struct Disk {
        all: BTreeMap<String, Option<usize>>,
        bins: usize,
        /// Cuántas veces se han juntado dos carpetas.
        merges: usize,
    }

    /// Lo que se contesta cuando ya hay uno con ese nombre.
    #[derive(Clone, Copy, PartialEq)]
    enum Say {
        Skip,
        Both,
        Stop,
    }

    impl Disk {
        fn kids(&self, folder: &str) -> Vec<String> {
            self.all.keys().filter(|p| route::parent(p) == Some(folder)).cloned().collect()
        }

        fn shift(&mut self, from: &str, to: &str, copies: bool) {
            let own: Vec<_> =
                self.all.iter().filter(|(p, _)| route::is_in(p, from)).map(|(p, d)| (p.clone(), *d)).collect();
            for (p, d) in own {
                if !copies {
                    self.all.remove(&p);
                }
                self.all.insert(format!("{to}{}", &p[from.len()..]), d);
            }
        }

        /// Cuenta lo de dentro de una carpeta que ya se ha copiado entera.
        fn tell_inside(&self, t: &mut Tally, from: &str, to: &str) {
            for kid in self.kids(to) {
                let own = route::join(from, route::name(&kid));
                t.before(&own, kid.clone(), |_| None);
                t.after(own.clone(), End::Done(Some(kid.clone())));
                self.tell_inside(t, &own, &kid);
            }
        }

        /// Lleva una cosa a un sitio como Windows. Devuelve si se sigue con las demás.
        fn send(&mut self, t: &mut Tally, from: &str, to: &str, copies: bool, say: &mut dyn FnMut() -> Say) -> bool {
            let there = self.all.get(to).map(Option::is_none);
            t.before(from, to.into(), |_| there);
            let is_folder = self.all[from].is_none();
            let mut goal = to.to_string();
            match there {
                Some(true) if is_folder => {
                    self.merges += 1;
                    t.after(from.into(), End::Done(Some(to.into())));
                    for kid in self.kids(from) {
                        if !self.send(t, &kid, &route::join(to, route::name(&kid)), copies, say) {
                            return false;
                        }
                    }
                    if !copies && self.kids(from).is_empty() {
                        self.all.remove(from);
                    }
                    return true;
                }
                Some(_) => match say() {
                    Say::Skip => {
                        t.after(from.into(), End::Skipped);
                        return true;
                    }
                    Say::Stop => {
                        t.after(from.into(), End::Stopped);
                        return false;
                    }
                    Say::Both => {
                        goal = (2..).map(|n| format!("{to} ({n})")).find(|p| !self.all.contains_key(p)).unwrap()
                    }
                },
                None => {}
            }
            self.shift(from, &goal, copies);
            t.after(from.into(), End::Done(Some(goal.clone())));
            if copies {
                self.tell_inside(t, from, &goal);
            }
            true
        }

        fn obey(&mut self, job: &Job, say: &mut dyn FnMut() -> Say) -> Outcome {
            let is_copy = matches!(job, Job::Copy { .. });
            let mut asked: Vec<(String, String)> = match job {
                Job::Copy { paths, to } | Job::Move { paths, to } => {
                    paths.iter().map(|p| (p.clone(), route::join(to, route::name(p)))).collect()
                }
                Job::Put(all) => all.clone(),
                Job::Bin(paths) => {
                    let bin = |p: &String| {
                        self.bins += 1;
                        (p.clone(), format!(r"C:\$Recycle.Bin\S-1\$R{}", self.bins))
                    };
                    paths.iter().map(bin).collect()
                }
                Job::Erase(paths) => {
                    paths.iter().for_each(|p| self.all.retain(|q, _| !route::is_in(q, p)));
                    return Outcome::default();
                }
                Job::Make { path, seed } => {
                    self.all.insert(path.clone(), (*seed != Seed::Folder).then_some(7));
                    return Outcome { steps: vec![(String::new(), path.clone())], ..Outcome::default() };
                }
                Job::Take { .. } | Job::Link(_) | Job::Unpack(_) | Job::Pack(_) => unreachable!(),
            };
            let (mut gone, mut news, mut ends) = (vec![], vec![], vec![]);
            for (_, folder) in asked.extract_if(.., |a| a.0.is_empty()) {
                self.make_up_to(&folder);
                news.push((String::new(), folder));
            }
            let empty: Vec<_> = asked.extract_if(.., |a| a.1.is_empty()).collect();
            asked.retain(|(p, _)| {
                self.all.contains_key(p) || {
                    gone.push(p.clone());
                    false
                }
            });
            let mut t = Tally::new(asked.iter().map(|a| a.0.clone()).collect(), is_copy);
            for (from, to) in &asked {
                assert!(self.all.contains_key(from), "{job:?} {from}");
                self.make_up_to(route::parent(to).unwrap());
                if !self.send(&mut t, from, to, is_copy, say) {
                    break;
                }
            }
            for (folder, _) in empty {
                if self.kids(&folder).is_empty() {
                    self.all.remove(&folder);
                    ends.push((folder, String::new()));
                }
            }
            let mut out = t.end(|p| self.all.contains_key(p));
            out.steps = [news, out.steps, ends].concat();
            Outcome { gone, ..out }
        }

        /// Hace esa carpeta y las de encima, si faltan.
        fn make_up_to(&mut self, folder: &str) {
            for c in route::crumbs(folder).into_iter().skip(1) {
                self.all.entry(c.path).or_default();
            }
        }

        /// Lo que hay fuera de la Papelera.
        fn seen(&self) -> Vec<(String, Option<usize>)> {
            self.all.iter().filter(|(p, _)| !is_binned(p)).map(|(p, d)| (p.clone(), *d)).collect()
        }
    }

    /// Al deshacerlo todo queda como al principio, y al rehacerlo, como al final.
    #[test]
    fn al_azar_todo_vuelve_a_su_sitio() {
        let (mut undone, mut merges, mut stops) = (0, 0, 0);
        for seed in 0..3000 {
            let mut dice = Dice::new(seed);
            let mut disk = Disk::default();
            for (i, p) in [r"C:\a", r"C:\b", r"C:\b\x", r"C:\b\x\y", r"C:\c"].iter().enumerate() {
                disk.all.insert(p.to_string(), None);
                for name in ["x", "y", "z"] {
                    let p = route::join(p, name);
                    if dice.below(2) == 0 && !disk.all.contains_key(&p) {
                        disk.all.insert(p, (name != "x").then_some(i * 10 + dice.below(10)));
                    }
                }
            }
            let mut d = Deeds::default();
            let mut states = vec![disk.clone()];
            for _ in 0..8 {
                let folders: Vec<_> =
                    disk.all.iter().filter(|(p, k)| k.is_none() && !p.contains('$')).map(|(p, _)| p.clone()).collect();
                let things: Vec<_> = disk.all.keys().filter(|p| p.len() > 4 && !p.contains('$')).cloned().collect();
                if things.is_empty() {
                    break;
                }
                let to = folders[dice.below(folders.len())].clone();
                let mut paths: Vec<_> =
                    (0..1 + dice.below(3)).map(|_| things[dice.below(things.len())].clone()).collect();
                paths.sort();
                paths.dedup();
                paths.retain(|p| !route::is_in(&to, p) && route::parent(p) != Some(&to));
                // Juntar una carpeta con otra que la contiene: Windows no dice cuándo desaparece, y al volver puede
                // faltar una carpeta vacía.
                paths.retain(|p| !route::is_in(p, &route::join(&to, route::name(p))));
                let free =
                    |name: &str| (0..).map(|n| format!("{name}{n}")).find(|p| !disk.all.contains_key(p)).unwrap();
                let job = match dice.below(6) {
                    0 | 1 => Job::Copy { paths, to },
                    2 | 3 => Job::Move { paths, to },
                    4 => Job::Bin(paths),
                    _ if dice.below(2) == 0 => {
                        let old = things[dice.below(things.len())].clone();
                        let new = free(&route::join(route::parent(&old).unwrap(), "n"));
                        Job::Put(vec![(old, new)])
                    }
                    _ => {
                        let seed = if dice.below(2) == 0 { Seed::Folder } else { Seed::Empty };
                        Job::Make { path: free(&route::join(&to, "m")), seed }
                    }
                };
                let Some(job) = job.tidy() else { continue };
                let id = d.start(String::new(), job.clone(), 0.0);
                let mut say = || {
                    let s = [Say::Skip, Say::Both, Say::Both, Say::Stop][dice.below(4)];
                    stops += usize::from(s == Say::Stop);
                    s
                };
                let out = disk.obey(&job, &mut say);
                d.end(id, &out);
                if !out.steps.is_empty() {
                    states.push(disk.clone());
                }
            }
            merges += disk.merges;
            // Adelante y atrás unas cuantas veces, y acabando en cada punta.
            let mut at = states.len() - 1;
            let mut check = |d: &mut Deeds, disk: &mut Disk, redo: bool, at: &mut usize| {
                d.ask(redo);
                let Some((id, job)) = d.next(100.0) else { return false };
                let out = disk.obey(&job, &mut || panic!("vuelta {seed}: no debería haber nada en su sitio: {job:?}"));
                assert!(out.gone.is_empty() && out.left.is_empty(), "vuelta {seed}: {job:?} {out:?}");
                d.end(id, &out);
                *at = if redo { *at + 1 } else { *at - 1 };
                assert_eq!(disk.seen(), states[*at].seen(), "vuelta {seed}, {at}: {job:?}");
                undone += 1;
                true
            };
            for _ in 0..10 {
                let redo = dice.below(2) == 0;
                check(&mut d, &mut disk, redo, &mut at);
            }
            while check(&mut d, &mut disk, false, &mut at) {}
            assert_eq!(at, 0);
            while check(&mut d, &mut disk, true, &mut at) {}
            assert_eq!(at, states.len() - 1);
        }
        assert!(undone > 30_000 && merges > 300 && stops > 300, "{undone} {merges} {stops}");
    }
}
