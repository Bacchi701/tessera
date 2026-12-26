//! Registro mínimo. No guarda títulos de ventanas ni contenido del usuario.

use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const MAX: u64 = 512 * 1024;

pub fn line(msg: &str) {
    let _guard = LOCK.lock();
    let path = crate::paths::state_dir().join("tessera.log");
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX);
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
