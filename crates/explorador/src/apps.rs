//! Con qué se abre cada tipo de archivo, como lo enseña Windows en su «Abrir con». Saberlo carga medio Explorador, y por
//! eso se hace en el proceso de [`shell`](crate::shell) y no en la ventana.

use crate::reader::is_near;
use crate::recents;
use std::io::ErrorKind;
use std::path::Path;
use tessera_app::programs::{self, LISTED};
use tessera_app::win;
use tessera_core::browse_menu::App;
use tessera_core::route;
use windows::Win32::Foundation::{ERROR_NO_ASSOCIATION, HWND};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, IAssocHandler, IObjectWithAppUserModelID, IObjectWithProgID, SHAssocEnumHandlers,
};
use windows::core::{HSTRING, Interface, PWSTR, Result};

/// Los programas de un tipo. El primero es el que los abre siempre.
pub fn all(ext: &str) -> Result<Vec<App>> {
    Ok(handlers(ext)?.filter_map(|h| app(&h)).collect())
}

/// Abre con uno de ellos unos archivos, que son todos del mismo tipo.
pub fn open(owner: HWND, paths: &[String], own: &App, all: impl FnOnce() -> Result<IDataObject>) -> Result<()> {
    let ext = paths.first().map(|p| route::ext(route::name(p))).unwrap_or_default();
    // El nombre puede no ser ya el mismo: ver `app`.
    let h = handlers(&ext)?.find(|h| app(h).is_some_and(|a| a.id == own.id)).ok_or(ERROR_NO_ASSOCIATION)?;
    let ask = || unsafe { h.Invoke(&all()?) };
    // Quien no lo dice es que solo se ha elegido alguna vez a mano.
    let class = said(h.cast::<IObjectWithProgID>().and_then(|o| unsafe { o.GetProgID() }));
    let Some(class) = class else { return ask() };
    // A los demás no se les pide a ellos: desde la segunda vez Windows pregunta otra vez con cuál se abren.
    let mut done = Ok(());
    for (n, path) in paths.iter().enumerate() {
        match programs::open_with(owner, &class, path) {
            Ok(()) => recents::add(path),
            Err(e) if n == 0 && e.code() == ERROR_NO_ASSOCIATION.to_hresult() => return ask(),
            Err(e) => done = done.and(Err(e)),
        }
    }
    done
}

fn handlers(ext: &str) -> Result<impl Iterator<Item = IAssocHandler>> {
    let all = unsafe { SHAssocEnumHandlers(&HSTRING::from(format!(".{ext}")), ASSOC_FILTER_RECOMMENDED) }?;
    let next = move || {
        let mut one = [None];
        unsafe { all.Next(&mut one, None) }.ok().and(one[0].take())
    };
    Ok(std::iter::from_fn(next))
}

fn said(text: Result<PWSTR>) -> Option<String> {
    text.ok().map(win::taken).filter(|t| !t.is_empty())
}

fn app(h: &IAssocHandler) -> Option<App> {
    let (name, path) = unsafe { (said(h.GetUIName())?, said(h.GetName())?) };
    // De los de la tienda no dice dónde están, sino otra vez cómo se llaman. De los que ya no están, muchas veces, igual.
    if !Path::new(&path).is_absolute() {
        let id = said(h.cast::<IObjectWithAppUserModelID>().and_then(|o| unsafe { o.GetAppID() }))?;
        return Some(App { icon: format!("{LISTED}{id}"), id, name });
    }
    // Con uno que ya no está no se abre nada, y Windows no lo dice.
    if is_near(&path) && std::fs::metadata(&path).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return None;
    }
    // Mientras no se haya abierto nunca, en lugar de su nombre Windows dice dónde está.
    let name = if Path::new(&name).is_absolute() {
        programs::description(&path).unwrap_or_else(|| programs::plain(&path))
    } else {
        name
    };
    let (mut from, mut which) = (PWSTR::null(), 0);
    let place = said(unsafe { h.GetIconLocation(&mut from, &mut which) }.map(|()| from));
    // El de un paquete se dice de una manera que solo entiende quien lo lee de él.
    let (from, which) = place.filter(|p| !p.starts_with('@')).map_or((path.clone(), 0), |p| (p, which));
    Some(App { id: path, name, icon: format!("{from},{which}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Com;
    use std::collections::HashSet;

    #[test]
    fn los_de_algunos_tipos() {
        let _com = Com::new();
        let of = |ext: &str| {
            let own = all(ext).unwrap();
            println!("{ext}: {own:#?}");
            let ids: HashSet<_> = own.iter().map(|a| &a.id).collect();
            assert_eq!(ids.len(), own.len(), "{ext}");
            assert!(!own.iter().any(|a| a.name.contains('\\')), "{ext}");
            own
        };
        assert!(of("txt")[0].id.to_lowercase().ends_with(r"\notepad.exe"));
        assert!(of("html").len() > 1);
        // Alguno que no se haya abierto nunca en un equipo recién puesto.
        assert!(!of("xml").is_empty() && !of("bmp").is_empty());
        // Uno de la tienda.
        let store = of("msix");
        assert!(store.iter().any(|a| a.icon == format!("{LISTED}{}", a.id)), "{store:?}");
        for none in ["exe", "lnk", "zzqq"] {
            assert_eq!(of(none), []);
        }
    }
}
