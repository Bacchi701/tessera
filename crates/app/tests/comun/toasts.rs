//! Avisos de Windows de verdad, para las pruebas que los necesitan.
#![allow(dead_code)]

use std::process::Command;
use tessera_app::win;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible};
use windows::core::{HSTRING, w};

/// Un valor del registro que se cambia mientras dura la prueba.
pub struct Changed(HSTRING, HSTRING, Option<Vec<u16>>);

impl Changed {
    pub fn text(key: &str, name: &str, to: &str) -> Self {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let (mut old, mut n) = ([0u16; 64], 128u32);
        let read = unsafe {
            let to = Some(old.as_mut_ptr().cast());
            RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut n))
        };
        let old = (read == ERROR_SUCCESS).then(|| old[..n as usize / 2].to_vec());
        let made = Self(key, name, old);
        made.put(&win::wide(to));
        made
    }

    fn put(&self, to: &[u16]) {
        let (from, n) = (Some(to.as_ptr().cast()), size_of_val(to) as u32);
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.0, &self.1, REG_SZ.0, from, n) };
        assert_eq!(r, ERROR_SUCCESS);
    }
}

impl Drop for Changed {
    fn drop(&mut self) {
        match &self.2 {
            Some(old) => self.put(old),
            None => _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &self.0) },
        }
    }
}

/// Donde Windows apunta si los programas pueden leer los avisos. Tessera no lo toca nunca: lo pone la
/// prueba, como haría la persona en Configuración.
pub const ALLOWED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener";

/// Un aviso de ese programa, con eso dentro.
pub fn notify(app: &str, inside: &str) {
    send(app, inside, true);
}

/// Lo mismo, pero va a la lista sin que salga su cartel. Windows los enseña de uno en uno, unos ocho segundos cada uno:
/// los últimos saldrían en medio de las pruebas siguientes, encima de lo que se mire o se pulse. En una máquina recién
/// puesta en marcha no se nota, porque Windows empieza con «No molestar».
pub fn notify_quietly(app: &str, inside: &str) {
    send(app, inside, false);
}

fn send(app: &str, inside: &str, pops: bool) {
    let xml = XmlDocument::new().unwrap();
    let whole = format!("<toast><visual><binding template='ToastGeneric'>{inside}</binding></visual></toast>");
    xml.LoadXml(&HSTRING::from(whole)).unwrap();
    let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
    toast.SetSuppressPopup(!pops).unwrap();
    let to = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app)).unwrap();
    to.Show(&toast).unwrap();
}

/// Quien enseña los avisos en Windows.
const SHELL: &str = "ShellExperienceHost.exe";

/// Si se ve el panel de avisos de Windows.
pub fn theirs() -> bool {
    let next = |last| unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), None) }.ok();
    std::iter::successors(next(None), |h| next(Some(*h))).any(|h| {
        let shown = unsafe { IsWindowVisible(h) }.as_bool() && !win::is_cloaked(h);
        shown && win::path_of(win::pid(h)).ends_with(SHELL)
    })
}

/// Deja a Windows como si su panel no se hubiera abierto. Después de abrirlo y cerrarlo, a veces no atiende el
/// aviso siguiente hasta que se vuelve a abrir, y las pruebas que esperen uno se quedarían esperando.
pub fn forget_theirs() {
    let _ = Command::new("taskkill").args(["/F", "/IM", SHELL]).output();
}
