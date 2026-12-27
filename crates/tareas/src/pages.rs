//! Une lo que se lee con las páginas y responde a lo que se pulsa.

use crate::act::{self, End};
use crate::performance::{Graphics, Moment};
use crate::processes::{News, Reader, Snapshot, What};
use crate::startup::{self, Entry};
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};
use tessera_app::frame::{Input, Mods, Program, Waker, Window};
use tessera_app::surface::Renderer;
use tessera_app::{clipboard, log, programs};
use tessera_core::command::Command;
use tessera_core::menu::Item;
use tessera_core::panels::Look;
use tessera_core::search;
use tessera_core::tasks::{Id, Key, List, Load, Reading, Row, Sort, View, bytes, list, loads, percent};
use tessera_core::tasks_view::{self as view, Act, Meter, Tab, place_of, rows, seen};
use tessera_core::ui::{HISTORY, RectF, Scene};
use windows::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que se le da a un programa para cerrarse antes de decir que no se pudo.
const PATIENCE: Duration = Duration::from_secs(3);

/// Se abre en los programas de inicio.
pub const STARTUP: usize = 1;

/// Lo que ofrece el menú de una fila.
#[derive(Clone, Copy, PartialEq)]
enum Do {
    End,
    Folder,
    CopyPath,
    Efficiency(bool),
    Web,
    Windows,
}

pub struct Tasks {
    waker: Waker,
    reader: Option<Reader>,
    cores: u32,
    tab: Tab,
    view: View,
    now: Option<Snapshot>,
    loads: HashMap<Id, Load>,
    list: List,
    selected: Option<Key>,
    /// Lecturas hechas, para las pruebas.
    count: u64,
    note: String,
    ending: Vec<(String, Vec<Id>, Instant)>,
    /// Sobre qué fila se abrió el menú, y qué ofrece.
    menu: Option<(Key, Vec<Do>)>,
    acts: Vec<Act>,
    /// Iconos ya pedidos.
    asked: HashSet<String>,
    moment: Moment,
    history: BTreeMap<String, VecDeque<f32>>,
    entries: Vec<Entry>,
    spanish: bool,
}

fn image(path: &str) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    h.finish()
}

fn page_name(t: Tab) -> &'static str {
    match t {
        Tab::Processes => "processes",
        Tab::Performance => "performance",
        Tab::Startup => "startup",
    }
}

fn sort_name(s: Sort) -> &'static str {
    match s {
        Sort::Name => "name",
        Sort::Cpu => "cpu",
        Sort::Memory => "memory",
        Sort::Disk => "disk",
    }
}

impl Tasks {
    pub fn new(waker: Waker, kept: Value) -> Tasks {
        let sort = [Sort::Name, Sort::Cpu, Sort::Memory, Sort::Disk].into_iter();
        let sort = sort.into_iter().find(|s| kept["sort"] == sort_name(*s)).unwrap_or_default();
        let tabs = [Tab::Processes, Tab::Performance, Tab::Startup];
        Tasks {
            waker,
            reader: None,
            cores: unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1),
            tab: tabs.into_iter().find(|t| kept["page"] == page_name(*t)).unwrap_or_default(),
            view: View { sort, up: kept["up"] == true, ..View::default() },
            now: None,
            loads: HashMap::new(),
            list: List::default(),
            selected: None,
            count: 0,
            note: String::new(),
            ending: vec![],
            menu: None,
            acts: vec![],
            asked: HashSet::new(),
            moment: Moment::default(),
            history: BTreeMap::new(),
            entries: vec![],
            spanish: true,
        }
    }

    fn tr(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.spanish { es } else { en }
    }

    fn what(&self) -> What {
        match self.tab {
            Tab::Processes => What::Processes,
            Tab::Performance => What::Meters,
            Tab::Startup => What::Nothing,
        }
    }

    /// Rehace la lista con lo último que se leyó.
    fn rebuild(&mut self, hold: bool) {
        let Some(s) = &self.now else { return };
        self.view.held = hold.then(|| rows(&self.list).map(|r| r.key.clone()).collect());
        let named = |p: &tessera_core::tasks::Process| s.names.get(&p.id).cloned().unwrap_or_default();
        self.list = list(&s.reading, &self.loads, &s.wins, &named, &self.view);
        if self.selected.as_ref().is_some_and(|k| !rows(&self.list).any(|r| r.key == *k)) {
            self.selected = None;
        }
    }

    fn news(&mut self, w: &mut Window) {
        let Some(reader) = &self.reader else { return };
        for (path, p) in reader.pictures() {
            w.renderer().add_image(image(&path), &p);
            w.refresh();
        }
        let news = match reader.take() {
            Some(Ok(n)) => n,
            Some(Err(e)) => {
                log::line(&format!("administrador de tareas: {e}"));
                self.note = self
                    .tr(
                        "No se pueden leer los procesos. Usa el de Windows: F12.",
                        "Can't read the processes. Use the Windows one: F12.",
                    )
                    .into();
                return w.refresh();
            }
            None => return,
        };
        self.count += 1;
        match news {
            News::Processes(s) => {
                let before = self.now.as_ref().map(|s| &s.reading);
                // Tras un rato sin leer, lo de antes no dice nada de ahora.
                let near = |b: &&Reading| s.reading.at_ms.saturating_sub(b.at_ms) < 5000;
                self.loads = loads(before.filter(near), &s.reading, self.cores);
                self.now = Some(s);
                self.rebuild(w.busy());
                self.follow_ending();
            }
            News::Meters(m) => self.record(m),
        }
        w.refresh();
    }

    /// Los que se pidió terminar: se dice cuál sigue ahí.
    fn follow_ending(&mut self) {
        let Some(s) = &self.now else { return };
        let alive: HashSet<Id> = s.reading.all.iter().map(|p| p.id).collect();
        let mut note = None;
        let spanish = self.spanish;
        self.ending.retain(|(name, ids, since)| {
            if !ids.iter().any(|i| alive.contains(i)) {
                return false;
            }
            let late = since.elapsed() >= PATIENCE;
            note = Some(match (late, spanish) {
                (false, true) => format!("Finalizando {name}…"),
                (false, false) => format!("Ending {name}…"),
                (true, true) => format!("No se pudo finalizar {name}"),
                (true, false) => format!("Couldn't end {name}"),
            });
            !late
        });
        let n = s.reading.all.len().saturating_sub(1);
        self.note = note.unwrap_or_else(|| if spanish { format!("{n} procesos") } else { format!("{n} processes") });
    }

    fn record(&mut self, m: Moment) {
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
        let (m, es) = (&self.moment, self.spanish);
        let history =
            |what: &str| self.history.get(what).map(|h| h.iter().copied().collect::<Vec<f32>>()).unwrap_or_default();
        let giga = |v: u64| {
            let t = format!("{:.1} GB", v as f64 / f64::from(1 << 30));
            if es { t.replace('.', ",") } else { t }
        };
        let speed = |v: u64| bytes(v, es) + "/s";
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
                value: percent(c.load, es),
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
                value: percent(d.active, es),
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

    fn turn(&mut self, tab: Tab, w: &mut Window) {
        if self.tab == tab && self.count > 0 {
            return;
        }
        self.tab = tab;
        w.reveal(RectF::default());
        self.history.clear();
        self.moment = Moment::default();
        self.note.clear();
        if tab == Tab::Startup {
            self.entries = startup::all();
        }
        if let Some(r) = &self.reader {
            r.watch(self.what());
        }
        w.refresh();
    }

    fn row(&self, key: &Key) -> Option<&Row> {
        rows(&self.list).find(|r| r.key == *key)
    }

    fn select(&mut self, n: usize, w: &mut Window) {
        let Some(r) = rows(&self.list).nth(n) else { return };
        self.selected = Some(r.key.clone());
        if let Some(at) = place_of(&self.list, n, w.room()) {
            w.reveal(at);
        }
        w.refresh();
    }

    fn fold(&mut self, key: &Key, open: Option<bool>, w: &mut Window) {
        let now = self.view.open.contains(key);
        if open.unwrap_or(!now) == now {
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
        w.reveal(RectF::default());
        w.refresh();
    }

    /// Termina lo que hay en una fila. Con lo de Windows no se puede, y lo que necesita
    /// permiso de administrador se hace de uno en uno.
    fn end(&mut self, key: &Key, w: &mut Window) {
        let Some(r) = self.row(key) else { return };
        let (name, ids) = (r.name.clone(), r.ids.clone());
        let can: Vec<End> = ids.iter().map(|i| act::can_end(*i)).collect();
        let done = if can.contains(&End::No) {
            Err(self.tr("Windows lo necesita para funcionar", "Windows needs it to work").to_string())
        } else if !can.contains(&End::Admin) {
            let tries: Vec<_> = ids.iter().map(|i| act::end(*i)).collect();
            // Al cerrar uno, los demás del mismo programa suelen irse solos.
            if tries.iter().any(Result::is_ok) { Ok(()) } else { tries.into_iter().collect() }
        } else if let [id] = ids[..] {
            act::end_as_admin(id, w.hwnd())
        } else {
            self.fold(key, Some(true), w);
            let text = self.tr(
                "Tiene procesos de administrador: finalízalos de uno en uno",
                "It has administrator processes: end them one by one",
            );
            Err(text.to_string())
        };
        match done {
            Ok(()) => {
                self.note = if self.spanish { format!("Finalizando {name}…") } else { format!("Ending {name}…") };
                self.ending.push((name, ids, Instant::now()));
                if let Some(r) = &self.reader {
                    r.now();
                }
            }
            Err(e) => self.note = e,
        }
        w.refresh();
    }

    fn open_menu(&mut self, at: (i32, i32), w: &mut Window) {
        let Some(r) = self.selected.as_ref().and_then(|k| self.row(k)) else { return };
        let can: Vec<End> = r.ids.iter().map(|i| act::can_end(*i)).collect();
        let slow = r.ids.iter().filter_map(|i| act::efficiency(*i)).collect::<Vec<_>>();
        let slow = !slow.is_empty() && slow.iter().all(|s| *s);
        let known = !r.path.is_empty();
        let key = r.key.clone();
        let mut acts = vec![];
        let mut act = |what: Do| {
            acts.push(what);
            acts.len() - 1
        };
        let items = vec![
            Item::new("stop", self.tr("Finalizar tarea", "End task"), act(Do::End))
                .keys(self.tr("Supr", "Del"))
                .danger()
                .only_if(!can.contains(&End::No)),
            Item::line(),
            Item::new("folder", self.tr("Abrir ubicación del archivo", "Open file location"), act(Do::Folder))
                .only_if(known),
            Item::new("copy", self.tr("Copiar la ruta", "Copy path"), act(Do::CopyPath)).only_if(known),
            Item::switch("sleep", self.tr("Modo de eficiencia", "Efficiency mode"), slow, act(Do::Efficiency(!slow)))
                .only_if(can.iter().all(|c| *c == End::Yes)),
            Item::line(),
            Item::new("web", self.tr("Buscar en la web", "Search the web"), act(Do::Web)),
            Item::new("tasks", self.tr("Abrir el de Windows", "Open the Windows one"), act(Do::Windows)).keys("F12"),
        ];
        self.menu = Some((key, acts));
        w.menu(items, at);
    }

    fn chosen(&mut self, n: usize, w: &mut Window) {
        let Some((key, acts)) = self.menu.take() else { return };
        let Some(what) = acts.get(n).copied() else { return };
        if what == Do::End {
            return self.end(&key, w);
        }
        if what == Do::Windows {
            return self.windows_own(w);
        }
        // Se actúa sobre la fila en la que se abrió, si aún está.
        let Some(r) = self.row(&key).cloned() else { return };
        let done = match what {
            Do::Folder => programs::open_as(programs::How::Folder, &r.path),
            Do::CopyPath => {
                clipboard::copy(w.hwnd(), &r.path);
                Ok(())
            }
            Do::Efficiency(on) => r.ids.iter().try_for_each(|i| act::set_efficiency(*i, on)),
            _ => {
                let file = r.path.rsplit('\\').next().filter(|f| !f.is_empty()).unwrap_or(&r.name);
                programs::open(&search::address(&w.settings().launcher.web, file))
            }
        };
        if let Err(e) = done {
            self.note = e;
            w.refresh();
        }
    }

    fn windows_own(&mut self, w: &mut Window) {
        if let Err(e) = programs::open_windows(&programs::task_manager()) {
            self.note = e;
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
                self.view.up = if self.view.sort == s { !self.view.up } else { s == Sort::Name };
                self.view.sort = s;
                self.rebuild(false);
                w.refresh();
            }
            Act::Fold(k) => self.fold(&k, None, w),
            Act::End => {
                if let Some(k) = self.selected.clone() {
                    self.end(&k, w);
                }
            }
            Act::Switch(i) => {
                let Some(e) = self.entries.get(i).cloned() else { return };
                self.note = startup::switch(&e, !e.state.on).err().unwrap_or_default();
                self.entries = startup::all();
                w.refresh();
            }
            Act::Link(to) => {
                self.note = programs::open(to).err().unwrap_or_default();
                w.refresh();
            }
            Act::Row(_) | Act::Section(_) => {}
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY, m: Mods, w: &mut Window) {
        match k {
            VK_1 | VK_2 | VK_3 if m.ctrl => {
                let tab = [Tab::Processes, Tab::Performance, Tab::Startup][(k.0 - VK_1.0) as usize];
                return self.turn(tab, w);
            }
            VK_F12 => return self.windows_own(w),
            VK_F5 => {
                if self.tab == Tab::Startup {
                    self.entries = startup::all();
                }
                if let Some(r) = &self.reader {
                    r.now();
                }
                return w.refresh();
            }
            _ if self.tab != Tab::Processes => return,
            _ => {}
        }
        let total = rows(&self.list).count();
        let at = self.selected.as_ref().and_then(|k| rows(&self.list).position(|r| r.key == *k));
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
                let text = clipboard::paste(w.hwnd());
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
        let (scene, acts) = match self.tab {
            Tab::Processes => {
                let near = seen(&self.list, room, by);
                let paths = rows(&self.list).skip(near.start).take(near.len()).map(|r| &r.path);
                let new = paths.filter(|p| !p.is_empty() && !self.asked.contains(*p));
                let missing: HashSet<String> = new.cloned().collect();
                self.asked.extend(missing.iter().cloned());
                if let Some(reader) = self.reader.as_ref().filter(|_| !missing.is_empty()) {
                    reader.wanted(missing.into_iter().collect(), 27);
                }
                let images = |path: &str| Some(image(path)).filter(|i| r.has_image(*i));
                let p = view::Processes {
                    list: &self.list,
                    view: &self.view,
                    selected: self.selected.as_ref(),
                    note: &self.note,
                    spanish: self.spanish,
                    images: &images,
                };
                view::processes(&p, room, by, look, r)
            }
            Tab::Performance => view::performance(&self.meters(), room, by, self.spanish, look),
            Tab::Startup => {
                let entry = |e: &Entry| view::Entry {
                    name: e.name.strip_suffix(".lnk").unwrap_or(&e.name).into(),
                    command: e.command.clone(),
                    on: e.state.on,
                    fixed: e.state.fixed || !e.place.is_own(),
                };
                let all: Vec<_> = self.entries.iter().map(entry).collect();
                view::startup(&all, &self.note, room, by, self.spanish, look)
            }
        };
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        self.spanish = w.settings().spanish;
        match e {
            Input::Seen(on) => {
                let (waker, own) = (self.waker, w.hwnd().0 as isize);
                let first = self.reader.is_none();
                let what = if on { self.what() } else { What::Nothing };
                self.reader.get_or_insert_with(|| Reader::new(waker, own)).watch(what);
                if first && self.tab == Tab::Startup {
                    self.entries = startup::all();
                }
            }
            Input::Woken => self.news(w),
            Input::Asked(STARTUP) => self.turn(Tab::Startup, w),
            Input::Asked(_) => {}
            Input::Press { on, .. } => match on.and_then(|c| self.act_of(&c)) {
                Some(Act::Row(k) | Act::Fold(k)) => {
                    let n = rows(&self.list).position(|r| r.key == k);
                    if let Some(n) = n {
                        self.select(n, w);
                    }
                }
                None if self.selected.is_some() => {
                    self.selected = None;
                    w.refresh();
                }
                _ => {}
            },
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
            Input::Menu(at) if self.tab == Tab::Processes => self.open_menu(at, w),
            Input::Menu(_) => {}
            Input::Chosen(n) => self.chosen(n, w),
            Input::Key(k, m) => self.key(k, m, w),
            Input::Text(t) if self.tab == Tab::Processes => self.filter(|f| f.push_str(&t), w),
            Input::Text(_) => {}
            // Son de las ventanas con tablero.
            Input::Pointer(_) | Input::Release | Input::Wheel { .. } | Input::Dropped(_) => {}
        }
    }

    fn keep(&self) -> Value {
        json!({ "page": page_name(self.tab), "sort": sort_name(self.view.sort), "up": self.view.up })
    }

    fn describe(&self, w: &Window) -> Value {
        let split = self.list.apps.len();
        let spot = |a: &Act| self.acts.iter().position(|b| a == b).and_then(|n| w.place_of(&Command::Pick(n)));
        let row = |(n, r): (usize, &Row)| {
            json!({
                "name": r.name,
                "section": if n < split { "apps" } else { "back" },
                "depth": r.depth,
                "pids": r.ids.iter().map(|i| i.pid).collect::<Vec<_>>(),
                "cpu": r.load.cpu,
                "memory": r.load.memory,
                "rect": spot(&Act::Row(r.key.clone())),
            })
        };
        let entry =
            |(n, e): (usize, &Entry)| json!({ "name": e.name, "on": e.state.on, "rect": spot(&Act::Switch(n)) });
        let chosen = self.selected.as_ref().and_then(|k| self.row(k));
        json!({
            "page": page_name(self.tab),
            "selected": chosen.map(|r| r.name.clone()),
            "selected_pids": chosen.map(|r| r.ids.iter().map(|i| i.pid).collect::<Vec<_>>()),
            "filter": self.view.filter,
            "note": self.note,
            "count": self.count,
            "seen": w.is_seen(),
            "end": spot(&Act::End),
            "rows": rows(&self.list).enumerate().map(row).collect::<Vec<_>>(),
            "meters": self.meters().iter().map(|m| json!([m.title, m.value, m.detail])).collect::<Vec<_>>(),
            "entries": self.entries.iter().enumerate().map(entry).collect::<Vec<_>>(),
        })
    }
}
