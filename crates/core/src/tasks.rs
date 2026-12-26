//! Administrador de tareas: de dos lecturas de los procesos a una lista que
//! se puede ordenar, agrupar y filtrar.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::search::fold;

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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub at_ms: u64,
    pub all: Vec<Process>,
}

/// Lo que gasta: % del equipo entero, bytes y bytes por segundo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    pub cpu: f32,
    pub memory: u64,
    pub io: u64,
}

impl Load {
    fn add(self, o: Load) -> Load {
        Load { cpu: (self.cpu + o.cpu).min(100.0), memory: self.memory + o.memory, io: self.io + o.io }
    }
}

/// Lo que ha gastado cada proceso entre las dos lecturas. Sin la anterior no
/// se sabe, y sale cero.
pub fn loads(before: Option<&Reading>, now: &Reading, cores: u32) -> HashMap<Id, Load> {
    let past: HashMap<Id, &Process> = before.iter().flat_map(|r| &r.all).map(|p| (p.id, p)).collect();
    let ms = before.map_or(0, |r| now.at_ms.saturating_sub(r.at_ms));
    now.all
        .iter()
        .map(|p| {
            let mut load = Load { memory: p.memory, ..Load::default() };
            if ms > 0 {
                // El que no estaba nació entre las dos: cuenta entero.
                let (cpu, io) = past.get(&p.id).map_or((0, 0), |b| (b.cpu, b.io));
                let room = ms as f64 * 10_000.0 * cores.max(1) as f64;
                load.cpu = (p.cpu.saturating_sub(cpu) as f64 / room * 100.0).min(100.0) as f32;
                load.io = (p.io.saturating_sub(io) as f64 * 1000.0 / ms as f64) as u64;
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

/// Qué representa una fila. Los programas, por su ruta en minúsculas o, si no
/// se sabe, por su archivo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    App(String),
    Back(String),
    One(Id),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    Name,
    #[default]
    Cpu,
    Memory,
    Disk,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub sort: Sort,
    /// De menos a más.
    pub up: bool,
    pub filter: String,
    /// Los programas desplegados.
    pub open: HashSet<Key>,
    /// Orden que no debe cambiar mientras se usa la lista.
    pub held: Option<Vec<Key>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Key,
    pub name: String,
    pub path: String,
    /// 0, un programa; 1, uno de sus procesos.
    pub depth: u8,
    pub ids: Vec<Id>,
    pub load: Load,
    pub hung: bool,
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub apps: Vec<Row>,
    pub back: Vec<Row>,
    /// Lo que gastan todos, también los que el filtro deja fuera.
    pub total: Load,
}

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

/// Las filas, agrupadas por programa y ya ordenadas.
pub fn list(
    now: &Reading,
    loads: &HashMap<Id, Load>,
    wins: &[Win],
    named: &dyn Fn(&Process) -> Named,
    v: &View,
) -> List {
    // El número 0 es el tiempo libre del procesador, no un programa.
    let all: Vec<&Process> = now.all.iter().filter(|p| p.id.pid != 0).collect();
    let by_pid: HashMap<u32, &Process> = all.iter().map(|p| (p.id.pid, *p)).collect();
    let load = |id: Id| loads.get(&id).copied().unwrap_or_default();

    let mut groups: HashMap<String, (Named, Vec<&Process>)> = HashMap::new();
    for p in &all {
        let host = p.file.eq_ignore_ascii_case(WEBVIEW).then(|| host_of(p, &by_pid)).flatten();
        let n = named(host.unwrap_or(p));
        let path = if n.path.is_empty() { &host.unwrap_or(p).file } else { &n.path };
        groups.entry(path.to_lowercase()).or_insert_with(|| (n, Vec::new())).1.push(p);
    }

    let filter = fold(v.filter.trim());
    let mut out = List { total: all.iter().fold(Load::default(), |t, p| t.add(load(p.id))), ..List::default() };
    let (mut apps, mut back) = (Vec::new(), Vec::new());
    for (path, (n, mut members)) in groups {
        let found = filter.is_empty()
            || fold(&n.name).contains(&filter)
            || members.iter().any(|p| fold(&p.file).contains(&filter) || p.id.pid.to_string() == filter);
        if !found {
            continue;
        }
        members.sort_by_key(|p| p.id.pid);
        let own = |pid: u32| wins.iter().filter(move |w| w.pid == pid);
        let is_app = members.iter().any(|p| own(p.id.pid).next().is_some());
        let key = if is_app { Key::App(path) } else { Key::Back(path) };
        let open = members.len() > 1 && v.open.contains(&key);
        let row = Row {
            name: n.name,
            path: n.path,
            depth: 0,
            ids: members.iter().map(|p| p.id).collect(),
            load: members.iter().fold(Load::default(), |t, p| t.add(load(p.id))),
            hung: members.iter().any(|p| own(p.id.pid).any(|w| w.hung)),
            open,
            key,
        };
        let mut parts: Vec<Row> = Vec::new();
        if open {
            parts.extend(members.iter().map(|p| {
                let n = named(p);
                // Con ventana, su título dice mejor cuál es.
                let title = own(p.id.pid).map(|w| w.title.as_str()).find(|t| !t.is_empty());
                Row {
                    key: Key::One(p.id),
                    name: title.map_or(n.name, str::to_string),
                    path: n.path,
                    depth: 1,
                    ids: vec![p.id],
                    load: load(p.id),
                    hung: own(p.id.pid).any(|w| w.hung),
                    open: false,
                }
            }));
        }
        if is_app { &mut apps } else { &mut back }.push((row, parts));
    }

    let place: Option<HashMap<&Key, usize>> =
        v.held.as_ref().map(|h| h.iter().enumerate().map(|(i, k)| (k, i)).collect());
    let order = |a: &Row, b: &Row| {
        let held = |r: &Row| place.as_ref().map_or(0, |p| p.get(&r.key).copied().unwrap_or(usize::MAX));
        held(a).cmp(&held(b)).then_with(|| compare(a, b, v))
    };
    let flat = |mut rows: Vec<(Row, Vec<Row>)>| {
        rows.sort_by(|a, b| order(&a.0, &b.0));
        let mut out = Vec::new();
        for (row, mut parts) in rows {
            parts.sort_by(order);
            out.push(row);
            out.append(&mut parts);
        }
        out
    };
    out.apps = flat(apps);
    out.back = flat(back);
    out
}

/// Se compara lo que se lee, en décimas: si no, las filas a «0 %» cambiarían
/// de sitio en cada lectura.
fn compare(a: &Row, b: &Row, v: &View) -> Ordering {
    let name = || fold(&a.name).cmp(&fold(&b.name));
    let main = match v.sort {
        Sort::Name => name(),
        Sort::Cpu => tenths(a.load.cpu as f64).cmp(&tenths(b.load.cpu as f64)),
        Sort::Memory => megas(a.load.memory).cmp(&megas(b.load.memory)),
        Sort::Disk => megas(a.load.io).cmp(&megas(b.load.io)),
    };
    if v.up { main } else { main.reverse() }.then_with(name).then_with(|| a.ids.cmp(&b.ids))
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
        all.iter().map(|&(pid, cpu)| (id(pid, 1), Load { cpu, ..Load::default() })).collect()
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    fn back(pid: u32) -> Key {
        Key::Back(format!(r"c:\p{pid}.exe"))
    }

    #[test]
    fn el_uso_sale_de_la_diferencia() {
        // Medio segundo de procesador en un segundo y dos núcleos: un cuarto del equipo.
        let a = reading(1000, [p(10, 1)]);
        let b = reading(2000, [Process { cpu: 5_000_000, io: 300, ..p(10, 1) }]);
        let l = loads(Some(&a), &b, 2)[&id(10, 1)];
        assert_eq!((l.cpu, l.io), (25.0, 300));
        assert_eq!(loads(None, &b, 2)[&id(10, 1)].cpu, 0.0);
        // Dos lecturas en el mismo instante no dividen entre cero.
        assert_eq!(loads(Some(&b), &b, 2)[&id(10, 1)].cpu, 0.0);
    }

    #[test]
    fn un_numero_reutilizado_es_otro_proceso() {
        let a = reading(1000, [Process { cpu: 90_000_000, ..p(10, 1) }]);
        let b = reading(2000, [Process { cpu: 1_000_000, ..p(10, 7) }]);
        assert_eq!(loads(Some(&a), &b, 1)[&id(10, 7)].cpu, 10.0);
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
        let l = list(&reading(0, all), &HashMap::new(), &[win(10)], &plain, &View::default());
        assert_eq!(l.apps.len(), 1);
        assert_eq!(l.apps[0].ids, [id(10, 1), id(20, 2), id(21, 3)]);
        let alone = l.back.iter().find(|r| r.name == "msedgewebview2").unwrap();
        assert_eq!(alone.ids, [id(30, 3)]);
    }

    #[test]
    fn los_padres_en_circulo_no_cuelgan() {
        let all = [named_file(5, 1, 6, WEBVIEW), named_file(6, 1, 5, WEBVIEW)];
        assert_eq!(list(&reading(0, all), &HashMap::new(), &[], &plain, &View::default()).back.len(), 1);
    }

    #[test]
    fn lo_que_se_lee_igual_no_se_mueve() {
        let now = reading(0, [p(1, 1), p(2, 1), p(3, 1)]);
        let show = |l| names(&list(&now, &cpu(l), &[], &plain, &View::default()).back).join(" ");
        assert_eq!(show(&[(1, 0.01), (2, 0.04), (3, 7.0)]), "p3 p1 p2");
        assert_eq!(show(&[(1, 0.04), (2, 0.01), (3, 7.0)]), "p3 p1 p2");
    }

    #[test]
    fn con_el_orden_retenido_nada_salta() {
        let now = reading(0, [p(1, 1), p(2, 1), p(3, 1)]);
        let held = Some(vec![back(2), back(1), back(9)]);
        let l = list(&now, &cpu(&[(1, 5.0), (2, 1.0), (3, 90.0)]), &[], &plain, &View { held, ..View::default() });
        assert_eq!(l.back.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [back(2), back(1), back(3)]);
    }

    #[test]
    fn se_despliega_en_sus_procesos() {
        let all = [named_file(1, 1, 0, "a.exe"), named_file(2, 1, 1, "a.exe"), named_file(3, 1, 0, "b.exe")];
        let app = Key::App(r"c:\a.exe".into());
        let v = View { open: HashSet::from([app.clone()]), ..View::default() };
        let l = list(&reading(0, all), &cpu(&[(1, 1.0), (2, 3.0)]), &[win(1)], &plain, &v);
        assert_eq!(
            l.apps.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
            [app, Key::One(id(2, 1)), Key::One(id(1, 1))]
        );
        assert_eq!(l.apps[0].load.cpu, 4.0);
        assert_eq!(names(&l.apps), ["a", "a", "Ventana 1"]);
        assert_eq!(l.total.cpu, 4.0);
    }

    #[test]
    fn filtra_por_nombre_archivo_y_numero() {
        let now = reading(0, [named_file(4321, 1, 0, "spotify.exe"), named_file(43210, 1, 0, "b.exe")]);
        for q in ["musica", "spotify.exe", " 4321 "] {
            let v = View { filter: q.into(), ..View::default() };
            assert_eq!(names(&list(&now, &HashMap::new(), &[], &plain, &v).back), ["Música"], "{q}");
        }
    }

    #[test]
    fn el_tiempo_libre_no_es_un_programa() {
        let now = reading(0, [p(0, 0), p(4, 0)]);
        let l = list(
            &now,
            &HashMap::from([(id(0, 0), Load { cpu: 97.0, ..Load::default() })]),
            &[],
            &plain,
            &View::default(),
        );
        assert_eq!((names(&l.back), l.total.cpu), (vec!["p4"], 0.0));
    }

    #[test]
    fn cifras_en_los_dos_idiomas() {
        assert_eq!((percent(12.34, true), percent(12.34, false)), ("12,3 %".into(), "12.3%".into()));
        assert_eq!((percent(0.04, true), percent(100.0, true)), ("0 %".into(), "100,0 %".into()));
        assert_eq!(bytes(1_294_467_072, true), "1.234,5 MB");
        assert_eq!(bytes(1_294_467_072, false), "1,234.5 MB");
    }
}
