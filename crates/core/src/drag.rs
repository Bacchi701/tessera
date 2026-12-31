//! Archivos que el ratón lleva por encima de una ventana, los traiga quien los traiga.

/// Lo que se lleva.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Load {
    pub paths: Vec<String>,
    /// Aún no son archivos: quien los trae los da cuando se sueltan. Rutas no hay ninguna.
    pub is_loose: bool,
    /// Quien los trae deja que se copien, y que se muevan.
    pub copies: bool,
    pub moves: bool,
    /// Se llevan con el botón derecho: al soltarlos se pregunta qué hacer.
    pub asks: bool,
}

/// Las teclas que se tienen apretadas mientras tanto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Lo que pasará si se sueltan donde están.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fate {
    /// Dejarán de estar donde estaban. Si no, se copian.
    pub moves: bool,
    /// Lo que se dice al lado del puntero, con «%1» donde va el nombre del sitio.
    pub says: &'static str,
    pub name: String,
}
