//! Une lo que se lee con las páginas y responde a lo que se pulsa.

use crate::act::{self, End};
use crate::performance::{Graphics, Moment};
use crate::processes::{News, Reader, Snapshot, What};
use crate::services::{self as manager, Trouble};
use crate::startup::{self, Entry};
use crate::{history, sessions};
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tessera_app::frame::{Input, Mods, Program, Waker, Window};
use tessera_app::surface::Renderer;
use tessera_app::{clipboard, log, programs};
use tessera_core::columns::{self, Columns};
use tessera_core::command::Command;
use tessera_core::menu::{self, Item};
use tessera_core::panels::Look;
use tessera_core::search;
use tessera_core::services::{self, Order, Service, State};
use tessera_core::table::{Column, Key, List, Row, Sort, View};
use tessera_core::tasks::{self, Id, Owner, Process, Seen, Session, bytes, percent};
use tessera_core::tasks_view::{self as view, Act, Button, Meter, Tab, place_of, seen};
use tessera_core::ui::{HISTORY, Scene};
use tessera_core::usage::{self, History};
use windows::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, PROCESS_CREATION_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que se le da a un programa para cerrarse antes de decir que no se pudo.
const PATIENCE: Duration = Duration::from_secs(3);
/// Lo que se deja leer un aviso.
const SAID: Duration = Duration::from_secs(6);
/// Windows anota el historial cada hora, y lo último lo suma al preguntarlo.
const USED: Duration = Duration::from_secs(60);
/// Los procesos de un árbol que se nombran, y los procesadores que caben en un menú.
const NAMED: usize = 8;
const CORES: u32 = 24;

/// Se abre en los programas de inicio.
pub const STARTUP: usize = 1;

/// Lo que ofrece el menú de una fila.
#[derive(Clone, Debug, PartialEq)]
enum Do {
    End,
    /// Termina estos, que salieron unos de otros.
    Tree(Vec<Id>),
    /// Ese proceso, en Detalles.
    Details(u32),
    /// Los servicios que corren en él.
    Services(u32),
    Folder,
    CopyPath,
    Efficiency(bool),
    Priority(PROCESS_CREATION_FLAGS),
    /// En qué procesadores puede correr, un bit por cada uno.
    Affinity(usize),
    Order(Order),
    Disconnect,
    SignOut,
    /// Pone o quita una columna.
    Column(Sort),
    /// Las columnas que hay si no se toca nada.
    Usual,
    Open(String),
    Web(String),
    Windows,
}

/// Lo que vuelve de un trabajo hecho aparte.
enum Done {
    Did(Result<(), String>),
    /// Se pidió terminar algo como administrador.
    Ended(String, Vec<Id>, Result<(), String>),
    Used(Result<History, String>),
}

pub struct Tasks {
    waker: Waker,
    reader: Option<Reader>,
    done: (Sender<Done>, Receiver<Done>),
    cores: u32,
    tab: Tab,
    /// Las que se ven en Procesos y en Usuarios.
    columns: Columns,
    /// Por qué columna se ordena cada página, y si de menos a más.
    orders: HashMap<Tab, (Sort, bool)>,
    view: View,
    now: Option<Snapshot>,
    sessions: Vec<Session>,
    services: Vec<Service>,
    /// El historial, y cuándo se leyó.
    used: Option<(History, Instant)>,
    loading: bool,
    list: List,
    selected: Option<Key>,
    /// El proceso que hay que elegir en cuanto se lea, si se viene de otra página a verlo.
    wanted: Option<u32>,
    /// Lecturas hechas, para las pruebas.
    count: u64,
    /// El último aviso, y cuándo se dio.
    said: Option<(String, Instant)>,
    /// Lo que se está haciendo aparte. De una en una.
    doing: Option<String>,
    /// Por qué no se puede leer la página.
    trouble: Option<String>,
    ending: Vec<(String, Vec<Id>, Instant)>,
    /// Lo que había debajo al apretar el botón derecho.
    under: Option<Option<Act>>,
    /// Sobre qué fila se abrió el menú, si es de una, y qué ofrece.
    menu: Option<(Option<Key>, Vec<Do>)>,
    acts: Vec<Act>,
    /// Iconos ya pedidos.
    asked: HashSet<String>,
    moment: Moment,
    history: BTreeMap<String, VecDeque<f32>>,
    entries: Vec<Entry>,
}

fn image(path: &str) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    h.finish()
}

/// Si una página se puede ordenar por ahí.
fn has(t: Tab, sort: Sort, own: &Columns) -> bool {
    sort == Sort::Name || t.sheet(own).is_some_and(|s| s.columns.iter().any(|c| c.sort == sort))
}

/// Cómo se ordena una página si nadie dice otra cosa: por lo que más gasta o, si no se ve, por el nombre.
fn first(t: Tab, own: &Columns) -> (Sort, bool) {
    let by_name = matches!(t, Tab::Details | Tab::Services) || !has(t, Sort::Cpu, own);
    if by_name { (Sort::Name, true) } else { (Sort::Cpu, false) }
}

/// Con qué orden se quedó cada página, si sigue teniendo esa columna.
fn orders(kept: &Value, own: &Columns) -> HashMap<Tab, (Sort, bool)> {
    let of = |t: Tab| {
        let own = &kept["orders"][t.name()];
        let (sort, up) = if t == Tab::Processes { (&kept["sort"], &kept["up"]) } else { (&own[0], &own[1]) };
        Some((Sort::named(sort.as_str()?)?, *up == true))
    };
    Tab::ALL.into_iter().map(|t| (t, of(t).filter(|(s, _)| has(t, *s, own)).unwrap_or(first(t, own)))).collect()
}

/// Por qué no se hizo lo que se pidió a un servicio.
fn explain(t: Trouble, spanish: bool) -> String {
    let tr = |es: &'static str, en: &'static str| if spanish { es } else { en };
    match t {
        Trouble::Needed(all) => {
            // Con los tres primeros se sabe de qué va.
            let mut names = all[..all.len().min(3)].join(", ");
            if all.len() > 3 {
                names += &format!(" {} {} {}", tr("y", "and"), all.len() - 3, tr("más", "more"));
            }
            format!(
                "{} {names}",
                tr("Antes hay que detener los que lo necesitan:", "Stop the ones that need it first:")
            )
        }
        Trouble::Idle => {
            tr("Se inició y se detuvo solo: no tenía nada que hacer", "It started and stopped: it had nothing to do")
                .into()
        }
        Trouble::Late => tr("El servicio tarda en responder", "The service is slow to respond").into(),
        Trouble::Other(why) => why,
    }
}

impl Tasks {
    pub fn new(waker: Waker, kept: Value) -> Tasks {
        let columns = kept["columns"].as_array().map(|all| Columns::named(all.iter().filter_map(Value::as_str)));
        let columns = columns.unwrap_or_default();
        let mut out = Tasks {
            waker,
            reader: None,
            done: channel(),
            cores: unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1),
            tab: kept["page"].as_str().and_then(Tab::named).unwrap_or_default(),
            orders: orders(&kept, &columns),
            columns,
            // La de uno mismo sale desplegada.
            view: View { open: HashSet::from([Key::Session(sessions::own())]), ..View::default() },
            now: None,
            sessions: vec![],
            services: vec![],
            used: None,
            loading: false,
            list: List::default(),
            selected: None,
            wanted: None,
            count: 0,
            said: None,
            doing: None,
            trouble: None,
            ending: vec![],
            under: None,
            menu: None,
            acts: vec![],
            asked: HashSet::new(),
            moment: Moment::default(),
            history: BTreeMap::new(),
            entries: vec![],
        };
        out.sort();
        out
    }

    fn tr<T>(&self, es: T, en: T) -> T {
        self.view.tr((es, en))
    }

    fn what(&self) -> What {
        match self.tab {
            Tab::Processes => What::Processes,
            Tab::Performance => What::Meters,
            Tab::Users => What::Users,
            Tab::Details => What::Details,
            Tab::Services => What::Services,
            Tab::History | Tab::Startup => What::Nothing,
        }
    }

    /// La página que se ve se ordena como se dejó.
    fn sort(&mut self) {
        (self.view.sort, self.view.up) = self.orders.get(&self.tab).copied().unwrap_or_default();
    }

    /// Rehace la lista con lo último que se leyó.
    fn rebuild(&mut self, hold: bool) {
        self.view.held = hold.then(|| self.list.rows.iter().map(|r| r.key.clone()).collect());
        let v = &self.view;
        self.list = match (self.tab, &self.now, &self.used) {
            (Tab::Services, ..) => services::list(&self.services, v),
            (Tab::History, _, Some((h, _))) => usage::list(h, v),
            (tab @ (Tab::Processes | Tab::Users | Tab::Details), Some(s), _) => {
                let named = |p: &Process| s.names.get(&p.id).cloned().unwrap_or_default();
                let seen = Seen { now: &s.reading, loads: &s.loads, wins: &s.wins, named: &named, more: &s.more };
                match tab {
                    Tab::Users => tasks::users(&seen, &self.sessions, &self.columns, v),
                    Tab::Details => {
                        let owner = |p: &Process| match &s.owners {
                            Some(all) => all.get(&p.id).cloned().unwrap_or_default(),
                            // Viene de otra página: enseguida se sabrá.
                            None => Owner { user: "…".into(), bits: "…" },
                        };
                        tasks::details(&seen, &owner, v)
                    }
                    _ => tasks::processes(&seen, &self.columns, v),
                }
            }
            _ => List::default(),
        };
        if self.selected.as_ref().is_some_and(|k| self.list.place(k).is_none()) {
            self.selected = None;
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.said = Some((text.into(), Instant::now()));
    }

    /// Hace algo que puede tardar sin parar la ventana.
    fn apart(&self, job: impl FnOnce() -> Done + Send + 'static) {
        let (to, waker) = (self.done.0.clone(), self.waker);
        std::thread::spawn(move || {
            let _ = to.send(job());
            waker.wake();
        });
    }

    fn read_now(&self) {
        if let Some(r) = &self.reader {
            r.now();
        }
    }

    /// Vuelve a leer el historial, si no se está en ello.
    fn read_used(&mut self) {
        if !std::mem::replace(&mut self.loading, true) {
            self.apart(|| Done::Used(history::ask()));
        }
    }

    fn finished(&mut self, d: Done, w: &mut Window) {
        match d {
            Done::Used(r) => {
                self.loading = false;
                match r {
                    Ok(h) => {
                        self.count += 1;
                        self.used = Some((h, Instant::now()));
                        if self.tab == Tab::History {
                            self.trouble = None;
                            self.rebuild(w.busy());
                        }
                    }
                    Err(e) if self.tab == Tab::History => self.failed(e),
                    Err(_) => {}
                }
            }
            Done::Did(r) => {
                self.doing = None;
                if let Err(e) = r {
                    self.say(e);
                }
            }
            Done::Ended(name, ids, r) => {
                self.doing = None;
                match r {
                    Ok(()) => self.ending.push((name, ids, Instant::now())),
                    Err(e) => self.say(e),
                }
            }
        }
        self.read_now();
        w.refresh();
    }

    /// Falla cada vez que lo intenta: se apunta una.
    fn failed(&mut self, e: String) {
        if self.trouble.as_ref() != Some(&e) {
            log::line(&format!("administrador de tareas, {}: {e}", self.tab.name()));
        }
        self.trouble = Some(e);
    }

    fn news(&mut self, w: &mut Window) {
        while let Ok(d) = self.done.1.try_recv() {
            self.finished(d, w);
        }
        let Some(reader) = &self.reader else { return };
        for (path, p) in reader.pictures() {
            w.renderer().add_image(image(&path), p);
            w.refresh();
        }
        let news = match reader.take() {
            Some(Ok(n)) => n,
            Some(Err(e)) => {
                self.failed(e);
                return w.refresh();
            }
            None => return,
        };
        (self.trouble, self.count) = (None, self.count + 1);
        let live = self.tab.is_list();
        match news {
            News::Processes(mut s) => {
                if let Some(all) = s.sessions.take() {
                    self.sessions = all;
                }
                self.now = Some(*s);
                self.follow_ending();
                if live {
                    self.rebuild(w.busy());
                }
                if let Some(pid) = self.wanted.take_if(|_| self.tab == Tab::Details) {
                    let own = |r: &Row| matches!(r.key, Key::One(id) if id.pid == pid);
                    if let Some(n) = self.list.rows.iter().position(own) {
                        self.select(n, w);
                    }
                }
            }
            News::Meters(m) => self.record(m),
            News::Services(all) => {
                self.services = all;
                if live {
                    self.rebuild(w.busy());
                }
            }
        }
        w.refresh();
    }

    /// Los que se pidió terminar: se dice cuál sigue ahí.
    fn follow_ending(&mut self) {
        let Some(s) = &self.now else { return };
        let alive: HashSet<Id> = s.reading.all.iter().map(|p| p.id).collect();
        let mut stays = None;
        self.ending.retain(|(name, ids, since)| {
            let there = ids.iter().any(|i| alive.contains(i));
            let late = there && since.elapsed() >= PATIENCE;
            if late {
                stays = Some(name.clone());
            }
            there && !late
        });
        if let Some(name) = stays {
            self.say(self.tr(format!("No se pudo finalizar {name}"), format!("Couldn't end {name}")));
        }
    }

    /// Lo que se lee abajo: un aviso reciente, lo que se esté haciendo o, si no, cuántos hay.
    fn footer(&self) -> String {
        if let Some((text, _)) = self.said.as_ref().filter(|(_, at)| at.elapsed() < SAID) {
            return text.clone();
        }
        if self.trouble.is_some() {
            let (es, en) = match self.tab {
                Tab::History => ("Windows no da el historial.", "Windows doesn't give the history."),
                Tab::Services => ("No se pueden leer los servicios.", "Can't read the services."),
                _ => ("No se pueden leer los procesos.", "Can't read the processes."),
            };
            return self.tr(format!("{es} Usa el de Windows: F12."), format!("{en} Use the Windows one: F12."));
        }
        if let Some(text) = &self.doing {
            return text.clone();
        }
        if let Some((name, ..)) = self.ending.last() {
            return self.tr(format!("Finalizando {name}…"), format!("Ending {name}…"));
        }
        match self.tab {
            Tab::Performance | Tab::Startup => String::new(),
            Tab::History => match &self.used {
                Some(_) if self.loading => self.tr("Actualizando…", "Refreshing…").into(),
                Some((h, _)) => h.about(self.view.spanish),
                None => String::new(),
            },
            Tab::Users => match self.sessions.len() {
                0 => String::new(),
                1 => self.tr("1 usuario", "1 user").into(),
                n => self.tr(format!("{n} usuarios"), format!("{n} users")),
            },
            Tab::Services if self.services.is_empty() => String::new(),
            Tab::Services => {
                let (n, on) = (self.services.len(), self.services.iter().filter(|s| s.state != State::Stopped).count());
                self.tr(format!("{n} servicios, {on} en ejecución"), format!("{n} services, {on} running"))
            }
            Tab::Processes | Tab::Details => match &self.now {
                Some(s) => {
                    let n = s.reading.all.len().saturating_sub(1);
                    self.tr(format!("{n} procesos"), format!("{n} processes"))
                }
                None => String::new(),
            },
        }
    }

    fn record(&mut self, m: Moment) {
        if !m.is_ready {
            self.moment = m;
            return;
        }
        let mut put = |what: String, v: f32| {
            let h = self.history.entry(what).or_default();
            if h.len() == HISTORY {
                h.pop_front();
            }
            h.push_back(v);
        };
        if let Some(cpu) = m.cpu {
            put("cpu".into(), cpu / 100.0);
        }
        put("ram".into(), m.ram_used as f32 / m.ram_total.max(1) as f32);
        put("net".into(), (m.down + m.up) as f32);
        for d in &m.disks {
            put(format!("disk{}", d.number), d.active / 100.0);
        }
        for g in &m.cards {
            put(format!("card{}", g.card.luid), g.card.load / 100.0);
        }
        self.moment = m;
    }

    fn meters(&self) -> Vec<Meter> {
        let (m, es) = (&self.moment, self.view.spanish);
        let history =
            |what: &str| self.history.get(what).map(|h| h.iter().copied().collect::<Vec<f32>>()).unwrap_or_default();
        let giga = |v: u64| {
            let t = format!("{:.1} GB", v as f64 / f64::from(1 << 30));
            if es { t.replace('.', ",") } else { t }
        };
        // Lo que sale de comparar dos lecturas no se sabe con la primera.
        let known = |text: String| if m.is_ready { text } else { "–".into() };
        let speed = |v: u64| known(bytes(v, es) + "/s");
        let mut out = vec![
            Meter {
                title: self.tr("Procesador", "Processor").into(),
                value: m.cpu.map_or("–".into(), |v| percent(v, es)),
                detail: if es {
                    format!("{} núcleos lógicos", self.cores)
                } else {
                    format!("{} logical cores", self.cores)
                },
                history: history("cpu"),
                lines: vec![],
            },
            Meter {
                title: self.tr("Memoria", "Memory").into(),
                value: percent(m.ram_used as f32 * 100.0 / m.ram_total.max(1) as f32, es),
                detail: format!("{} {} {}", giga(m.ram_used), self.tr("de", "of"), giga(m.ram_total)),
                history: history("ram"),
                lines: vec![],
            },
        ];
        for Graphics { name, card: c, by } in &m.cards {
            let name = if name.is_empty() { self.tr("Tarjeta gráfica", "Graphics card") } else { name };
            out.push(Meter {
                title: name.into(),
                value: known(percent(c.load, es)),
                detail: format!(
                    "{} {}",
                    giga(c.memory),
                    self.tr("de memoria propia en uso", "of dedicated memory in use")
                ),
                history: history(&format!("card{}", c.luid)),
                lines: by.iter().map(|(n, v)| (n.clone(), percent(*v, es))).collect(),
            });
        }
        for d in &m.disks {
            let (read, write) = (self.tr("Lee", "Reads"), self.tr("escribe", "writes"));
            out.push(Meter {
                title: format!("{} {} ({})", self.tr("Disco", "Disk"), d.number, d.letters),
                value: known(percent(d.active, es)),
                detail: format!("{read} {} · {write} {}", speed(d.read), speed(d.written)),
                history: history(&format!("disk{}", d.number)),
                lines: vec![],
            });
        }
        // La red no tiene tope: se compara con su propio máximo del último minuto.
        let net = history("net");
        let top = net.iter().copied().fold(100_000.0, f32::max);
        out.push(Meter {
            title: self.tr("Red", "Network").into(),
            value: speed(m.down + m.up),
            detail: format!(
                "{} {} · {} {}",
                self.tr("Baja", "Down"),
                speed(m.down),
                self.tr("sube", "up"),
                speed(m.up)
            ),
            history: net.iter().map(|v| v / top).collect(),
            lines: vec![],
        });
        out
    }

    /// Cambia de página. Lo que se busca sigue puesto, como en la de Windows.
    fn turn(&mut self, tab: Tab, w: &mut Window) {
        if self.tab == tab && self.count > 0 {
            return;
        }
        self.tab = tab;
        self.sort();
        (self.selected, self.said, self.trouble) = (None, None, None);
        self.history.clear();
        self.moment = Moment::default();
        self.rebuild(false);
        w.top();
        self.enter();
    }

    /// Empieza a leer la página que se ve.
    fn enter(&mut self) {
        match self.tab {
            Tab::Startup => self.entries = startup::all(),
            Tab::History if self.used.as_ref().is_none_or(|(_, at)| at.elapsed() >= USED) => self.read_used(),
            _ => {}
        }
        if let Some(r) = &self.reader {
            r.watch(self.what());
        }
    }

    fn row(&self, key: &Key) -> Option<&Row> {
        self.list.rows.iter().find(|r| r.key == *key)
    }

    fn service(&self, id: &str) -> Option<&Service> {
        self.services.iter().find(|s| s.id == id)
    }

    fn select(&mut self, n: usize, w: &mut Window) {
        let Some(r) = self.list.rows.get(n) else { return };
        self.selected = Some(r.key.clone());
        if let Some(at) = place_of(&self.list, n, w.room()) {
            w.reveal(at);
        }
        w.refresh();
    }

    fn fold(&mut self, key: &Key, open: Option<bool>, w: &mut Window) {
        let now = self.view.open.contains(key);
        let folds = self.row(key).is_some_and(|r| r.depth == 0 && r.ids.len() > 1);
        if !folds || open.unwrap_or(!now) == now {
            return;
        }
        if now {
            self.view.open.remove(key);
        } else {
            self.view.open.insert(key.clone());
        }
        self.rebuild(true);
        w.refresh();
    }

    fn filter(&mut self, f: impl FnOnce(&mut String), w: &mut Window) {
        f(&mut self.view.filter);
        // Lo que se escribe va al filtro: Supr no puede terminar algo elegido antes.
        self.selected = None;
        self.rebuild(false);
        w.top();
    }

    /// Quién puede terminar todo eso.
    fn can_end(&self, ids: &[Id]) -> End {
        let names = self.now.as_ref().map(|s| &s.names);
        let mut out = End::Yes;
        for id in ids {
            match act::can_end(*id, names.and_then(|n| n.get(id)).map_or("", |n| &n.path)) {
                End::No => return End::No,
                End::Admin => out = End::Admin,
                End::Yes => {}
            }
        }
        out
    }

    /// Termina lo que hay en una fila. Con lo de Windows no se puede, y lo que necesita
    /// permiso de administrador se hace de uno en uno.
    fn end(&mut self, key: &Key, w: &mut Window) {
        if !matches!(key, Key::App(_) | Key::Back(_) | Key::One(_) | Key::Within(..)) {
            return;
        }
        let Some(r) = self.row(key) else { return };
        let (name, ids) = (r.name.clone(), r.ids.clone());
        match (self.can_end(&ids), &ids[..]) {
            (End::No, _) => self.say(self.tr("Windows lo necesita para funcionar", "Windows needs it to work")),
            (End::Yes, _) => self.end_all(name, ids),
            (End::Admin, _) if self.doing.is_some() => {}
            (End::Admin, [id]) => {
                let (id, window) = (*id, w.hwnd().0 as isize);
                let all = self.now.iter().flat_map(|s| &s.reading.all);
                let file = all.into_iter().find(|p| p.id == id).map_or(String::new(), |p| p.file.clone());
                self.doing = Some(self.tr(format!("Finalizando {name}…"), format!("Ending {name}…")));
                self.apart(move || Done::Ended(name, vec![id], act::end_as_admin(id, &file, window)));
            }
            (End::Admin, _) => {
                self.fold(key, Some(true), w);
                self.say(if self.tab == Tab::Users {
                    self.tr(
                        "Tiene procesos de administrador: finalízalos de uno en uno, en Detalles",
                        "It has administrator processes: end them one by one, in Details",
                    )
                } else {
                    self.tr(
                        "Tiene procesos de administrador: finalízalos de uno en uno",
                        "It has administrator processes: end them one by one",
                    )
                });
            }
        }
        w.refresh();
    }

    /// Termina los que se dejan.
    fn end_all(&mut self, name: String, ids: Vec<Id>) {
        let tries: Vec<_> = ids.iter().map(|i| act::end(*i)).collect();
        // Al cerrar uno, los demás del mismo programa suelen irse solos.
        let done = if tries.iter().any(Result::is_ok) { Ok(()) } else { tries.into_iter().collect() };
        match done {
            Ok(()) => {
                self.ending.push((name, ids, Instant::now()));
                self.read_now();
            }
            Err(e) => self.say(e),
        }
    }

    /// Arranca o para un servicio.
    fn order(&mut self, id: &str, what: Order, w: &mut Window) {
        let Some(s) = self.service(id).filter(|s| self.doing.is_none() && s.allows(what)) else { return };
        let verb = match what {
            Order::Start => self.tr("Iniciando", "Starting"),
            Order::Stop => self.tr("Deteniendo", "Stopping"),
            Order::Restart => self.tr("Reiniciando", "Restarting"),
        };
        self.doing = Some(format!("{verb} {}…", s.name));
        let (id, spanish, window) = (id.to_string(), self.view.spanish, w.hwnd().0 as isize);
        self.apart(move || Done::Did(manager::order(&id, what, window).map_err(|t| explain(t, spanish))));
        w.refresh();
    }

    /// Desconecta una sesión, o la cierra del todo.
    fn leave(&mut self, session: u32, out: bool, w: &mut Window) {
        if self.doing.is_some() {
            return;
        }
        let text =
            if out { ("Cerrando la sesión…", "Signing out…") } else { ("Desconectando…", "Disconnecting…") };
        self.doing = Some(self.tr(text.0, text.1).into());
        let (window, run) = (w.hwnd().0 as isize, if out { sessions::sign_out } else { sessions::disconnect });
        self.apart(move || Done::Did(run(session, window)));
        w.refresh();
    }

    /// Lo que hace el botón de arriba.
    fn button(&self) -> Button {
        let free = self.doing.is_none();
        let plain = |icon, text, on| Button { icon, text, danger: false, on };
        match (self.tab, &self.selected) {
            (Tab::History, _) => plain("refresh", self.tr("Actualizar", "Refresh"), !self.loading),
            (Tab::Services, k) => {
                let s = if let Some(Key::Service(id)) = k { self.service(id) } else { None };
                let can = |o| free && s.is_some_and(|s| s.allows(o));
                if s.is_some_and(|s| s.state != State::Stopped) {
                    plain("stop", self.tr("Detener", "Stop"), can(Order::Stop))
                } else {
                    plain("play", self.tr("Iniciar", "Start"), can(Order::Start))
                }
            }
            (_, Some(Key::Session(_))) => plain("signout", self.tr("Desconectar", "Disconnect"), free),
            (_, k) => Button { danger: true, ..plain("stop", self.tr("Finalizar tarea", "End task"), k.is_some()) },
        }
    }

    fn main(&mut self, w: &mut Window) {
        match (self.tab, self.selected.clone()) {
            (Tab::History, _) => self.read_used(),
            (_, Some(Key::Service(id))) => {
                let start = self.service(&id).is_some_and(|s| s.allows(Order::Start));
                self.order(&id, if start { Order::Start } else { Order::Stop }, w);
            }
            (_, Some(Key::Session(id))) => self.leave(id, false, w),
            (_, Some(k)) => self.end(&k, w),
            _ => {}
        }
        w.refresh();
    }

    /// El de una fila o el de las columnas, según lo que haya debajo. Con el teclado, el de la fila elegida.
    fn open_menu(&mut self, at: (i32, i32), w: &mut Window) {
        let of = match self.under.take() {
            Some(Some(Act::Row(k) | Act::Fold(k))) => Some(k),
            Some(None | Some(Act::Sort(_))) => None,
            None => self.selected.clone(),
            _ => return,
        };
        let Some((items, acts)) = self.offers(of.as_ref(), w) else { return };
        self.menu = Some((of, acts));
        w.menu(items, at);
    }

    /// Se suelen cambiar varios seguidos: el menú sigue abierto, y enseña cómo queda.
    fn keep_menu(&mut self, of: Option<Key>, w: &mut Window) {
        if let Some((items, acts)) = self.offers(of.as_ref(), w) {
            self.menu = Some((of, acts));
            w.keep_menu(items);
        }
    }

    /// Lo que lleva el menú de una fila, o el de las columnas.
    fn offers(&self, of: Option<&Key>, w: &Window) -> Option<(Vec<Item<usize>>, Vec<Do>)> {
        let mut items = of.map_or(Some(vec![]), |k| self.row(k).map(|r| self.choices(r)))?;
        if self.is_own() {
            let columns = self.for_columns(w.room().0);
            if of.is_none() {
                items = columns;
            } else {
                // Delante de abrir el de Windows, que va siempre al final.
                let more = Item::more("layout", self.tr("Columnas", "Columns"), columns);
                items.insert(items.len() - 1, more);
            }
        }
        (!items.is_empty()).then(|| menu::numbered(items))
    }

    /// Si la página que se ve lleva las columnas que se han elegido.
    fn is_own(&self) -> bool {
        matches!(self.tab, Tab::Processes | Tab::Users)
    }

    /// Las que se pueden ver. De las elegidas que no quepan en una ventana de ese ancho, se dice.
    fn for_columns(&self, wide: f32) -> Vec<Item<Do>> {
        let item = |c: &Column| {
            let mut text = self.tr(c.title.0, c.title.1).to_string();
            if self.columns.needs(c.sort).is_some_and(|w| w > wide) {
                text += self.tr("  ·  no cabe", "  ·  no room");
            }
            Item::switch("", text, self.columns.has(c.sort), Do::Column(c.sort))
        };
        let usual = Item::new("", self.tr("Las de siempre", "The usual ones"), Do::Usual);
        let end = [Item::line(), usual.only_if(!self.columns.is_usual())];
        columns::ALL.iter().map(item).chain(end).collect()
    }

    /// Cambia las que se ven.
    fn set_columns(&mut self, columns: Columns, w: &mut Window) {
        self.columns = columns;
        // Por una que ya no se ve no se ordena.
        for (tab, order) in &mut self.orders {
            if !has(*tab, order.0, &self.columns) {
                *order = first(*tab, &self.columns);
            }
        }
        let before = (self.view.sort, self.view.up);
        self.sort();
        self.rebuild(before == (self.view.sort, self.view.up));
        if let Some(r) = &self.reader {
            r.show(self.columns.clone());
        }
        w.refresh();
    }

    /// Lo que se puede hacer con una fila.
    fn choices(&self, r: &Row) -> Vec<Item<Do>> {
        let mut items = match &r.key {
            Key::Session(id) => self.for_session(*id),
            Key::Service(id) => self.service(id).map(|s| self.for_service(s)).unwrap_or_default(),
            Key::Used(_) => self.for_file(r),
            _ => self.for_processes(r),
        };
        items.push(Item::line());
        let web = match &r.key {
            Key::Session(_) => None,
            Key::Service(id) => {
                Some(format!("{} {}", services::common(id), self.tr("servicio de Windows", "Windows service")))
            }
            _ => {
                let file = Some(&r.path).filter(|p| !p.starts_with(programs::LISTED));
                let file = file.and_then(|p| p.rsplit('\\').next()).filter(|f| !f.is_empty());
                Some(file.unwrap_or(&r.name).to_string())
            }
        };
        items.extend(web.map(|t| Item::new("web", self.tr("Buscar en la web", "Search the web"), Do::Web(t))));
        items.push(Item::new("tasks", self.tr("Abrir el de Windows", "Open the Windows one"), Do::Windows).keys("F12"));
        items
    }

    /// Dónde está su archivo.
    fn for_file(&self, r: &Row) -> Vec<Item<Do>> {
        let known = !r.path.is_empty() && !r.path.starts_with(programs::LISTED);
        vec![
            Item::new("folder", self.tr("Abrir ubicación del archivo", "Open file location"), Do::Folder)
                .only_if(known),
            Item::new("copy", self.tr("Copiar la ruta", "Copy path"), Do::CopyPath).only_if(known),
        ]
    }

    fn for_processes(&self, r: &Row) -> Vec<Item<Do>> {
        let can = self.can_end(&r.ids);
        let alone = if let (Tab::Details, [id]) = (self.tab, &r.ids[..]) { Some(*id) } else { None };
        let mut items = vec![
            Item::new("stop", self.tr("Finalizar tarea", "End task"), Do::End)
                .keys(self.tr("Supr", "Del"))
                .danger()
                .only_if(can != End::No),
        ];
        items.extend(alone.map(|id| self.for_tree(id, can)));
        items.push(Item::line());
        match alone {
            Some(id) if manager::is_host(id.pid) => {
                let text = self.tr("Ir a los servicios", "Go to services");
                items.push(Item::new("service", text, Do::Services(id.pid)));
            }
            Some(_) => {}
            None => {
                // De varios, el que tiene la ventana.
                let wins = self.now.iter().flat_map(|s| &s.wins);
                let shown = wins.map(|w| w.pid).find(|p| r.ids.iter().any(|i| i.pid == *p));
                if let Some(pid) = shown.or(r.ids.first().map(|i| i.pid)) {
                    items.push(Item::new("details", self.tr("Ir a detalles", "Go to details"), Do::Details(pid)));
                }
            }
        }
        items.extend(self.for_file(r));
        let slow = r.ids.iter().filter_map(|i| act::efficiency(*i)).collect::<Vec<_>>();
        let slow = !slow.is_empty() && slow.iter().all(|s| *s);
        let text = self.tr("Modo de eficiencia", "Efficiency mode");
        items.push(Item::switch("sleep", text, slow, Do::Efficiency(!slow)).only_if(can == End::Yes));
        if let Some(id) = alone {
            items.push(self.for_priority(id, can));
            items.push(self.for_affinity(id, can));
        }
        items
    }

    /// Terminarlo con todos los que salieron de él. Antes se dice cuáles son.
    fn for_tree(&self, id: Id, can: End) -> Item<Do> {
        let all = self.now.as_ref().map_or(&[][..], |s| &s.reading.all);
        let mut ids = if can == End::Yes { tasks::tree(all, id) } else { vec![] };
        // Este mismo programa, el último: después no queda quien siga.
        ids.sort_by_key(|i| i.pid == std::process::id());
        let useful = ids.len() > 1 && self.can_end(&ids) == End::Yes;
        let file = |i: &Id| all.iter().find(|p| p.id == *i).map(|p| format!("{} ({})", p.file, p.id.pid));
        let mut items: Vec<Item<Do>> = ids.iter().take(NAMED).filter_map(file).map(Item::title).collect();
        if ids.len() > NAMED {
            let n = ids.len() - NAMED;
            items.push(Item::title(self.tr(format!("y {n} más"), format!("and {n} more"))));
        }
        items.push(Item::line());
        let n = ids.len();
        let text = self.tr(format!("Finalizar los {n}"), format!("End all {n}"));
        items.push(Item::new("stop", text, Do::Tree(ids)).danger());
        Item::more("tree", self.tr("Finalizar árbol de procesos", "End process tree"), items).only_if(useful)
    }

    fn for_priority(&self, id: Id, can: End) -> Item<Do> {
        let now = act::priority(id);
        let item = |(class, name): &(PROCESS_CREATION_FLAGS, (&'static str, &'static str))| {
            Item::switch("", self.tr(name.0, name.1), now == Some(*class), Do::Priority(*class))
        };
        let items = act::PRIORITIES.iter().map(item).collect();
        Item::more("speed", self.tr("Prioridad", "Priority"), items).only_if(can == End::Yes && now.is_some())
    }

    fn for_affinity(&self, id: Id, can: End) -> Item<Do> {
        let text = self.tr("Afinidad", "Affinity");
        let known = act::affinity(id).filter(|(_, all)| can == End::Yes && all.count_ones() <= CORES);
        let Some((own, all)) = known else { return Item::more("chip", text, vec![]).only_if(false) };
        let mut items = vec![Item::switch("", self.tr("Todos", "All"), own == all, Do::Affinity(all)), Item::line()];
        for n in (0..usize::BITS).filter(|n| all & 1 << n != 0) {
            items.push(Item::switch("", format!("CPU {n}"), own & 1 << n != 0, Do::Affinity(own ^ 1 << n)));
        }
        Item::more("chip", text, items)
    }

    fn for_service(&self, s: &Service) -> Vec<Item<Do>> {
        let item = |icon, text, o| Item::new(icon, text, Do::Order(o)).only_if(self.doing.is_none() && s.allows(o));
        let console = Do::Open(act::system_file("services.msc"));
        vec![
            item("play", self.tr("Iniciar", "Start"), Order::Start),
            item("stop", self.tr("Detener", "Stop"), Order::Stop),
            item("restart", self.tr("Reiniciar", "Restart"), Order::Restart),
            Item::line(),
            Item::new("details", self.tr("Ir a detalles", "Go to details"), Do::Details(s.pid)).only_if(s.pid != 0),
            Item::new("settings", self.tr("Abrir Servicios", "Open Services"), console),
        ]
    }

    fn for_session(&self, id: u32) -> Vec<Item<Do>> {
        let free = self.doing.is_none();
        let user = self.sessions.iter().find(|s| s.id == id).map_or("", |s| &s.user);
        let text = self.tr(format!("Cerrar la de {user}"), format!("Sign out {user}"));
        let sure = vec![
            Item::title(self.tr("Se cierra todo lo que tenga abierto", "Everything it has open will close")),
            Item::new("signout", text, Do::SignOut).danger(),
        ];
        let accounts = Do::Open("ms-settings:otherusers".into());
        vec![
            Item::new("user", self.tr("Desconectar", "Disconnect"), Do::Disconnect).only_if(free),
            Item::more("signout", self.tr("Cerrar sesión", "Sign out"), sure).only_if(free),
            Item::line(),
            Item::new("settings", self.tr("Cuentas de usuario", "User accounts"), accounts),
        ]
    }

    fn chosen(&mut self, n: usize, w: &mut Window) {
        let Some((key, acts)) = self.menu.take() else { return };
        let Some(what) = acts.into_iter().nth(n) else { return };
        let done = match what {
            Do::Windows => return self.windows_own(w),
            Do::Column(_) | Do::Usual => {
                let mut columns = Columns::default();
                if let Do::Column(sort) = what {
                    columns.clone_from(&self.columns);
                    columns.turn(sort);
                }
                self.set_columns(columns, w);
                return self.keep_menu(key, w);
            }
            Do::Open(to) => programs::open(&to),
            Do::Web(text) => programs::open(&search::address(&w.settings().launcher.web, &text)),
            Do::Details(pid) => {
                self.view.filter.clear();
                self.turn(Tab::Details, w);
                self.wanted = Some(pid);
                Ok(())
            }
            Do::Services(pid) => {
                self.view.filter = pid.to_string();
                self.turn(Tab::Services, w);
                Ok(())
            }
            what => {
                // Se actúa sobre la fila en la que se abrió, si aún está.
                let Some(r) = key.and_then(|k| self.row(&k)).cloned() else { return };
                match self.act_on(&r, what, w) {
                    Some(done) => done,
                    None => return,
                }
            }
        };
        if let Err(e) = done {
            self.say(e);
            w.refresh();
        }
    }

    /// Lo que se le hace a una fila. Nada si ya se ocupa otro de contar cómo fue.
    fn act_on(&mut self, r: &Row, what: Do, w: &mut Window) -> Option<Result<(), String>> {
        let each = |f: &dyn Fn(Id) -> Result<(), String>| Some(r.ids.iter().try_for_each(|i| f(*i)));
        match (what, &r.key) {
            (Do::End, k) => self.end(k, w),
            (Do::Tree(ids), _) => {
                self.end_all(r.name.clone(), ids);
                w.refresh();
            }
            (Do::Folder, _) => return Some(programs::open_as(programs::How::Folder, &r.path)),
            (Do::CopyPath, _) => {
                clipboard::copy(w.hwnd(), &r.path);
            }
            (Do::Efficiency(on), _) => return each(&|i| act::set_efficiency(i, on)),
            (Do::Priority(class), _) => return each(&|i| act::set_priority(i, class)),
            (Do::Affinity(mask), k) => {
                // Sin ninguno no podría correr: el último no se quita.
                let done = if mask == 0 { Ok(()) } else { each(&|i| act::set_affinity(i, mask))? };
                if done.is_err() {
                    return Some(done);
                }
                self.keep_menu(Some(k.clone()), w);
            }
            (Do::Order(o), Key::Service(id)) => self.order(id, o, w),
            (Do::Disconnect, Key::Session(id)) => self.leave(*id, false, w),
            (Do::SignOut, Key::Session(id)) => self.leave(*id, true, w),
            _ => {}
        }
        None
    }

    fn windows_own(&mut self, w: &mut Window) {
        if let Err(e) = programs::open_windows(&programs::TASKS.original()) {
            self.say(e);
            w.refresh();
        }
    }

    fn act_of(&self, c: &Command) -> Option<Act> {
        if let Command::Pick(n) = c { self.acts.get(*n).cloned() } else { None }
    }

    fn click(&mut self, a: Act, w: &mut Window) {
        match a {
            Act::Tab(t) => self.turn(t, w),
            Act::Sort(s) => {
                // La primera vez, por donde interesa: de la A a la Z, o lo que más gasta.
                let up = if self.view.sort == s { !self.view.up } else { s.starts_up() };
                self.orders.insert(self.tab, (s, up));
                self.sort();
                self.rebuild(false);
                w.refresh();
            }
            Act::Fold(k) => self.fold(&k, None, w),
            Act::Main => self.main(w),
            Act::Switch(i) => {
                let Some(e) = self.entries.get(i).cloned() else { return };
                match startup::switch(&e, !e.state.on) {
                    Ok(()) => self.said = None,
                    Err(e) => self.say(e),
                }
                self.entries = startup::all();
                w.refresh();
            }
            Act::Link(to) => {
                if let Err(e) = programs::open(to) {
                    self.say(e);
                    w.refresh();
                }
            }
            Act::Row(_) => {}
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY, m: Mods, w: &mut Window) {
        let pages = Tab::ALL.len();
        match k {
            _ if m.ctrl && (VK_1.0..VK_1.0 + pages as u16).contains(&k.0) => {
                return self.turn(Tab::ALL[(k.0 - VK_1.0) as usize], w);
            }
            VK_TAB if m.ctrl => {
                let at = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or_default();
                return self.turn(Tab::ALL[(at + if m.shift { pages - 1 } else { 1 }) % pages], w);
            }
            VK_F12 => return self.windows_own(w),
            VK_F5 => {
                match self.tab {
                    Tab::Startup => self.entries = startup::all(),
                    Tab::History => self.read_used(),
                    _ => self.read_now(),
                }
                return w.refresh();
            }
            _ if !self.tab.is_list() => return,
            _ => {}
        }
        let total = self.list.rows.len();
        let at = self.selected.as_ref().and_then(|k| self.list.place(k));
        let page = seen(&self.list, w.room(), w.scrolled()).len().saturating_sub(2).max(1);
        let to = match k {
            VK_DOWN => at.map_or(0, |i| i + 1),
            VK_UP => at.map_or(0, |i| i.saturating_sub(1)),
            VK_HOME => 0,
            VK_END => total.saturating_sub(1),
            VK_NEXT => at.unwrap_or(0) + page,
            VK_PRIOR => at.unwrap_or(0).saturating_sub(page),
            VK_RIGHT | VK_LEFT | VK_RETURN => {
                if let Some(key) = self.selected.clone() {
                    let open = if k == VK_RETURN { None } else { Some(k == VK_RIGHT) };
                    self.fold(&key, open, w);
                }
                return;
            }
            VK_DELETE => {
                if let Some(key) = self.selected.clone() {
                    self.end(&key, w);
                }
                return;
            }
            VK_ESCAPE => {
                if !self.view.filter.is_empty() {
                    self.filter(String::clear, w);
                } else {
                    self.selected = None;
                    w.refresh();
                }
                return;
            }
            VK_BACK => {
                let cut = |f: &mut String| {
                    if m.ctrl {
                        f.truncate(f.trim_end().rfind(' ').map_or(0, |i| i + 1));
                    } else {
                        f.pop();
                    }
                };
                return self.filter(cut, w);
            }
            VK_V if m.ctrl => {
                let text = clipboard::paste(w.hwnd(), clipboard::LINE);
                return self.filter(|f| f.extend(text.chars().filter(|c| !c.is_control()).take(100)), w);
            }
            _ => return,
        };
        if total > 0 {
            self.select(to.min(total - 1), w);
        }
    }
}

impl Program for Tasks {
    fn draw(&mut self, room: (f32, f32), by: f32, look: &Look, r: &Renderer) -> Scene {
        let spanish = self.view.spanish;
        let (scene, acts) = match (self.tab, self.tab.sheet(&self.columns)) {
            (tab, Some(sheet)) => {
                let near = seen(&self.list, room, by);
                let paths = self.list.rows[near].iter().map(|r| &r.path);
                let new = paths.filter(|p| !p.is_empty() && !self.asked.contains(*p));
                let missing: HashSet<String> = new.cloned().collect();
                self.asked.extend(missing.iter().cloned());
                if let Some(reader) = self.reader.as_ref().filter(|_| !missing.is_empty()) {
                    reader.wanted(missing.into_iter().collect(), 27);
                }
                let empty = match tab {
                    _ if self.trouble.is_some() => "",
                    Tab::History if !self.loading => {
                        self.tr("Windows todavía no ha anotado nada", "Windows hasn't recorded anything yet")
                    }
                    Tab::History => self.tr("Leyendo el historial…", "Reading the history…"),
                    Tab::Services => self.tr("Leyendo los servicios…", "Reading services…"),
                    _ => self.tr("Leyendo los procesos…", "Reading processes…"),
                };
                let t = view::Table {
                    tab,
                    sheet,
                    list: &self.list,
                    view: &self.view,
                    selected: self.selected.as_ref(),
                    button: self.button(),
                    note: &self.footer(),
                    empty,
                    images: &|path| Some(image(path)).filter(|i| r.has_image(*i)),
                };
                view::table(&t, room, by, look, r)
            }
            (Tab::Startup, _) => {
                let entry = |e: &Entry| view::Entry {
                    name: e.name.strip_suffix(".lnk").unwrap_or(&e.name).into(),
                    command: e.command.clone(),
                    on: e.state.on,
                    fixed: e.state.fixed || !e.place.is_own(),
                };
                let all: Vec<_> = self.entries.iter().map(entry).collect();
                view::startup(&all, &self.footer(), room, by, spanish, look)
            }
            _ => view::performance(&self.meters(), room, by, spanish, look),
        };
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        let spanish = w.settings().spanish;
        if std::mem::replace(&mut self.view.spanish, spanish) != spanish {
            self.rebuild(true);
        }
        match e {
            Input::Seen(on) => {
                let (waker, own, cores) = (self.waker, w.hwnd().0 as isize, self.cores);
                let reader = self.reader.get_or_insert_with(|| Reader::new(waker, own, cores, self.columns.clone()));
                if on {
                    self.enter();
                } else {
                    reader.watch(What::Nothing);
                }
            }
            Input::Woken => self.news(w),
            Input::Asked(STARTUP) => self.turn(Tab::Startup, w),
            Input::Asked(_) => {}
            Input::Press { on, right } => {
                let on = on.and_then(|c| self.act_of(&c));
                match &on {
                    Some(Act::Row(k) | Act::Fold(k)) => {
                        if let Some(n) = self.list.place(k) {
                            self.select(n, w);
                        }
                    }
                    None if self.selected.is_some() => {
                        self.selected = None;
                        w.refresh();
                    }
                    _ => {}
                }
                self.under = right.then_some(on);
            }
            Input::Click(c) => {
                if let Some(a) = self.act_of(&c) {
                    self.click(a, w);
                }
            }
            Input::Double(on) => {
                if let Some(Act::Row(k)) = on.and_then(|c| self.act_of(&c)) {
                    self.fold(&k, None, w);
                }
            }
            Input::Menu(at) => self.open_menu(at, w),
            Input::Chosen(n) => self.chosen(n, w),
            Input::Key(k, m) => self.key(k, m, w),
            Input::Text(t) if self.tab.is_list() => self.filter(|f| f.push_str(&t), w),
            Input::Text(_) => {}
            Input::Front(_) | Input::Middle(_) | Input::Beside(_) | Input::Drives => {}
            // Son de las ventanas que los piden.
            Input::Pointer(_) | Input::Release | Input::Wheel { .. } | Input::Sideways { .. } | Input::Dropped(_) => {}
        }
    }

    fn keep(&self) -> Value {
        let of = |t: Tab| self.orders.get(&t).copied().unwrap_or_default();
        let (sort, up) = of(Tab::Processes);
        let others = Tab::ALL.into_iter().filter(|t| *t != Tab::Processes && t.is_list());
        let orders: serde_json::Map<String, Value> =
            others.map(|t| (t.name().into(), json!([of(t).0.name(), of(t).1]))).collect();
        let columns: Vec<&str> = self.columns.names().collect();
        json!({ "page": self.tab.name(), "sort": sort.name(), "up": up, "orders": orders, "columns": columns })
    }

    fn describe(&self, w: &Window) -> Value {
        let spot = |a: &Act| self.acts.iter().position(|b| a == b).and_then(|n| w.place_of(&Command::Pick(n)));
        let mut section = "";
        let mut rows = vec![];
        for r in &self.list.rows {
            match r.key {
                Key::App(_) => section = "apps",
                Key::Back(_) => section = "back",
                _ => {}
            }
            rows.push(json!({
                "name": r.name,
                "section": section,
                "depth": r.depth,
                "pids": r.ids.iter().map(|i| i.pid).collect::<Vec<_>>(),
                "cpu": r.load.cpu,
                "memory": r.load.memory,
                "cells": r.cells.iter().map(|c| &c.text).collect::<Vec<_>>(),
                "path": r.path,
                "rect": spot(&Act::Row(r.key.clone())),
            }));
        }
        let entry =
            |(n, e): (usize, &Entry)| json!({ "name": e.name, "on": e.state.on, "rect": spot(&Act::Switch(n)) });
        let heads = self.tab.sheet(&self.columns).map_or(&[][..], |s| s.columns).iter();
        let heads: serde_json::Map<String, Value> =
            heads.map(|c| (c.sort.name().into(), json!(spot(&Act::Sort(c.sort))))).collect();
        let (chosen, button) = (self.selected.as_ref().and_then(|k| self.row(k)), self.button());
        json!({
            "page": self.tab.name(),
            "selected": chosen.map(|r| r.name.clone()),
            "selected_pids": chosen.map(|r| r.ids.iter().map(|i| i.pid).collect::<Vec<_>>()),
            "filter": self.view.filter,
            "sort": [self.view.sort.name(), self.view.up],
            "heads": heads,
            "columns": self.columns.names().collect::<Vec<_>>(),
            "totals": self.list.totals,
            "note": self.footer(),
            "doing": self.doing,
            "count": self.count,
            "seen": w.is_seen(),
            "button": { "text": button.text, "on": button.on },
            "end": spot(&Act::Main),
            "rows": rows,
            "meters": self.meters().iter().map(|m| json!([m.title, m.value, m.detail])).collect::<Vec<_>>(),
            "entries": self.entries.iter().enumerate().map(entry).collect::<Vec<_>>(),
        })
    }
}
