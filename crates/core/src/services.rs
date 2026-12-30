//! Los servicios de Windows, para el Administrador de tareas: qué se enseña de cada uno y
//! con qué orden se arranca o se para.

use crate::search::fold;
use crate::table::{Cell, Column, Key, List, Row, Sheet, Sort, View, ordered};

pub const SHEET: Sheet = Sheet {
    name: ("Servicio", "Service"),
    columns: &[
        Column { sort: Sort::Service, title: ("Nombre", "Name"), wide: 180.0, from: 780.0, figure: false },
        Column { sort: Sort::Pid, title: ("PID", "PID"), wide: 64.0, from: 480.0, figure: true },
        Column { sort: Sort::State, title: ("Estado", "Status"), wide: 116.0, from: 0.0, figure: false },
        Column { sort: Sort::Group, title: ("Grupo", "Group"), wide: 220.0, from: 1000.0, figure: false },
    ],
    hint: ("Escribe para filtrar por nombre o número", "Type to filter by name or number"),
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Starting,
    Stopping,
    Running,
    Resuming,
    Pausing,
    Paused,
}

impl State {
    /// Con los números de Windows.
    pub fn of(code: u32) -> State {
        match code {
            2 => State::Starting,
            3 => State::Stopping,
            4 => State::Running,
            5 => State::Resuming,
            6 => State::Pausing,
            7 => State::Paused,
            _ => State::Stopped,
        }
    }

    /// A medio camino: no se le puede pedir nada.
    pub fn is_changing(self) -> bool {
        !matches!(self, State::Stopped | State::Running | State::Paused)
    }

    fn text(self) -> (&'static str, &'static str) {
        match self {
            State::Stopped => ("Detenido", "Stopped"),
            State::Starting => ("Iniciándose", "Starting"),
            State::Stopping => ("Deteniéndose", "Stopping"),
            State::Running => ("En ejecución", "Running"),
            State::Resuming => ("Reanudándose", "Resuming"),
            State::Pausing => ("Pausándose", "Pausing"),
            State::Paused => ("En pausa", "Paused"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    pub id: String,
    /// El nombre para leer.
    pub name: String,
    /// El proceso en el que corre; 0 si está parado.
    pub pid: u32,
    pub state: State,
    /// Con cuáles comparte proceso, si comparte.
    pub group: String,
    /// Atiende si se le pide que pare. Los que Windows necesita no lo hacen.
    pub stops: bool,
}

/// Lo que se le puede pedir a un servicio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Start,
    Stop,
    Restart,
}

impl Service {
    pub fn allows(&self, order: Order) -> bool {
        match order {
            Order::Start => self.state == State::Stopped,
            Order::Stop | Order::Restart => self.stops && matches!(self.state, State::Running | State::Paused),
        }
    }
}

/// El grupo de un servicio, que Windows pone en la orden con la que lo abre.
pub fn group_of(command: &str) -> String {
    let mut words = command.split_whitespace();
    let host = words.next().unwrap_or_default().trim_matches('"').to_ascii_lowercase();
    if !host.ends_with("svchost.exe") {
        return String::new();
    }
    words.skip_while(|w| !w.eq_ignore_ascii_case("-k")).nth(1).unwrap_or_default().into()
}

/// Con qué cuenta corre un servicio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Account {
    System,
    LocalService,
    NetworkService,
    Other(String),
}

/// La cuenta de un servicio, por cómo la escribe Windows en su configuración.
pub fn account(name: &str) -> Account {
    let own = name.rsplit('\\').next().unwrap_or(name);
    match own.replace(' ', "").to_ascii_lowercase().as_str() {
        "" | "localsystem" | "system" => Account::System,
        "localservice" => Account::LocalService,
        "networkservice" => Account::NetworkService,
        _ => Account::Other(own.into()),
    }
}

/// Si su nombre puede ir en una orden sin que signifique otra cosa.
pub fn is_plain(id: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || " _.$-()@#+{}".contains(c);
    !id.is_empty() && id.trim() == id && !id.starts_with('-') && id.chars().all(plain)
}

/// Cómo se llama en cualquier equipo. A los de cada usuario Windows les pone detrás el número de
/// su sesión: «CDPUserSvc_3f2a1».
pub fn common(id: &str) -> &str {
    let session = |s: &str| (4..=8).contains(&s.len()) && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    match id.rsplit_once('_') {
        Some((name, end)) if !name.is_empty() && session(end) => name,
        _ => id,
    }
}

/// Los servicios. Los parados se ven apagados.
pub fn list(all: &[Service], v: &View) -> List {
    let filter = fold(v.filter.trim());
    let found = |s: &Service| {
        [&s.id, &s.name, &s.group].iter().any(|t| fold(t).contains(&filter)) || s.pid > 0 && s.pid.to_string() == filter
    };
    let row = |s: &Service| Row {
        faint: s.state == State::Stopped,
        cells: vec![
            Cell::text(&s.id),
            Cell::figure(if s.pid > 0 { s.pid.to_string() } else { String::new() }, s.pid as u64),
            Cell::text(v.tr(s.state.text())),
            Cell::text(&s.group),
        ],
        ..Row::new(Key::Service(s.id.clone()), if s.name.is_empty() { &s.id } else { &s.name })
    };
    let rows = all.iter().filter(|s| found(s)).map(|s| (row(s), vec![])).collect();
    List { rows: ordered(rows, SHEET.columns, v), ..List::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: &str, name: &str, pid: u32) -> Service {
        let state = if pid == 0 { State::Stopped } else { State::Running };
        Service { id: id.into(), name: name.into(), pid, state, ..Service::default() }
    }

    #[test]
    fn cada_uno_con_lo_suyo() {
        let mut all = [service("Spooler", "Cola de impresión", 3100), service("wuauserv", "Windows Update", 0)];
        all[0].group = "impresoras".into();
        let see = |filter: &str| {
            let v = View { sort: Sort::Name, up: true, filter: filter.into(), spanish: true, ..View::default() };
            list(&all, &v)
        };
        let l = see("");
        assert_eq!((l.rows[0].name.as_str(), l.rows[1].name.as_str()), ("Cola de impresión", "Windows Update"));
        let read = |n: usize| l.rows[n].cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>();
        assert_eq!(read(0), ["Spooler", "3100", "En ejecución", "impresoras"]);
        // El número de uno parado no es un cero.
        assert_eq!(read(1), ["wuauserv", "", "Detenido", ""]);
        assert_eq!((l.rows[0].faint, l.rows[1].faint), (false, true));
        assert_eq!(l.rows[0].key, Key::Service("Spooler".into()));
        for q in ["impresion", "SPOOL", "3100", "impresoras"] {
            assert_eq!(see(q).rows.len(), 1, "{q}");
        }
        assert!(see("310").rows.is_empty() && see("0").rows.is_empty());
    }

    #[test]
    fn el_que_no_tiene_nombre_enseña_el_suyo_corto() {
        assert_eq!(list(&[service("raro", "", 0)], &View::default()).rows[0].name, "raro");
    }

    #[test]
    fn los_estados_de_windows() {
        let texts: Vec<_> = (0..9).map(|n| State::of(n).text().0).collect();
        let all = ["Detenido", "Iniciándose", "Deteniéndose", "En ejecución", "Reanudándose", "Pausándose", "En pausa"];
        assert_eq!(texts[1..8], all);
        // Uno que no se conoce no se da por encendido.
        assert_eq!((texts[0], texts[8]), ("Detenido", "Detenido"));
        assert!([2, 3, 5, 6].iter().all(|n| State::of(*n).is_changing()));
        assert!([1, 4, 7].iter().all(|n| !State::of(*n).is_changing()));
    }

    #[test]
    fn el_grupo_sale_de_su_orden() {
        assert_eq!(group_of(r"C:\Windows\system32\svchost.exe -k netsvcs -p"), "netsvcs");
        assert_eq!(group_of(r"%SystemRoot%\System32\SvcHost.exe -p -k LocalService"), "LocalService");
        // El «-k» de otro programa es cosa suya.
        assert_eq!(group_of(r#""C:\tools\Apache24\bin\httpd.exe" -k runservice"#), "");
        assert_eq!(group_of(r"C:\Windows\system32\svchost.exe -k"), "");
        assert_eq!(group_of(""), "");
    }

    #[test]
    fn la_cuenta_de_cada_servicio() {
        for system in ["", "LocalSystem", r".\LocalSystem", r"NT AUTHORITY\SYSTEM"] {
            assert_eq!(account(system), Account::System, "{system}");
        }
        assert_eq!(account(r"NT AUTHORITY\LocalService"), Account::LocalService);
        assert_eq!(account(r"nt authority\networkservice"), Account::NetworkService);
        assert_eq!(account(r"NT Authority\Network Service"), Account::NetworkService);
        assert_eq!(account(r".\Ana"), Account::Other("Ana".into()));
        assert_eq!(account(r"NT SERVICE\MSSQLSERVER"), Account::Other("MSSQLSERVER".into()));
        assert_eq!(account("ana@casa.local"), Account::Other("ana@casa.local".into()));
    }

    #[test]
    fn solo_se_le_pide_lo_que_puede_hacer() {
        let can = |state, stops| {
            let s = Service { state, stops, ..Service::default() };
            [Order::Start, Order::Stop, Order::Restart].map(|o| s.allows(o))
        };
        assert_eq!(can(State::Stopped, false), [true, false, false]);
        assert_eq!(can(State::Running, true), [false, true, true]);
        assert_eq!(can(State::Paused, true), [false, true, true]);
        assert_eq!(can(State::Running, false), [false; 3]);
        // A medio camino, nada.
        assert_eq!(can(State::Starting, true), [false; 3]);
        assert_eq!(can(State::Stopping, true), [false; 3]);
    }

    #[test]
    fn solo_van_en_una_orden_los_nombres_corrientes() {
        for ok in ["wuauserv", "Steam Client Service", "MSSQL$UNO", "CDPUserSvc_1a2b", "Intel(R) TCP", "a.b-c"] {
            assert!(is_plain(ok), "{ok}");
        }
        for bad in ["", "a\"b", "a&b", "%PATH%", "/x", "-x", " x", "x ", "a|b", "a^b", "a\nb", "a>b", "a\\b"] {
            assert!(!is_plain(bad), "{bad}");
        }
    }

    #[test]
    fn el_nombre_que_tiene_en_todos_los_equipos() {
        assert_eq!(common("CDPUserSvc_3f2a1"), "CDPUserSvc");
        for id in ["Spooler", "Intel(R)_Servicio", "nada_", "_3f2a1", "NVDisplay.ContainerLocalSystem"] {
            assert_eq!(common(id), id);
        }
    }
}
