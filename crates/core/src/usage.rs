//! Historial de aplicaciones: de lo que Windows anota cada hora a una fila por programa.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::search::fold;
use crate::table::{Cell, Column, Key, List, Row, Sheet, Sort, View, ordered};
use crate::tasks::{bytes, heat};
use crate::template::Time;

pub const SHEET: Sheet = Sheet {
    name: ("Nombre", "Name"),
    columns: &[
        Column { sort: Sort::Cpu, title: ("Tiempo de CPU", "CPU time"), wide: 120.0, from: 0.0, figure: true },
        Column { sort: Sort::Network, title: ("Red", "Network"), wide: 110.0, from: 520.0, figure: true },
        Column {
            sort: Sort::Notices,
            title: ("Notificaciones", "Notifications"),
            wide: 120.0,
            from: 760.0,
            figure: true,
        },
    ],
    hint: ("Escribe para filtrar por nombre", "Type to filter by name"),
};

/// Una anotación: lo que gastó un programa en un rato.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// La ruta como la escribe Windows, o el nombre de un paquete de la Tienda.
    pub who: String,
    pub package: bool,
    /// Ciclos de procesador.
    pub cycles: u64,
    pub net: u64,
    /// Lo que pesaban sus notificaciones, en bytes.
    pub notices: u64,
}

/// Lo que suma un programa.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Used {
    /// Su ruta o, si es de la Tienda, la familia de su paquete.
    pub who: String,
    pub package: bool,
    pub cycles: u64,
    pub net: u64,
    pub notices: u64,
}

/// Junta las anotaciones de cada programa. `drives` son las unidades: cómo las llama Windows por
/// dentro y con qué letra.
pub fn sum(all: impl IntoIterator<Item = Record>, drives: &[(String, String)]) -> Vec<Used> {
    let mut out: HashMap<String, Used> = HashMap::new();
    for r in all {
        let (who, package) = if r.package { (family(&r.who).unwrap_or(r.who), true) } else { program(&r.who, drives) };
        if who.is_empty() {
            continue;
        }
        let key = who.to_lowercase();
        // La red anota las rutas en minúsculas: vale más la de otra tabla.
        let small = who == key;
        let used = out.entry(key).or_default();
        if used.who.is_empty() || !small {
            used.who = who;
        }
        used.package |= package;
        used.cycles += r.cycles;
        used.net += r.net;
        used.notices += r.notices;
    }
    out.into_values().collect()
}

/// Una ruta como la escribe Windows por dentro, con la letra de su unidad.
pub fn dos_path(path: &str, drives: &[(String, String)]) -> Option<String> {
    let after = |start: &str| match path.split_at_checked(start.len()) {
        Some((a, b)) if a.eq_ignore_ascii_case(start) && b.starts_with('\\') => Some(b),
        _ => None,
    };
    let drive = |(inside, letter): &(String, String)| Some(format!("{letter}{}", after(inside)?));
    drives.iter().find_map(drive).or_else(|| Some(format!("\\{}", after(r"\Device\Mup")?)))
}

/// De quién es una anotación que lleva una ruta, y si es de un paquete de la Tienda.
fn program(path: &str, drives: &[(String, String)]) -> (String, bool) {
    let mut path = path;
    // A los servicios les pone detrás su grupo: «svchost.exe [netsvcs]».
    while let Some((before, _)) = path.strip_suffix(']').and_then(|p| p.rsplit_once(" [")) {
        path = before;
    }
    let store = path.split('\\').skip_while(|p| !p.eq_ignore_ascii_case("WindowsApps")).nth(1).and_then(family);
    if let Some(family) = store {
        return (family, true);
    }
    (dos_path(path, drives).unwrap_or_else(|| path.into()), false)
}

/// La familia de un paquete: su nombre completo sin la versión ni el procesador.
pub fn family(full: &str) -> Option<String> {
    let parts: Vec<&str> = full.split('_').collect();
    let &[name, _, _, _, publisher] = &parts[..] else { return None };
    (!name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

/// Un programa del historial, listo para enseñarlo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub id: String,
    /// Vacío, los que ya no están en el equipo.
    pub name: String,
    pub path: String,
    pub cpu_ms: u64,
    pub net: u64,
    pub notices: u64,
}

/// Todo lo anotado.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub programs: Vec<Program>,
    /// Año, mes y día de lo más antiguo.
    pub since: Option<(u16, u16, u16)>,
    /// Windows no ha dado lo de la red.
    pub without_net: bool,
}

impl History {
    /// Desde cuándo cuenta, y lo que le falta.
    pub fn about(&self, spanish: bool) -> String {
        let Some((year, month, day)) = self.since else { return String::new() };
        let t = Time { year, month, day, weekday: 0, hour: 0, minute: 0, second: 0 };
        let tr = |es: &'static str, en: &'static str| if spanish { es } else { en };
        let mut out = t.format(tr("Desde el %e de %B, con tu cuenta", "Since %B %e, with your account"), spanish);
        if self.without_net {
            out += tr(". Windows no da los datos de la red", ". Windows doesn't give the network data");
        }
        out
    }
}

/// «1:02:03». Lo que no llega a un segundo cuenta como uno.
pub fn clock(ms: u64) -> String {
    let s = if ms == 0 { 0 } else { (ms / 1000).max(1) };
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

pub fn list(h: &History, v: &View) -> List {
    let all = &h.programs;
    let filter = fold(v.filter.trim());
    // Cada cifra se mide con la mayor de su columna.
    let most = |of: fn(&Program) -> u64| all.iter().map(of).max().unwrap_or_default();
    let (cpu, net, notices) = (most(|p| p.cpu_ms), most(|p| p.net), most(|p| p.notices));
    let hot = |cell: Cell, v: u64, most: u64| Cell { heat: heat(v as f32, 1.0, most as f32), ..cell };
    // Lo que Windows no ha dado no es un cero.
    let of_net = |n: u64| if h.without_net { "–".into() } else { bytes(n, v.spanish) };
    let net_cell = |n: u64| if h.without_net { Cell::text(of_net(n)) } else { hot(Cell::figure(of_net(n), n), n, net) };
    let mut rows = Vec::new();
    for p in all {
        let gone = p.name.is_empty();
        let name = if gone { v.tr(("Programas que ya no están", "Apps that are gone")) } else { &p.name };
        if !fold(name).contains(&filter) {
            continue;
        }
        let row = Row {
            path: p.path.clone(),
            faint: gone,
            cells: vec![
                hot(Cell::figure(clock(p.cpu_ms), p.cpu_ms), p.cpu_ms, cpu),
                net_cell(p.net),
                hot(Cell::figure(bytes(p.notices, v.spanish), p.notices), p.notices, notices),
            ],
            ..Row::new(Key::Used(p.id.clone()), name)
        };
        rows.push((row, vec![]));
    }
    let sum = |of: fn(&Program) -> u64| all.iter().map(of).sum::<u64>();
    let totals = vec![clock(sum(|p| p.cpu_ms)), of_net(sum(|p| p.net)), bytes(sum(|p| p.notices), v.spanish)];
    List { rows: ordered(rows, SHEET.columns, v), totals, ..List::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drives() -> Vec<(String, String)> {
        vec![(r"\Device\HarddiskVolume3".into(), "C:".into()), (r"\Device\HarddiskVolume30".into(), "D:".into())]
    }

    fn record(who: &str, cycles: u64) -> Record {
        Record { who: who.into(), cycles, ..Record::default() }
    }

    #[test]
    fn se_juntan_las_anotaciones_de_cada_programa() {
        let all = [
            Record { net: 7, ..record(r"\device\harddiskvolume3\juegos\uno.exe", 0) },
            record(r"\Device\HarddiskVolume3\Juegos\Uno.exe", 10),
            Record { notices: 2, ..record(r"\Device\HarddiskVolume3\Juegos\Uno.exe", 5) },
            record(r"\Device\HarddiskVolume30\Dos.exe", 1),
        ];
        let mut out = sum(all, &drives());
        out.sort_by_key(|u| u.who.clone());
        // La red llega en minúsculas; se enseña como es de verdad.
        let one = Used { who: r"C:\Juegos\Uno.exe".into(), cycles: 15, net: 7, notices: 2, package: false };
        assert_eq!(out, [one, Used { who: r"D:\Dos.exe".into(), cycles: 1, ..Used::default() }]);
    }

    #[test]
    fn los_servicios_van_con_su_programa() {
        let host = r"\Device\HarddiskVolume3\Windows\System32\svchost.exe";
        let all = [host.to_string(), format!("{host} [netsvcs]"), format!("{host} [UnistackSvcGroup] [CDPUserSvc]")];
        let out = sum(all.map(|w| record(&w, 1)), &drives());
        assert_eq!((out.len(), out[0].cycles, out[0].who.as_str()), (1, 3, r"C:\Windows\System32\svchost.exe"));
        // Unos corchetes que son de la carpeta.
        let folder = r"\Device\HarddiskVolume3\Juego [GOG]\x.exe";
        assert_eq!(sum([record(folder, 1)], &drives())[0].who, r"C:\Juego [GOG]\x.exe");
    }

    #[test]
    fn un_programa_de_la_tienda_es_el_mismo_en_todas_sus_versiones() {
        let full = |v: &str| format!("Microsoft.WindowsTerminal_{v}_x64__8wekyb3d8bbwe");
        let inside = |v: &str| {
            let dir = r"\Device\HarddiskVolume3\Program Files\WindowsApps";
            record(&format!(r"{dir}\{}\WindowsTerminal.exe", full(v)), 1)
        };
        let package = Record { package: true, ..record(&full("1.22.1.0"), 1) };
        let out = sum([inside("1.22.1.0"), inside("1.23.1.0"), package], &drives());
        let who = "Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_string();
        assert_eq!(out, [Used { who, package: true, cycles: 3, ..Used::default() }]);
        assert_eq!(family("Uno_1.0.0.0_neutral_es-es_abc"), Some("Uno_abc".into()));
        for bad in ["", "Uno", "Uno_1.0", "_____", "Uno_1_2_3_"] {
            assert_eq!(family(bad), None, "{bad}");
        }
    }

    #[test]
    fn lo_que_no_es_un_archivo_se_queda_con_su_nombre() {
        let out =
            sum([record("System", 4), record(r"\Device\Mup\casa\x.exe", 1), record(r"\Device\Otro\y.exe", 1)], &[]);
        let mut names: Vec<_> = out.iter().map(|u| u.who.as_str()).collect();
        names.sort();
        assert_eq!(names, ["System", r"\Device\Otro\y.exe", r"\\casa\x.exe"]);
        assert!(sum([record("", 9)], &[]).is_empty());
    }

    #[test]
    fn las_rutas_de_dentro_con_su_letra() {
        let dos = |p: &str| dos_path(p, &drives());
        assert_eq!(dos(r"\Device\HarddiskVolume30\a\b.exe"), Some(r"D:\a\b.exe".into()));
        assert_eq!(dos(r"\DEVICE\harddiskvolume3\a.exe"), Some(r"C:\a.exe".into()));
        assert_eq!(dos(r"\Device\Mup\casa\x.exe"), Some(r"\\casa\x.exe".into()));
        for none in
            ["", "System", r"\Device\HarddiskVolume3", r"\Device\HarddiskVolume4\a.exe", "ñ", r"\Device\ñandú\a"]
        {
            assert_eq!(dos(none), None, "{none}");
        }
    }

    fn program(name: &str, cpu_ms: u64, net: u64) -> Program {
        Program { id: name.to_lowercase(), name: name.into(), cpu_ms, net, ..Program::default() }
    }

    #[test]
    fn el_tiempo_se_lee_en_horas() {
        assert_eq!(
            [0, 1, 1999, 61_000, 3_723_000, 360_000_000].map(clock).join(" "),
            "0:00:00 0:00:01 0:00:01 0:01:01 1:02:03 100:00:00"
        );
    }

    #[test]
    fn cada_programa_con_lo_que_ha_gastado() {
        let programs = vec![program("Uno", 5_000, 3 << 20), program("Dós", 65_000, 0), program("", 1_000, 0)];
        let mut h = History { programs, ..History::default() };
        let see = |filter: &str| list(&h, &View { filter: filter.into(), spanish: true, ..View::default() });
        let l = see("");
        let names: Vec<_> = l.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Dós", "Uno", "Programas que ya no están"]);
        let read = |n: usize| l.rows[n].cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>();
        assert_eq!(read(1), ["0:00:05", "3,0 MB", "0 MB"]);
        assert_eq!(l.totals, ["0:01:11", "3,0 MB", "0 MB"]);
        assert!(l.rows[2].faint && !l.rows[1].faint);
        assert_eq!((see("dos").rows.len(), see("ya no").rows.len(), see("nada").rows.len()), (1, 1, 0));
        // Lo que más ha gastado es lo que más se ve.
        assert!(l.rows[0].cells[0].heat > l.rows[1].cells[0].heat && l.rows[1].cells[2].heat == 0.0);
        // Lo que Windows no ha dado no es un cero.
        h.without_net = true;
        let l = list(&h, &View { spanish: true, ..View::default() });
        assert!(l.rows.iter().all(|r| r.cells[1] == Cell::text("–")), "{:?}", l.rows[1].cells);
        assert_eq!(l.totals, ["0:01:11", "–", "0 MB"]);
    }

    #[test]
    fn dice_desde_cuando_cuenta() {
        let mut h = History { since: Some((2026, 11, 27)), ..History::default() };
        assert_eq!(h.about(true), "Desde el 27 de noviembre, con tu cuenta");
        assert_eq!(h.about(false), "Since November 27, with your account");
        h.without_net = true;
        assert_eq!(h.about(true), "Desde el 27 de noviembre, con tu cuenta. Windows no da los datos de la red");
        // Recién estrenado no hay nada.
        assert_eq!(History::default().about(true), "");
    }
}
