//! Cómo están las cosas en este equipo: lo que enseña el explorador de Windows y dónde tiene la persona sus
//! carpetas. No se mira ningún disco, que podría tardar.

use tessera_core::browse_prefs::{Known, Usual};
use tessera_core::folder::Show;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, PCWSTR, Param, w};

/// Una de sus opciones de carpeta.
fn option(name: PCWSTR) -> Option<u32> {
    own(w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"), name)
}

fn own(key: impl Param<PCWSTR>, name: impl Param<PCWSTR>) -> Option<u32> {
    let (mut n, mut long) = (0u32, 4);
    let to = Some((&raw mut n).cast());
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, to, Some(&mut long)) };
    got.is_ok().then_some(n)
}

pub fn show() -> Show {
    Show {
        hidden: option(w!("Hidden")) == Some(1),
        guarded: option(w!("ShowSuperHidden")) == Some(1),
        exts: option(w!("HideFileExt")) == Some(0),
    }
}

/// Enseña lo que hay dentro de los archivos, y no solo su icono.
pub fn photos() -> bool {
    option(w!("IconsOnly")) != Some(1)
}

/// Enseña en su inicio los archivos que se han usado hace poco. Se le puede decir que no los apunte, o que los apunte y
/// no los enseñe.
pub fn recent() -> bool {
    let shows = own(w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer"), w!("ShowRecent"));
    option(w!("Start_TrackDocs")) != Some(0) && shows != Some(0)
}

/// Las carpetas de la persona, en el orden en el que las ancla Windows.
pub fn usual(spanish: bool) -> Vec<Usual> {
    use Known::*;
    let all: [(Known, &GUID, &str, &str); 6] = [
        (Desktop, &FOLDERID_Desktop, "Escritorio", "Desktop"),
        (Downloads, &FOLDERID_Downloads, "Descargas", "Downloads"),
        (Documents, &FOLDERID_Documents, "Documentos", "Documents"),
        (Pictures, &FOLDERID_Pictures, "Imágenes", "Pictures"),
        (Music, &FOLDERID_Music, "Música", "Music"),
        (Videos, &FOLDERID_Videos, "Vídeos", "Videos"),
    ];
    let usual = |(what, id, es, en): (_, _, &str, &str)| {
        let name = if spanish { es } else { en }.into();
        Some(Usual { what, path: place(id)?, name })
    };
    all.into_iter().filter_map(usual).collect()
}

/// Dónde está una de las que conoce Windows, aunque se haya cambiado de sitio.
pub fn place(id: &GUID) -> Option<String> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let place = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        place
    }
}

/// La que se guarda en la nube, si hay una.
pub fn cloud() -> Option<String> {
    var("OneDrive").filter(|p| std::path::Path::new(p).is_dir())
}

pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::OPTIONS;
    use std::time::Instant;
    use windows::core::HSTRING;

    #[test]
    fn las_carpetas_de_la_persona() {
        let start = Instant::now();
        let (all, first) = (usual(true), start.elapsed());
        println!("{all:#?}\nen {first:?}, y luego en {:?}", {
            let start = Instant::now();
            assert_eq!(usual(true), all);
            start.elapsed()
        });
        let home = std::env::var("USERPROFILE").unwrap();
        assert_eq!(all.len(), 6);
        assert!(all.iter().all(|u| u.path.starts_with(&home)));
        assert_eq!((all[1].what, all[1].path.clone()), (Known::Downloads, format!(r"{home}\Downloads")));
        assert_eq!((all[2].name.as_str(), usual(false)[2].name.as_str()), ("Documentos", "Documents"));
    }

    #[test]
    fn lo_que_ensena_el_de_windows() {
        let _alone = OPTIONS.lock();
        let start = Instant::now();
        println!("{:?} en {:?}", show(), start.elapsed());
        let explorer = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer";
        let advanced = &format!(r"{explorer}\Advanced");
        let reg = |args: &[&str]| {
            assert!(std::process::Command::new("reg").args(args).output().unwrap().status.success());
        };
        let set = |name: &str, n: &str| reg(&["add", advanced, "/v", name, "/t", "REG_DWORD", "/d", n, "/f"]);
        let (was, photos_too) = (show(), photos());
        for on in [true, false] {
            set("Hidden", if on { "1" } else { "2" });
            set("ShowSuperHidden", if on { "1" } else { "0" });
            set("HideFileExt", if on { "0" } else { "1" });
            set("IconsOnly", if on { "0" } else { "1" });
            assert_eq!((show(), photos()), (Show { hidden: on, guarded: on, exts: on }, on));
        }
        set("Hidden", if was.hidden { "1" } else { "2" });
        set("ShowSuperHidden", if was.guarded { "1" } else { "0" });
        set("HideFileExt", if was.exts { "0" } else { "1" });
        set("IconsOnly", if photos_too { "0" } else { "1" });

        // Los recientes se ven si no se ha dicho otra cosa, y basta con una de las dos para que no.
        for (key, name) in [(advanced.as_str(), "Start_TrackDocs"), (explorer, "ShowRecent")] {
            let was = own(&HSTRING::from(&key[5..]), &HSTRING::from(name));
            for on in [false, true] {
                reg(&["add", key, "/v", name, "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"]);
                assert_eq!(recent(), on, "{name}");
            }
            match was {
                Some(n) => reg(&["add", key, "/v", name, "/t", "REG_DWORD", "/d", &n.to_string(), "/f"]),
                None => reg(&["delete", key, "/v", name, "/f"]),
            }
            assert!(recent());
        }
    }
}
