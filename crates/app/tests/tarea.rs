//! Abierto como lo abre una persona, Tessera es un solo proceso: el Programador de tareas
//! de Windows vigila por si se cierra a la fuerza. Usa la tarea y las carpetas de verdad,
//! así que solo se hace en la integración continua.
#![cfg(windows)]

mod comun;

use comun::*;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Instant;
use tessera_app::ipc::request;
use tessera_app::win::{self, id};
use tessera_app::{guard, helper};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Los procesos de Tessera: número y con qué orden se abrió.
fn processes() -> Vec<(u32, String)> {
    let script =
        "Get-CimInstance Win32_Process -Filter \"Name='tessera.exe'\" | % { \"$($_.ProcessId) $($_.CommandLine)\" }";
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines().filter_map(|l| l.split_once(' ')).map(|(p, c)| (p.parse().unwrap(), c.to_string())).collect()
}

fn task_name() -> String {
    format!("Tessera-{}", win::user_sid().unwrap())
}

/// Un proceso que no se queda preguntando algo si la prueba falla.
struct Held(Child);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Lo abre como al pulsar su icono: ese proceso pide a la tarea que lo abra, y termina.
fn start(exe: &Path) {
    let began = Instant::now();
    let mut p = Held(Command::new(exe).spawn().unwrap());
    until("se abre sin preguntar nada", || p.0.try_wait().unwrap().is_some());
    assert!(p.0.wait().unwrap().success());
    println!("abierto en {:?}", began.elapsed());
    until("en marcha", || request("query state").is_ok());
}

fn kill(more: &[&str]) {
    let pid = processes()[0].0.to_string();
    Command::new("taskkill").args(["/F", "/PID", &pid]).args(more).status().unwrap();
}

/// Lo que se usa de verdad se quita al acabar, vaya bien o mal.
struct Clean(Vec<PathBuf>);

impl Drop for Clean {
    fn drop(&mut self) {
        let _ = request("quit");
        wait(1500);
        for dir in &self.0 {
            println!("--- {}\n{}", dir.display(), std::fs::read_to_string(dir.join("tessera.log")).unwrap_or_default());
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = guard::remove_task();
        let _ = helper::remove();
    }
}

#[test]
fn un_solo_proceso_que_windows_vigila() {
    if std::env::var_os("CI").is_none() {
        println!("solo en la integración continua");
        return;
    }
    let base = |v: &str| PathBuf::from(std::env::var_os(v).unwrap()).join("Tessera");
    let _clean = Clean(vec![base("LOCALAPPDATA"), base("APPDATA")]);
    let exe = Path::new(env!("CARGO_BIN_EXE_tessera"));
    let bar = || win::taskbar().is_some_and(|h| visible(id(h)));
    let find = |class: &str| win::top_level().into_iter().find(|h| win::class(*h) == class).map(id);

    let keys = "[keys]\n\"ctrl+alt+shift+f9\" = \"exec notepad.exe\"";
    std::fs::create_dir_all(base("APPDATA")).unwrap();
    std::fs::write(base("APPDATA").join("tessera.toml"), DEFAULT.replacen("[keys]", keys, 1)).unwrap();
    // La primera vez, sin elevar, crea la tarea. Con la cuenta «Administrador» de Windows, que
    // es la de la máquina de pruebas, haría falta además estar en su grupo.
    let _ = guard::remove_task();
    // Mientras se abre se sigue usando otro programa, y Windows no deja que nadie más se ponga delante.
    let busy = open("ocupada", Shape { color: 0x181410, ..NORMAL });
    until("la ocupada", || front() == busy);
    let (x, y) = win::window_rect(win::hwnd(busy)).unwrap().center();
    unsafe { SetCursorPos(x, y) }.unwrap();
    spawn_limited(exe.to_str().unwrap());
    press(MOUSEEVENTF_LEFTDOWN);
    press(MOUSEEVENTF_LEFTUP);
    until("en marcha", || request("query state").is_ok());
    // Ofrece una vez ocupar el lugar de las herramientas de Windows.
    let question = || find("#32770").filter(|h| win::title(win::hwnd(*h)) == "Tessera");
    until("la pregunta", || question().is_some());
    // Y se ve: es casi blanca, y las de debajo, casi negras.
    let shown = Instant::now();
    until("la pregunta a la vista", || {
        let r = question().and_then(|h| win::visible_rect(win::hwnd(h))).unwrap();
        lightness(r.inset(20)) > 170
    });
    println!("a la vista a los {:?}", shown.elapsed());
    capture("t-ofrece");
    close(busy);
    let answer = |with: MESSAGEBOX_RESULT| {
        let with = WPARAM(with.0 as usize);
        let _ = unsafe { PostMessageW(question().map(win::hwnd), WM_COMMAND, with, LPARAM(0)) };
        until("contestada", || question().is_none());
    };
    answer(IDNO);
    wait(3000);
    let all = processes();
    println!("{all:?} {}", request("query stats").unwrap()["data"]);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(all[0].1.ends_with("--tarea"), "{all:?}");
    // Las dos siguientes pregunta por las fotos y por los textos: nunca dos cosas seguidas.
    for what in ["fotos", "textos"] {
        let mut again = Held(Command::new(exe).spawn().unwrap());
        until(what, || question().is_some());
        wait(500);
        capture(&format!("t-{what}"));
        let text = text_of(unsafe { GetDlgItem(question().map(win::hwnd), 0xFFFF) }.unwrap());
        let about = if what == "fotos" { "«Fotos de Tessera»" } else { "«Bloc de notas de Tessera»" };
        assert!(text.contains(about), "{text}");
        answer(IDNO);
        assert!(again.0.wait().unwrap().success());
    }
    // Y ya no hay más: volver a abrirlo no hace nada.
    start(exe);
    assert_eq!(processes(), all);
    // Abierto así también puede quedarse con el teclado.
    let panel = || request("query state").unwrap()["data"]["panel"].as_i64().map(|p| p as isize);
    tap(VK_LWIN);
    until("inicio", || panel().is_some_and(|p| p == front()));
    wait(500);
    capture("t-inicio");
    tap(VK_ESCAPE);
    until("inicio cerrado", || panel().is_none());
    // Mantenida enseña los atajos hasta que se suelta. Un teclado repite la que se mantiene.
    let sheet = || request("query state").unwrap()["data"]["shows"]["keys"] == true;
    let hold = || {
        (0..40).for_each(|_| key(VK_LWIN, true));
        until("hoja de atajos", sheet);
    };
    // El menú Inicio de Windows y su búsqueda.
    let windows = || win::class(win::hwnd(front())) == "Windows.UI.Core.CoreWindow";
    hold();
    wait(300);
    capture("t-hoja");
    key(VK_LWIN, false);
    until("se va al soltarla", || panel().is_none());
    wait(1000);
    assert!(panel().is_none() && !windows(), "ni se abre el inicio ni el de Windows");
    // Con la hoja a la vista se puede usar uno de ellos.
    hold();
    tap(VK_A);
    until("otro panel en vez de la hoja", || panel().is_some() && !sheet());
    key(VK_LWIN, false);
    wait(1000);
    assert!(panel().is_some_and(|p| p == front()), "sigue a la vista");
    tap(VK_ESCAPE);
    until("cerrado", || panel().is_none());

    // A la fuerza, con una ventana en otro escritorio y la barra de Windows quitada: todo
    // vuelve a su sitio, y un programa abierto desde Tessera sigue.
    let (a, b) = (window("una", false), window("otra", false));
    until("las dos", || visible(a) && visible(b) && front() == b && !bar());
    wait(700);
    chord(&[VK_CONTROL, VK_MENU, VK_SHIFT, VK_F9]);
    until("bloc de notas", || find("Notepad").is_some());
    let note = find("Notepad").unwrap();
    // Se pone delante cuando acaba de cargar, no al enseñarse.
    wait(1500);
    for (i, tree) in [&[] as &[&str], &["/T"]].into_iter().enumerate() {
        until("la otra delante", || {
            win::to_front(win::hwnd(b));
            front() == b
        });
        wait(300);
        request("send 2").unwrap();
        until("oculta", || !visible(b));
        wait(500);
        let began = Instant::now();
        kill(tree);
        until("todo de vuelta", || visible(b) && visible(a) && bar());
        println!("de vuelta a los {:?}", began.elapsed());
        until("sin procesos", || processes().is_empty());
        wait(3000);
        assert!(visible(note), "lo abierto desde Tessera sigue: {i}");
        start(exe);
        until("en su sitio otra vez", || !bar());
        wait(1500);
    }

    // Una copia nueva ocupa el lugar de la otra, y sigue siendo un solo proceso.
    let copy = exe.with_file_name("nueva").join("tessera.exe");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(exe, &copy).unwrap();
    start(&copy);
    wait(3000);
    let all = processes();
    assert!(all.len() == 1 && all[0].1.contains("nueva"), "{all:?}");
    assert!(!bar());

    // Si el ayudante de administrador es de la 0.3, se ofrece el nuevo una sola vez.
    let old = PathBuf::from(std::env::var_os("ProgramFiles").unwrap()).join("Tessera").join("ayudante.exe");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "").unwrap();
    let asks = |answer: MESSAGEBOX_RESULT| {
        let mut p = Command::new(&copy).spawn().unwrap();
        let mut asked = false;
        until("termina", || {
            let mine = |h: &HWND| win::pid(*h) == p.id() && win::class(*h) == "#32770";
            if let Some(h) = win::top_level().into_iter().find(mine).filter(|_| !asked) {
                wait(500);
                capture("t-pregunta");
                asked = true;
                unsafe { PostMessageW(Some(h), WM_COMMAND, WPARAM(answer.0 as usize), LPARAM(0)) }.unwrap();
            }
            p.try_wait().unwrap().is_some()
        });
        asked
    };
    assert!(asks(IDNO) && helper::outdated());
    assert!(!asks(IDNO), "ya se preguntó");
    std::fs::remove_file(base("LOCALAPPDATA").join("ayudante.json")).unwrap();
    assert!(asks(IDYES) && helper::installed() && !helper::outdated() && !old.exists());
    helper::remove().unwrap();
    assert_eq!(processes().len(), 1);

    // Al salir no queda ningún proceso, tampoco el repaso; y al dejarlo todo como estaba,
    // tampoco la tarea ni el inicio con Windows.
    let task = || Command::new("schtasks").args(["/query", "/tn", &task_name()]).status().unwrap().success();
    let run = || {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        Command::new("reg").args(["query", key, "/v", "Tessera"]).status().unwrap().success()
    };
    let cli = |line: &[&str]| Command::new(env!("CARGO_BIN_EXE_tesserac")).args(line).status().unwrap().success();
    assert!(cli(&["autostart", "on"]) && run() && task());
    assert!(cli(&["restore"]));
    until("cerrada", || processes().is_empty() && bar());
    assert!(!run() && !task());
    [a, b, note].into_iter().for_each(close);
}
