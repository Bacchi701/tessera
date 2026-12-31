//! Cuándo llega un aviso. A un programa sin empaquetar Windows no se lo dice, pero en su registro apunta al
//! momento a qué hora llegó el último de cada programa: esperar a que eso cambie no gasta nada, y no hace
//! falta leer ninguno. Aquí no se escribe nada.

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{Error, Owned, PCWSTR, Result, w};

const WHERE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");

pub struct Arrivals {
    key: Owned<HKEY>,
    /// Salta cuando llega uno.
    event: Owned<HANDLE>,
}

impl Arrivals {
    /// Ninguno si Windows no lo apunta donde siempre.
    pub fn open() -> Option<Self> {
        Self::at(WHERE).ok()
    }

    fn at(path: PCWSTR) -> Result<Self> {
        let mut key = HKEY::default();
        let (key, event) = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_NOTIFY, &mut key).ok()?;
            (Owned::new(key), Owned::new(CreateEventW(None, false, false, None)?))
        };
        let new = Self { key, event };
        new.again().then_some(new).ok_or(Error::empty())
    }

    pub fn event(&self) -> HANDLE {
        *self.event
    }

    /// Después de que salte hay que volver a pedirlo, y solo entonces mirar: así no se escapa ninguno.
    pub fn again(&self) -> bool {
        let what = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        unsafe { RegNotifyChangeKeyValue(*self.key, true, what, Some(*self.event), true) }.is_ok()
    }

    /// Espera a que llegue uno. Falso si ya no se puede saber.
    pub fn wait(&self) -> bool {
        unsafe { WaitForSingleObject(*self.event, INFINITE) == WAIT_OBJECT_0 && self.again() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::wide;

    #[test]
    fn salta_cuando_llega_uno() {
        let at = wide(&format!(r"Software\Tessera-prueba-{}", std::process::id()));
        let at = PCWSTR(at.as_ptr());
        assert!(Arrivals::at(at).is_err(), "sin la clave no se vigila, y no se crea");
        // Como lo hace Windows: una clave por programa, con la hora del último.
        let came = |app: PCWSTR, when: u64| unsafe {
            let mut key = HKEY::default();
            RegCreateKeyW(HKEY_CURRENT_USER, at, &mut key).ok().unwrap();
            let data = Some((&raw const when).cast());
            RegSetKeyValueW(*Owned::new(key), app, w!("Last"), REG_QWORD.0, data, 8).ok().unwrap();
        };
        came(w!("Uno"), 1);
        let a = Arrivals::at(at).unwrap();
        let jumps = || unsafe { WaitForSingleObject(a.event(), 200) } == WAIT_OBJECT_0;
        assert!(!jumps());
        came(w!("Uno"), 2);
        assert!(jumps());
        assert!(a.again() && !jumps());
        // Y el primero de un programa nuevo.
        came(w!("Otro"), 1);
        assert!(jumps());
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, at) }.ok().unwrap();
    }
}
