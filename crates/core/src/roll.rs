//! Por dónde va una lista que no cabe entera.

use crate::anim::Track;

/// Lo que avanza por cada renglón de los que mueve la rueda, en puntos, y lo que tarda en llegar, en
/// segundos.
const LINE: f32 = 34.0;
pub const GLIDE: f32 = 0.24;
/// Lo que se deja ver más allá de lo que se busca.
const AROUND: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Roll {
    by: Track,
    long: f32,
    high: f32,
    /// Se ha pedido moverla y aún no se ha dicho que ha llegado.
    sliding: bool,
}

impl Roll {
    /// Lo que mide la lista entera y el hueco por el que se ve.
    pub fn fit(&mut self, long: f32, high: f32) {
        (self.long, self.high) = (long, high);
        if self.by.goal() > self.most() {
            self.by = Track::new(self.most());
        }
    }

    /// Lo que puede llegar a subir.
    pub fn most(&self) -> f32 {
        (self.long - self.high).max(0.0)
    }

    /// Cuánto ha subido en este instante. Son píxeles enteros, para que la letra no baile.
    pub fn at(&self, now: f64, scale: f32) -> f32 {
        (self.by.at(now).clamp(0.0, self.most()) * scale).round() / scale
    }

    pub fn moves(&self, now: f64) -> bool {
        self.by.moves(now)
    }

    pub fn go(&mut self, to: f32, now: f64, seconds: f32) {
        self.by.go(to.clamp(0.0, self.most()), now, seconds);
        self.sliding = true;
    }

    /// Un cuadro: por dónde va, si se mueve, y si aún le queda.
    pub fn step(&mut self, now: f64, scale: f32) -> Option<(f32, bool)> {
        if !self.sliding {
            return None;
        }
        self.sliding = self.moves(now);
        Some((self.at(now, scale), self.sliding))
    }

    /// Lo que la rueda: `lines` es lo que Windows dice que mueve cada muesca. Sin animaciones llega
    /// de golpe.
    pub fn wheel(&mut self, turns: f32, lines: f32, now: f64, animated: bool) {
        let by = -turns * (lines * LINE).min(self.high);
        // Un panel táctil manda muchos trozos: cada uno llega antes que el siguiente.
        let seconds = if turns.abs() < 1.0 { GLIDE / 4.0 } else { GLIDE };
        self.go(self.by.goal() + by, now, if animated { seconds } else { 0.0 });
    }

    /// Lo justo para que se vea lo que hay entre esas dos alturas de la lista.
    pub fn reveal(&mut self, top: f32, bottom: f32, now: f64, animated: bool) {
        let at = self.by.goal();
        let to = at.max(bottom + AROUND - self.high).min(top - AROUND);
        if to != at {
            self.go(to, now, if animated { GLIDE } else { 0.0 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roll(long: f32, high: f32) -> Roll {
        let mut r = Roll::default();
        r.fit(long, high);
        r
    }

    #[test]
    fn la_rueda_la_mueve_y_no_se_pasa() {
        let mut r = roll(1000.0, 300.0);
        r.wheel(-1.0, 3.0, 0.0, true);
        assert!(r.moves(0.1) && r.at(0.05, 1.0) > 0.0 && r.at(0.05, 1.0) < 102.0);
        assert!(!r.moves(1.0));
        assert_eq!(r.at(1.0, 1.0), 102.0);
        // Dos muescas seguidas llevan el doble de lejos aunque la primera no haya llegado.
        r.wheel(-1.0, 3.0, 2.0, true);
        r.wheel(-1.0, 3.0, 2.01, true);
        assert_eq!(r.at(3.0, 1.0), 306.0);
        r.wheel(-50.0, 3.0, 4.0, true);
        assert_eq!(r.at(5.0, 1.0), 700.0);
        r.wheel(1.0, 3.0, 6.0, false);
        assert_eq!((r.at(6.0, 1.0), r.moves(6.0)), (598.0, false));
        r.wheel(90.0, 3.0, 7.0, true);
        assert_eq!(r.at(8.0, 1.0), 0.0);
        // Si Windows mueve una pantalla por muesca, una pantalla de la lista.
        r.wheel(-1.0, 1e9, 9.0, true);
        assert_eq!(r.at(10.0, 1.0), 300.0);
        // Un panel táctil manda trozos pequeños, que llegan antes.
        r.wheel(-0.1, 3.0, 11.0, true);
        assert!(r.moves(11.0 + GLIDE as f64 / 5.0) && !r.moves(11.0 + GLIDE as f64 / 3.0));
    }

    #[test]
    fn si_cabe_entera_no_se_mueve() {
        let mut r = roll(200.0, 300.0);
        r.wheel(-3.0, 3.0, 0.0, true);
        assert_eq!((r.most(), r.at(0.1, 1.0), r.moves(0.1)), (0.0, 0.0, false));
    }

    #[test]
    fn al_encoger_no_se_queda_mas_abajo_que_su_final() {
        let mut r = roll(1000.0, 300.0);
        r.go(650.0, 0.0, 0.0);
        r.fit(800.0, 300.0);
        assert_eq!(r.at(0.0, 1.0), 500.0);
        // Y al crecer otra vez se queda donde estaba.
        r.fit(1000.0, 300.0);
        assert_eq!(r.at(0.0, 1.0), 500.0);
    }

    #[test]
    fn ensena_lo_que_se_busca_moviendose_lo_justo() {
        let mut r = roll(1000.0, 300.0);
        r.reveal(100.0, 140.0, 0.0, false);
        assert_eq!(r.at(0.0, 1.0), 0.0, "ya se veía");
        r.reveal(400.0, 440.0, 0.0, false);
        assert_eq!(r.at(0.0, 1.0), 440.0 + AROUND - 300.0);
        r.reveal(20.0, 60.0, 0.0, false);
        assert_eq!(r.at(0.0, 1.0), 20.0 - AROUND);
        // Lo primero y lo último, hasta el tope.
        r.reveal(0.0, 40.0, 0.0, false);
        assert_eq!(r.at(0.0, 1.0), 0.0);
        r.reveal(960.0, 1000.0, 0.0, false);
        assert_eq!(r.at(0.0, 1.0), 700.0);
        // Si aún va de camino cuenta dónde va a parar.
        r.go(0.0, 1.0, 1.0);
        r.reveal(680.0, 720.0, 1.1, false);
        assert_eq!(r.at(2.5, 1.0), 720.0 + AROUND - 300.0);
        r.reveal(0.0, 40.0, 3.0, true);
        assert!(r.moves(3.1) && r.at(3.1, 1.0) > 0.0);
    }

    #[test]
    fn va_por_pixeles_enteros() {
        let mut r = roll(1000.0, 300.0);
        r.go(333.0, 0.0, 1.0);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for i in 0..50 {
                let px = r.at(i as f64 / 50.0, scale) * scale;
                assert!((px - px.round()).abs() < 0.01, "{px}");
            }
        }
    }
}
