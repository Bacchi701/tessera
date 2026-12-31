//! Una pestaña que pasa a una ventana nueva, que es otra copia del programa. Lo que lleva son rutas y nombres, y va por
//! su entrada: lo que se escribe en la orden puede verlo cualquier programa.

use crate::errands;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::process::{Command, Stdio};
use tessera_core::geom::Spot;
use tessera_core::tab::Luggage;

/// Lo que se le dice al programa para que abra una ventana con la que le den.
pub const ORDER: &str = "--pestana";

#[derive(Default, Serialize, Deserialize)]
pub struct Order {
    pub all: Luggage,
    /// Dónde sale, si se ha soltado en algún sitio.
    pub spot: Option<Spot>,
}

/// Abre la ventana, y vuelve en cuanto empieza.
pub fn open(order: &Order) -> std::io::Result<()> {
    let all = serde_json::to_vec(order)?;
    let mut c = Command::new(std::env::current_exe()?);
    let mut child = c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    errands::yields(child.id());
    let mut to = child.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
    // Si es mucho, no cabe hasta que lo vaya leyendo.
    std::thread::Builder::new().spawn(move || to.write_all(&all))?;
    Ok(())
}

/// Lo que le han dado. Si no se entiende, nada: la ventana sale en el inicio.
pub fn order() -> Order {
    serde_json::from_reader(std::io::stdin().lock()).unwrap_or_default()
}
