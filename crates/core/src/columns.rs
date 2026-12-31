//! Qué columnas se ven en «Procesos» y en «Usuarios» del Administrador de tareas, que comparten las suyas. Se eligen
//! con clic derecho en los títulos.

use crate::table::{Column, Sheet, Sort};
use crate::tasks::HINT;
use crate::tasks_view::window_for;

const fn figure(sort: Sort, title: (&'static str, &'static str), wide: f32) -> Column {
    Column { sort, title, wide, from: 0.0, figure: true }
}

const fn words(sort: Sort, title: (&'static str, &'static str), wide: f32) -> Column {
    Column { sort, title, wide, from: 0.0, figure: false }
}

/// Todas, en el orden en que se ven, que es el de Windows.
pub const ALL: [Column; 11] = [
    words(Sort::State, ("Estado", "Status"), 96.0),
    words(Sort::Maker, ("Editor", "Publisher"), 150.0),
    figure(Sort::Pid, ("PID", "PID"), 64.0),
    words(Sort::File, ("Nombre del proceso", "Process name"), 150.0),
    words(Sort::Line, ("Línea de comandos", "Command line"), 240.0),
    figure(Sort::Cpu, ("CPU", "CPU"), 74.0),
    figure(Sort::Memory, ("Memoria", "Memory"), 100.0),
    figure(Sort::Disk, ("Disco", "Disk"), 100.0),
    figure(Sort::Network, ("Red", "Network"), 100.0),
    figure(Sort::Gpu, ("GPU", "GPU"), 74.0),
    words(Sort::Engine, ("Motor de GPU", "GPU engine"), 130.0),
];

/// De la que más falta hace a la que menos: si no caben, se van por el final.
const WORTH: [Sort; 11] = [
    Sort::Cpu,
    Sort::Memory,
    Sort::Disk,
    Sort::Network,
    Sort::Gpu,
    Sort::State,
    Sort::Pid,
    Sort::Engine,
    Sort::File,
    Sort::Maker,
    Sort::Line,
];

/// Las que se ven si no se toca nada.
const USUAL: [Sort; 3] = [Sort::Cpu, Sort::Memory, Sort::Disk];

/// Lo que se queda el nombre como poco: con una o dos columnas, y con más.
const NAME: (f32, f32) = (174.0, 214.0);

/// Las elegidas, en el orden en que se ven y sabiendo qué ventana hace falta para cada una.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns(Vec<Column>);

impl Default for Columns {
    fn default() -> Columns {
        Columns::of(|s| USUAL.contains(&s))
    }
}

impl Columns {
    fn of(has: impl Fn(Sort) -> bool) -> Columns {
        let mut all: Vec<Column> = ALL.into_iter().filter(|c| has(c.sort)).collect();
        let (mut long, mut many) = (0.0, 0);
        for sort in WORTH {
            if let Some(c) = all.iter_mut().find(|c| c.sort == sort) {
                long += c.wide;
                many += 1;
                c.from = window_for(long + if many < 3 { NAME.0 } else { NAME.1 });
            }
        }
        Columns(all)
    }

    /// Las que se recordaban, por su nombre.
    pub fn named<'a>(names: impl Iterator<Item = &'a str>) -> Columns {
        let all: Vec<Sort> = names.filter_map(Sort::named).collect();
        Columns::of(|s| all.contains(&s))
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.0.iter().map(|c| c.sort.name())
    }

    pub fn has(&self, sort: Sort) -> bool {
        self.0.iter().any(|c| c.sort == sort)
    }

    /// Pone una, o la quita si estaba.
    pub fn turn(&mut self, sort: Sort) {
        *self = Columns::of(|s| self.has(s) != (s == sort));
    }

    pub fn is_usual(&self) -> bool {
        *self == Columns::default()
    }

    /// Lo ancha que tiene que ser la ventana para que se vea una de las elegidas.
    pub fn needs(&self, sort: Sort) -> Option<f32> {
        self.0.iter().find(|c| c.sort == sort).map(|c| c.from)
    }

    pub fn all(&self) -> &[Column] {
        &self.0
    }

    /// La página que las lleva, con lo que se lee encima del nombre.
    pub fn sheet(&self, name: (&'static str, &'static str)) -> Sheet<'_> {
        Sheet { name, columns: &self.0, hint: HINT }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tasks_view::tests::room_for;

    /// Con todas.
    pub fn every() -> Columns {
        Columns::of(|_| true)
    }

    fn shown(c: &Columns, wide: f32) -> Vec<Sort> {
        c.sheet(("", "")).shown(wide).iter().map(|(_, c)| c.sort).collect()
    }

    #[test]
    fn de_serie_se_ven_las_de_siempre_con_los_anchos_de_siempre() {
        let c = Columns::default();
        assert!(c.is_usual());
        let at = |wide| shown(&c, wide);
        for wide in [360.0, 419.0] {
            assert_eq!(at(wide), [Sort::Cpu], "{wide}");
        }
        for wide in [420.0, 559.0] {
            assert_eq!(at(wide), [Sort::Cpu, Sort::Memory], "{wide}");
        }
        for wide in [560.0, 719.0, 720.0, 980.0, 1920.0] {
            assert_eq!(at(wide), USUAL, "{wide}");
        }
    }

    #[test]
    fn se_ponen_y_se_quitan() {
        let mut c = Columns::default();
        c.turn(Sort::Gpu);
        c.turn(Sort::State);
        assert!(c.has(Sort::Gpu) && c.has(Sort::State) && !c.has(Sort::Network) && !c.is_usual());
        // Cada una en su sitio, sin importar cuándo se puso.
        assert_eq!(shown(&c, 1920.0), [Sort::State, Sort::Cpu, Sort::Memory, Sort::Disk, Sort::Gpu]);
        c.turn(Sort::Gpu);
        c.turn(Sort::State);
        assert_eq!(c, Columns::default());
        // Se pueden quitar todas: queda el nombre.
        USUAL.iter().for_each(|s| c.turn(*s));
        assert!(shown(&c, 1920.0).is_empty() && !c.is_usual());
    }

    #[test]
    fn se_recuerdan() {
        for c in [Columns::default(), every(), Columns::of(|_| false), Columns::of(|s| s == Sort::Line)] {
            let names: Vec<&str> = c.names().collect();
            assert_eq!(Columns::named(names.iter().copied()), c);
        }
        // Una de otra versión, una repetida, una que no es de aquí y en otro orden.
        let c = Columns::named(["gpu", "nada", "cpu", "gpu", "user", "name"].into_iter());
        assert_eq!(c.names().collect::<Vec<_>>(), ["cpu", "gpu"]);
    }

    /// Con cualquier elección y cualquier ancho.
    #[test]
    fn si_no_caben_se_van_las_que_menos_falta_hacen() {
        for on in 0..1u32 << ALL.len() {
            let c = Columns::of(|s| ALL.iter().position(|c| c.sort == s).is_some_and(|i| on & 1 << i != 0));
            let mine: Vec<Sort> = WORTH.into_iter().filter(|s| c.has(*s)).collect();
            let mut last = 0;
            for wide in (360..1900).step_by(20).map(|w| w as f32) {
                let seen = c.sheet(("", "")).shown(wide);
                let columns: f32 = seen.iter().map(|(_, c)| c.wide).sum();
                let name = room_for(wide) - columns;
                assert!(name >= if seen.len() < 3 { 174.0 } else { 214.0 }, "{mine:?} a {wide}: {name}");
                assert!(mine[..seen.len()].iter().all(|s| seen.iter().any(|(_, c)| c.sort == *s)), "{mine:?} a {wide}");
                // Al ensanchar la ventana no se va ninguna.
                assert!(seen.len() >= last, "{mine:?} a {wide}");
                last = seen.len();
            }
            assert_eq!(last, mine.len(), "{mine:?}");
        }
    }

    #[test]
    fn se_sabe_que_ventana_hace_falta() {
        let mut c = Columns::default();
        assert_eq!((c.needs(Sort::Disk), c.needs(Sort::Gpu)), (Some(560.0), None));
        c.turn(Sort::Line);
        let wide = c.needs(Sort::Line).unwrap();
        assert!(!shown(&c, wide - 1.0).contains(&Sort::Line) && shown(&c, wide).contains(&Sort::Line), "{wide}");
    }
}
