//! Lo que la ventana les encarga a otros programas, sin esperar a ninguno.

use crate::links;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use tessera_app::frame::Waker;
use tessera_app::{log, programs, win};
use tessera_core::tab::Place;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{HSTRING, PWSTR, Result};

/// Lo que se sabe después.
pub enum Done {
    /// A qué carpetas llevaban los accesos directos que se han abierto, y desde qué pestaña y sitio.
    Folders((u64, Place), Vec<String>),
    /// Qué no se ha podido hacer, en español y en inglés, y por qué.
    Failed(&'static str, &'static str, String),
}

pub struct Errands {
    heard: (Sender<Done>, Receiver<Done>),
    /// La ventana, a la que se despierta. Antes de que la haya no se encarga nada.
    waker: Option<Waker>,
}

impl Errands {
    pub fn new() -> Self {
        Self { heard: channel(), waker: None }
    }

    pub fn tell(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn done(&self) -> Option<Done> {
        self.heard.1.try_recv().ok()
    }

    fn run(&self, work: impl FnOnce() -> Vec<Done> + Send + 'static) {
        let (to, waker) = (self.heard.0.clone(), self.waker);
        let work = move || {
            let all = work();
            if !all.is_empty() {
                all.into_iter().for_each(|d| drop(to.send(d)));
                waker.iter().for_each(|w| w.wake());
            }
        };
        if let Err(e) = std::thread::Builder::new().spawn(work) {
            log::line(&format!("explorador: {e}"));
        }
    }

    /// Abre unos archivos con su programa. Los accesos directos a carpetas, no: dice a cuáles llevan.
    pub fn open(&self, files: Vec<String>, from: (u64, Place)) {
        self.run(move || {
            let (mut folders, mut rest) = (vec![], vec![]);
            for file in files {
                match links::folder(&file) {
                    Some(folder) => folders.push(folder),
                    None => rest.push(file),
                }
            }
            let mut done = vec![];
            if !rest.is_empty()
                && let Err(e) = programs::open_all(&rest)
            {
                done.push(Done::Failed("No se ha podido abrir", "It could not be opened", e.to_string()));
            }
            if !folders.is_empty() {
                done.push(Done::Folders(from, folders));
            }
            done
        });
    }

    /// Abre una consola en una carpeta: la que se diga o, si no, la mejor que haya.
    pub fn console(&self, kind: Option<&'static str>, folder: String) {
        self.run(move || {
            let mut why = String::new();
            for (exe, args) in consoles(kind) {
                match start(&exe, args, &folder) {
                    Ok(()) => return vec![],
                    Err(e) => why = e.message(),
                }
            }
            vec![Done::Failed("No se ha podido abrir la consola", "The console could not be opened", why)]
        });
    }

    /// Abre algo en el explorador de Windows.
    pub fn windows(&self, what: &str) {
        self.launch(explorer(what), "No se ha podido abrir", "It could not be opened");
    }

    /// Enseña qué ocupa una carpeta en el mapa del disco.
    pub fn weigh(&self, folder: String) {
        let (es, en) = ("No se ha podido abrir el mapa del disco", "The disk map could not be opened");
        let mut c = Command::new(programs::DISK.path().unwrap_or_else(|| "tessera-disco.exe".into()));
        c.arg(folder);
        self.launch(c, es, en);
    }

    fn launch(&self, c: Command, es: &'static str, en: &'static str) {
        self.run(move || spawn(c).err().into_iter().map(|e| Done::Failed(es, en, e.to_string())).collect());
    }
}

/// El explorador de Windows, con algo que enseñar.
pub fn explorer(what: &str) -> Command {
    let mut c = Command::new(win::windows_dir().join("explorer.exe"));
    // Lee las órdenes a su manera: sin comillas, una coma le parte la ruta.
    c.raw_arg(format!("\"{what}\""));
    c
}

/// Empieza un programa que no tiene que contestar nada.
pub fn spawn(mut c: Command) -> std::io::Result<()> {
    yields(c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?.id());
    Ok(())
}

/// Quien ha recibido el clic es este, y así lo que se abre puede ponerse delante.
fn yields(program: u32) {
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
