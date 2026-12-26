//! Uso de procesador a partir de los contadores acumulados del sistema.

/// Por debajo de este tiempo, la diferencia entre dos lecturas es casi todo azar:
/// el sistema solo actualiza sus contadores unas 64 veces por segundo.
const SHORTEST_MS: u64 = 400;

/// Convierte lecturas sucesivas en un porcentaje. Preguntar más a menudo de lo
/// que se puede medir devuelve el último valor en vez de uno al azar.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    /// Momento, tiempo inactivo y tiempo total de la última lectura válida.
    last: Option<(u64, u64, u64)>,
    shown: Option<f32>,
}

impl Meter {
    /// `None` mientras no haya dos lecturas con las que comparar.
    pub fn read(&mut self, now_ms: u64, idle: u64, total: u64) -> Option<f32> {
        let Some((then, i0, t0)) = self.last else {
            self.last = Some((now_ms, idle, total));
            return self.shown;
        };
        let spent = total.saturating_sub(t0);
        if now_ms.saturating_sub(then) >= SHORTEST_MS && spent > 0 {
            let busy = 100.0 - idle.saturating_sub(i0) as f32 * 100.0 / spent as f32;
            self.shown = Some(busy.clamp(0.0, 100.0));
            self.last = Some((now_ms, idle, total));
        }
        self.shown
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

    #[test]
    fn preguntar_muy_seguido_no_cambia_el_valor() {
        let mut m = Meter::default();
        assert_eq!(m.read(0, 0, 0), None);
        assert_eq!(m.read(1000, 750, 1000), Some(25.0));
        // Mover el volumen pregunta decenas de veces por segundo, justo cuando el
        // sistema tiene picos de trabajo de un instante.
        for i in 1..=300 {
            let idle = 750 + if i % 2 == 0 { i } else { 0 };
            assert_eq!(m.read(1000 + i, idle, 1000 + i), Some(25.0), "a los {i} ms");
        }
        // La siguiente medida cubre todo el tiempo pasado, no el último instante.
        assert_eq!(m.read(2000, 1250, 2000), Some(50.0));
    }

    #[test]
    fn aguanta_contadores_raros() {
        let mut m = Meter::default();
        m.read(0, 100, 100);
        assert_eq!(m.read(1000, 100, 100), None, "sin avance no hay medida");
        assert_eq!(m.read(2000, 50, 50), None, "ni si retroceden");
        assert_eq!(m.read(3000, 900, 200), Some(0.0));
        m.forget();
        assert_eq!(m.read(9000, 0, 0), Some(0.0), "se conserva el último mientras tanto");
    }
}
