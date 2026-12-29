//! Uso de procesador a partir de los contadores acumulados del sistema.

use std::ops::RangeInclusive;

/// Por debajo de este tiempo, la diferencia entre dos lecturas es casi todo azar:
/// el sistema solo actualiza sus contadores unas 64 veces por segundo.
const SHORTEST_MS: u64 = 400;

/// Lo que tarda el equipo en calmarse después de abrir algo. Lo que se mida antes es la propia apertura.
pub const SETTLES_MS: u64 = 500;

/// Lo que llevan contado los contadores: cuándo se leyeron, el tiempo sin hacer nada y el total.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub ms: u64,
    pub idle: u64,
    pub total: u64,
}

impl Counts {
    /// Lo que se ha usado el procesador desde otra lectura, en tanto por ciento.
    fn since(self, then: Counts) -> Option<f32> {
        let spent = self.total.saturating_sub(then.total);
        let busy = || 100.0 - self.idle.saturating_sub(then.idle) as f32 * 100.0 / spent as f32;
        (spent > 0).then(|| busy().clamp(0.0, 100.0))
    }
}

/// Las últimas lecturas de algo que va sumando, para comparar con ellas la de ahora.
#[derive(Clone, Debug)]
pub struct Past<T> {
    /// Lo leído antes de este momento no vale.
    from: u64,
    /// De hace cuánto puede ser: una más nueva solo diría lo de este instante, y una más vieja, nada de ahora.
    age: RangeInclusive<u64>,
    kept: [Option<(u64, T)>; 2],
}

impl<T> Past<T> {
    pub fn new(from: u64, age: RangeInclusive<u64>) -> Past<T> {
        Past { from, age, kept: [None, None] }
    }

    pub fn note(&mut self, now: u64, read: T) {
        let [_, last] = &mut self.kept;
        // La que llega enseguida se deja pasar: para la siguiente aún valdrá alguna de las que hay.
        if last.as_ref().is_none_or(|(t, _)| *t < self.from || now.saturating_sub(*t) >= *self.age.start()) {
            self.kept = [last.take(), Some((now, read))];
        }
    }

    /// Con cuál se compara lo de ahora.
    pub fn base(&self, now: u64) -> Option<&T> {
        let good = |t: u64| t >= self.from && self.age.contains(&now.saturating_sub(t));
        self.kept.iter().rev().flatten().find(|(t, _)| good(*t)).map(|(_, read)| read)
    }
}

/// Convierte lecturas sucesivas en un porcentaje. Preguntar más a menudo de lo
/// que se puede medir devuelve el último valor en vez de uno al azar.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    /// Lo de antes de este momento no se cuenta.
    from: u64,
    /// La última lectura válida.
    last: Option<Counts>,
    shown: Option<f32>,
}

impl Meter {
    /// El de algo que se abre ahora. Desde el principio dice cuánto se usaba el procesador, si se sabe, y no lo
    /// que cuesta abrirlo.
    pub fn opening(past: &Past<Counts>, now: Counts) -> Meter {
        Meter { from: now.ms + SETTLES_MS, last: None, shown: past.base(now.ms).and_then(|c| now.since(*c)) }
    }

    /// `None` mientras no haya dos lecturas con las que comparar.
    pub fn read(&mut self, now: Counts) -> Option<f32> {
        match self.last {
            _ if now.ms < self.from => {}
            None => self.last = Some(now),
            Some(then) if now.ms.saturating_sub(then.ms) < SHORTEST_MS => {}
            Some(then) => {
                if let Some(v) = now.since(then) {
                    (self.shown, self.last) = (Some(v), Some(now));
                }
            }
        }
        self.shown
    }

    /// Lo que falta para que otra lectura diga algo nuevo.
    pub fn wait(&self, now_ms: u64) -> u64 {
        match (self.last, self.shown) {
            (None, _) => self.from.saturating_sub(now_ms),
            // La primera cifra, cuanto antes.
            (_, None) => 500,
            _ => 1000,
        }
    }

    /// La última medida, si ya hubo alguna.
    pub fn shown(&self) -> Option<f32> {
        self.shown
    }

    /// Tras una pausa larga lo acumulado no representa el presente.
    pub fn forget(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un equipo de mentira.
    struct Machine(Counts);

    impl Machine {
        /// Un rato con el procesador a un tanto por ciento.
        fn run(&mut self, ms: u64, busy: u64) -> Counts {
            let was = self.0;
            self.0 = Counts { ms: was.ms + ms, idle: was.idle + ms * (100 - busy), total: was.total + ms * 100 };
            self.0
        }
    }

    /// Todo lo que se lee después de abrir algo, y cuándo. Abrirlo ocupa medio segundo el procesador.
    fn opening(m: &mut Machine, past: &Past<Counts>) -> Vec<(u64, Option<f32>)> {
        let start = m.0.ms;
        let mut meter = Meter::opening(past, m.0);
        let mut out = vec![(0, meter.read(m.0))];
        while m.0.ms < start + 4000 {
            for _ in 0..meter.wait(m.0.ms).max(10) {
                m.run(1, if m.0.ms < start + 500 { 90 } else { 10 });
            }
            let v = meter.read(m.0);
            if out.last().is_some_and(|(_, last)| *last != v) || out.len() == 1 {
                out.push((m.0.ms - start, v));
            }
        }
        out
    }

    #[test]
    fn abrir_algo_no_se_cuenta_a_si_mismo() {
        let (mut m, mut past) = (Machine(Counts::default()), Past::new(0, 1000..=120_000));
        let now = m.run(5000, 0);
        past.note(now.ms, now);
        m.run(8000, 25);
        // Desde el primer momento se sabe cuánto se usaba, y lo siguiente ya es de cuando se ha calmado.
        let seen = opening(&mut m, &past);
        assert_eq!(seen[0], (0, Some(25.0)));
        assert!(seen[1..].iter().all(|(_, v)| *v == Some(25.0) || *v == Some(10.0)), "{seen:?}");
        assert!(seen.iter().any(|(t, v)| *t <= 1600 && *v == Some(10.0)), "{seen:?}");
        // Sin nada apuntado no se dice ninguna cifra hasta poder decir una buena.
        let seen = opening(&mut m, &Past::new(0, 1000..=120_000));
        assert_eq!(seen[0], (0, None));
        let first = seen.iter().find(|(_, v)| v.is_some());
        assert!(first.is_some_and(|(t, v)| *t <= 1100 && *v == Some(10.0)), "{seen:?}");
        // Tampoco si se pregunta antes de tiempo, como al mover el volumen nada más abrirlo.
        let mut meter = Meter::opening(&Past::new(0, 1000..=120_000), m.0);
        for i in 0..10 {
            assert_eq!(meter.read(m.run(50, 90)), None, "la {i}");
        }
        assert_eq!(meter.read(m.run(400, 10)), Some(10.0));
    }

    #[test]
    fn con_que_se_compara_lo_de_ahora() {
        // No vale lo leído antes del 500, ni lo de hace menos de 400 o más de 5000.
        let mut past = Past::new(500, 400..=5000);
        past.note(200, 'a');
        assert_eq!(past.base(900), None, "de cuando aún no contaba");
        past.note(500, 'b');
        assert_eq!(past.base(899), None, "de hace un instante");
        assert_eq!(past.base(900), Some(&'b'));
        // Las que llegan enseguida se dejan pasar: si no, tras unas cuantas seguidas no quedaría ninguna que valiera.
        past.note(899, 'c');
        past.note(900, 'd');
        for (i, x) in "efg".chars().enumerate() {
            let now = 1000 + 100 * i as u64;
            assert_eq!(past.base(now), Some(&'b'), "a los {now}");
            past.note(now, x);
        }
        assert_eq!(past.base(1300), Some(&'d'));
        assert_eq!(past.base(5900), Some(&'d'));
        assert_eq!(past.base(5901), None, "de hace demasiado");
    }

    #[test]
    fn preguntar_muy_seguido_no_cambia_el_valor() {
        let mut m = Meter::default();
        let mut read = |ms, idle| m.read(Counts { ms, idle, total: ms });
        assert_eq!(read(0, 0), None);
        assert_eq!(read(1000, 750), Some(25.0));
        // Mover el volumen pregunta decenas de veces por segundo, justo cuando el
        // sistema tiene picos de trabajo de un instante.
        for i in 1..=300 {
            let idle = 750 + if i % 2 == 0 { i } else { 0 };
            assert_eq!(read(1000 + i, idle), Some(25.0), "a los {i} ms");
        }
        // La siguiente medida cubre todo el tiempo pasado, no el último instante.
        assert_eq!(read(2000, 1250), Some(50.0));
    }

    #[test]
    fn aguanta_contadores_raros() {
        let mut m = Meter::default();
        let mut read = |ms, idle, total| m.read(Counts { ms, idle, total });
        read(0, 100, 100);
        assert_eq!(read(1000, 100, 100), None, "sin avance no hay medida");
        assert_eq!(read(2000, 50, 50), None, "ni si retroceden");
        assert_eq!(read(3000, 900, 200), Some(0.0));
        m.forget();
        assert_eq!(m.read(Counts { ms: 9000, idle: 0, total: 0 }), Some(0.0), "se conserva el último mientras tanto");
    }
}
