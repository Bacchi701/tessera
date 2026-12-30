//! Lo que tardan en verse y lo que gastan el centro de control y los avisos, al lado de los de Windows y en
//! la misma máquina, con los mismos avisos. Falla si los de Tessera gastan más. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

mod comun;
#[path = "comun/toasts.rs"]
mod toasts;

use comun::*;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::process::Command;
use std::time::Instant;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use toasts::*;
use windows::UI::Notifications::Management::UserNotificationListener;
use windows::UI::Notifications::NotificationKinds;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Los procesos que enseñan los paneles.
const THEIRS: [&str; 5] =
    ["ShellHost.exe", "ShellExperienceHost.exe", "RuntimeBroker.exe", "explorer.exe", "sihost.exe"];
const OURS: [&str; 1] = ["tessera.exe"];
/// El de Tessera que le pregunta a Windows, que ya no está al acabar.
const SIDE: &str = "auxiliar";
/// Quienes trabajan para unos y para otros; los servicios de Windows, por su nombre. Lo que hagan los demás a
/// la vez, como buscar actualizaciones, no es de abrirlos.
const BOTH: [&str; 9] = [
    "ctfmon.exe",
    "RpcSs",
    "DcomLaunch",
    "StateRepository",
    "UserManager",
    "WpnUserService",
    "NPSMSvc",
    "netprofm",
    "camsvc",
];
const DWM: &str = "dwm.exe";
/// Los avisos que se le ponen a cada uno de los dos programas: los de un rato, y los más que guarda Windows.
const FEW: u32 = 3;
const MOST: u32 = 20;

type All = BTreeMap<u32, (f64, f64)>;

/// Lo que cuesta abrir un panel, dejarlo un rato y cerrarlo.
#[derive(Debug)]
struct Look {
    /// Milisegundos hasta que se ve, y hasta que ya no se mueve.
    seen: f64,
    done: f64,
    /// Milisegundos de procesador de cada uno.
    work: BTreeMap<String, f64>,
    /// MB de los que lo enseñan, abierto y ya cerrado.
    open: f64,
    left: f64,
}

impl Look {
    /// De todos menos del que compone la pantalla.
    fn cpu(&self) -> f64 {
        self.work.iter().filter(|w| w.0 != DWM).map(|w| w.1).sum()
    }

    fn whole(&self) -> f64 {
        self.work.values().sum()
    }
}

fn name(pid: u32) -> String {
    win::path_of(pid).rsplit('\\').next().unwrap_or_default().to_string()
}

fn weigh(names: &[&str]) -> f64 {
    everyone().iter().filter(|(p, _)| names.contains(&name(**p).as_str())).map(|(_, a)| a.1).sum()
}

/// Los servicios de Windows que lleva cada proceso.
fn services() -> BTreeMap<u32, Vec<String>> {
    let ask = ["/svc", "/nh", "/fo", "csv", "/fi", "imagename eq svchost.exe"];
    let all = Command::new("tasklist").args(ask).output().unwrap();
    let line = |l: &str| {
        let (_, l) = l.trim_matches('"').split_once("\",\"")?;
        let (pid, names) = l.split_once("\",\"")?;
        // Los de cada usuario llevan detrás un número.
        Some((pid.parse().ok()?, names.split(',').map(|n| n.split('_').next().unwrap().into()).collect()))
    };
    String::from_utf8_lossy(&all.stdout).lines().filter_map(line).collect()
}

/// Lo que ha hecho cada uno de los que cuentan, entre la primera vez que se miró y la última en que estaba.
fn work(all: &[All], side: Option<u32>) -> BTreeMap<String, f64> {
    let (mut by, services) = (BTreeMap::new(), services());
    let last: All = all.iter().flatten().map(|(p, a)| (*p, *a)).collect();
    for (p, now) in last {
        let names =
            if Some(p) == side { vec![SIDE.into()] } else { services.get(&p).cloned().unwrap_or(vec![name(p)]) };
        let counts = |n: &String| [&THEIRS[..], &OURS, &BOTH, &[SIDE, DWM]].iter().any(|l| l.contains(&n.as_str()));
        if let Some(name) = names.into_iter().find(counts) {
            *by.entry(name).or_default() += now.0 - all[0].get(&p).map_or(0.0, |a| a.0);
        }
    }
    by
}

/// `side`, el proceso que ayuda a enseñarlo y que se irá con él.
fn look(key: VIRTUAL_KEY, names: &[&str], side: &dyn Fn() -> Option<u32>) -> Look {
    let s = win::screens()[0].work;
    let zone = Rect::new(s.right() - 330, s.bottom() - 330, 300, 300);
    let whole = Rect::new(zone.x, s.y + 10, zone.w, zone.bottom() - s.y - 10);
    let (was, mut all) = (snap(), vec![everyone()]);
    let start = Instant::now();
    let ms = |to: Instant| (to - start).as_secs_f64() * 1000.0;
    chord(&[VK_LWIN, key]);
    let mut now = snap();
    while changed(&was, &now, zone) < 0.3 {
        assert!(start.elapsed().as_secs() < 10, "no se ha abierto con {key:?}");
        now = snap();
    }
    let seen = ms(Instant::now());
    let mut last = Instant::now();
    while last.elapsed().as_millis() < 250 {
        let next = snap();
        if changed(&now, &next, whole) > 0.0005 {
            last = Instant::now();
        }
        now = next;
    }
    wait(4000 - start.elapsed().as_millis().min(4000) as u64);
    let side = side();
    all.push(everyone());
    let open = weigh(names);
    chord(&[VK_LWIN, key]);
    until("cerrado", || changed(&was, &snap(), zone) < 0.1);
    wait(1500);
    all.push(everyone());
    Look { seen, done: ms(last), work: work(&all, side), open, left: weigh(names) }
}

/// Lo abre cuatro veces y se queda con lo que cuesta siempre, sin lo que en una de ellas haya hecho otro por
/// su cuenta. La primera no vale: en Windows cuesta mucho más.
fn cost(what: &str, key: VIRTUAL_KEY, names: &[&str], side: &dyn Fn() -> Option<u32>) -> Look {
    let before = weigh(names);
    let mut all: Vec<_> = (0..4).map(|_| look(key, names, side)).collect();
    let first = all.remove(0);
    println!("{what}, la primera vez: {first:.0?}");
    let least = |of: &dyn Fn(&Look) -> f64| all.iter().map(of).fold(f64::MAX, f64::min);
    let always = |n: &String| least(&|l| l.work.get(n).copied().unwrap_or_default());
    let l = Look {
        seen: least(&|l| l.seen),
        done: least(&|l| l.done),
        work: all[0].work.keys().map(|n| (n.clone(), always(n))).filter(|w| w.1 >= 0.5).collect(),
        open: least(&|l| l.open) - before,
        left: least(&|l| l.left) - before,
    };
    println!("{what}, después: {l:.1?}; {:.0} ms, y con el que compone la pantalla {:.0}\n", l.cpu(), l.whole());
    l
}

fn animated(on: bool) -> bool {
    let mut was = windows::core::BOOL::default();
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut was).cast()), Default::default()).unwrap();
        let to = Some(on as usize as *mut c_void);
        SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, to, SPIF_SENDCHANGE).unwrap();
    }
    was.as_bool()
}

/// Deja a Windows con esos avisos de cada uno de los dos programas, y ninguno más: pueden quedar de otras
/// pruebas.
fn fill(each: u32) {
    let own = UserNotificationListener::Current().unwrap();
    let all = || own.GetNotificationsAsync(NotificationKinds::Toast).unwrap().join().unwrap();
    // Quitarlos todos de una vez, Windows solo se lo deja a los programas de su tienda.
    all().into_iter().for_each(|n| own.RemoveNotification(n.Id().unwrap()).unwrap());
    until("sin avisos", || all().Size().unwrap() == 0);
    for i in 0..each {
        notify_quietly("MSEdge", &format!("<text>Aviso {i}</text><text>Lo que dice el aviso número {i}</text>"));
        let other = format!("<text>Otro {i}</text><text>De otro programa</text>");
        notify_quietly("Microsoft.Windows.Explorer", &other);
    }
    until_ms(60_000, "todos los avisos", || all().Size().unwrap() == 2 * each);
}

#[test]
fn gastan_menos_que_los_de_windows() {
    force_effects();
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _allowed = Changed::text(ALLOWED, "Value", "Allow");
    // Los dos, con sus animaciones: en las máquinas de pruebas Windows las trae apagadas, y los suyos no se
    // enteran de que se encienden hasta que arrancan otra vez.
    let was = animated(true);
    for host in ["ShellExperienceHost.exe", "ShellHost.exe"] {
        let _ = Command::new("taskkill").args(["/F", "/IM", host]).output();
    }
    let _ = unsafe { SetCursorPos(2, 2) };
    let b = backdrop();
    fill(FEW);
    wait(3000);
    let none = || None;
    let control = cost("Windows, control", VK_A, &THEIRS, &none);
    let few = cost("Windows, con pocos avisos", VK_N, &THEIRS, &none);
    fill(MOST);
    wait(3000);
    let theirs = [control, few, cost("Windows, con todos los que guarda", VK_N, &THEIRS, &none)];

    let t = Tessera::start(&DEFAULT.replace("[tiling]\nenabled = true", "[tiling]\nenabled = false"));
    until_ms(40_000, "lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    let _ = unsafe { SetCursorPos(2, 2) };
    let side = || t.ask("query state")["shows"]["side"].as_u64().map(|p| p as u32);
    // Lo que tarde en mirar si alguno es nuevo no es de abrirlos.
    wait(12_000);
    let most = cost("Tessera, con todos los que guarda", VK_N, &OURS, &side);
    fill(FEW);
    wait(12_000);
    let few = cost("Tessera, con pocos avisos", VK_N, &OURS, &side);
    let ours = [cost("Tessera, control", VK_A, &OURS, &side), few, most];
    drop(t);
    close(b);
    animated(was);
    for (i, (ours, theirs)) in ours.iter().zip(&theirs).enumerate() {
        // Con todos, a los dos lo que más les cuesta es que Windows se los dé, y en eso empatan. Al dibujarlos,
        // no.
        let less = if i < 2 { ours.cpu() < theirs.cpu() } else { ours.whole() < theirs.whole() };
        assert!(less, "{ours:?}\n{theirs:?}");
        assert!(ours.work[DWM] < 1.5 * theirs.work[DWM], "{ours:?}\n{theirs:?}");
        // La memoria de los de Windows no se compara: puede que ya los hubiera abierto otra prueba.
        assert!(ours.open < 6.0 && ours.left < 1.0, "{ours:?}");
        assert!(ours.seen < 500.0 && ours.done < 1000.0, "{ours:?}");
    }
}
