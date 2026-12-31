//! Lo que la ventana encarga, sin esperar a que acabe: lo que se hace con los archivos y lo que hacen otros programas.

use crate::doer::{self, Doing};
use crate::shell::{self, Order, Said, Task};
use crate::{links, quick};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tessera_app::frame::Waker;
use tessera_app::{log, programs, win};
use tessera_core::browse_menu::Verb;
use tessera_core::browse_work::No;
use tessera_core::deeds::Outcome;
use tessera_core::tab::Place;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{HSTRING, PWSTR, Result};

/// Lo que se espera, al irse, a que empiece lo que se haya encargado.
const LAST: Duration = Duration::from_secs(5);

/// Lo que se sabe después.
#[derive(Debug, PartialEq)]
pub enum Done {
    /// Lo que traía otro programa para ese encargo ya está en el disco, y no hace falta que lo conserve.
    Taken(u64),
    /// En qué ha quedado lo que se ha encargado con ese número y, si solo era un nombre, qué le pasa.
    Did(u64, Outcome, Option<No>),
    /// A qué carpetas llevaban los accesos directos que se han abierto, y desde qué pestaña y sitio.
    Folders((u64, Place), Vec<String>),
    /// Lo que se ha elegido en el menú de Windows y hace el explorador, y de qué carpeta y archivos era el menú.
    Chosen(Verb, String, Vec<String>),
    /// Lo que se ha quitado de los recientes de Windows, o de sus favoritos si se dice. O no se ha podido.
    Forgot(Vec<String>, bool),
    /// Qué no se ha podido hacer, en español y en inglés, y por qué.
    Failed(&'static str, &'static str, String),
}

pub struct Errands {
    heard: (Sender<Done>, Receiver<Done>),
    /// La ventana, a la que se despierta. Antes de que la haya no se encarga nada.
    waker: Option<Waker>,
    /// Se cierra cuando empieza lo último que se ha encargado con los archivos.
    begun: Option<Receiver<()>>,
}

impl Errands {
    pub fn new() -> Self {
        Self { heard: channel(), waker: None, begun: None }
    }

    pub fn tell(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn done(&self) -> Option<Done> {
        self.heard.1.try_recv().ok()
    }

    /// Hace algo en otro hilo, que va diciendo lo que se sepa.
    fn run(&self, work: impl FnOnce(&dyn Fn(Done)) + Send + 'static) {
        let (to, waker) = (self.heard.0.clone(), self.waker);
        let say = move |done| {
            let _ = to.send(done);
            waker.iter().for_each(|w| w.wake());
        };
        if let Err(e) = std::thread::Builder::new().spawn(move || work(&say)) {
            log::line(&format!("explorador: {e}"));
        }
    }

    /// Hace algo con los archivos. `cloud` es la carpeta de la nube.
    pub fn carry(&mut self, id: u64, order: doer::Order, cloud: Option<String>) {
        let (own, begun) = channel();
        let before = self.begun.replace(begun);
        self.run(move |say| {
            // Lo que se pide antes empieza antes: lo siguiente puede contar con ello.
            let _ = before.map(|b| b.recv());
            carry(id, order, cloud.as_deref(), own, say);
        });
    }

    /// Espera a que empiece todo lo que se haya encargado con los archivos. Lo que haga Windows sigue después sin este
    /// programa, y lo demás no.
    pub fn settle(&mut self) {
        let _ = self.begun.take().map(|b| b.recv_timeout(LAST));
    }

    /// Abre unos archivos con su programa. Los accesos directos a carpetas, no: dice a cuáles llevan.
    pub fn open(&self, files: Vec<String>, from: (u64, Place)) {
        self.run(move |say| {
            let (mut folders, mut rest) = (vec![], vec![]);
            for file in files {
                match links::folder(&file) {
                    Some(folder) => folders.push(folder),
                    None => rest.push(file),
                }
            }
            if !rest.is_empty()
                && let Err(e) = programs::open_all(&rest)
            {
                say(Done::Failed("No se ha podido abrir", "It could not be opened", e.to_string()));
            }
            if !folders.is_empty() {
                say(Done::Folders(from, folders));
            }
        });
    }

    /// Abre una consola en una carpeta: la que se diga o, si no, la mejor que haya.
    pub fn console(&self, kind: Option<&'static str>, folder: String) {
        self.run(move |say| {
            let mut why = String::new();
            for (exe, args) in consoles(kind) {
                match start(&exe, args, &folder) {
                    Ok(()) => return,
                    Err(e) => why = e.message(),
                }
            }
            say(Done::Failed("No se ha podido abrir la consola", "The console could not be opened", why));
        });
    }

    /// Que Windows enseñe algo suyo, por delante de esa ventana.
    pub fn shell(&self, task: Task, from: HWND) {
        let order = Order { from: win::id(from), task };
        self.run(move |say| match (shell::ask(&order), order.task) {
            (Said::Chosen(v), Task::Menu { folder, paths, .. }) => say(Done::Chosen(v, folder, paths)),
            (said, Task::Forget { paths, stars }) => {
                say(Done::Forgot(paths, stars));
                if said == Said::Failed {
                    let (es, en) = ("No se ha podido quitar de la lista", "It could not be removed from the list");
                    say(Done::Failed(es, en, String::new()));
                }
            }
            (Said::Failed, task) => {
                let (es, en) = match task {
                    Task::Empty => ("No se ha podido vaciar la Papelera", "The Recycle Bin could not be emptied"),
                    Task::Eject(_) => ("No se ha podido expulsar", "It could not be ejected"),
                    _ => ("Windows no ha podido abrirlo", "Windows could not open it"),
                };
                revive(win::hwnd(order.from));
                say(Done::Failed(es, en, String::new()));
            }
            _ => {}
        });
    }

    /// Abre algo en el explorador de Windows.
    pub fn windows(&self, what: &str) {
        self.launch(programs::explorer(what), "No se ha podido abrir", "It could not be opened");
    }

    /// Enseña qué ocupa una carpeta en el mapa del disco.
    pub fn weigh(&self, folder: String) {
        let (es, en) = ("No se ha podido abrir el mapa del disco", "The disk map could not be opened");
        let mut c = Command::new(programs::DISK.path().unwrap_or_else(|| "tessera-disco.exe".into()));
        c.arg(folder);
        self.launch(c, es, en);
    }

    fn launch(&self, c: Command, es: &'static str, en: &'static str) {
        self.run(move |say| {
            if let Err(e) = spawn(c) {
                say(Done::Failed(es, en, e.to_string()));
            }
        });
    }
}

/// `begun` se suelta en cuanto pueda empezar lo siguiente.
fn carry(id: u64, mut order: doer::Order, cloud: Option<&str>, begun: Sender<()>, say: &dyn Fn(Done)) {
    let is_name = order.job.new_name().is_some();
    let quick::Quick { out, rest, why } = quick::run(order.job, cloud);
    let Some(rest) = rest else { return say(Done::Did(id, out, None)) };
    let nothing = rest.nothing();
    if is_name && why.is_some() {
        // A Windows le pasaría lo mismo, y preguntaría.
        return say(Done::Did(id, out.then(nothing), why));
    }
    order.job = rest;
    let doing = Doing::start(&order);
    drop(begun);
    match doing.and_then(|d| d.end(|| say(Done::Taken(id)))) {
        Ok(next) => say(Done::Did(id, out.then(next), None)),
        Err(e) => {
            log::line(&format!("explorador: no se sabe cómo ha acabado un encargo: {e}"));
            revive(win::hwnd(order.owner));
            let (es, en) = ("Windows no ha acabado lo que se le ha pedido", "Windows did not finish what it was asked");
            say(Done::Did(id, out.then(nothing), None));
            say(Done::Failed(es, en, String::new()));
        }
    }
}

/// Si lo que preguntaba algo delante de una ventana se ha caído, la ha dejado apagada y detrás de otras.
fn revive(owner: HWND) {
    if unsafe { EnableWindow(owner, true) }.as_bool() {
        win::to_front(owner);
    }
}

/// Empieza un programa que no tiene que contestar nada.
pub fn spawn(mut c: Command) -> std::io::Result<Child> {
    let child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    yields(child.id());
    Ok(child)
}

/// Quien ha recibido el clic es este, y así lo que se abre puede ponerse delante.
pub fn yields(program: u32) {
    let _ = unsafe { AllowSetForegroundWindow(program) };
}

/// Las consolas que se prueban, por orden, y con qué se abren.
fn consoles(kind: Option<&str>) -> Vec<(PathBuf, &'static str)> {
    let within = |var: &str, path: &str| std::env::var_os(var).map(|dir| Path::new(&dir).join(path));
    let system = |path: &str| Some(win::windows_dir().join("System32").join(path));
    let apps = |name: &str| within("LOCALAPPDATA", r"Microsoft\WindowsApps").map(|dir| dir.join(name));
    let old = || (system(r"WindowsPowerShell\v1.0\powershell.exe"), "");
    let all = match kind {
        Some("cmd") => vec![(system("cmd.exe"), "")],
        Some("powershell") => vec![old()],
        Some("pwsh") => vec![(within("ProgramFiles", r"PowerShell\7\pwsh.exe"), ""), (apps("pwsh.exe"), "")],
        Some(_) => vec![(apps("wt.exe"), " -d .")],
        None => vec![(apps("wt.exe"), " -d ."), old()],
    };
    all.into_iter().filter_map(|(exe, args)| Some((exe?, args))).collect()
}

/// Empieza un programa en una carpeta, con una consola suya si es de los que la usan.
fn start(exe: &Path, args: &str, folder: &str) -> Result<()> {
    let mut line = win::wide(&format!("\"{}\"{args}", exe.display()));
    let how = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut own = PROCESS_INFORMATION::default();
    let (exe, folder, line) = (HSTRING::from(exe), HSTRING::from(folder), Some(PWSTR(line.as_mut_ptr())));
    unsafe {
        CreateProcessW(&exe, line, None, None, false, CREATE_NEW_CONSOLE, None, &folder, &how, &mut own)?;
        yields(own.dwProcessId);
        let _ = CloseHandle(own.hThread);
        let _ = CloseHandle(own.hProcess);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place;
    use tessera_core::deeds::{Job, Seed};

    fn order(job: Job) -> doer::Order {
        doer::Order { job, gift: None, owner: 0, spanish: true }
    }

    fn wait(e: &Errands) -> Done {
        e.heard.1.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    /// Cada uno necesita lo que ha hecho el de antes, y se cuentan en el mismo orden.
    #[test]
    fn uno_detras_de_otro() {
        let p = place::Place::new("encargos");
        p.file("0", "x");
        let mut e = Errands::new();
        let step = |n: u64| p.pairs(&[(&n.to_string(), &(n + 1).to_string())]);
        (0..200).for_each(|n| e.carry(n, order(Job::Put(step(n))), None));
        e.settle();
        assert_eq!(p.tree(), "200=x");
        for n in 0..200 {
            assert_eq!(wait(&e), Done::Did(n, Outcome { steps: step(n), ..Outcome::default() }, None));
        }
    }

    /// Si lo que no puede ser es el nombre, no se le pide a Windows.
    #[test]
    fn un_nombre_que_no_puede_ser() {
        let p = place::Place::new("nombres encargados");
        p.file("a", "a");
        p.file("b", "b");
        let mut e = Errands::new();
        let rename = |to: &str| Job::Put(p.pairs(&[("a", to)]));
        let left = |names: &[&str]| Outcome { left: p.all(names), ..Outcome::default() };
        for (job, out, why) in [
            (rename("b"), left(&["a"]), No::There),
            (rename("b?"), left(&["a"]), No::Name),
            (Job::Make { path: p.at("a"), seed: Seed::Folder }, left(&[]), No::There),
        ] {
            e.carry(1, order(job), None);
            assert_eq!(wait(&e), Done::Did(1, out, Some(why)));
        }
        assert_eq!(p.tree(), "a=a | b=b");
    }

    /// Con las pruebas dentro, el programa no entiende el encargo, y es como si se cayera.
    #[test]
    fn si_no_contesta() {
        let p = place::Place::new("sin respuesta");
        p.file("a", "a");
        p.folder("c");
        let mut e = Errands::new();
        e.carry(1, order(Job::Copy { paths: p.all(&["a"]), to: p.at("c") }), None);
        assert_eq!(wait(&e), Done::Did(1, Outcome { left: p.all(&["a"]), ..Outcome::default() }, None));
        assert!(matches!(wait(&e), Done::Failed(..)));
        // Y lo siguiente se hace.
        let steps = p.pairs(&[("a", "b")]);
        e.carry(2, order(Job::Put(steps.clone())), None);
        assert_eq!(wait(&e), Done::Did(2, Outcome { steps, ..Outcome::default() }, None));
    }
}
