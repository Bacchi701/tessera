//! El punto del reloj: si hay avisos que aún no se han visto.
//!
//! De que llega uno se entera Tessera sin gastar nada, pero no de que se pulsa o se quita en el cartel con
//! el que sale en la pantalla. Por eso se espera a que el cartel se vaya, y entonces se mira una vez si
//! queda alguno de los nuevos. Con el punto puesto solo se vuelve a mirar al cambiar de ventana, porque
//! muchos programas quitan los suyos cuando se leen en ellos.

/// Lo que se da a quien lo vio en el cartel, o a su programa, para acabar de quitarlo, en segundos.
const AFTER: f64 = 3.0;
/// Lo que se espera como mucho si no dejan de llegar, y lo que pasa entre mirar una vez y otra.
const MOST: f64 = 30.0;

#[derive(Default)]
pub struct News {
    on: bool,
    /// Cuándo se vieron los últimos, como lo cuenta Windows. Los de después son nuevos.
    seen: i64,
    /// Cuándo llegó el primero de los que faltan por mirar, y cuándo se mira.
    wait: Option<(f64, f64)>,
    /// Cuándo se miró la última vez.
    last: Option<f64>,
    /// Ha llegado otro después.
    late: bool,
}

impl News {
    /// Hay que poner el punto.
    pub fn on(&self) -> bool {
        self.on
    }

    /// Se están viendo, o se acaban de ver: a esta hora, contada como lo hace Windows.
    pub fn see(&mut self, at: i64) {
        (self.on, self.seen, self.wait) = (false, at, None);
    }

    /// Ha llegado uno, y el cartel dura esos segundos.
    pub fn came(&mut self, now: f64, shown: f64) {
        self.late = true;
        if self.on {
            return;
        }
        let first = self.wait.map_or(now, |w| w.0);
        let soon = (now + shown + AFTER).min(first + MOST);
        let at = self.last.map_or(soon, |last| soon.max(last + MOST));
        self.wait = Some((first, at));
    }

    /// Lo que falta para mirar, si hay que mirar.
    pub fn left(&self, now: f64) -> Option<f64> {
        self.wait.map(|w| (w.1 - now).max(0.0))
    }

    /// Toca mirar si queda alguno, si es que hace falta: desde cuándo son nuevos.
    pub fn look(&mut self, now: f64) -> Option<i64> {
        self.wait.take()?;
        (self.last, self.late) = (Some(now), false);
        Some(self.seen)
    }

    /// Se usa otra ventana.
    pub fn used(&mut self, now: f64) {
        if self.on {
            let rest = self.last.map_or(now, |last| last + MOST);
            self.wait = Some((now, rest.max(now + AFTER)));
        }
    }

    /// Lo que se ha encontrado al mirar.
    pub fn told(&mut self, any: bool) {
        if any && !self.on {
            (self.on, self.wait) = (true, None);
        } else if !any && !self.late {
            self.on = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Llega uno: lo que falta para mirar.
    fn came(n: &mut News, now: f64, shown: f64) -> Option<f64> {
        n.came(now, shown);
        n.left(now)
    }

    #[test]
    fn se_mira_una_vez_cuando_se_va_el_cartel() {
        let mut n = News::default();
        n.see(700);
        assert_eq!((n.on(), n.look(0.0)), (false, None));
        assert_eq!((n.left(9.0), came(&mut n, 10.0, 5.0)), (None, Some(8.0)));
        assert_eq!((n.left(12.0), n.left(40.0)), (Some(6.0), Some(0.0)));
        assert_eq!((n.look(18.0), n.left(18.0)), (Some(700), None));
        assert_eq!(n.look(18.0), None, "ya se está mirando");
        n.told(true);
        assert!(n.on());
        // Con el punto puesto no hay nada que mirar.
        assert_eq!((came(&mut n, 100.0, 5.0), n.look(108.0)), (None, None));
        // Al verlos se quita, y los nuevos son los de después.
        n.see(900);
        assert!(!n.on());
        assert_eq!((n.look(150.0), came(&mut n, 200.0, 5.0), n.look(208.0)), (None, Some(8.0), Some(900)));
    }

    /// Se usa otra ventana: lo que falta para mirar.
    fn used(n: &mut News, now: f64) -> Option<f64> {
        n.used(now);
        n.left(now)
    }

    #[test]
    fn si_su_programa_los_quita_se_va_el_punto() {
        let mut n = News::default();
        assert_eq!(used(&mut n, 1.0), None, "sin punto no hay nada que quitar");
        n.see(5);
        n.came(0.0, 5.0);
        n.look(8.0);
        n.told(true);
        // No se mira una vez detrás de otra, y siempre se da un momento para quitarlos.
        assert_eq!((used(&mut n, 10.0), used(&mut n, 30.0), used(&mut n, 37.0)), (Some(28.0), Some(8.0), Some(3.0)));
        assert_eq!((n.look(40.0), n.on()), (Some(5), true));
        // Si se usa otra mientras se mira, se volverá a mirar.
        assert_eq!(used(&mut n, 40.5), Some(29.5));
        n.told(true);
        assert_eq!((n.on(), n.left(41.0)), (true, Some(29.0)));
        n.look(70.0);
        n.told(false);
        assert_eq!((n.on(), n.left(71.0)), (false, None));
        assert_eq!(came(&mut n, 200.0, 5.0), Some(8.0));
    }

    #[test]
    fn el_que_llega_mientras_se_mira_deja_el_punto() {
        let mut n = News::default();
        n.came(0.0, 5.0);
        n.look(8.0);
        n.told(true);
        n.used(100.0);
        n.look(103.0);
        assert_eq!(came(&mut n, 103.1, 5.0), None);
        n.told(false);
        assert!(n.on(), "cuando se preguntó aún no estaba");
        // La próxima vez vale lo que se encuentre.
        n.used(200.0);
        n.look(203.0);
        n.told(false);
        assert!(!n.on());
    }

    #[test]
    fn el_que_se_vio_en_el_cartel_no_deja_punto() {
        let mut n = News::default();
        n.came(0.0, 5.0);
        n.look(8.0);
        // Llega otro mientras se mira: también se mirará, pero no una vez detrás de otra.
        assert_eq!(came(&mut n, 9.0, 5.0), Some(29.0));
        n.told(false);
        assert!(!n.on());
        assert_eq!(n.look(38.0), Some(0));
        n.told(false);
        assert_eq!((n.look(38.0), came(&mut n, 200.0, 7.0)), (None, Some(10.0)));
    }

    #[test]
    fn si_no_dejan_de_llegar_se_mira_igual() {
        let mut n = News::default();
        assert_eq!(came(&mut n, 0.0, 5.0), Some(8.0));
        assert_eq!(came(&mut n, 4.0, 5.0), Some(8.0), "cuenta el cartel del último");
        assert_eq!(came(&mut n, 20.0, 5.0), Some(8.0));
        assert_eq!(came(&mut n, 26.0, 5.0), Some(4.0));
        assert_eq!(came(&mut n, 31.0, 5.0), Some(0.0), "nunca hacia atrás");
        // Abrir el panel lo deja todo visto.
        n.see(1);
        assert_eq!(n.look(40.0), None);
    }
}
