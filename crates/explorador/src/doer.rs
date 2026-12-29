//! Lo que Windows hace con los archivos: copiar, llevar a otra unidad, mandar a la Papelera y todo lo que necesite
//! preguntas o permisos. Cada encargo va en un proceso, que lo acaba aunque se cierre la ventana.

use crate::items::{self, Items};
use crate::{errands, quick};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tessera_app::progress::{self, Follow};
use tessera_app::{log, side, trash, win};
use tessera_core::deeds::{End, Job, Outcome, Tally};
use tessera_core::route;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::core::{HRESULT, HSTRING, PCWSTR, Result};

/// Lo que se le dice al programa para que solo haga esto.
pub const ORDER: &str = "--hacer";

#[derive(Serialize, Deserialize)]
struct Order {
    /// La ventana delante de la que se pregunta.
    owner: isize,
    job: Job,
}

/// Un encargo que ya ha empezado otro proceso.
pub struct Doing(Child);

impl Doing {
    pub fn start(owner: isize, job: Job) -> std::io::Result<Self> {
        let mut c = Command::new(std::env::current_exe()?);
        let mut child = c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        // Lo que pregunte tiene que poder ponerse delante.
        errands::yields(child.id());
        let mut to = child.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        to.write_all(&serde_json::to_vec(&Order { owner, job })?)?;
        Ok(Self(child))
    }

    /// Espera a que acabe, y dice en qué ha quedado.
    pub fn end(mut self) -> std::io::Result<Outcome> {
        let from = self.0.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        let mut line = String::new();
        BufReader::new(from).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    }
}

// ------------------------------------------------------------------ el proceso

/// Hace el encargo que le den.
pub fn serve() {
    let Ok(Order { owner, job }) = serde_json::from_reader(std::io::stdin().lock()) else { return };
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
    if unsafe { OleInitialize(None) }.is_ok()
        && let Ok(out) = obey(win::hwnd(owner), job)
    {
        let _ = side::tell(&out);
    }
}

/// Con COM iniciado en este hilo.
fn obey(owner: HWND, job: Job) -> Result<Outcome> {
    let mut b = Boss { owner, items: Items::new()?, out: Outcome::default() };
    match job {
        Job::Copy { paths, to } => b.send(paths, &to, true),
        Job::Move { paths, to } => b.send(paths, &to, false),
        Job::Put(all) => b.put(all),
        Job::Bin(paths) => b.bin(paths),
        Job::Erase(paths) => b.erase(paths),
        Job::Make { path, is_folder } => b.make(&path, is_folder),
    }?;
    quick::leave_bin(&b.out.steps);
    Ok(b.out)
}

/// Para copiar y mover. Las carpetas que hagan falta se hacen, y las que ya están se juntan.
const SENDS: FILEOPERATION_FLAGS = FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0);

struct Boss {
    owner: HWND,
    items: Items,
    out: Outcome,
}

/// Lo que se le pide a Windows de una vez.
struct Batch {
    op: IFileOperation,
    asked: Vec<String>,
    /// Cómo se ha pedido cada cosa, por como la llama Windows: con [`route::key`].
    names: HashMap<String, String>,
    /// Se copia.
    copies: bool,
    /// Solo vale si va a la Papelera.
    bins: bool,
}

impl Batch {
    fn new(how: FILEOPERATION_FLAGS) -> Result<Self> {
        let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
        unsafe { op.SetOperationFlags(how) }?;
        Ok(Self { op, asked: vec![], names: HashMap::new(), copies: false, bins: false })
    }
}

/// Hay algo en esa ruta, aunque no se deje mirar.
fn is_there(path: &str) -> bool {
    items::bits(path).is_some() || ![ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].contains(&unsafe { GetLastError() })
}

impl Boss {
    /// Lo que se pregunta sale delante de la ventana que lo ha pedido, si aún está.
    fn asking(&self, how: FILEOPERATION_FLAGS) -> Result<Batch> {
        let b = Batch::new(how)?;
        if unsafe { IsWindow(Some(self.owner)) }.as_bool() {
            unsafe { b.op.SetOwnerWindow(self.owner) }?;
        }
        Ok(b)
    }

    /// Prepara una cosa, si está y Windows no la va a confundir con otra.
    fn add(&mut self, b: &mut Batch, path: String, ask: impl FnOnce(&IFileOperation, &IShellItem) -> Result<()>) {
        if !is_there(&path) {
            return self.out.gone.push(path);
        }
        let found = if trash::is_exact(Path::new(&path)) { self.items.of(&path).ok() } else { None };
        match found.filter(|(item, _)| ask(&b.op, item).is_ok()) {
            Some((_, called)) => {
                b.names.insert(route::key(&called), path.clone());
                b.asked.push(path);
            }
            None => self.out.odd.push(path),
        }
    }

    /// La carpeta a la que va algo. Si no puede ser, queda apuntado por qué.
    fn folder(&mut self, path: &str) -> Option<IShellItem> {
        let found = if trash::is_exact(Path::new(path)) { self.items.folder(path).ok() } else { None };
        let folder = found.map(|(item, _)| item.clone());
        if folder.is_none() {
            let why = if is_there(path) { &mut self.out.odd } else { &mut self.out.gone };
            why.push(path.into());
        }
        folder
    }

    /// Que lo haga Windows. Si se ha parado por algo que no iba a ir a la Papelera, dice qué.
    fn perform(&mut self, b: Batch) -> Result<Option<String>> {
        if b.asked.is_empty() {
            return Ok(None);
        }
        let tally = Tally::new(b.asked, b.copies);
        let told =
            Arc::new(Story(Mutex::new(Told { tally, names: b.names, bins: b.bins, refused: None, stopped: false })));
        let done = unsafe {
            b.op.Advise(&progress::sink(told.clone()))?;
            b.op.PerformOperations()
        };
        let mut t = told.lock();
        let tally = std::mem::replace(&mut t.tally, Tally::new(vec![], false));
        self.out = std::mem::take(&mut self.out).then(tally.end(is_there));
        let refused = t.refused.take();
        if let (None, Err(e)) = (&refused, done) {
            t.stopped |= is_stop(e.code());
            if !t.stopped {
                log::line(&format!("explorador: Windows no ha acabado un encargo: {}", e.code()));
            }
        }
        self.out.stopped |= t.stopped;
        Ok(refused)
    }

    fn send(&mut self, paths: Vec<String>, to: &str, copies: bool) -> Result<()> {
        let Some(folder) = self.folder(to) else {
            self.out.left.extend(paths);
            return Ok(());
        };
        // Los que se copian en la carpeta en la que ya están se quedan con otro nombre.
        let is_there_too = |p: &String| copies && route::parent(p).is_some_and(|f| route::is_same(f, to));
        let (twice, once): (Vec<_>, Vec<_>) = paths.into_iter().partition(is_there_too);
        for (paths, how) in [(twice, SENDS | FOF_RENAMEONCOLLISION), (once, SENDS)] {
            if self.out.stopped {
                self.out.left.extend(paths);
                continue;
            }
            let mut b = Batch { copies, ..Batch::new(how)? };
            for p in paths {
                self.add(&mut b, p, |op, item| unsafe {
                    match copies {
                        true => op.CopyItem(item, &folder, None, None),
                        false => op.MoveItem(item, &folder, None, None),
                    }
                });
            }
            self.perform(b)?;
        }
        Ok(())
    }

    /// Cada cosa a su sitio y por su orden: lo de detrás puede necesitar lo de delante.
    fn put(&mut self, all: Vec<(String, String)>) -> Result<()> {
        // Las páginas van sin la carpeta de sus imágenes: al deshacer ya se dice qué va con qué, y al cambiarles el
        // nombre Windows fallaría sin decir nada.
        let how = SENDS | FOF_NO_CONNECTED_ELEMENTS;
        let mut b = Batch::new(how)?;
        for (from, to) in all {
            let folder = route::parent(&to).unwrap_or_default();
            if from.is_empty() || to.is_empty() || !is_there(&from) || !is_there(folder) {
                self.perform(std::mem::replace(&mut b, Batch::new(how)?))?;
            }
            if self.out.stopped {
                self.out.left.extend(Some(from).filter(|p| !p.is_empty()));
            } else if from.is_empty() {
                // Si no hace falta permiso, basta con esto, que hace también las de encima.
                match fs::create_dir_all(route::long(&to)) {
                    Ok(()) => self.out.steps.push((from, to)),
                    Err(_) => self.make(&to, true)?,
                }
            } else if to.is_empty() {
                if fs::remove_dir(route::long(&from)).is_ok() {
                    self.out.steps.push((from, to));
                }
            } else if !is_there(&from) {
                self.out.gone.push(from);
            } else if route::parent(&from).is_some_and(|f| route::is_same(f, folder)) {
                let name = HSTRING::from(route::name(&to));
                self.add(&mut b, from, |op, item| unsafe { op.RenameItem(item, &name, None) });
            } else {
                let _ = fs::create_dir_all(route::long(folder));
                let Some(folder) = self.folder(folder) else {
                    self.out.left.push(from);
                    continue;
                };
                let name = HSTRING::from(route::name(&to));
                self.add(&mut b, from, |op, item| unsafe { op.MoveItem(item, &folder, &name, None) });
            }
        }
        self.perform(b)?;
        Ok(())
    }

    /// Una carpeta o un archivo vacío.
    fn make(&mut self, path: &str, is_folder: bool) -> Result<()> {
        let Some(folder) = route::parent(path).and_then(|up| self.folder(up)) else { return Ok(()) };
        let mut b = Batch::new(SENDS)?;
        let what = if is_folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        unsafe { b.op.NewItem(&folder, what.0, &HSTRING::from(route::name(path)), PCWSTR::null(), None) }?;
        b.asked.push(String::new());
        self.perform(b)?;
        Ok(())
    }

    /// Una memoria o una carpeta de la red no tienen Papelera, y se puede apagar la de una unidad.
    fn has_bin(&self, path: &str) -> bool {
        trash::Doomed::new(self.owner, HSTRING::from(path)).map_or(true, |d| d.refused(0).is_none())
    }

    /// A la Papelera. Lo que no puede ir a ella se borra para siempre solo si la persona dice que sí.
    fn bin(&mut self, mut todo: Vec<String>) -> Result<()> {
        let is_long = |p: &str| p.encode_utf16().count() >= MAX_PATH as usize;
        // Si se le pidiera todo junto, Windows preguntaría si se borra todo, también lo que sí puede ir, y después otra
        // vez por lo que no.
        let mut roots: Vec<(String, bool)> = vec![];
        for p in todo.iter().filter(|p| !is_long(p)) {
            if !roots.iter().any(|(own, _)| route::is_same_root(own, p)) {
                roots.push((p.clone(), self.has_bin(p)));
            }
        }
        let has_none = |p: &mut String| roots.iter().any(|(own, has)| !has && route::is_same_root(own, p));
        let mut never: Vec<String> = todo.extract_if(.., has_none).collect();
        loop {
            let mut b =
                Batch { bins: true, ..self.asking(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING)? };
            for p in todo {
                self.add(&mut b, p, |op, item| unsafe { op.DeleteItem(item, None) });
            }
            let refused = self.perform(b)?;
            let left = std::mem::take(&mut self.out.left);
            // Las va haciendo por su orden.
            let which = |no: String| left.iter().find(|p| route::is_in(&no, p)).or(left.first()).cloned();
            let Some(no) = refused.and_then(which) else {
                self.out.left = left;
                break;
            };
            // Por las rutas largas se pregunta una sola vez.
            let is_like = |p: &String| *p == no || is_long(p) && is_long(&no);
            let (none, some): (Vec<_>, Vec<_>) = left.into_iter().partition(is_like);
            never.extend(none);
            todo = some;
        }
        if self.out.stopped {
            self.out.left.extend(never);
            return Ok(());
        }
        self.erase(never)
    }

    /// Para siempre. Antes pregunta Windows.
    fn erase(&mut self, paths: Vec<String>) -> Result<()> {
        let mut b = self.asking(FILEOPERATION_FLAGS(0))?;
        for p in paths {
            self.add(&mut b, p, |op, item| unsafe { op.DeleteItem(item, None) });
        }
        self.perform(b)?;
        Ok(())
    }
}

// ------------------------------------------------------------------ lo que va contando

struct Told {
    tally: Tally,
    names: HashMap<String, String>,
    bins: bool,
    /// Lo que no iba a ir a la Papelera.
    refused: Option<String>,
    stopped: bool,
}

struct Story(Mutex<Told>);

fn is_stop(code: HRESULT) -> bool {
    [COPYENGINE_E_USER_CANCELLED, ERROR_CANCELLED.to_hresult()].contains(&code)
}

impl Story {
    fn lock(&self) -> MutexGuard<'_, Told> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Told {
    /// Como se ha pedido, o como la llama Windows si es de dentro de otra. Al crear algo aún no hay nada.
    fn name(&self, item: Option<&IShellItem>) -> String {
        let path = item.and_then(progress::path).unwrap_or_default();
        self.names.get(&route::key(&path)).cloned().unwrap_or(path)
    }
}

impl Follow for Story {
    fn before(&self, how: u32, item: Option<&IShellItem>, to: Option<&IShellItem>, new: Option<String>) -> Result<()> {
        let mut t = self.lock();
        let from = t.name(item);
        let folder = match to {
            Some(to) => progress::path(to),
            None if new.is_some() => route::parent(&from).map(String::from),
            None => None,
        };
        if let Some(folder) = folder {
            let to = route::join(&folder, new.as_deref().unwrap_or(route::name(&from)));
            t.tally.before(&from, to, |p| items::bits(p).map(|b| b.contains(FILE_ATTRIBUTE_DIRECTORY)));
        } else if t.bins && how & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            // Windows lo iba a borrar para siempre. Se para todo antes de que lo toque.
            t.refused = Some(from);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn after(&self, item: Option<&IShellItem>, code: HRESULT, new: Option<&IShellItem>) {
        let end = match code {
            // Está preguntando, y volverá a decirlo.
            COPYENGINE_S_PENDING => return,
            COPYENGINE_S_USER_IGNORED => End::Skipped,
            _ if is_stop(code) => End::Stopped,
            _ if code.is_err() => End::Skipped,
            _ => End::Done(new.and_then(progress::path)),
        };
        let mut t = self.lock();
        t.stopped |= end == End::Stopped;
        let from = t.name(item);
        t.tally.after(from, end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Com, Place, mark};
    use std::time::Instant;
    use tessera_core::deeds::is_binned;

    /// Solo hay una Papelera, y se cuenta lo que hay en ella: de una en una, las que la usan.
    static BIN: Mutex<()> = Mutex::new(());

    /// Sin ninguna ventana. Si Windows preguntara algo, la prueba no acabaría.
    fn run(job: Job) -> Outcome {
        let _com = Com::new();
        obey(HWND::default(), job).unwrap()
    }

    /// Lo que se puede hacer de las dos maneras acaba igual, y se cuenta igual.
    #[test]
    fn da_igual_quien_lo_haga() {
        let jobs: [fn(&Place) -> Job; 7] = [
            |p| Job::Put(p.pairs(&[("a.txt", "ñandú 日本.txt")])),
            |p| Job::Put(p.pairs(&[("a.txt", "A.TXT")])),
            |p| Job::Put(p.pairs(&[("d", "car")])),
            |p| Job::Move { paths: p.all(&["a.txt", "nada", "d"]), to: p.at("e") },
            |p| {
                Job::Put(p.pairs(&[
                    ("", r"vieja\y"),
                    (r"d\x\uno.txt", r"vieja\y\uno.txt"),
                    (r"d\nada", "nada"),
                    (r"d\dos.txt", r"otra\más\dos.txt"),
                    // Lo que acaba de llegar vuelve a salir.
                    (r"otra\más", "más"),
                    (r"más\dos.txt", "dos.txt"),
                    (r"d\x", ""),
                    ("otra", ""),
                    ("más", ""),
                ]))
            },
            |p| Job::Make { path: p.at("nueva"), is_folder: true },
            |p| Job::Make { path: p.at("nuevo.txt"), is_folder: false },
        ];
        for (i, job) in jobs.into_iter().enumerate() {
            let [(own, a), (windows, b)] = ["a mano", "con windows"].map(|name| {
                let p = Place::new(name);
                p.folder("e");
                for (name, what) in [("a.txt", "a"), (r"d\x\uno.txt", "1"), (r"d\dos.txt", "2"), (r"d\tres.txt", "3")] {
                    p.file(name, what);
                }
                let out = if name == "a mano" {
                    let q = quick::run(job(&p), None);
                    assert_eq!((q.rest, q.why), (None, None), "{i}");
                    q.out
                } else {
                    run(job(&p))
                };
                let short = |all: Vec<String>| all.iter().map(|t| t.replacen(&p.at(""), "", 1)).collect::<Vec<_>>();
                let steps = out.steps.iter().map(|(a, b)| format!("{a} -> {b}").replace(&p.at(""), "")).collect();
                ((short(steps), short(out.gone), out.over, out.left, out.odd), p.tree())
            });
            println!("{i}: {own:?} {a}");
            assert_eq!((windows, b), (own, a), "{i}");
        }
    }

    #[test]
    fn se_copia() {
        let p = Place::new("copiar");
        for (name, what) in [("a.txt", "a"), (r"c\x.txt", "x"), (r"c\s\y.txt", "y")] {
            p.file(name, what);
        }
        fs::write(route::long(&p.at("raro.")), "r").unwrap();
        let out = run(Job::Copy { paths: p.all(&["a.txt", "c", "nada", "raro."]), to: p.folder("d") });
        let steps = p.pairs(&[("a.txt", r"d\a.txt"), ("c", r"d\c")]);
        assert_eq!(out, Outcome { steps, gone: p.all(&["nada"]), odd: p.all(&["raro."]), ..Outcome::default() });
        let own = r"a.txt=a | c\ | c\s\ | c\s\y.txt=y | c\x.txt=x";
        let there = r"d\ | d\a.txt=a | d\c\ | d\c\s\ | d\c\s\y.txt=y | d\c\x.txt=x";
        assert_eq!(p.tree(), format!("{own} | {there} | raro.=r"));

        // En la carpeta en la que ya está, con otro nombre. El que viene de otra, con el suyo.
        let out = run(Job::Copy { paths: p.all(&["a.txt", r"c\x.txt"]), to: p.at("") });
        let [(from, to), other] = &out.steps[..] else { panic!("{out:?}") };
        assert_eq!((from, other), (&p.at("a.txt"), &p.pairs(&[(r"c\x.txt", "x.txt")])[0]));
        assert!(to != from && route::parent(to) == Some(&p.at("")) && fs::read(to).unwrap() == b"a", "{to}");

        // A una que ya no está no va nada.
        let out = run(Job::Copy { paths: p.all(&["a.txt"]), to: p.at("no está") });
        assert_eq!(out, Outcome { gone: p.all(&["no está"]), left: p.all(&["a.txt"]), ..Outcome::default() });
    }

    /// Lo que se mueve deja entrar a quien la carpeta en la que acaba. Y a otra unidad va de verdad.
    #[test]
    fn se_mueve() {
        let p = Place::new("mover");
        let guests = "*S-1-5-32-546";
        let args = [&p.folder("abierta"), "/grant", &format!("{guests}:(OI)(CI)(M)")];
        assert!(Command::new("icacls").args(args).output().unwrap().status.success());
        p.file("a.txt", "a");
        p.file(r"c\x.txt", "x");
        let out = run(Job::Move { paths: p.all(&["a.txt", "c"]), to: p.at("abierta") });
        let steps = p.pairs(&[("a.txt", r"abierta\a.txt"), ("c", r"abierta\c")]);
        assert_eq!(out, Outcome { steps, ..Outcome::default() });
        for path in p.all(&[r"abierta\a.txt", r"abierta\c", r"abierta\c\x.txt"]) {
            let out = Command::new("icacls").args([&path, "/findsid", guests]).output().unwrap();
            assert!(String::from_utf8_lossy(&out.stdout).contains(&path), "{path}: {out:?}");
        }

        // La misma, por la red, es otra unidad.
        let far = |name: &str| p.at(name).replacen(':', "$", 1);
        let far = |name: &str| format!(r"\\localhost\{}", far(name));
        p.folder("lejos");
        let paths = p.all(&[r"abierta\a.txt", r"abierta\c"]);
        let out = run(Job::Move { paths: paths.clone(), to: far("lejos") });
        let steps = paths.into_iter().zip([far(r"lejos\a.txt"), far(r"lejos\c")]).collect();
        assert_eq!(out, Outcome { steps, ..Outcome::default() });
        assert_eq!(p.tree(), r"abierta\ | lejos\ | lejos\a.txt=a | lejos\c\ | lejos\c\x.txt=x");
    }

    /// Cuántas cosas dice Windows que hay en la Papelera de esa unidad.
    fn binned(p: &Place) -> i64 {
        let mut all = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(&HSTRING::from(&p.at("")[..3]), &mut all) }.unwrap();
        all.i64NumItems
    }

    #[test]
    fn va_a_la_papelera_y_vuelve() {
        let _alone = BIN.lock();
        let p = Place::new("papelera");
        for (name, what) in [("a.txt", "a"), (r"c\x.txt", "x"), ("leer.txt", "l")] {
            p.file(name, what);
        }
        mark(&p.at("leer.txt"), FILE_ATTRIBUTE_READONLY);
        let (before, many) = (p.tree(), binned(&p));
        let paths = p.all(&["a.txt", "c", "leer.txt"]);
        let job = Job::Bin(paths.clone());
        // Lo que se apunta de cada una al lado.
        let notes = |out: &Outcome| -> Vec<bool> {
            let all =
                out.steps.iter().map(|(_, to)| fs::exists(to.replacen(r"\$R", r"\$I", 2).replacen("$I", "$R", 1)));
            all.map(|e| e.unwrap()).collect()
        };
        for who in ["a mano", "windows"] {
            let out = run(job.clone());
            assert_eq!(out.steps.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), paths, "{out:?}");
            assert!(out.steps.iter().all(|(_, to)| is_binned(to) && fs::exists(to).unwrap()), "{out:?}");
            println!("{who}: {:?} {:?}", out.steps, notes(&out));
            assert_eq!((p.tree().as_str(), binned(&p) - many), ("", 3), "{who}");
            let back = job.reverse(&out).unwrap();
            let done = match who {
                "windows" => run(back.clone()),
                _ => {
                    let q = quick::run(back.clone(), None);
                    assert_eq!((q.rest, q.why), (None, None));
                    q.out
                }
            };
            assert_eq!(Job::Put(done.steps), back);
            assert_eq!((p.tree(), binned(&p)), (before.clone(), many), "{who}");
            assert_eq!(notes(&out), [false; 3], "{who}");
        }
    }

    /// Lo que tardan mil.
    #[test]
    fn mil() {
        let _alone = BIN.lock();
        let p = Place::new("mil");
        let names: Vec<String> = (0..1000).map(|n| format!("{n}.dat")).collect();
        let paths: Vec<_> = names.iter().map(|n| p.file(n, "x")).collect();
        let timed = |what: &str, job: Job| {
            let start = Instant::now();
            let out = run(job);
            println!("{what} mil: {:?}", start.elapsed());
            assert_eq!(out.steps.len(), 1000);
            out
        };
        timed("copiar", Job::Copy { paths: paths.clone(), to: p.folder("d") });
        let job = Job::Bin(paths);
        let out = timed("a la Papelera", job.clone());
        let start = Instant::now();
        let q = quick::run(job.reverse(&out).unwrap(), None);
        println!("volver mil: {:?}", start.elapsed());
        assert_eq!((q.out.steps.len(), q.rest), (1000, None));
    }

    /// Una página guardada y la carpeta de sus imágenes van juntas a todas partes, y vuelven juntas.
    #[test]
    fn las_paginas_van_con_sus_imagenes() {
        let _alone = BIN.lock();
        for (page, folder) in [("uno.html", "uno_files"), ("uno.htm", "uno_archivos")] {
            let p = Place::new("páginas");
            p.file(page, "p");
            p.file(&format!(r"{folder}\i.png"), "i");
            let (to, both) = (p.folder("d"), p.all(&[page, folder]));
            let before = p.tree();
            for asked in [&both[..1], &both[1..], &both[..]] {
                let paths = || asked.to_vec();
                for job in [Job::Move { paths: paths(), to: to.clone() }, Job::Bin(paths())] {
                    let out = run(job.clone());
                    let mut moved: Vec<_> = out.steps.iter().map(|s| s.0.clone()).collect();
                    assert_eq!(moved[0], asked[0], "{out:?}");
                    moved.sort();
                    let same = Outcome { steps: out.steps.clone(), ..Outcome::default() };
                    assert_eq!((&moved, &out), (&both, &same));
                    assert!(!both.iter().any(|p| is_there(p)), "{out:?}");
                    assert_eq!(run(job.reverse(&out).unwrap()).steps.len(), 2);
                    assert_eq!(p.tree(), before);
                }
            }
            // Al cambiarle el nombre a una se queda la otra como estaba, que es lo que hace Windows.
            for (from, to) in [(page, "dos.html"), (folder, "imágenes")] {
                let steps = p.pairs(&[(from, to)]);
                assert_eq!(run(Job::Put(steps.clone())), Outcome { steps, ..Outcome::default() });
            }
            assert_eq!(p.tree(), r"d\ | dos.html=p | imágenes\ | imágenes\i.png=i");
        }
    }
}
