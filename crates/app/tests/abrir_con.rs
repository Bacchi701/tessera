//! El visor de fotos y el bloc de notas en las listas de Windows de los programas con los que se abren
//! los archivos. Cambia la cuenta con la que se prueba y la deja como estaba.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;
use tessera_app::{openers, win};
use tessera_core::config::DEFAULT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RETURN};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// Cómo llama Windows al programa de Tessera que ofrece para abrir ese tipo de archivo.
fn named(kind: &str, exe: &str) -> Option<String> {
    unsafe {
        let all = SHAssocEnumHandlers(&HSTRING::from(kind), ASSOC_FILTER_NONE).unwrap();
        loop {
            let (mut one, mut n) = ([None], 0);
            all.Next(&mut one, Some(&mut n)).unwrap();
            let one = one[0].take().filter(|_| n == 1)?;
            if one.GetName().unwrap().to_string().unwrap().ends_with(exe) {
                return Some(one.GetUIName().unwrap().to_string().unwrap());
            }
        }
    }
}

fn offered(kind: &str) -> bool {
    named(kind, "tessera-fotos.exe").is_some()
}

fn offered_for_text(kind: &str) -> bool {
    named(kind, "tessera-notas.exe").is_some()
}

fn has(key: &str, more: &[&str]) -> bool {
    Command::new("reg").args(["query", key]).args(more).output().unwrap().status.success()
}

/// Con qué abre Windows los de esos tipos y con qué dibujo los enseña. Los que no estén, lo pregunta.
fn opened() -> BTreeMap<&'static str, [String; 2]> {
    let ask = |t: &str, what: ASSOCSTR| unsafe {
        let (mut to, mut long) = ([0; 600], 600);
        let out = Some(PWSTR(to.as_mut_ptr()));
        AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, what, &HSTRING::from(t), None, out, &mut long).ok().ok()?;
        Some(String::from_utf16_lossy(&to[..long as usize - 1]))
    };
    let types = [
        ".txt", ".log", ".ini", ".inf", ".json", ".xml", ".nfo", ".md", ".csv", ".yml", ".toml", ".jpg", ".png",
        ".bmp", ".webp", ".heic", ".rw2",
    ];
    let one = |t| Some((t, [ask(t, ASSOCSTR_PROGID)?, ask(t, ASSOCSTR_DEFAULTICON).unwrap_or_default()]));
    types.into_iter().filter_map(one).collect()
}

/// Tessera no le quita ninguno al programa que ya los abría, tampoco si lo hizo una versión anterior.
fn no_quita_nada(before: &BTreeMap<&str, [String; 2]>) {
    let now = opened();
    for t in before.keys().chain(now.keys()).collect::<BTreeSet<_>>() {
        println!("{t}: {:?} y ahora {:?}", before.get(t), now.get(t));
    }
    assert!(before.iter().all(|(t, was)| now.get(t) == Some(was)));
    // Y los que no abría nadie, sin preguntar.
    let new: Vec<_> = now.iter().filter(|(t, _)| !before.contains_key(*t)).collect();
    assert!(new.iter().all(|(_, [id, _])| id.starts_with("Tessera.")), "{new:?}");
    assert_eq!((now[".toml"][0].as_str(), before.get(".toml")), ("Tessera.Datos", None));
}

/// Windows los conoce por su nombre: con él abre la pantalla en la que se elige.
fn known() -> [bool; 2] {
    let is_there = |name: &str, about: &str| {
        has(r"HKCU\Software\RegisteredApplications", &["/v", name]) && has(&format!(r"HKCU\Software\{about}"), &[])
    };
    [is_there("Tessera", r"Tessera\Capabilities"), is_there("TesseraNotas", r"Tessera\Notas\Capabilities")]
}

/// Lo que hace Windows al abrir uno cuando es el elegido para ellos.
fn open_with(file: &Path, class: PCWSTR) {
    let file = HSTRING::from(file);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpClass: class,
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.unwrap();
}

#[test]
fn abrir_con() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let set = |t: &Tessera, photos: bool, notes: bool| {
        let tools = format!("[tools]\nphotos = {photos}\nnotepad = {notes}\n");
        std::fs::write(t.dir.join("tessera.toml"), format!("{DEFAULT}\n{tools}")).unwrap();
        t.ask("reload");
    };
    openers::leave().unwrap();
    let before = opened();
    // Una versión anterior decía que eran suyos todos, y por eso estos se quedaban sin programa.
    for (t, id) in [(".ini", "Tessera.Datos"), (".log", "Tessera.Texto")] {
        let add = |key: &str, value: &[&str]| {
            let key = format!(r"HKCU\Software\Classes\{key}");
            assert!(Command::new("reg").args(["add", &key, "/f"]).args(value).status().unwrap().success());
        };
        add(&format!(r"{id}\shell\open\command"), &["/ve", "/d", "notepad %1"]);
        add(&format!(r"{t}\OpenWithProgids"), &["/v", id, "/d", ""]);
        assert!(before.contains_key(t) && !opened().contains_key(t), "{t}: {:?}", opened());
    }

    let t = Tessera::start(DEFAULT);
    until("en las listas", || offered(".rw2") && offered_for_text(".nfo") && known() == [true; 2]);
    no_quita_nada(&before);
    assert_eq!(named(".jpg", "tessera-fotos.exe").unwrap(), "Fotos de Tessera");
    assert_eq!(named(".txt", "tessera-notas.exe").unwrap(), "Bloc de notas de Tessera");
    assert!([".jpg", ".png", ".heic", ".webp", ".cr2"].iter().all(|k| offered(k)));
    assert!([".txt", ".mp4"].iter().all(|k| !offered(k)));
    assert!([".txt", ".log", ".ini", ".md", ".json"].iter().all(|k| offered_for_text(k)));
    // Los que nadie sabe abrir también son para él, si se buscan todos.
    println!("para uno cualquiera: {:?}", [".xyz", ".bat", ".mp4"].map(|k| named(k, "tessera-notas.exe")));

    fotos(&t);
    textos(&t);

    set(&t, false, true);
    until("sin las fotos", || !offered(".jpg") && known() == [false, true]);
    assert!(offered_for_text(".txt"));
    set(&t, true, false);
    until("sin los textos", || offered(".rw2") && !offered_for_text(".txt") && known() == [true, false]);
    set(&t, true, true);
    until("los dos otra vez", || offered(".rw2") && offered_for_text(".nfo"));
    assert!(Command::new(exe("tesserac.exe")).arg("restore").status().unwrap().success());
    assert!(!offered(".jpg") && !offered_for_text(".txt") && known() == [false; 2]);
    assert_eq!(opened(), before);
    let classes = ["Tessera.Foto", "Tessera.Texto", "Tessera.Datos", r"Applications\tessera-notas.exe"];
    for key in classes.map(|c| format!(r"Classes\{c}")).iter().map(String::as_str).chain(["Tessera"]) {
        assert!(!has(&format!(r"HKCU\Software\{key}"), &[]), "queda {key}");
    }
}

fn fotos(t: &Tessera) {
    let photo = t.dir.join("una foto.jpg");
    std::fs::write(&photo, "nada").unwrap();
    open_with(&photo, w!("Tessera.Foto"));
    until("la foto", || find(FOTOS).is_some());
    until("es esa", || {
        let view = view_of(find(FOTOS).unwrap(), &t.dir, "fotos");
        view["name"] == "una foto.jpg" && view["place"] == json!([1, 1])
    });
    assert_eq!(win::pid(win::hwnd(find(FOTOS).unwrap())), win::pid(win::hwnd(front())), "no sale delante");
    // En la barra, con ese mismo nombre y no con el de su ejecutable.
    until("en la barra", || {
        let state = t.ask("query state");
        state["apps"].as_array().unwrap().iter().any(|a| a["name"] == "Fotos de Tessera")
    });
    gone(FOTOS);
}

fn textos(t: &Tessera) {
    let names = |h: isize| {
        let v = view_of(h, &t.dir, "notas");
        v["tabs"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    // Tres a la vez, como al elegirlos y pulsar Intro: Windows abre el programa una vez por cada uno.
    let files = ["uno.txt", "dos.ini", "tres.md"].map(|n| t.dir.join(n));
    for f in &files {
        std::fs::write(f, "algo").unwrap();
        let class = if f.extension().unwrap() == "txt" { w!("Tessera.Texto") } else { w!("Tessera.Datos") };
        open_with(f, class);
    }
    until("los tres", || find(NOTAS).is_some_and(|h| names(h).len() == 3));
    let h = find(NOTAS).unwrap();
    println!("se abren {:?}", names(h));
    let all = win::top_level().into_iter().filter(|h| win::class(*h) == NOTAS).count();
    assert_eq!((all, front()), (1, h), "en una sola ventana, y delante");
    // En la barra, con el nombre del de Windows, al que sustituye en Tessera.
    let named = || {
        let state = t.ask("query state");
        let all = state["apps"].as_array().unwrap();
        all.iter().find(|a| a["windows"].as_array().unwrap().contains(&h.into())).map(|a| a["name"].clone())
    };
    until("en la barra", || named().is_some());
    println!("en la barra: {:?}", named());
    assert!(named().is_some_and(|n| n == "Notepad" || n == "Bloc de notas"));
    gone(NOTAS);

    // Desde el inicio, por su nombre.
    tap(VK_LWIN);
    until("inicio", || t.ask("query state")["panel"].as_i64().is_some_and(|p| p as isize == front()));
    write("notepad");
    wait(500);
    capture("notas-inicio");
    tap(VK_RETURN);
    until("su ventana", || find(NOTAS).is_some_and(|h| h == front()));
    assert!(find("Notepad").is_none());
    gone(NOTAS);
}
