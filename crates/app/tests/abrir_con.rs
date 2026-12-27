//! El visor de fotos en la lista de Windows de los programas que las abren. Cambia la cuenta con la
//! que se prueba y la deja como estaba.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::json;
use std::path::Path;
use std::process::Command;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, w};

/// El visor, si Windows lo ofrece para abrir ese tipo de archivo.
fn offered(kind: &str) -> Option<IAssocHandler> {
    unsafe {
        let all = SHAssocEnumHandlers(&HSTRING::from(kind), ASSOC_FILTER_NONE).unwrap();
        loop {
            let (mut one, mut n) = ([None], 0);
            all.Next(&mut one, Some(&mut n)).unwrap();
            let one = one[0].take().filter(|_| n == 1)?;
            if one.GetName().unwrap().to_string().unwrap().ends_with("tessera-fotos.exe") {
                return Some(one);
            }
        }
    }
}

/// Windows conoce a Tessera por su nombre: con él abre la pantalla en la que se elige.
fn known() -> bool {
    unsafe {
        let all: IApplicationAssociationRegistration =
            CoCreateInstance(&ApplicationAssociationRegistration, None, CLSCTX_INPROC_SERVER).unwrap();
        all.QueryAppIsDefault(w!(".jpg"), AT_FILEEXTENSION, AL_EFFECTIVE, w!("Tessera")).is_ok()
    }
}

/// Lo que hace Windows al elegirlo en «Abrir con».
fn open_with(photo: &Path) {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(photo), None).unwrap();
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
        offered(".jpg").unwrap().Invoke(&data).unwrap();
    }
}

#[test]
fn abrir_con() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let set = |t: &Tessera, on: bool| {
        std::fs::write(t.dir.join("tessera.toml"), format!("{DEFAULT}\n[tools]\nphotos = {on}\n")).unwrap();
        t.ask("reload");
    };
    let t = Tessera::start(DEFAULT);
    until("en la lista", || offered(".srw").is_some() && known());
    assert_eq!(unsafe { offered(".jpg").unwrap().GetUIName().unwrap().to_string().unwrap() }, "Fotos de Tessera");
    for kind in [".jpg", ".png", ".heic", ".webp", ".cr2"] {
        assert!(offered(kind).is_some(), "{kind}");
    }
    assert!([".txt", ".mp4"].iter().all(|k| offered(k).is_none()));

    let photo = t.dir.join("una foto.jpg");
    std::fs::write(&photo, "nada").unwrap();
    open_with(&photo);
    until("la foto", || find(FOTOS).is_some());
    let view = view_of(find(FOTOS).unwrap(), &t.dir, "fotos");
    assert_eq!((&view["name"], &view["place"]), (&json!("una foto.jpg"), &json!([1, 1])));
    assert_eq!(win::pid(win::hwnd(find(FOTOS).unwrap())), win::pid(win::hwnd(front())), "no sale delante");
    gone(FOTOS);

    set(&t, false);
    until("fuera de la lista", || offered(".jpg").is_none() && !known());
    set(&t, true);
    until("otra vez", || offered(".srw").is_some());
    assert!(Command::new(exe("tesserac.exe")).arg("restore").status().unwrap().success());
    assert!(offered(".jpg").is_none() && !known());
    for key in [r"HKCU\Software\Classes\Tessera.Foto", r"HKCU\Software\Tessera"] {
        assert!(!Command::new("reg").args(["query", key]).status().unwrap().success(), "queda {key}");
    }
}
