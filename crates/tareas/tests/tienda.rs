//! Las aplicaciones de la Tienda que se abren con la sesión, en la página Inicio.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::Value;
use std::time::SystemTime;
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::HSTRING;

const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
/// La única que trae la máquina de las pruebas.
const TERMINAL: &str = r"Microsoft.WindowsTerminal_8wekyb3d8bbwe\StartTerminalOnLoginTask";
/// Lo que Windows guarda de cada una.
const VALUES: [(&str, REG_VALUE_TYPE); 4] = [
    ("State", REG_DWORD),
    ("UserEnabledStartupOnce", REG_DWORD),
    ("ShowNotification", REG_DWORD),
    ("LastDisabledTime", REG_QWORD),
];

fn key(task: &str) -> HSTRING {
    HSTRING::from(format!(r"{STORE}\{task}"))
}

fn value(task: &str, name: &str) -> Option<u64> {
    let (mut v, mut n) = (0u64, 8u32);
    let kinds = RRF_RT_REG_DWORD | RRF_RT_REG_QWORD;
    let to = Some((&raw mut v).cast());
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(task), &HSTRING::from(name), kinds, None, to, Some(&mut n)) };
    (r == ERROR_SUCCESS).then_some(v)
}

/// Sin nada, la quita.
fn set(task: &str, name: &str, v: Option<u64>) {
    let (key, text) = (key(task), HSTRING::from(name));
    let kind = VALUES.iter().find(|k| k.0 == name).unwrap().1;
    let Some(v) = v else {
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &text) };
        return;
    };
    let (bytes, long) = (v.to_le_bytes(), if kind == REG_QWORD { 8 } else { 4 });
    let from = Some(bytes.as_ptr().cast());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &text, kind.0, from, long) }.ok().unwrap();
}

/// Deja todo como estaba, también si la prueba falla.
struct Kept {
    terminal: Vec<Option<u64>>,
    ghosts: [String; 2],
}

impl Drop for Kept {
    fn drop(&mut self) {
        for ((name, _), v) in VALUES.iter().zip(&self.terminal) {
            set(TERMINAL, name, *v);
        }
        for g in &self.ghosts {
            // De la que no está instalada sobra también la de la aplicación.
            let whole = if g.starts_with("Tessera") { g.split('\\').next().unwrap() } else { g };
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &key(whole)) };
        }
    }
}

#[test]
fn las_de_la_tienda() {
    let me = std::process::id();
    let kept = Kept {
        terminal: VALUES.iter().map(|(name, _)| value(TERMINAL, name)).collect(),
        // Una que su aplicación ya no tiene, y la de una aplicación que ya no está.
        ghosts: [
            format!(r"Microsoft.WindowsTerminal_8wekyb3d8bbwe\TesseraPrueba{me}"),
            format!(r"Tessera.Prueba{me}_8wekyb3d8bbwe\Una"),
        ],
    };
    assert!(kept.terminal[0].is_some(), "sin la Terminal hace falta otra de la Tienda que se abra con la sesión");
    // Como la deja Windows al instalarla.
    for ((name, _), v) in VALUES.iter().zip([Some(0), Some(0), Some(1), None]) {
        set(TERMINAL, name, v);
    }
    for g in &kept.ghosts {
        set(g, "State", Some(2));
    }

    let t = Tareas::start(DEFAULT);
    until("al frente", || front() == t.hwnd);
    chord(&[VK_CONTROL, VK_4]);
    until("inicio", || t.view()["page"] == "startup");
    let named = |what: &str| -> Vec<Value> {
        let all = t.view()["entries"].as_array().cloned().unwrap_or_default();
        all.into_iter().filter(|e| e["name"].as_str().unwrap().contains(what)).collect()
    };
    println!("{}", t.view()["entries"]);
    wait(400);
    capture("t-tienda");
    assert_eq!((named("Terminal").len(), named("Prueba").len()), (1, 0));
    let terminal = || named("Terminal").pop().unwrap_or_default();
    assert_eq!(terminal()["on"], false);

    // Lo que queda es lo mismo que cuando se cambia en Configuración.
    let press = || {
        let (x, y) = rect(&terminal()["rect"]).center();
        click(x, y);
    };
    press();
    until("encendida", || terminal()["on"] == true);
    let left = || VALUES.map(|(name, _)| value(TERMINAL, name));
    assert_eq!(left(), [Some(2), Some(1), None, None]);
    press();
    until("apagada", || terminal()["on"] == false);
    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let [state, once, first, when] = left();
    assert_eq!((state, once, first), (Some(1), Some(1), None));
    assert!(when.is_some_and(|w| w <= now && now - w < 60), "{when:?} y son las {now}");

    // Lo que decide una directiva se enseña, pero no se puede tocar.
    for (state, on) in [(4, true), (3, false)] {
        set(TERMINAL, "State", Some(state));
        tap(VK_F5);
        until("de una directiva", || terminal()["on"] == on && terminal()["rect"].is_null());
    }

    // Se desinstala con la lista a la vista: no se vuelve a crear lo suyo.
    set(TERMINAL, "State", Some(1));
    tap(VK_F5);
    until("otra vez", || !terminal()["rect"].is_null());
    let (x, y) = rect(&terminal()["rect"]).center();
    set(TERMINAL, "State", None);
    click(x, y);
    until("fuera de la lista", || named("Terminal").is_empty());
    assert_eq!((value(TERMINAL, "State"), value(TERMINAL, "LastDisabledTime")), (None, when));
    println!("{}", t.view()["note"]);
}
