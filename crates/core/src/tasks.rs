//! Administrador de tareas: de dos lecturas de los procesos a una lista que
//! se puede ordenar, agrupar y filtrar.

use std::collections::{BTreeMap, HashMap};

use crate::search::fold;
use crate::table::{Cell, Column, Key, List, Row, Sheet, Sort, View, ordered};

/// Quien aloja las páginas web de otros programas. Sus procesos se cuentan
/// con el programa que los abrió.
const WEBVIEW: &str = "msedgewebview2.exe";

/// Windows reutiliza los números de proceso: con cuándo nació no hay confusión.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    pub pid: u32,
    pub born: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub id: Id,
    pub parent: u32,
    pub file: String,
    /// Tiempo de procesador desde que nació, en unidades de 100 ns.
    pub cpu: u64,
    /// Memoria que solo usa él, en bytes.
    pub memory: u64,
    /// Bytes leídos y escritos desde que nació.
    pub io: u64,
    pub session: u32,
    /// Windows lo tiene parado: ninguno de sus hilos corre.
    pub asleep: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub at_ms: u64,
    pub all: Vec<Process>,
}

/// Lo que gasta: % del equipo entero, bytes y bytes por segundo. Nada en lo que aún no se ha medido.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    pub cpu: Option<f32>,
    pub memory: u64,
    pub io: Option<u64>,
}

impl Load {
    fn add(self, o: Load) -> Load {
        fn both<T>(a: Option<T>, b: Option<T>, add: impl Fn(T, T) -> T) -> Option<T> {
            match (a, b) {
                (Some(a), Some(b)) => Some(add(a, b)),
                (a, b) => a.or(b),
            }
        }
        let cpu = both(self.cpu, o.cpu, |a, b| (a + b).min(100.0));
        Load { cpu, memory: self.memory + o.memory, io: both(self.io, o.io, |a, b| a + b) }
    }
}

/// Lo que ha gastado cada proceso entre las dos lecturas. Sin la anterior, lo último que se supo de él.
pub fn loads(before: Option<&Reading>, last: &HashMap<Id, Load>, now: &Reading, cores: u32) -> HashMap<Id, Load> {
    let past: HashMap<Id, &Process> = before.iter().flat_map(|r| &r.all).map(|p| (p.id, p)).collect();
    let ms = before.map_or(0, |r| now.at_ms.saturating_sub(r.at_ms));
    now.all
        .iter()
        .map(|p| {
            let mut load = Load { memory: p.memory, ..last.get(&p.id).copied().unwrap_or_default() };
            if ms > 0 {
                // El que no estaba nació entre las dos: cuenta entero.
                let (cpu, io) = past.get(&p.id).map_or((0, 0), |b| (b.cpu, b.io));
                let room = ms as f64 * 10_000.0 * cores.max(1) as f64;
                load.cpu = Some((p.cpu.saturating_sub(cpu) as f64 / room * 100.0).min(100.0) as f32);
                load.io = Some((p.io.saturating_sub(io) as f64 * 1000.0 / ms as f64) as u64);
            }
            (p.id, load)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub id: isize,
    pub pid: u32,
    pub title: String,
    pub hung: bool,
}

/// Cómo se llama un programa y dónde está. `path` vacío si no se sabe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub name: String,
    pub path: String,
}

const fn figure(sort: Sort, title: (&'static str, &'static str), wide: f32, from: f32) -> Column {
    Column { sort, title, wide, from, figure: true }
}

const fn words(sort: Sort, title: (&'static str, &'static str), wide: f32, from: f32) -> Column {
    Column { sort, title, wide, from, figure: false }
}

pub const PROCESSES: Sheet = Sheet {
    name: ("Nombre", "Name"),
    columns: &[
        figure(Sort::Cpu, ("CPU", "CPU"), 74.0, 0.0),
        figure(Sort::Memory, ("Memoria", "Memory"), 100.0, 420.0),
        figure(Sort::Disk, ("Disco", "Disk"), 100.0, 560.0),
    ],
    hint: ("Escribe para filtrar por nombre o número", "Type to filter by name or number"),
};

pub const USERS: Sheet = Sheet { name: ("Usuario", "User"), ..PROCESSES };

pub const DETAILS: Sheet = Sheet {
    columns: &[
        figure(Sort::Pid, ("PID", "PID"), 64.0, 0.0),
        words(Sort::State, ("Estado", "Status"), 110.0, 760.0),
        words(Sort::User, ("Usuario", "User name"), 130.0, 900.0),
        figure(Sort::Cpu, ("CPU", "CPU"), 74.0, 0.0),
        figure(Sort::Memory, ("Memoria", "Memory"), 100.0, 520.0),
        words(Sort::Bits, ("Arquitectura", "Architecture"), 100.0, 1000.0),
        words(Sort::About, ("Descripción", "Description"), 240.0, 1240.0),
    ],
    ..PROCESSES
};

/// El programa que abrió este alojador web, si se puede saber. Un padre que
/// nació después que su hijo es otro proceso con el número reutilizado.
fn host_of<'a>(p: &Process, by_pid: &HashMap<u32, &'a Process>) -> Option<&'a Process> {
    let (mut parent, mut born) = (p.parent, p.id.born);
    for _ in 0..8 {
        let up = *by_pid.get(&parent)?;
        if up.id.born > born || up.id.pid == 0 {
            return None;
        }
        if !up.file.eq_ignore_ascii_case(WEBVIEW) {
            return Some(up);
        }
        (parent, born) = (up.parent, up.id.born);
    }
    None
}

/// Un programa: cómo se llama y sus procesos.
type Program<'a> = (Named, Vec<&'a Process>);

/// Los programas, por su ruta en minúsculas o, si no se sabe, por su archivo.
fn programs<'a>(all: &[&'a Process], named: &dyn Fn(&Process) -> Named) -> HashMap<String, Program<'a>> {
    let by_pid: HashMap<u32, &Process> = all.iter().map(|p| (p.id.pid, *p)).collect();
    let mut out: HashMap<String, Program> = HashMap::new();
    for p in all {
        let host = p.file.eq_ignore_ascii_case(WEBVIEW).then(|| host_of(p, &by_pid)).flatten();
        let n = named(host.unwrap_or(p));
        let path = if n.path.is_empty() { &host.unwrap_or(p).file } else { &n.path };
        out.entry(path.to_lowercase()).or_insert_with(|| (n, Vec::new())).1.push(p);
    }
    out.values_mut().for_each(|(_, members)| members.sort_by_key(|p| p.id.pid));
    out
}

/// El número 0 es el tiempo libre del procesador, no un programa.
fn real(now: &Reading) -> Vec<&Process> {
    now.all.iter().filter(|p| p.id.pid != 0).collect()
}

/// Por nombre, por archivo o por número. `filter` ya pasado por [`fold`].
fn found(filter: &str, name: &str, members: &[&Process]) -> bool {
    filter.is_empty()
        || fold(name).contains(filter)
        || members.iter().any(|p| fold(&p.file).contains(filter) || p.id.pid.to_string() == filter)
}

/// Lo que se lee del gasto, en las columnas de [`PROCESSES`].
fn spent(l: &Load, spanish: bool) -> [Cell; 3] {
    let mega = 1_048_576.0;
    let unknown = || Cell::text("–");
    let cpu = |v: f32| Cell { heat: heat(v, 0.05, 60.0), ..Cell::figure(percent(v, spanish), tenths(v as f64)) };
    let memory = Cell::figure(bytes(l.memory, spanish), megas(l.memory));
    let disk = |v: u64| {
        let heat = heat(v as f32, 0.05 * mega, 100.0 * mega);
        Cell { heat, ..Cell::figure(bytes(v, spanish) + "/s", megas(v)) }
    };
    [
        l.cpu.map_or_else(unknown, cpu),
        Cell { heat: heat(l.memory as f32, 50.0 * mega, 2048.0 * mega), ..memory },
        l.io.map_or_else(unknown, disk),
    ]
}

/// Cuánto llama la atención una cifra, de 0 a 1 y en pasos, para que un cambio
/// que no se nota no obligue a repintar.
pub(crate) fn heat(v: f32, from: f32, most: f32) -> f32 {
    if v >= from { ((v / most).min(1.0).sqrt() * 10.0).ceil() / 10.0 } else { 0.0 }
}

/// Lo que gastan unos procesos entre todos.
fn sum(loads: &HashMap<Id, Load>, members: &[&Process]) -> Load {
    members.iter().fold(Load::default(), |t, p| t.add(loads.get(&p.id).copied().unwrap_or_default()))
}

/// La fila de unos procesos que van juntos.
fn row(key: Key, n: Named, members: &[&Process], loads: &HashMap<Id, Load>, wins: &[Win], v: &View) -> Row {
    let load = sum(loads, members);
    Row {
        path: n.path,
        ids: members.iter().map(|p| p.id).collect(),
        load,
        hung: members.iter().any(|p| wins.iter().any(|w| w.hung && w.pid == p.id.pid)),
        open: members.len() > 1 && v.open.contains(&key),
        cells: spent(&load, v.spanish).into(),
        ..Row::new(key, n.name)
    }
}

/// Los procesos, agrupados por programa.
pub fn processes(
    now: &Reading,
    loads: &HashMap<Id, Load>,
    wins: &[Win],
    named: &dyn Fn(&Process) -> Named,
    v: &View,
) -> List {
    let all = real(now);
    let filter = fold(v.filter.trim());
    let (mut apps, mut back) = (Vec::new(), Vec::new());
    for (path, (n, members)) in programs(&all, named) {
        if !found(&filter, &n.name, &members) {
            continue;
        }
        let is_app = members.iter().any(|p| wins.iter().any(|w| w.pid == p.id.pid));
        let key = if is_app { Key::App(path) } else { Key::Back(path) };
        let whole = row(key, n, &members, loads, wins, v);
        let part = |p: &&Process| {
            let n = named(p);
            // Con ventana, su título dice mejor cuál es.
            let title = wins.iter().find(|w| w.pid == p.id.pid && !w.title.is_empty());
            let name = title.map_or(n.name, |w| w.title.clone());
            Row { depth: 1, ..row(Key::One(p.id), Named { name, ..n }, &[*p], loads, wins, v) }
        };
        let parts = if whole.open { members.iter().map(part).collect() } else { vec![] };
        if is_app { &mut apps } else { &mut back }.push((whole, parts));
    }
    let totals = spent(&sum(loads, &all), v.spanish).map(|c| c.text).into();
    let mut out = List { totals, ..List::default() };
    let titles = [("Aplicaciones", "Apps"), ("Procesos en segundo plano", "Background processes")];
    for (groups, title) in [apps, back].into_iter().zip(titles) {
        if !groups.is_empty() {
            out.titles.push((out.rows.len(), format!("{} ({})", v.tr(title), groups.len())));
            out.rows.extend(ordered(groups, &PROCESSES, v));
        }
    }
    out
}

/// Alguien que tiene la sesión abierta en este equipo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: u32,
    pub user: String,
    /// Sigue abierta, pero nadie la está viendo.
    pub away: bool,
}

/// Las sesiones, cada una con sus programas.
pub fn users(
    now: &Reading,
    loads: &HashMap<Id, Load>,
    wins: &[Win],
    named: &dyn Fn(&Process) -> Named,
    sessions: &[Session],
    v: &View,
) -> List {
    let all = real(now);
    let filter = fold(v.filter.trim());
    let mut groups = Vec::new();
    for s in sessions {
        let own: Vec<&Process> = all.iter().filter(|p| p.session == s.id).copied().collect();
        let name =
            if s.away { format!("{} · {}", s.user, v.tr(("Desconectada", "Disconnected"))) } else { s.user.clone() };
        let whole = row(Key::Session(s.id), Named { name, path: String::new() }, &own, loads, wins, v);
        // Al buscar a alguien salen todos sus programas, y al buscar un programa, quién lo tiene.
        let filter = if fold(&whole.name).contains(&filter) { "" } else { &filter };
        let open = whole.open || !v.filter.trim().is_empty();
        let mut parts = Vec::new();
        for (path, (n, members)) in programs(&own, named) {
            if found(filter, &n.name, &members) {
                parts.push(Row { depth: 1, ..row(Key::Within(s.id, path), n, &members, loads, wins, v) });
            }
        }
        if filter.is_empty() || !parts.is_empty() {
            groups.push((Row { open, ..whole }, if open { parts } else { vec![] }));
        }
    }
    let totals = spent(&sum(loads, &all), v.spanish).map(|c| c.text).into();
    List { rows: ordered(groups, &USERS, v), totals, ..List::default() }
}

/// Lo que hay que preguntarle a cada proceso, y no todos dejan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Owner {
    pub user: String,
    pub bits: &'static str,
}

/// Todos los procesos, uno por fila.
pub fn details(
    now: &Reading,
    loads: &HashMap<Id, Load>,
    wins: &[Win],
    named: &dyn Fn(&Process) -> Named,
    owner: &dyn Fn(&Process) -> Owner,
    v: &View,
) -> List {
    let all = real(now);
    let filter = fold(v.filter.trim());
    let known = |text: &str| Cell::text(if text.is_empty() { "–" } else { text });
    let mut rows = Vec::new();
    for p in &all {
        let (n, who) = (named(p), owner(p));
        if !found(&filter, &n.name, &[*p]) {
            continue;
        }
        let whole = row(Key::One(p.id), Named { name: p.file.clone(), path: n.path }, &[*p], loads, wins, v);
        let state = if whole.hung {
            ("No responde", "Not responding")
        } else if p.asleep {
            ("Suspendido", "Suspended")
        } else {
            ("En ejecución", "Running")
        };
        let [cpu, memory, _] = spent(&whole.load, v.spanish);
        let cells = vec![
            Cell::figure(p.id.pid.to_string(), p.id.pid as u64),
            Cell::text(v.tr(state)),
            known(&who.user),
            cpu,
            memory,
            known(who.bits),
            Cell::text(n.name),
        ];
        rows.push((Row { faint: p.asleep, cells, ..whole }, vec![]));
    }
    let [cpu, memory, _] = spent(&sum(loads, &all), v.spanish).map(|c| c.text);
    let none = String::new;
    let totals = vec![none(), none(), none(), cpu, memory, none(), none()];
    List { rows: ordered(rows, &DETAILS, v), totals, ..List::default() }
}

/// La cuenta de los procesos de Windows que no dejan preguntarla. Siempre es la misma; `system`
/// es cómo se llama la del sistema en este equipo. Vacío si no se sabe.
pub fn keeper(file: &str, session: u32, system: &str) -> String {
    const SYSTEM: [&str; 11] = [
        "System",
        "Registry",
        "Secure System",
        "Memory Compression",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "winlogon.exe",
        "services.exe",
        "lsass.exe",
        "LsaIso.exe",
    ];
    if SYSTEM.iter().any(|n| n.eq_ignore_ascii_case(file)) {
        system.into()
    } else if file.eq_ignore_ascii_case("dwm.exe") {
        format!("DWM-{session}")
    } else if file.eq_ignore_ascii_case("fontdrvhost.exe") {
        format!("UMFD-{session}")
    } else {
        String::new()
    }
}

/// Para qué procesador es un programa, por el número que le pone Windows.
pub fn bits(machine: u16) -> &'static str {
    match machine {
        0x8664 => "x64",
        0x014c => "x86",
        0xaa64 => "ARM64",
        0x01c4 => "ARM",
        _ => "",
    }
}

/// El número de un ejecutable, que va al principio del archivo.
pub fn machine_of(start: &[u8]) -> Option<u16> {
    let at = u32::from_le_bytes(start.strip_prefix(b"MZ")?.get(0x3a..0x3e)?.try_into().ok()?);
    let head = start.get(at as usize..)?.strip_prefix(b"PE\0\0")?;
    Some(u16::from_le_bytes(head.get(..2)?.try_into().ok()?))
}

/// Los procesos que salieron de uno, directa o indirectamente, y él el primero.
pub fn tree(all: &[Process], root: Id) -> Vec<Id> {
    let mut out: Vec<Id> = all.iter().map(|p| p.id).filter(|i| *i == root).collect();
    let mut next = 0;
    while let Some(up) = out.get(next).copied() {
        next += 1;
        for p in all {
            // Un padre que nació después es otro con el número reutilizado.
            if p.parent == up.pid && p.id.born >= up.born && p.id.pid != 0 && !out.contains(&p.id) {
                out.push(p.id);
            }
        }
    }
    out
}

fn tenths(v: f64) -> u64 {
    (v * 10.0).round().max(0.0) as u64
}

fn megas(v: u64) -> u64 {
    tenths(v as f64 / 1_048_576.0)
}

/// Décimas con la coma y los miles de cada idioma. El cero, sin decimales.
fn number(tenths: u64, spanish: bool) -> String {
    let (point, group) = if spanish { (',', '.') } else { ('.', ',') };
    if tenths == 0 {
        return "0".into();
    }
    let whole = (tenths / 10).to_string();
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(group);
        }
        out.push(c);
    }
    format!("{out}{point}{}", tenths % 10)
}

/// «12,3 %» o «12.3%».
pub fn percent(v: f32, spanish: bool) -> String {
    format!("{}{}", number(tenths(v as f64), spanish), if spanish { " %" } else { "%" })
}

/// «1.234,5 MB» o «1,234.5 MB».
pub fn bytes(v: u64, spanish: bool) -> String {
    format!("{} MB", number(megas(v), spanish))
}

/// Una tarjeta gráfica. `luid` es su número en Windows y `load`, su uso en %.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub luid: u64,
    pub load: f32,
    /// Memoria propia ocupada, en bytes.
    pub memory: u64,
    /// Lo que la usa cada proceso, en %.
    pub by: HashMap<u32, f32>,
}

/// Las tarjetas, a partir de los contadores de Windows. Cada una vale lo que su
/// motor más ocupado, y cada proceso, lo que el motor que más usa.
pub fn cards(engines: &[(String, f64)], memory: &[(String, f64)]) -> Vec<Card> {
    let mut all: BTreeMap<u64, Card> = BTreeMap::new();
    let mut busy: HashMap<(u64, &str), f64> = HashMap::new();
    for (name, v) in engines {
        let (Some(luid), Some((_, engine))) = (luid(name), name.split_once("_eng_")) else { continue };
        let card = all.entry(luid).or_insert_with(|| Card { luid, ..Card::default() });
        *busy.entry((luid, engine)).or_default() += v.max(0.0);
        let pid = name.strip_prefix("pid_").and_then(|n| n.split('_').next()?.parse().ok());
        if let Some(pid) = pid {
            let by = card.by.entry(pid).or_default();
            *by = by.max(v.clamp(0.0, 100.0) as f32);
        }
    }
    for ((luid, _), v) in busy {
        if let Some(c) = all.get_mut(&luid) {
            c.load = c.load.max(v.min(100.0) as f32);
        }
    }
    for (name, v) in memory {
        if let Some(luid) = luid(name) {
            all.entry(luid).or_insert_with(|| Card { luid, ..Card::default() }).memory += v.max(0.0) as u64;
        }
    }
    all.into_values().collect()
}

/// El número de la tarjeta: «…luid_0x00000000_0x0000E4F8…».
fn luid(name: &str) -> Option<u64> {
    let mut parts = name.split_once("luid_0x")?.1.splitn(3, '_');
    let high = u32::from_str_radix(parts.next()?, 16).ok()?;
    let low = u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok()?;
    Some((high as u64) << 32 | low as u64)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub number: u32,
    /// Sus unidades: «C: D:».
    pub letters: String,
    /// % del tiempo que está ocupado.
    pub active: f32,
    /// Bytes por segundo.
    pub read: u64,
    pub written: u64,
}

/// Los discos. Windows cuenta el tiempo que están parados: lo que falta es el ocupado.
pub fn disks(idle: &[(String, f64)], read: &[(String, f64)], written: &[(String, f64)]) -> Vec<Disk> {
    let of =
        |all: &[(String, f64)], name: &str| all.iter().find(|(n, _)| n == name).map_or(0, |(_, v)| v.max(0.0) as u64);
    let mut out: Vec<Disk> = idle
        .iter()
        .filter_map(|(name, v)| {
            let (number, letters) = name.split_once(' ').unwrap_or((name, ""));
            Some(Disk {
                number: number.parse().ok()?,
                letters: letters.into(),
                active: (100.0 - v).clamp(0.0, 100.0) as f32,
                read: of(read, name),
                written: of(written, name),
            })
        })
        .collect();
    out.sort_by_key(|d| d.number);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn la_tarjeta_vale_lo_que_su_motor_mas_ocupado() {
        let e = |pid: u32, n: u32, kind: &str, v: f64| {
            (format!("pid_{pid}_luid_0x00000000_0x0000E4F8_phys_0_eng_{n}_engtype_{kind}"), v)
        };
        let memory = [("luid_0x00000000_0x0000E4F8_phys_0".to_string(), 5e8)];
        let all = cards(&[e(4, 0, "3D", 40.0), e(9, 0, "3D", 20.0), e(9, 6, "VideoEncode", 30.0)], &memory);
        let [c] = &all[..] else { panic!("{all:?}") };
        assert_eq!((c.luid, c.load, c.by[&9], c.memory), (0xE4F8, 60.0, 30.0, 500_000_000));
    }

    #[test]
    fn un_nombre_raro_no_hace_dano() {
        for name in ["basura", "", "pid_x_luid_0x_0x_eng_", "luid_0x1", "luid_0xZZ_0x1_eng_0"] {
            assert!(cards(&[(name.into(), 3.0)], &[(name.into(), 3.0)]).is_empty(), "{name}");
        }
        assert!(disks(&[("_Total".into(), 90.0), ("".into(), 1.0)], &[], &[]).is_empty());
    }

    #[test]
    fn el_disco_activo_es_lo_que_falta_del_inactivo() {
        let d = disks(&[("0 C:".into(), 48.75), ("_Total".into(), 90.0)], &[("0 C:".into(), 7.0)], &[]);
        assert_eq!((d.len(), d[0].active, d[0].read), (1, 51.25, 7));
        assert_eq!(d[0].letters, "C:");
    }

    fn id(pid: u32, born: u64) -> Id {
        Id { pid, born }
    }

    fn p(pid: u32, born: u64) -> Process {
        Process { id: id(pid, born), file: format!("p{pid}.exe"), ..Process::default() }
    }

    fn named_file(pid: u32, born: u64, parent: u32, file: &str) -> Process {
        Process { parent, file: file.into(), ..p(pid, born) }
    }

    fn reading(at_ms: u64, all: impl Into<Vec<Process>>) -> Reading {
        Reading { at_ms, all: all.into() }
    }

    fn plain(p: &Process) -> Named {
        let name = if p.file == "spotify.exe" { "Música" } else { p.file.trim_end_matches(".exe") };
        Named { name: name.into(), path: format!(r"C:\{}", p.file) }
    }

    fn win(pid: u32) -> Win {
        Win { id: pid as isize, pid, title: format!("Ventana {pid}"), hung: false }
    }

    fn cpu(all: &[(u32, f32)]) -> HashMap<Id, Load> {
        all.iter().map(|&(pid, cpu)| (id(pid, 1), Load { cpu: Some(cpu), io: Some(0), memory: 0 })).collect()
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    fn keys(l: &List) -> Vec<Key> {
        l.rows.iter().map(|r| r.key.clone()).collect()
    }

    fn back(pid: u32) -> Key {
        Key::Back(format!(r"c:\p{pid}.exe"))
    }

    fn list(now: &Reading, loads: &HashMap<Id, Load>, wins: &[Win], v: &View) -> List {
        processes(now, loads, wins, &plain, v)
    }

    #[test]
    fn el_uso_sale_de_la_diferencia() {
        // Medio segundo de procesador en un segundo y dos núcleos: un cuarto del equipo.
        let a = reading(1000, [p(10, 1)]);
        let b = reading(2000, [Process { cpu: 5_000_000, io: 300, ..p(10, 1) }]);
        let l = loads(Some(&a), &HashMap::new(), &b, 2);
        assert_eq!((l[&id(10, 1)].cpu, l[&id(10, 1)].io), (Some(25.0), Some(300)));
        // Sin nada con que comparar vale lo último que se supo de cada uno, y de los nuevos no se sabe. Dos lecturas
        // en el mismo instante tampoco dicen nada: no se divide entre cero.
        let c = reading(2000, [Process { memory: 7, ..p(10, 1) }, p(11, 1)]);
        for before in [None, Some(&b)] {
            let l = loads(before, &l, &c, 2);
            assert_eq!(l[&id(10, 1)], Load { cpu: Some(25.0), memory: 7, io: Some(300) });
            assert_eq!(l[&id(11, 1)], Load::default());
        }
    }

    /// Un cero que no se ha medido se leería como que no gasta nada.
    #[test]
    fn lo_que_aun_no_se_ha_medido_no_es_cero() {
        let now = reading(1000, [Process { memory: 3 << 20, ..p(10, 1) }, p(11, 1)]);
        let v = View { spanish: true, ..View::default() };
        let new = loads(None, &HashMap::new(), &now, 2);
        let l = list(&now, &new, &[], &v);
        let read = |r: &Row| r.cells.iter().map(|c| c.text.clone()).collect::<Vec<_>>();
        assert_eq!(
            (names(&l.rows), read(&l.rows[0])),
            (vec!["p10", "p11"], vec!["–".into(), "3,0 MB".into(), "–".into()])
        );
        assert_eq!(l.totals, ["–", "3,0 MB", "–"]);
        let l = details(&now, &new, &[], &plain, &owner, &v);
        assert_eq!((l.totals[3].as_str(), l.rows[0].cells[3].text.as_str()), ("–", "–"));
    }

    #[test]
    fn un_numero_reutilizado_es_otro_proceso() {
        let a = reading(1000, [Process { cpu: 90_000_000, ..p(10, 1) }]);
        let b = reading(2000, [Process { cpu: 1_000_000, ..p(10, 7) }]);
        assert_eq!(loads(Some(&a), &HashMap::new(), &b, 1)[&id(10, 7)].cpu, Some(10.0));
    }

    #[test]
    fn cada_webview_va_con_su_programa() {
        // 20 es hijo de 10, y 21, de 20; 30 dice ser hijo de 11, que nació
        // después: es un número reutilizado.
        let all = [
            named_file(10, 1, 0, "teams.exe"),
            named_file(20, 2, 10, "msedgewebview2.exe"),
            named_file(21, 3, 20, "msedgewebview2.exe"),
            named_file(11, 9, 0, "otro.exe"),
            named_file(30, 3, 11, "msedgewebview2.exe"),
        ];
        let l = list(&reading(0, all), &HashMap::new(), &[win(10)], &View::default());
        assert_eq!(names(&l.rows), ["teams", "msedgewebview2", "otro"]);
        assert_eq!(l.rows[0].ids, [id(10, 1), id(20, 2), id(21, 3)]);
        assert_eq!(l.rows[1].ids, [id(30, 3)]);
    }

    #[test]
    fn los_padres_en_circulo_no_cuelgan() {
        let all = [named_file(5, 1, 6, WEBVIEW), named_file(6, 1, 5, WEBVIEW)];
        assert_eq!(list(&reading(0, all), &HashMap::new(), &[], &View::default()).rows.len(), 1);
    }

    #[test]
    fn lo_que_se_lee_igual_no_se_mueve() {
        let now = reading(0, [p(1, 1), p(2, 1), p(3, 1)]);
        let show = |l| names(&list(&now, &cpu(l), &[], &View::default()).rows).join(" ");
        assert_eq!(show(&[(1, 0.01), (2, 0.04), (3, 7.0)]), "p3 p1 p2");
        assert_eq!(show(&[(1, 0.04), (2, 0.01), (3, 7.0)]), "p3 p1 p2");
    }

    #[test]
    fn con_el_orden_retenido_nada_salta() {
        let now = reading(0, [p(1, 1), p(2, 1), p(3, 1)]);
        let held = Some(vec![back(2), back(1), back(9)]);
        let l = list(&now, &cpu(&[(1, 5.0), (2, 1.0), (3, 90.0)]), &[], &View { held, ..View::default() });
        assert_eq!(keys(&l), [back(2), back(1), back(3)]);
    }

    #[test]
    fn se_despliega_en_sus_procesos() {
        let all = [named_file(1, 1, 0, "a.exe"), named_file(2, 1, 1, "a.exe"), named_file(3, 1, 0, "b.exe")];
        let app = Key::App(r"c:\a.exe".into());
        let v = View { open: HashSet::from([app.clone()]), spanish: true, ..View::default() };
        let l = list(&reading(0, all), &cpu(&[(1, 1.0), (2, 3.0)]), &[win(1)], &v);
        let b = Key::Back(r"c:\b.exe".into());
        assert_eq!(keys(&l), [app, Key::One(id(2, 1)), Key::One(id(1, 1)), b]);
        assert_eq!((l.rows[0].load.cpu, l.rows[0].open), (Some(4.0), true));
        assert_eq!(names(&l.rows), ["a", "a", "Ventana 1", "b"]);
        assert_eq!(l.totals, ["4,0 %", "0 MB", "0 MB/s"]);
        // Las aplicaciones y lo demás, cada cosa con su título y cuántas son.
        let titles = [(0, "Aplicaciones (1)".to_string()), (3, "Procesos en segundo plano (1)".to_string())];
        assert_eq!(l.titles, titles);
    }

    #[test]
    fn filtra_por_nombre_archivo_y_numero() {
        let now = reading(0, [named_file(4321, 1, 0, "spotify.exe"), named_file(43210, 1, 0, "b.exe")]);
        for q in ["musica", "spotify.exe", " 4321 "] {
            let v = View { filter: q.into(), ..View::default() };
            assert_eq!(names(&list(&now, &HashMap::new(), &[], &v).rows), ["Música"], "{q}");
            assert_eq!(names(&details(&now, &HashMap::new(), &[], &plain, &owner, &v).rows), ["spotify.exe"], "{q}");
        }
    }

    #[test]
    fn el_tiempo_libre_no_es_un_programa() {
        let now = reading(0, [p(0, 0), p(4, 0)]);
        let load = |cpu| Load { cpu: Some(cpu), ..Load::default() };
        let free = HashMap::from([(id(0, 0), load(97.0)), (id(4, 0), load(0.0))]);
        let l = list(&now, &free, &[], &View::default());
        assert_eq!((names(&l.rows), l.totals[0].as_str()), (vec!["p4"], "0%"));
        assert_eq!(details(&now, &free, &[], &plain, &owner, &View::default()).rows.len(), 1);
    }

    #[test]
    fn llama_la_atencion_lo_que_gasta() {
        let heats = |l: Load| spent(&l, true).iter().map(|c| c.heat).collect::<Vec<_>>();
        assert_eq!(heats(Load { cpu: Some(0.04), memory: 40 << 20, io: Some(1000) }), [0.0; 3]);
        assert_eq!(heats(Load { cpu: Some(100.0), memory: 9 << 30, io: Some(1 << 30) }), [1.0; 3]);
        // Un cambio pequeño se ve igual.
        let cpu = |v| heats(Load { cpu: Some(v), ..Load::default() });
        assert_eq!(cpu(10.0), cpu(10.4));
    }

    fn of(pid: u32, session: u32, file: &str) -> Process {
        Process { session, ..named_file(pid, 1, 0, file) }
    }

    fn session(id: u32, user: &str) -> Session {
        Session { id, user: user.into(), away: false }
    }

    #[test]
    fn cada_usuario_con_sus_programas() {
        let all = [of(1, 0, "lsass.exe"), of(2, 1, "a.exe"), of(3, 1, "a.exe"), of(4, 1, "b.exe"), of(5, 2, "a.exe")];
        let now = reading(0, all);
        let who = [session(1, "Ana"), Session { away: true, ..session(2, "Bea") }];
        let loads = cpu(&[(1, 50.0), (2, 1.0), (3, 2.0), (4, 4.0), (5, 1.0)]);
        let see = |v: &View| users(&now, &loads, &[], &plain, &who, v);
        let v = View { open: HashSet::from([Key::Session(1)]), spanish: true, ..View::default() };
        let l = see(&v);
        // Lo que es de Windows no es de nadie, pero cuenta en el total.
        assert_eq!(names(&l.rows), ["Ana", "b", "a", "Bea · Desconectada"]);
        assert_eq!(l.rows[2].key, Key::Within(1, r"c:\a.exe".into()));
        assert_eq!((l.rows[0].load.cpu, l.rows[2].load.cpu), (Some(7.0), Some(3.0)));
        assert_eq!(l.rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 1, 1, 0]);
        assert_eq!(l.rows[0].ids.len(), 3);
        assert_eq!((l.totals[0].as_str(), l.titles.len()), ("58,0 %", 0));

        // Al filtrar, se despliega lo que tiene algo que enseñar.
        let find = |q: &str| names(&see(&View { filter: q.into(), ..v.clone() }).rows).join(", ");
        assert_eq!(find("b.exe"), "Ana, b");
        assert_eq!(find("bea"), "Bea · Desconectada, a");
        assert_eq!(find("lsass"), "");
    }

    fn owner(p: &Process) -> Owner {
        let user = if p.id.pid == 9 { String::new() } else { format!("U{}", p.id.pid) };
        Owner { user, bits: "x64" }
    }

    #[test]
    fn detalles_de_cada_proceso() {
        let asleep = Process { asleep: true, ..named_file(7, 1, 0, "calma.exe") };
        let now = reading(0, [named_file(30, 1, 0, "spotify.exe"), asleep, p(9, 1)]);
        let hung = Win { hung: true, ..win(9) };
        let loads = HashMap::from([(id(30, 1), Load { cpu: Some(12.0), memory: 200 << 20, io: Some(5) })]);
        let v = View { sort: Sort::Pid, up: true, spanish: true, ..View::default() };
        let l = details(&now, &loads, &[win(30), hung], &plain, &owner, &v);
        assert_eq!(names(&l.rows), ["calma.exe", "p9.exe", "spotify.exe"]);
        let read = |n: usize| l.rows[n].cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>();
        assert_eq!(read(2), ["30", "En ejecución", "U30", "12,0 %", "200,0 MB", "x64", "Música"]);
        assert_eq!((read(0)[1], read(1)[1]), ("Suspendido", "No responde"));
        // De quién es, si no se sabe, no se inventa.
        assert_eq!(read(1)[2], "–");
        assert_eq!((l.rows[0].faint, l.rows[1].hung, l.rows[2].faint), (true, true, false));
        assert_eq!(l.rows[2].key, Key::One(id(30, 1)));
        assert_eq!(l.rows[2].path, r"C:\spotify.exe");
        assert_eq!(l.totals, ["", "", "", "12,0 %", "200,0 MB", "", ""]);
        assert!(l.rows.iter().all(|r| r.cells.len() == DETAILS.columns.len()));
    }

    #[test]
    fn de_quien_son_los_que_no_se_dejan_preguntar() {
        for f in ["System", "Registry", "csrss.exe", "LSASS.EXE", "services.exe"] {
            assert_eq!(keeper(f, 0, "SYSTEM"), "SYSTEM", "{f}");
        }
        assert_eq!((keeper("dwm.exe", 1, "x"), keeper("fontdrvhost.exe", 0, "x")), ("DWM-1".into(), "UMFD-0".into()));
        // De los demás no se inventa nada.
        assert_eq!(keeper("svchost.exe", 0, "SYSTEM"), "");
    }

    #[test]
    fn para_que_procesador_es() {
        assert_eq!([0x8664, 0x14c, 0xaa64, 7].map(bits), ["x64", "x86", "ARM64", ""]);
        let mut file = vec![0u8; 0x90];
        file[..2].copy_from_slice(b"MZ");
        file[0x3c] = 0x80;
        file[0x80..0x86].copy_from_slice(&[b'P', b'E', 0, 0, 0x64, 0x86]);
        assert_eq!(machine_of(&file), Some(0x8664));
        // Cortado, o que no es un ejecutable.
        assert_eq!(machine_of(&file[..0x85]), None);
        assert_eq!(machine_of(&file[..0x20]), None);
        file[0x81] = 0;
        assert_eq!(machine_of(&file), None);
        file[0x3c..0x40].copy_from_slice(&[0xff; 4]);
        assert_eq!(machine_of(&file), None);
    }

    #[test]
    fn un_proceso_y_los_que_salieron_de_el() {
        let from = |pid: u32, born: u64, parent: u32| Process { parent, ..p(pid, born) };
        // 40 dice ser hijo de 10, pero nació antes: es un número reutilizado. 50 y 60, en círculo.
        let all = [from(10, 5, 1), from(20, 6, 10), from(30, 7, 20), from(40, 2, 10), from(50, 8, 60), from(60, 8, 50)];
        assert_eq!(tree(&all, id(10, 5)), [id(10, 5), id(20, 6), id(30, 7)]);
        assert_eq!(tree(&all, id(50, 8)).len(), 2);
        // El número 0 es «padre» de lo que no lo tiene.
        assert_eq!(tree(&[from(0, 0, 0), from(4, 0, 0)], id(4, 0)), [id(4, 0)]);
        assert!(tree(&all, id(10, 9)).is_empty());
    }

    #[test]
    fn cifras_en_los_dos_idiomas() {
        assert_eq!((percent(12.34, true), percent(12.34, false)), ("12,3 %".into(), "12.3%".into()));
        assert_eq!((percent(0.04, true), percent(100.0, true)), ("0 %".into(), "100,0 %".into()));
        assert_eq!(bytes(1_294_467_072, true), "1.234,5 MB");
        assert_eq!(bytes(1_294_467_072, false), "1,234.5 MB");
    }
}
