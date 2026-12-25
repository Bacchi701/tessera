use serde::Serialize;

/// Motivos por los que Tessera debe dejar de consumir recursos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Activity {
    /// Juego, vídeo o presentación a pantalla completa en primer plano.
    pub fullscreen: bool,
    pub locked: bool,
    pub display_off: bool,
    pub battery_saver: bool,
    /// Pausa pedida por el usuario.
    pub paused: bool,
}

impl Activity {
    /// Refrescar barra y widgets.
    pub fn sampling(&self) -> bool {
        !(self.fullscreen || self.locked || self.display_off)
    }
    pub fn animations(&self) -> bool {
        self.sampling() && !self.battery_saver
    }
    pub fn tiling(&self) -> bool {
        !self.paused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_juego_detiene_todo_lo_visual() {
        let a = Activity { fullscreen: true, ..Default::default() };
        assert!(!a.sampling() && !a.animations());
        assert!(a.tiling());
    }

    #[test]
    fn el_ahorro_de_bateria_solo_quita_animaciones() {
        let a = Activity { battery_saver: true, ..Default::default() };
        assert!(a.sampling() && !a.animations());
    }
}
