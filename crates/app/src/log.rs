//! Registro mínimo. No guarda títulos de ventanas ni contenido del usuario.

use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const MAX: u64 = 512 * 1024;

pub fn line(msg: &str) {
    let _guard = LOCK.lock();
    let path = crate::paths::state_dir().join("tessera.log");
    let size = std::fs::metadata(&path).map(|m| m.len());
    if size.is_err() {
        // La primera vez puede haber algo que apuntar antes de preparar la carpeta.
        let _ = std::fs::create_dir_all(crate::paths::state_dir());
    }
    let big = size.is_ok_and(|n| n > MAX);
    let file = std::fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(&path);
    if let Ok(mut f) = file {
        let t = crate::sample::now();
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {msg}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        );
    }
}
