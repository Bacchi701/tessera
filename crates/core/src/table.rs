//! Una lista con columnas, como las del Administrador de tareas: se ordena por cualquiera de
//! ellas, se filtra, y se elige una fila.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::search::fold;
use crate::tasks::{Id, Load};

/// Qué representa una fila.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Un programa con ventana, por su ruta en minúsculas o, si no se sabe, por su archivo.
    App(String),
    /// Uno sin ella.
    Back(String),
    One(Id),
    /// Una sesión, por su número.
    Session(u32),
    /// Un programa de una sesión.
    Within(u32, String),
    Service(String),
    /// Un programa del historial.
    Used(String),
}

/// Por qué se ordena. Cada página usa las suyas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    Name,
    #[default]
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
    /// El motor de la tarjeta gráfica que más se usa.
    Engine,
    Notices,
    Pid,
    State,
    User,
    Bits,
    About,
    /// Quién hace el programa.
    Maker,
    /// Su archivo.
    File,
    /// Con qué orden se abrió.
    Line,
    Service,
    Group,
}

impl Sort {
    const NAMES: [(Sort, &str); 18] = [
        (Sort::Name, "name"),
        (Sort::Cpu, "cpu"),
        (Sort::Memory, "memory"),
        (Sort::Disk, "disk"),
        (Sort::Network, "network"),
        (Sort::Gpu, "gpu"),
        (Sort::Engine, "engine"),
        (Sort::Notices, "notices"),
        (Sort::Pid, "pid"),
        (Sort::State, "state"),
        (Sort::User, "user"),
        (Sort::Bits, "bits"),
        (Sort::About, "about"),
        (Sort::Maker, "maker"),
        (Sort::File, "file"),
        (Sort::Line, "line"),
        (Sort::Service, "service"),
        (Sort::Group, "group"),
    ];

    /// Con qué nombre se recuerda.
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(s, _)| *s == self).map_or("", |(_, n)| n)
    }

    pub fn named(name: &str) -> Option<Sort> {
        Self::NAMES.iter().find(|(_, n)| *n == name).map(|(s, _)| *s)
    }

    /// Hacia dónde se ordena la primera vez: el texto, de la A a la Z; lo que se gasta, de más a
    /// menos.
    pub fn starts_up(self) -> bool {
        !matches!(self, Sort::Cpu | Sort::Memory | Sort::Disk | Sort::Network | Sort::Gpu | Sort::Notices)
    }
}

/// Una columna. La del nombre no está aquí: va delante y se queda con lo que sobra.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub sort: Sort,
    /// En español y en inglés.
    pub title: (&'static str, &'static str),
    pub wide: f32,
    /// Lo ancha que tiene que ser la ventana para que salga.
    pub from: f32,
    /// Las cifras van a la derecha.
    pub figure: bool,
}

/// Las columnas de una página.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet<'a> {
    /// Qué se lee encima del nombre.
    pub name: (&'static str, &'static str),
    pub columns: &'a [Column],
    /// Qué se lee en el filtro cuando está vacío.
    pub hint: (&'static str, &'static str),
}

impl Sheet<'_> {
    /// Las que caben en una ventana de ese ancho, y qué celda es la de cada una.
    pub fn shown(&self, width: f32) -> Vec<(usize, Column)> {
        self.columns.iter().copied().enumerate().filter(|(_, c)| width >= c.from).collect()
    }
}

/// Lo que se lee en una columna de una fila.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    /// Por lo que se ordena; si no hay nada, por lo que se lee.
    pub rank: Option<u64>,
    /// Cuánto llama la atención, de 0 a 1.
    pub heat: f32,
}

impl Cell {
    pub fn text(text: impl Into<String>) -> Cell {
        Cell { text: text.into(), ..Cell::default() }
    }
    pub fn figure(text: impl Into<String>, rank: u64) -> Cell {
        Cell { text: text.into(), rank: Some(rank), heat: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Key,
    pub name: String,
    /// Su archivo, para el icono y para abrir su carpeta. Vacío si no se sabe.
    pub path: String,
    /// 0, lo principal; 1, lo que lleva dentro.
    pub depth: u8,
    /// Los procesos que cuenta.
    pub ids: Vec<Id>,
    pub load: Load,
    pub hung: bool,
    /// Está, pero parado.
    pub faint: bool,
    pub open: bool,
    /// Una por columna de su página.
    pub cells: Vec<Cell>,
}

impl Row {
    pub fn new(key: Key, name: impl Into<String>) -> Row {
        Row {
            key,
            name: name.into(),
            path: String::new(),
            depth: 0,
            ids: vec![],
            load: Load::default(),
            hung: false,
            faint: false,
            open: false,
            cells: vec![],
        }
    }
}

/// Cómo se está mirando una lista.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub sort: Sort,
    /// De menos a más.
    pub up: bool,
    pub filter: String,
    /// Las filas desplegadas.
    pub open: HashSet<Key>,
    /// Orden que no debe cambiar mientras se usa la lista.
    pub held: Option<Vec<Key>>,
    pub spanish: bool,
}

impl View {
    pub fn tr<T>(&self, both: (T, T)) -> T {
        if self.spanish { both.0 } else { both.1 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub rows: Vec<Row>,
    /// Qué se lee delante de algunas filas, y de cuáles.
    pub titles: Vec<(usize, String)>,
    /// Lo que suma cada columna, con lo que el filtro deja fuera. Vacío, si no se suma.
    pub totals: Vec<String>,
}

impl List {
    pub fn place(&self, key: &Key) -> Option<usize> {
        self.rows.iter().position(|r| r.key == *key)
    }
}

/// Pone en orden unas filas, cada una con las que lleva dentro, y las deja seguidas.
pub fn ordered(mut groups: Vec<(Row, Vec<Row>)>, columns: &[Column], v: &View) -> Vec<Row> {
    let at = columns.iter().position(|c| c.sort == v.sort);
    let held: Option<HashMap<&Key, usize>> =
        v.held.as_ref().map(|h| h.iter().enumerate().map(|(i, k)| (k, i)).collect());
    let place = |r: &Row| {
        let held = held.as_ref().map_or(0, |h| h.get(&r.key).copied().unwrap_or(usize::MAX));
        let name = fold(&r.name);
        let main = match at.and_then(|i| r.cells.get(i)) {
            Some(Cell { rank: Some(n), .. }) => (*n, String::new()),
            Some(c) => (0, fold(&c.text)),
            None if v.sort == Sort::Name => (0, name.clone()),
            None => (0, String::new()),
        };
        let main = if v.up { Ok(main) } else { Err(Reverse(main)) };
        (held, main, name, r.ids.clone())
    };
    groups.sort_by_cached_key(|(r, _)| place(r));
    for (_, parts) in &mut groups {
        parts.sort_by_cached_key(place);
    }
    groups.into_iter().flat_map(|(r, parts)| std::iter::once(r).chain(parts)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::columns::tests::every;
    use crate::tasks_view::Tab;

    const fn column(sort: Sort, from: f32) -> Column {
        Column { sort, title: ("a", "b"), wide: 60.0, from, figure: true }
    }

    const SHEET: Sheet = Sheet {
        name: ("Nombre", "Name"),
        columns: &[column(Sort::Pid, 400.0), column(Sort::State, 0.0), column(Sort::Memory, 700.0)],
        hint: ("", ""),
    };

    fn row(name: &str, pid: u64, state: &str) -> Row {
        let cells = vec![Cell::figure(pid.to_string(), pid), Cell::text(state), Cell::default()];
        Row { cells, ..Row::new(Key::Service(name.into()), name) }
    }

    fn names(rows: &[Row]) -> String {
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(" ")
    }

    fn sorted(sort: Sort, up: bool) -> String {
        let all = [row("beta", 9, "Zeta"), row("Alfa", 100, "ámbar"), row("gama", 9, "Barco")];
        let v = View { sort, up, ..View::default() };
        names(&ordered(all.into_iter().map(|r| (r, vec![])).collect(), SHEET.columns, &v))
    }

    #[test]
    fn las_cifras_se_ordenan_como_cifras_y_lo_igual_por_nombre() {
        assert_eq!(sorted(Sort::Pid, true), "beta gama Alfa");
        assert_eq!(sorted(Sort::Pid, false), "Alfa beta gama");
    }

    #[test]
    fn el_texto_se_ordena_sin_mirar_tildes_ni_mayusculas() {
        assert_eq!(sorted(Sort::State, true), "Alfa gama beta");
        assert_eq!(sorted(Sort::State, false), "beta gama Alfa");
        assert_eq!(sorted(Sort::Name, true), "Alfa beta gama");
        assert_eq!(sorted(Sort::Name, false), "gama beta Alfa");
        // Una columna que esta página no tiene.
        assert_eq!(sorted(Sort::Group, true), "Alfa beta gama");
    }

    #[test]
    fn lo_de_dentro_va_detras_de_lo_suyo() {
        let groups = vec![
            (row("uno", 1, ""), vec![row("u1", 5, ""), row("u2", 7, "")]),
            (row("dos", 2, ""), vec![row("d1", 3, "")]),
        ];
        let v = View { sort: Sort::Pid, ..View::default() };
        assert_eq!(names(&ordered(groups, SHEET.columns, &v)), "dos d1 uno u2 u1");
    }

    #[test]
    fn con_el_orden_retenido_nada_salta() {
        let all = ["a", "b", "c", "d"].map(|n| (row(n, 0, ""), vec![]));
        let held = Some(["d", "b", "z"].map(|n| Key::Service(n.into())).into());
        // Lo nuevo, detrás.
        assert_eq!(names(&ordered(all.into(), SHEET.columns, &View { held, ..View::default() })), "d b a c");
    }

    #[test]
    fn se_recuerda_por_que_se_ordena() {
        let every = every();
        for tab in Tab::ALL {
            for c in tab.sheet(&every).map_or(&[][..], |s| s.columns) {
                assert!(!c.sort.name().is_empty() && Sort::named(c.sort.name()) == Some(c.sort), "{c:?}");
                // Las cifras de lo que gasta, de más a menos. El número de proceso no es un gasto.
                assert_eq!(c.sort.starts_up(), !c.figure || c.sort == Sort::Pid, "{c:?}");
            }
        }
        assert!(Sort::named("name") == Some(Sort::Name) && Sort::Name.starts_up());
        assert_eq!(Sort::named("nada"), None);
    }

    #[test]
    fn salen_las_columnas_que_caben() {
        let at = |w: f32| SHEET.shown(w).iter().map(|(i, _)| *i).collect::<Vec<_>>();
        assert_eq!((at(360.0), at(400.0), at(2000.0)), (vec![1], vec![0, 1], vec![0, 1, 2]));
    }
}
