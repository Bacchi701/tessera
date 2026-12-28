//! Centro de control: qué botones lleva, qué se sabe del equipo y qué hace cada tecla, cada clic y
//! cada arrastre. Cómo se ve está en [`crate::center_view`].

use serde::Deserialize;

/// Un botón. En la configuración se escribe con su nombre en inglés.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    /// La red que da internet.
    Network,
    Wifi,
    Bluetooth,
    Airplane,
    Dark,
    /// El mosaico de ventanas.
    Tiling,
    /// El modo de energía.
    Energy,
    /// La luz nocturna.
    Night,
    /// «No molestar».
    Quiet,
    Capture,
    /// La barra de Windows.
    Taskbar,
    /// Qué se ve en cada pantalla.
    Project,
    /// Pantallas inalámbricas.
    Cast,
    /// Subtítulos en directo.
    Captions,
    Accessibility,
    Hotspot,
    /// Mandar archivos a equipos cercanos.
    Sharing,
    Vpn,
}

impl Tile {
    /// Los de serie.
    pub const USUAL: [Tile; 8] = [
        Tile::Network,
        Tile::Bluetooth,
        Tile::Dark,
        Tile::Tiling,
        Tile::Energy,
        Tile::Night,
        Tile::Capture,
        Tile::Taskbar,
    ];
}
