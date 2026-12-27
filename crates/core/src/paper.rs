//! Lo que se escribe, en papel.

use serde::{Deserialize, Serialize};

/// El margen más ancho que se admite, en milímetros.
const WIDEST: f32 = 200.0;

/// Cómo son las hojas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    /// El número que le da Windows a ese papel. Cero, el que tenga puesto la impresora.
    pub kind: i16,
    /// Tumbado.
    pub wide: bool,
    /// Los márgenes en milímetros: a la izquierda, arriba, a la derecha y abajo.
    pub margins: [f32; 4],
    /// Lo que va arriba y abajo de cada hoja, con las claves de [`line`].
    pub header: String,
    pub footer: String,
}

impl Default for Paper {
    fn default() -> Self {
        Self { kind: 0, wide: false, margins: [20.0, 25.0, 20.0, 25.0], header: "&f".into(), footer: "&p".into() }
    }
}

impl Paper {
    /// Lo mismo con todo en su sitio.
    pub fn tidy(mut self) -> Self {
        self.kind = self.kind.max(0);
        for (m, usual) in self.margins.iter_mut().zip(Self::default().margins) {
            *m = if m.is_nan() { usual } else { m.clamp(0.0, WIDEST) };
        }
        self
    }
}
