//! Lo que cuesta abrir una carpeta, ir de una a otra, recorrerla y tenerla quieta, al lado del Explorador de Windows:
//! las mismas carpetas, en ventanas iguales. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// Cuántos archivos hay en cada carpeta. Se elige con la primera letra.
const FOLDERS: [(&str, VIRTUAL_KEY, usize); 3] = [("cien", VK_C, 100), ("mil", VK_M, 1000), ("diez mil", VK_D, 10_000)];
const TIMES: usize = 5;

/// Los dos que se comparan.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Who {
    Tessera,
    Windows,
}

/// Lo que cuesta algo: cuándo se ve, cuándo deja de cambiar la pantalla y lo que trabajan entre todos los programas,
/// en milisegundos.
#[derive(Clone, Copy, Debug)]
struct Took {
    seen: f64,
    done: f64,
    work: f64,
}

/// Lo de cada carpeta.
#[derive(Debug)]
struct Costs {
    open: Took,
    go: Took,
    wheel: f64,
    still: f64,
    ram: f64,
}

impl Who {
    fn exe(self) -> &'static str {
        if self == Self::Tessera { "tessera-explorador.exe" } else { "explorer.exe" }
    }

    fn class(self) -> &'static str {
        if self == Self::Tessera { EXPLORADOR } else { "CabinetWClass" }
    }

    fn open(self, folder: &Path) {
        if self == Self::Tessera {
            drop(Command::new(exe(self.exe())).arg(folder).spawn().unwrap());
        } else {
            unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(folder), None, None, SW_SHOWNORMAL) };
        }
    }

    /// Sus procesos.
    fn pids(self) -> Vec<u32> {
        let is = |pid: &u32| win::path_of(*pid).rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case(self.exe()));
        everyone().into_keys().filter(is).collect()
    }

    fn ram(self) -> f64 {
        self.pids().into_iter().filter_map(try_memory).sum()
    }

    fn shut(self) {
        while let Some(h) = find(self.class()) {
            close(h);
            until("cerrada", || find(self.class()) != Some(h));
        }
        calm();
    }
}

/// Lo que ha trabajado cada uno desde entonces, menos la propia prueba.
fn since(before: &BTreeMap<u32, (f64, f64)>) -> Vec<(u32, f64)> {
    let now = everyone().into_iter().filter(|(pid, _)| *pid != std::process::id());
    now.map(|(pid, (ms, _))| (pid, ms - before.get(&pid).map_or(0.0, |b| b.0))).collect()
}

fn work(before: &BTreeMap<u32, (f64, f64)>) -> f64 {
    since(before).iter().map(|(_, ms)| ms).sum()
}

/// Espera a que no haya nadie trabajando. A veces Windows se pone con algo suyo durante un minuto, y no es de ninguno de
/// los dos. En toda la prueba, cinco minutos como mucho.
fn calm() {
    static PATIENCE: AtomicI32 = AtomicI32::new(300);
    loop {
        let before = everyone();
        wait(1000);
        let all = since(&before);
        let (pid, ms) = *all.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        if all.iter().map(|(_, ms)| ms).sum::<f64>() < 150.0 || PATIENCE.fetch_sub(1, Ordering::Relaxed) <= 0 {
            return;
        }
        let name = win::path_of(pid);
        println!("trabajando: {name}, {ms:.0} ms en un segundo");
        assert!(ms < 150.0 || !name.ends_with(Who::Tessera.exe()), "el nuestro no se está quieto");
    }
}

/// Hace algo y mira la pantalla hasta que deja de cambiar.
fn watch(act: impl FnOnce()) -> Took {
    let area = win::screens()[0].work;
    let area = Rect::new(area.x, area.y, area.w, area.h - 2);
    let (was, before, start) = (snap(), everyone(), Instant::now());
    act();
    let ms = || start.elapsed().as_secs_f64() * 1000.0;
    let (mut now, mut seen, mut done) = (was.clone(), None, 0.0);
    while seen.is_none() || ms() - done < 700.0 {
        assert!(ms() < 60_000.0, "no acaba");
        let next = snap();
        if seen.is_none() && changed(&was, &next, area) > 0.01 {
            seen = Some(ms());
        }
        if changed(&now, &next, area) > 0.0003 {
            done = ms();
        }
        now = next;
    }
    // Lo que se queda haciendo después también cuenta.
    wait(3000_u64.saturating_sub(ms() as u64));
    Took { seen: seen.unwrap(), done, work: work(&before) }
}

/// Recorre la carpeta con la rueda.
fn roll() -> f64 {
    glide((500, 400));
    calm();
    let before = everyone();
    for i in 0..80 {
        wheel(if i < 60 { -1.0 } else { 1.0 });
        wait(16);
    }
    wait(700);
    let took = work(&before);
    let _ = unsafe { SetCursorPos(2, 2) };
    took
}

/// Lo de en medio: una vez puede pillar a Windows con otra tarea.
fn middle<T>(all: &[T], of: fn(&T) -> f64) -> f64 {
    let mut all: Vec<f64> = all.iter().map(of).collect();
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

fn usual(all: &[Took]) -> Took {
    Took { seen: middle(all, |t| t.seen), done: middle(all, |t| t.done), work: middle(all, |t| t.work) }
}

fn measure(who: Who, root: &Path) -> Vec<Costs> {
    let none = who.ram();
    // En el mismo sitio y del mismo tamaño.
    let place = || unsafe { MoveWindow(hwnd(find(who.class()).unwrap()), 60, 20, 900, 640, true) }.unwrap();
    let mut opened = vec![];
    for (name, ..) in FOLDERS {
        let (mut times, mut wheels) = (vec![], vec![]);
        for _ in 0..TIMES {
            times.push(watch(|| who.open(&root.join(name))));
            place();
            wheels.push(roll());
            who.shut();
        }
        println!("{who:?}, «{name}»: abrir {times:.0?}; rueda {wheels:.0?}");
        who.open(&root.join(name));
        until("la ventana", || find(who.class()).is_some());
        place();
        // Los auxiliares se van solos.
        wait(14_000);
        let (ram, pids) = (who.ram() - none, who.pids());
        let all = || pids.iter().filter_map(|p| try_cpu(*p)).sum::<f64>();
        let before = all();
        wait(10_000);
        let still = (all() - before) / 100.0;
        capture(&format!("consumo-{who:?}-{name}"));
        who.shut();
        opened.push((usual(&times), middle(&wheels, |w| *w), still, ram));
    }
    // De una a otra en la misma ventana, con el teclado.
    who.open(root);
    until("la ventana", || find(who.class()).is_some_and(|h| front() == h));
    place();
    wait(3000);
    let mut costs = vec![];
    for ((name, letter, _), (open, wheel, still, ram)) in FOLDERS.into_iter().zip(opened) {
        let mut times = vec![];
        for _ in 0..TIMES {
            tap(letter);
            calm();
            times.push(watch(|| tap(VK_RETURN)));
            chord(&[VK_MENU, VK_UP]);
            wait(1500);
        }
        println!("{who:?}, a «{name}»: {times:.0?}");
        costs.push(Costs { open, go: usual(&times), wheel, still, ram });
    }
    who.shut();
    println!("{who:?}, al cerrarla: {:.1} MB más que antes de abrirla", who.ram() - none);
    costs
}

#[test]
fn cumple_las_metas() {
    let dir = Place::new("explorador-consumo");
    let root = dir.folder("raiz");
    let kinds = ["txt", "jpg", "pdf", "zip", "docx", "mp3", "html", "png", "rs", "exe"];
    for (name, _, many) in FOLDERS {
        std::fs::create_dir_all(root.join(name)).unwrap();
        for i in 0..many {
            let file = root.join(name).join(format!("archivo {i:05}.{}", kinds[i % 10]));
            std::fs::write(file, vec![b'a'; i % 300]).unwrap();
        }
    }
    // Sin tarjeta gráfica, un efecto de Windows lo pinta el procesador, y se mediría eso.
    usual_effects();
    let _ = unsafe { SetCursorPos(2, 2) };
    let back = backdrop();
    calm();

    let ours = measure(Who::Tessera, &root);
    let theirs = measure(Who::Windows, &root);
    close(back);
    let line = |c: &Costs| {
        let took = |t: &Took| format!("{:.0}-{:.0} ms y {:.0} de trabajo", t.seen, t.done, t.work);
        let (open, go) = (took(&c.open), took(&c.go));
        format!("abrir {open}; ir {go}; rueda {:.0}; quieta {:.3} % y {:.1} MB", c.wheel, c.still, c.ram)
    };
    for ((name, ..), (a, b)) in FOLDERS.iter().zip(ours.iter().zip(&theirs)) {
        println!("«{name}»\n  Tessera: {}\n  Windows: {}", line(a), line(b));
    }
    for (a, b) in ours.iter().zip(&theirs) {
        // Solo tiene sentido que ocupe su lugar si gasta menos.
        assert!(a.open.seen < b.open.seen, "{a:?} {b:?}");
        for (a, b) in [(a.open, b.open), (a.go, b.go)] {
            assert!(a.done < b.done && a.work < b.work, "{a:?} {b:?}");
        }
        assert!(a.wheel < b.wheel && a.ram < b.ram, "{a:?} {b:?}");
        assert!(a.still <= 0.03 && a.ram <= 15.0, "{a:?}");
    }
    // Al cerrarla no queda nada.
    until_ms(20_000, "sin procesos", || Who::Tessera.pids().is_empty());
    std::fs::remove_dir_all(&dir.0).unwrap();
}
