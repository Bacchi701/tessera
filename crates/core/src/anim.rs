use crate::geom::Rect;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Easing {
    Linear,
    #[default]
    OutCubic,
    OutExpo,
    InOutCubic,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::OutCubic => 1.0 - (1.0 - t).powi(3),
            Easing::OutExpo if t >= 1.0 => 1.0,
            Easing::OutExpo => 1.0 - 2f32.powf(-10.0 * t),
            Easing::InOutCubic if t < 0.5 => 4.0 * t * t * t,
            Easing::InOutCubic => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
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
        for easing in [Easing::Linear, Easing::OutCubic, Easing::OutExpo, Easing::InOutCubic] {
            let s = Slide { from: (-50, 7), to: Rect::new(333, 91, 10, 10), start_ms: 5.0, duration_ms: 120.0, easing };
            assert_eq!(s.at(5.0), ((-50, 7), false));
            assert_eq!(s.at(125.0), ((333, 91), true));
            assert_eq!(s.at(9999.0), ((333, 91), true));
        }
    }

    #[test]
    fn duracion_cero_no_divide_por_cero() {
        let s =
            Slide { from: (0, 0), to: Rect::new(9, 9, 1, 1), start_ms: 0.0, duration_ms: 0.0, easing: Easing::Linear };
        assert_eq!(s.at(0.0), ((9, 9), true));
    }
}
