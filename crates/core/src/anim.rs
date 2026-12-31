use crate::geom::Rect;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Easing {
    /// Muelle sin rebote. Conserva la velocidad si el destino cambia a medio
    /// camino, así que encadenar órdenes no produce tirones.
    #[default]
    Spring,
    Linear,
    OutCubic,
    OutExpo,
    InOutCubic,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Spring if t >= 1.0 => 1.0,
            Easing::Spring => 1.0 - (1.0 + SPRING * t) * (-SPRING * t).exp(),
            Easing::Linear => t,
            Easing::OutCubic => 1.0 - (1.0 - t).powi(3),
            Easing::OutExpo if t >= 1.0 => 1.0,
            Easing::OutExpo => 1.0 - 2f32.powf(-10.0 * t),
            Easing::InOutCubic if t < 0.5 => 4.0 * t * t * t,
            Easing::InOutCubic => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
        }
    }
}

/// Rigidez por la duración: con este valor, al terminar quedan menos de tres
/// diezmilésimas del recorrido.
const SPRING: f32 = 10.5;
const SEGMENTS: usize = 10;

/// Tramo de una curva: `c[0] + c[1]·t + c[2]·t² + c[3]·t³`, con `t` en segundos
/// desde `begin`. Es el formato que entiende el compositor de Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub begin: f64,
    pub c: [f32; 4],
}

/// Un valor que viaja de un número a otro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub from: f32,
    pub to: f32,
    /// Velocidad inicial, en unidades por segundo. Solo la usa el muelle.
    pub speed: f32,
    pub seconds: f32,
    pub easing: Easing,
}

impl Motion {
    pub fn still(v: f32) -> Self {
        Self { from: v, to: v, speed: 0.0, seconds: 0.0, easing: Easing::Linear }
    }

    /// Valor y velocidad pasados `t` segundos.
    pub fn at(&self, t: f32) -> (f32, f32) {
        if t >= self.seconds || self.seconds <= 0.0 {
            return (self.to, 0.0);
        }
        let t = t.max(0.0);
        let d = self.from - self.to;
        if self.easing == Easing::Spring {
            let w = SPRING / self.seconds;
            let k = self.speed + w * d;
            let e = (-w * t).exp();
            return (self.to + (d + k * t) * e, (self.speed - w * k * t) * e);
        }
        let value = |t: f32| self.to + d * (1.0 - self.easing.apply(t / self.seconds));
        let h = self.seconds / 1000.0;
        let (a, b) = ((t - h).max(0.0), (t + h).min(self.seconds));
        (value(t), (value(b) - value(a)) / (b - a))
    }

    pub fn moves(&self) -> bool {
        self.seconds > 0.0 && (self.from != self.to || self.speed != 0.0)
    }

    /// La curva en tramos, más cortos al principio, que es donde más cambia.
    pub fn cubics(&self) -> Vec<Cubic> {
        if !self.moves() {
            return vec![];
        }
        let at = |i: usize| self.seconds * (i as f32 / SEGMENTS as f32).powf(1.6);
        (0..SEGMENTS)
            .map(|i| {
                let (a, b) = (at(i), at(i + 1));
                let h = b - a;
                let ((v0, d0), (v1, d1)) = (self.at(a), self.at(b));
                let step = (v1 - v0) / h;
                Cubic {
                    begin: a as f64,
                    c: [v0, d0, (3.0 * step - 2.0 * d0 - d1) / h, (d0 + d1 - 2.0 * step) / (h * h)],
                }
            })
            .collect()
    }
}

/// De 0 a 1 en pasos contados. Para lo que se enciende o se apaga en el sitio: entre un
/// paso y otro no se ve la diferencia, y cada uno que se ahorra es un dibujo menos.
pub fn steps(v: f32) -> f32 {
    const STEPS: f32 = 20.0;
    (v.clamp(0.0, 1.0) * STEPS).round() / STEPS
}

/// Un valor que persigue a su destino. Si cambia de idea a medio camino, sigue
/// desde donde está y con la velocidad que llevaba. El tiempo va en segundos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    motion: Motion,
    began: f64,
}

impl Default for Track {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl Track {
    pub fn new(v: f32) -> Self {
        Self { motion: Motion::still(v), began: 0.0 }
    }

    pub fn at(&self, now: f64) -> f32 {
        self.motion.at((now - self.began) as f32).0
    }

    pub fn goal(&self) -> f32 {
        self.motion.to
    }

    pub fn moves(&self, now: f64) -> bool {
        self.motion.moves() && now - self.began < self.motion.seconds as f64
    }

    /// Dónde se para algo que va a esa velocidad y frena solo durante `seconds`.
    pub fn rest(from: f32, speed: f32, seconds: f32) -> f32 {
        from + speed * seconds / SPRING
    }

    /// Sale de `from` a esa velocidad, por segundo, y acaba en `to`.
    pub fn tossed(from: f32, speed: f32, to: f32, now: f64, seconds: f32) -> Self {
        Self { motion: Motion { from, to, speed, seconds, easing: Easing::Spring }, began: now }
    }

    /// Aparece `by` más allá y va a su destino con la velocidad que llevaba. Con cero segundos llega de golpe.
    pub fn jump(&mut self, by: f32, now: f64, seconds: f32) {
        let (from, speed) = self.motion.at((now - self.began) as f32);
        let to = self.motion.to;
        *self = if seconds <= 0.0 { Self::new(to) } else { Self::tossed(from + by, speed, to, now, seconds) };
    }

    /// Cambia el destino. Con cero segundos llega de golpe.
    pub fn go(&mut self, to: f32, now: f64, seconds: f32) {
        if seconds <= 0.0 {
            *self = Self::new(to);
        } else if to != self.motion.to {
            let (from, speed) = self.motion.at((now - self.began) as f32);
            *self = Self { motion: Motion { from, to, speed, seconds, easing: Easing::Spring }, began: now };
        }
    }
}

/// Desplazamiento de una ventana. Solo se anima la posición: el tamaño final se
/// aplica una vez al empezar, porque redimensionar en cada cuadro obliga a la
/// aplicación a redibujarse y es lo que hace que otros gestores den tirones.
#[derive(Clone, Copy, Debug)]
pub struct Slide {
    pub from: (i32, i32),
    pub to: Rect,
    pub start_ms: f64,
    pub duration_ms: f64,
    pub easing: Easing,
}

impl Slide {
    /// Posición en el instante dado y si ya terminó. Depende del tiempo y no del
    /// número de cuadros, así que perder uno no alarga la animación.
    pub fn at(&self, now_ms: f64) -> ((i32, i32), bool) {
        let t = if self.duration_ms <= 0.0 { 1.0 } else { ((now_ms - self.start_ms) / self.duration_ms) as f32 };
        if t >= 1.0 {
            return ((self.to.x, self.to.y), true);
        }
        let k = self.easing.apply(t);
        let mix = |a: i32, b: i32| a + ((b - a) as f32 * k).round() as i32;
        ((mix(self.from.0, self.to.x), mix(self.from.1, self.to.y)), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empieza_y_termina_exacto() {
        for easing in [Easing::Spring, Easing::Linear, Easing::OutCubic, Easing::OutExpo, Easing::InOutCubic] {
            let s = Slide { from: (-50, 7), to: Rect::new(333, 91, 10, 10), start_ms: 5.0, duration_ms: 120.0, easing };
            assert_eq!(s.at(5.0), ((-50, 7), false));
            assert_eq!(s.at(125.0), ((333, 91), true));
            assert_eq!(s.at(9999.0), ((333, 91), true));
        }
    }

    #[test]
    fn los_tramos_siguen_la_curva() {
        for easing in [Easing::Spring, Easing::OutCubic, Easing::OutExpo] {
            let m = Motion { from: 1900.0, to: 40.0, speed: 0.0, seconds: 0.3, easing };
            let cubics = m.cubics();
            for i in 0..=300 {
                let t = i as f64 / 1000.0;
                let s = cubics.iter().rev().find(|s| s.begin <= t).unwrap();
                let u = (t - s.begin) as f32;
                let v = s.c[0] + u * (s.c[1] + u * (s.c[2] + u * s.c[3]));
                assert!((v - m.at(t as f32).0).abs() < 8.0, "{easing:?} {t}: {v} {:?}", m.at(t as f32));
            }
        }
    }

    #[test]
    fn el_muelle_llega_y_conserva_la_velocidad() {
        let m = Motion { from: 0.0, to: 1000.0, speed: 0.0, seconds: 0.3, easing: Easing::Spring };
        assert!((m.at(0.2999).0 - 1000.0).abs() < 0.5);
        let (v, speed) = m.at(0.05);
        assert!(speed > 0.0);
        let back = Motion { from: v, to: 0.0, speed, ..m };
        assert_eq!(back.at(0.0), (v, speed));
        assert!(back.at(0.004).0 > v, "sigue un instante en la dirección que llevaba");
        assert!(Motion::still(5.0).cubics().is_empty());
    }

    #[test]
    fn un_valor_cambia_de_destino_sin_saltos() {
        let mut t = Track::new(0.0);
        assert!(!t.moves(5.0));
        t.go(1.0, 10.0, 0.2);
        assert_eq!(t.at(10.0), 0.0);
        let half = t.at(10.05);
        assert!(half > 0.1 && half < 1.0 && t.moves(10.05));
        t.go(1.0, 10.06, 0.2);
        assert_eq!(t.at(10.05), half, "pedir lo mismo no lo reinicia");
        t.go(0.0, 10.05, 0.2);
        assert!((t.at(10.05) - half).abs() < 1e-6);
        assert!(t.at(10.055) > half, "conserva la velocidad");
        assert!(!t.moves(10.3));
        assert_eq!(t.at(10.3), 0.0);
        t.go(1.0, 10.4, 0.0);
        assert!(t.at(10.4) == 1.0 && !t.moves(10.4));
    }

    #[test]
    fn soltado_en_marcha_frena_solo() {
        let rest = Track::rest(100.0, 2000.0, 1.0);
        assert!(rest > 200.0 && rest < 400.0, "{rest}");
        let t = Track::tossed(100.0, 2000.0, rest, 5.0, 1.0);
        assert_eq!((t.at(5.0), t.goal()), (100.0, rest));
        assert!((t.at(5.001) - 102.0).abs() < 0.05, "empieza a la velocidad que llevaba");
        let path: Vec<f32> = (0..=100).map(|i| t.at(5.0 + i as f64 / 100.0)).collect();
        assert!(path.windows(2).all(|w| w[1] >= w[0] && w[1] <= rest), "ni vuelve atrás ni se pasa");
        assert!(t.moves(5.9) && !t.moves(6.0) && t.at(6.0) == rest);
    }

    #[test]
    fn duracion_cero_no_divide_por_cero() {
        let s =
            Slide { from: (0, 0), to: Rect::new(9, 9, 1, 1), start_ms: 0.0, duration_ms: 0.0, easing: Easing::Linear };
        assert_eq!(s.at(0.0), ((9, 9), true));
    }
}
