//! Lo que Windows hace con los archivos: copiar, llevar a otra unidad, mandar a la Papelera y todo lo que necesite
//! preguntas o permisos. Cada encargo va en un proceso, que lo acaba aunque se cierre la ventana.

use crate::items::{self, Items};
use crate::loose::{self, Haul, Nest};
use crate::{errands, quick, shell, zips};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tessera_app::progress::{self, Follow};
use tessera_app::{log, side, trash, win};
use tessera_core::deeds::{End, Job, Outcome, Seed, Tally, is_binned};
use tessera_core::route;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IDataObject};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, Result};

/// Lo que se le dice al programa para que solo haga esto.
pub const ORDER: &str = "--hacer";

/// Un encargo, con lo que le hace falta a otro proceso para hacerlo.
#[derive(Serialize, Deserialize)]
pub struct Order {
    pub job: Job,
    /// Lo que se ha soltado, si aún no son archivos.
    pub gift: Option<Vec<u8>>,
    /// La ventana delante de la que se pregunta.
    pub owner: isize,
    /// En qué lengua se cuenta cómo va.
    pub spanish: bool,
}

/// Lo que va contestando.
#[derive(Serialize, Deserialize)]
enum Said {
    /// Lo que traía otro programa ya está en el disco, y no hace falta que lo conserve.
    Taken,
    Over(Outcome),
}

/// Un encargo que ya ha empezado otro proceso.
pub struct Doing(Child);

impl Doing {
    pub fn start(order: &Order) -> std::io::Result<Self> {
        let mut c = Command::new(std::env::current_exe()?);
        let mut child = c.arg(ORDER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        // Lo que pregunte tiene que poder ponerse delante.
        errands::yields(child.id());
        let mut to = child.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        to.write_all(&serde_json::to_vec(order)?)?;
        Ok(Self(child))
    }

    /// Espera a que acabe, y dice en qué ha quedado. A `taken` se la llama en cuanto quien haya traído algo ya no
    /// tenga que conservarlo.
    pub fn end(mut self, taken: impl Fn()) -> std::io::Result<Outcome> {
        let from = self.0.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        for line in BufReader::new(from).lines() {
            match serde_json::from_str(&line?)? {
                Said::Taken => taken(),
                Said::Over(out) => return Ok(out),
            }
        }
        Err(ErrorKind::UnexpectedEof.into())
    }
}

// ------------------------------------------------------------------ el proceso

/// Hace el encargo que le den.
pub fn serve() {
    let Ok(order) = serde_json::from_reader(std::io::stdin().lock()) else { return };
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
    shell::follow_theme();
    let taken = || _ = side::tell(&Said::Taken);
    if unsafe { OleInitialize(None) }.is_ok()
        && let Ok(out) = obey(order, &taken)
    {
        let _ = side::tell(&Said::Over(out));
    }
}

/// Con COM iniciado en este hilo.
fn obey(order: Order, taken: &dyn Fn()) -> Result<Outcome> {
    let Order { job, gift, owner, spanish } = order;
    let mut b = Boss { owner: win::hwnd(owner), spanish, items: Items::new()?, out: Outcome::default() };
    match job {
        Job::Copy { paths, to } => b.send(paths, &to, true),
        Job::Move { paths, to } => b.send(paths, &to, false),
        Job::Put(all) => b.put(all),
        Job::Bin(paths) => b.bin(paths),
        Job::Erase(paths) => b.erase(paths),
        Job::Make { path, seed } => b.make(&path, &seed),
        Job::Take { to, moves, clip } => b.take(loose::open(gift.as_deref(), clip)?, &to, moves, taken),
        Job::Link(to) => b.link(&to),
        Job::Unpack(paths) => b.unpack(paths),
        Job::Pack(paths) => b.pack(paths),
    }?;
    quick::leave_bin(&b.out.steps);
    Ok(b.out)
}

/// Lo que mide un zip sin nada dentro.
const EMPTY: u64 = 22;

/// Para copiar y mover. Las carpetas que hagan falta se hacen, y las que ya están se juntan.
const SENDS: FILEOPERATION_FLAGS = FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0);

struct Boss {
    owner: HWND,
    spanish: bool,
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

/// Cómo llama Windows a una cosa. No todas están en un disco: a las de dentro de un archivo comprimido les pone delante
/// la ruta de él.
fn called(item: &IShellItem) -> String {
    let other = || unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }.map(win::taken).ok();
    progress::path(item).or_else(other).unwrap_or_default()
}

/// Hay algo en esa ruta, aunque no se deje mirar.
fn is_there(path: &str) -> bool {
    items::bits(path).is_some() || ![ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].contains(&unsafe { GetLastError() })
}

/// Ahí no hay nada, o solo carpetas vacías, que entonces se quitan.
fn is_bare(path: &str) -> bool {
    let root = PathBuf::from(route::long(path));
    match fs::symlink_metadata(&root) {
        Err(_) => return true,
        Ok(m) if !m.is_dir() => return false,
        Ok(_) => {}
    }
    let (mut folders, mut next) = (vec![root], 0);
    while let Some(all) = folders.get(next).map(fs::read_dir) {
        next += 1;
        for e in all.into_iter().flatten().flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                return false;
            }
            folders.push(e.path());
        }
    }
    folders.iter().rev().for_each(|f| _ = fs::remove_dir(f));
    true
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

    /// Lo que trae otro programa y aún no son archivos. Se llama a `taken` cuando ya no hace falta que lo conserve, si
    /// es antes de acabar.
    fn take(&mut self, data: IDataObject, to: &str, moves: bool, taken: &dyn Fn()) -> Result<()> {
        let Some(folder) = self.folder(to) else { return Ok(()) };
        // Con qué nombre llega cada cosa no se sabe hasta que ha llegado.
        let names = fs::read_dir(route::long(to)).into_iter().flatten().flatten();
        let was: HashSet<_> = names.map(|e| route::key(&e.file_name().to_string_lossy())).collect();
        let items = loose::items(&data);
        if !items.is_empty() {
            self.pull(items, &folder, moves)?;
        } else if loose::has_notes(&data) {
            self.unload(data, &folder, to, taken)?;
        } else {
            let Haul { all, stopped, .. } = loose::files(&data, to, self.spanish);
            if all.is_empty() && !stopped {
                return Err(E_ABORT.into());
            }
            self.out.stopped = stopped;
            self.send(all, to, !moves)?;
        }
        // Lo que se ha puesto encima de otro no se puede deshacer, y lo que se ha movido solo vuelve a la Papelera.
        let is_new = |own: &str| {
            let is_here = route::parent(own).is_some_and(|f| route::is_same(f, to));
            !is_here || !was.contains(&route::key(route::name(own)))
        };
        let steps = std::mem::take(&mut self.out.steps).into_iter();
        let (steps, over) = steps.partition(|(from, own)| is_new(own) && (!moves || is_binned(from)));
        self.out.steps = steps;
        self.out.over.extend(Vec::into_iter(over).map(|(_, own)| own));
        Ok(())
    }

    /// Las que Windows sabe sacar de donde están.
    fn pull(&mut self, items: Vec<IShellItem>, folder: &IShellItem, moves: bool) -> Result<()> {
        let mut b = Batch { copies: !moves, ..Batch::new(SENDS)? };
        // Con el que se ven, que en un móvil o en la Papelera no tiene nada que ver con su ruta.
        let mut names = HashMap::new();
        for item in items {
            let done = unsafe {
                match moves {
                    true => b.op.MoveItem(&item, folder, None, None),
                    false => b.op.CopyItem(&item, folder, None, None),
                }
            };
            let (own, name) = (called(&item), unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.map(win::taken));
            names.insert(own.clone(), name.unwrap_or_default());
            match done {
                Ok(()) => {
                    b.names.insert(route::key(&own), own.clone());
                    b.asked.push(own);
                }
                Err(_) => self.out.left.push(own),
            }
        }
        self.perform(b)?;
        self.out.left.iter_mut().for_each(|p| *p = names.remove(p).unwrap_or_default());
        Ok(())
    }

    /// Las demás: se leen en otra carpeta, y de ella van a la suya.
    fn unload(&mut self, data: IDataObject, folder: &IShellItem, to: &str, taken: &dyn Fn()) -> Result<()> {
        let nest = Nest::new().map_err(Error::from)?;
        let haul = loose::read(&data, &nest.path(), to, self.spanish);
        drop(data);
        taken();
        let mut b = Batch { copies: true, ..Batch::new(SENDS)? };
        for p in haul.all {
            self.add(&mut b, p, |op, item| unsafe { op.MoveItem(item, folder, None, None) });
        }
        self.perform(b)?;
        // Si solo llega una parte, se ha quedado a medias.
        self.out.stopped |= haul.stopped || !haul.left.is_empty() && !self.out.steps.is_empty();
        self.out.left.extend(haul.left);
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
                    Err(_) => self.make(&to, &Seed::Folder)?,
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

    /// Algo nuevo.
    fn make(&mut self, path: &str, seed: &Seed) -> Result<()> {
        let Some(folder) = route::parent(path).and_then(|up| self.folder(up)) else { return Ok(()) };
        let name = route::name(path);
        let what = match seed {
            Seed::Folder => FILE_ATTRIBUTE_DIRECTORY,
            Seed::Empty => FILE_ATTRIBUTE_NORMAL,
            Seed::Bytes(_) | Seed::Like(_) => return self.plant(&folder, name, seed),
        };
        let mut b = Batch::new(SENDS)?;
        unsafe { b.op.NewItem(&folder, what.0, &HSTRING::from(name), PCWSTR::null(), None) }?;
        b.asked.push(String::new());
        self.perform(b)?;
        Ok(())
    }

    /// Un archivo con algo dentro. Windows no los crea: se hace en otra carpeta, y de ella va a la suya.
    fn plant(&mut self, folder: &IShellItem, name: &str, seed: &Seed) -> Result<()> {
        let nest = Nest::new().map_err(Error::from)?;
        let own = route::join(&nest.path(), name);
        quick::sow(&own, seed)?;
        self.adopt(folder, own)
    }

    /// Un acceso directo. El asistente le cambia el nombre a lo que se le da y escribe en ello, y lo borra si se cancela.
    /// Con la carpeta de la persona haría lo mismo: lo que se le da es un archivo vacío en una de paso.
    fn link(&mut self, to: &str) -> Result<()> {
        let nest = Nest::new().map_err(Error::from)?;
        let seed = route::join(&nest.path(), "Nuevo.lnk");
        quick::sow(&seed, &Seed::Empty)?;
        let mut wizard = Command::new(win::windows_dir().join(r"System32\rundll32.exe"));
        wizard.raw_arg(format!("appwiz.cpl,NewLinkHere {seed}"));
        errands::spawn(wizard)?.wait()?;
        // Queda el que ha hecho, que de una página de internet no es un «.lnk».
        let mut all = fs::read_dir(route::long(&nest.path()))?.flatten();
        let Some(made) = all.find(|e| e.metadata().is_ok_and(|m| m.len() > 0)) else { return Ok(()) };
        let name = made.file_name().to_string_lossy().into_owned();
        let own = route::join(&nest.path(), &route::free(&name, false, |n| is_there(&route::join(to, n))));
        fs::rename(made.path(), route::long(&own))?;
        self.folder(to).map_or(Ok(()), |folder| self.adopt(&folder, own))
    }

    /// Lleva a su sitio lo que se ha hecho en una carpeta de paso. Si ya hay uno con ese nombre, con otro.
    fn adopt(&mut self, folder: &IShellItem, own: String) -> Result<()> {
        let mut b = Batch { copies: true, ..Batch::new(SENDS | FOF_RENAMEONCOLLISION)? };
        self.add(&mut b, own.clone(), |op, item| unsafe { op.CopyItem(item, folder, None, None) });
        self.perform(b)?;
        // Para quien lo ha pedido no viene de ninguna parte.
        let from = self.out.steps.iter_mut().map(|s| &mut s.0).chain(&mut self.out.left);
        from.filter(|path| **path == own).for_each(String::clear);
        Ok(())
    }

    /// Lo que llevan dentro unos comprimidos, cada uno a su lado.
    fn unpack(&mut self, paths: Vec<String>) -> Result<()> {
        let mut lacks = false;
        for zip in paths {
            if self.out.stopped {
                self.out.left.push(zip);
            } else if !is_there(&zip) {
                self.out.gone.push(zip);
            } else if !trash::is_exact(Path::new(&zip)) {
                self.out.odd.push(zip);
            } else {
                let mut b = Self { items: Items::new()?, out: Outcome::default(), ..*self };
                let made = b.draw(&zip)?;
                self.out.stopped = b.out.stopped;
                lacks |= made.is_some() && !b.out.left.is_empty();
                match made {
                    Some(own) => self.out.steps.push((zip, own)),
                    None => self.out.left.push(zip),
                }
            }
        }
        self.out.stopped |= lacks;
        Ok(())
    }

    /// Lo de uno, en una carpeta nueva o, si es una cosa sola, tal cual. Devuelve dónde está, si ha salido algo, y deja
    /// apuntado si falta algo.
    fn draw(&mut self, zip: &str) -> Result<Option<String>> {
        let up = route::parent(zip).unwrap_or_default();
        let items = zips::inside(zip).unwrap_or_default();
        // A los nombres que no valen, Windows les pone otro sin decir cuál.
        let alone = match &items[..] {
            [] => return Ok(None),
            [item] => zips::name(item).ok().filter(|(n, _)| route::tidy(n) == n && route::wrong(n).is_none()),
            _ => None,
        };
        // Hay nombres que Windows se guarda, como «con».
        let is_taken = |n: &str| route::wrong(n).is_some() || is_there(&route::join(up, n));
        // Siempre con uno que no esté cogido: aunque se le diga que lo cambie él, Windows puede preguntar.
        let name = match &alone {
            Some((name, is_folder)) => route::free(name, *is_folder, is_taken),
            None => route::free(route::unpacked(route::name(zip)), true, is_taken),
        };
        let own = route::join(up, &name);
        if alone.is_none() && fs::create_dir(route::long(&own)).is_err() {
            // Hará falta permiso.
            self.make(&own, &Seed::Folder)?;
        }
        let Some(folder) = self.folder(if alone.is_some() { up } else { &own }) else { return Ok(None) };
        let name = HSTRING::from(name);
        let name = if alone.is_some() { PCWSTR(name.as_ptr()) } else { PCWSTR::null() };
        let mut b = Batch { copies: true, ..Batch::new(SENDS)? };
        for item in &items {
            unsafe { b.op.CopyItem(item, &folder, name, None) }?;
            let own = called(item);
            b.names.insert(route::key(&own), own.clone());
            b.asked.push(own);
        }
        let op = b.op.clone();
        self.perform(b)?;
        // De lo de dentro de una carpeta que no haya podido salir no dice nada más.
        if self.out.left.is_empty() && unsafe { op.GetAnyOperationsAborted() }.is_ok_and(|b| b.as_bool()) {
            self.out.left.push(zip.into());
        }
        let lacks = self.out.stopped || !self.out.left.is_empty();
        Ok(if lacks && is_bare(&own) { None } else { Some(own) })
    }

    /// Un comprimido con todo eso, que está en la misma carpeta, y en ella. Lo hace Windows, que no dice cuál es.
    fn pack(&mut self, paths: Vec<String>) -> Result<()> {
        let (paths, gone): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| is_there(p));
        let (paths, odd): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| trash::is_exact(Path::new(p)));
        (self.out.gone, self.out.odd) = (gone, odd);
        let Some(first) = paths.first() else { return Ok(()) };
        let (up, name) = (route::parent(first).unwrap_or_default(), route::name(first));
        let all = || -> HashSet<String> {
            let all = fs::read_dir(route::long(up)).into_iter().flatten().flatten();
            let names = all.map(|e| e.file_name().to_string_lossy().into_owned());
            names.filter(|n| route::is_pack_of(n, name)).collect()
        };
        let was = all();
        match zips::pack(&paths) {
            Err(e) if is_stop(e.code()) => return Ok(()),
            done => done?,
        }
        let Some(made) = all().into_iter().find(|n| !was.contains(n)) else { return Ok(()) };
        let made = route::join(up, &made);
        if fs::metadata(route::long(&made)).is_ok_and(|m| m.len() <= EMPTY) {
            // No ha podido leer nada de lo que se le ha dado, o se le ha dicho que se lo salte todo.
            let _ = fs::remove_file(route::long(&made));
            return Ok(());
        }
        // Windows toma por una extensión lo que haya detrás del último punto, también el de una carpeta.
        let is_folder = items::bits(first).is_some_and(|b| b.contains(FILE_ATTRIBUTE_DIRECTORY));
        let is_taken = |n: &str| Some(n) != made.rsplit('\\').next() && is_there(&route::join(up, n));
        let good = route::join(up, &route::free(&route::packed(name, is_folder), false, is_taken));
        let own = if quick::shift(&made, &good).is_ok() { good } else { made };
        self.out.steps.push((String::new(), own));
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
        let path = item.map(called).unwrap_or_default();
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
    use crate::bag::{Bag, How, Thing};
    use crate::documentos::zip;
    use crate::place::{Com, Place, mark};
    use std::cell::Cell;
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, Instant};
    use tessera_app::clipboard;
    use tessera_app::drag::{self, Loose};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE, OleSetClipboard};

    /// Solo hay una Papelera, y se cuenta lo que hay en ella: de una en una, las que la usan.
    static BIN: Mutex<()> = Mutex::new(());

    /// Sin ninguna ventana. Si Windows preguntara algo, la prueba no acabaría.
    fn run(job: Job) -> Outcome {
        let _com = Com::new();
        obey(order(job, None), &|| ()).unwrap()
    }

    fn order(job: Job, gift: Option<Vec<u8>>) -> Order {
        Order { job, gift, owner: 0, spanish: true }
    }

    /// Lo que se puede hacer de las dos maneras acaba igual, y se cuenta igual.
    #[test]
    fn da_igual_quien_lo_haga() {
        let jobs: [fn(&Place) -> Job; 10] = [
            |p| Job::Put(p.pairs(&[("a.txt", "ñandú 日本.txt")])),
            // Varios nombres a la vez. Dos se quedan con el del otro, y lo de dentro va antes que su carpeta.
            |p| {
                Job::Put(p.pairs(&[
                    (r"d\x\uno.txt", r"d\x\1.txt"),
                    (r"d\dos.txt", r"d\dos (2).txt"),
                    (r"d\tres.txt", r"d\dos.txt"),
                    (r"d\dos (2).txt", r"d\tres.txt"),
                    (r"d\x", r"d\y"),
                    ("a.txt", "b.txt"),
                    ("d", "a.txt"),
                ]))
            },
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
            |p| Job::Make { path: p.at("nueva"), seed: Seed::Folder },
            |p| Job::Make { path: p.at("nuevo.txt"), seed: Seed::Empty },
            |p| Job::Make { path: p.at("ñandú 日本.dat"), seed: Seed::Bytes(b"algo".to_vec()) },
            |p| Job::Make { path: p.at("como el otro.dat"), seed: Seed::Like(p.at(r"d\x\uno.txt")) },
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

    /// Como si se soltara en esa carpeta. Con COM iniciado.
    fn take(data: IDataObject, to: &str, moves: bool, taken: &dyn Fn()) -> Result<Outcome> {
        let gift = Loose(data).pack().unwrap();
        obey(order(Job::Take { to: to.into(), moves, clip: None }, Some(gift)), taken)
    }

    /// Cuántas carpetas de las de ir dejando cosas hay.
    fn nests() -> usize {
        let own = format!("tessera-{}-", std::process::id());
        let all = fs::read_dir(std::env::temp_dir()).unwrap();
        all.filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(&own)).count()
    }

    #[test]
    fn se_trae_lo_que_aun_no_es_un_archivo() {
        let _com = Com::new();
        let p = Place::new("traer");
        let to = p.folder("d");
        let names = ["foto.png", "sub", r"sub\a.txt", r"sub\b.txt", "largo.bin", "no.txt"];
        let how = [
            How::Block(3),
            How::Folder,
            How::Parts(1, Duration::ZERO),
            How::Block(0),
            How::Parts(9, Duration::ZERO),
            How::Never,
        ];
        let things: Vec<_> = names.iter().zip(how).map(|(name, how)| Thing::new(name, "abc", how)).collect();
        for (many, left) in [(5, vec![]), (6, vec!["no.txt".to_string()])] {
            let bag = Bag::of(&things[..many]);
            let (is_free, times) = (bag.is_free.clone(), Cell::new(0));
            // Se suelta en cuanto está todo leído, que su programa puede estar esperando.
            let out = take(bag.into(), &to, false, &|| {
                assert!(is_free.load(Relaxed) && p.tree() == r"d\");
                times.set(times.get() + 1);
            });
            let out = out.unwrap();
            let went: Vec<_> = out.steps.iter().map(|s| s.1.clone()).collect();
            assert_eq!(went, p.all(&[r"d\foto.png", r"d\sub", r"d\largo.bin"]));
            assert!(out.steps.iter().all(|s| !fs::exists(&s.0).unwrap()), "{out:?}");
            assert_eq!((&out.left, out.stopped, times.get()), (&left, !left.is_empty(), 1));
            let inside = r"d\sub\ | d\sub\a.txt=abc | d\sub\b.txt=abc";
            assert_eq!(p.tree(), format!(r"d\ | d\foto.png=abc | d\largo.bin=abc | {inside}"));
            fs::remove_dir_all(&to).unwrap();
            p.folder("d");
        }
        // Si no llega nada, no se ha quedado a medias. Y si no trae nada, o su carpeta ya no está, no hay nada que hacer.
        let out = take(Bag::of(&things[5..]).into(), &to, false, &|| ()).unwrap();
        assert_eq!(out, Outcome { left: vec!["no.txt".into()], ..Outcome::default() });
        assert!(take(Bag::default().into(), &to, false, &|| ()).is_err());
        let out = take(Bag::of(&things).into(), &p.at("nada"), false, &|| ()).unwrap();
        assert_eq!(out, Outcome { gone: p.all(&["nada"]), ..Outcome::default() });
        assert_eq!((p.tree().as_str(), nests()), (r"d\", 0));
    }

    /// Lo que cae en una carpeta que ya estaba se junta con lo de ella, y de eso solo se puede quitar lo nuevo.
    #[test]
    fn se_junta_con_lo_que_habia() {
        let _com = Com::new();
        let p = Place::new("juntar");
        p.file(r"d\Sub\viejo.txt", "v");
        // Con el nombre de uno de los que llegan, pero no donde cae.
        p.file(r"d\nuevo.txt", "v");
        let things = [r"sub\nuevo.txt", "otro.txt"].map(|name| Thing::new(name, "n", How::Block(0)));
        let out = take(Bag::of(&things).into(), &p.at("d"), false, &|| ()).unwrap();
        println!("{out:?}");
        let inside = r"d\Sub\ | d\Sub\nuevo.txt=n | d\Sub\viejo.txt=v";
        assert_eq!(p.tree(), format!(r"d\ | d\nuevo.txt=v | d\otro.txt=n | {inside}"));
        let keys = |all: Vec<String>| all.iter().map(|p| route::key(p)).collect::<Vec<_>>();
        let went = out.steps.into_iter().map(|s| s.1).collect();
        assert_eq!(keys(went), keys(p.all(&[r"d\sub\nuevo.txt", r"d\otro.txt"])));
        assert_eq!(keys(out.over), keys(p.all(&[r"d\sub"])));
    }

    /// Windows no lleva a ninguna parte las rutas de más de 260 letras, y el nombre se corta para que quepa.
    #[test]
    fn se_traen_los_nombres_largos() {
        let _com = Com::new();
        let p = Place::new("largos");
        let to = p.folder("d");
        let name = format!("{}.png", "n".repeat(250));
        let all = [Thing::new(&name, "a", How::Block(0)), Thing::new(&name, "b", How::Block(0))];
        let out = take(Bag::of(&all).into(), &to, false, &|| ()).unwrap();
        assert_eq!((out.steps.len(), &out.left, out.stopped), (2, &vec![], false));
        for ((_, path), what) in out.steps.iter().zip(["a", "b"]) {
            let long = route::name(path).len();
            assert!((100..=240).contains(&long) && path.ends_with(".png"), "{path}");
            assert_eq!(fs::read_to_string(route::long(path)).unwrap(), what);
        }
    }

    /// Lo que hay en el portapapeles tiene que ser lo de cuando se pidió.
    #[test]
    fn se_pega_lo_que_habia() {
        let _com = Com::new();
        let p = Place::new("pegar");
        let to = p.folder("d");
        let bag: IDataObject = Bag::of(&[Thing::new("a.txt", "a", How::Block(0))]).into();
        unsafe { OleSetClipboard(&bag) }.unwrap();
        let number = clipboard::number();
        let paste = |n| obey(order(Job::Take { to: to.clone(), moves: false, clip: Some(n) }, None), &|| ());
        assert!(paste(number.wrapping_sub(1)).is_err() && p.tree() == r"d\");
        assert_eq!(paste(number).unwrap().steps[0].1, p.at(r"d\a.txt"));
        assert_eq!(p.tree(), r"d\ | d\a.txt=a");
        // De lo de dentro de un comprimido, el Explorador solo dice si está cortado a quien se lo pregunta.
        for (how, is_cut) in [(None, false), (Some(DROPEFFECT_MOVE), true), (Some(DROPEFFECT_COPY), false)] {
            let mut bag = Bag::default().with(CFSTR_SHELLIDLIST, &[0; 4]);
            bag.quiet.extend(how.map(|how| (drag::kind(CFSTR_PREFERREDDROPEFFECT), how.0.to_le_bytes().to_vec())));
            let bag: IDataObject = bag.into();
            unsafe { OleSetClipboard(&bag) }.unwrap();
            assert_eq!(clipboard::paste_files(HWND::default()), Some((vec![], is_cut)), "{how:?}");
        }
        unsafe { OleSetClipboard(None) }.unwrap();
    }

    /// Lo que un navegador descarga después de soltarlo es de verdad un archivo, y se copia.
    #[test]
    fn se_trae_lo_que_se_descarga() {
        let _com = Com::new();
        let p = Place::new("descarga");
        let mut bag = Bag::default();
        bag.later = Some((Instant::now() + Duration::from_millis(200), vec![p.file("a.pdf", "a")]));
        let out = take(bag.into(), &p.folder("d"), false, &|| ()).unwrap();
        assert_eq!(out, Outcome { steps: p.pairs(&[("a.pdf", r"d\a.pdf")]), ..Outcome::default() });
        assert_eq!(p.tree(), r"a.pdf=a | d\ | d\a.pdf=a");
    }

    /// Lo que enseña Windows en una carpeta de las suyas.
    fn inside(folder: &IShellItem) -> Vec<IShellItem> {
        let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }.unwrap();
        std::iter::from_fn(|| {
            let mut one = [None];
            let _ = unsafe { all.Next(&mut one, None) };
            one[0].take()
        })
        .collect()
    }

    /// Lo que lleva el Explorador de Windows al arrastrarlas o copiarlas.
    fn carried(items: &[IShellItem]) -> IDataObject {
        unsafe {
            let ids: Vec<_> = items.iter().map(|i| SHGetIDListFromObject(i).unwrap().cast_const()).collect();
            let data = SHCreateShellItemArrayFromIDLists(&ids).unwrap().BindToHandler(None, &BHID_DataObject).unwrap();
            ids.iter().for_each(|i| CoTaskMemFree(Some(i.cast())));
            data
        }
    }

    #[test]
    fn se_trae_lo_de_un_comprimido() {
        let _com = Com::new();
        let p = Place::new("zip");
        p.file(r"o\b.txt", "b");
        p.file(r"o\sub\c.txt", "c");
        let (zip, from) = (p.at("cosas.zip"), p.at("o"));
        let args = ["-a", "-cf", &zip, "-C", &from, "b.txt", "sub"];
        assert!(Command::new(r"C:\Windows\System32\tar.exe").args(args).status().unwrap().success());
        fs::remove_dir_all(&from).unwrap();
        let own: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(&zip), None) }.unwrap();
        let mut out = take(carried(&inside(&own)), &p.folder("d"), false, &|| ()).unwrap();
        out.steps.sort();
        let steps = p.pairs(&[(r"cosas.zip\b.txt", r"d\b.txt"), (r"cosas.zip\sub", r"d\sub")]);
        assert_eq!(out, Outcome { steps, ..Outcome::default() });
        let there = |d: &str| format!(r"{d}\ | {d}\b.txt=b | {d}\sub\ | {d}\sub\c.txt=c");
        let tree = p.tree();
        assert!(tree.ends_with(&there("d")), "{tree}");

        // Lo que se corta ya no está en él, y no se puede volver a meter. De las carpetas deja el sitio, vacías.
        let mut out = take(carried(&inside(&own)), &p.folder("e"), true, &|| ()).unwrap();
        out.over.sort();
        assert_eq!(out, Outcome { over: p.all(&[r"e\b.txt", r"e\sub"]), ..Outcome::default() });
        let tree = p.tree();
        let is_left = |i: &IShellItem| called(i) == p.at(r"cosas.zip\sub") && inside(i).is_empty();
        assert!(tree.ends_with(&there("e")) && inside(&own).iter().all(is_left), "{tree}");
    }

    /// Todo lo que hay menos los comprimidos.
    fn others(p: &Place) -> String {
        let tree = p.tree();
        tree.split(" | ").filter(|own| !own.contains(".zip=")).collect::<Vec<_>>().join(" | ")
    }

    /// Lo de cada comprimido queda a su lado: en una carpeta que se llama como él o, si es una cosa sola, tal cual.
    #[test]
    fn se_extrae() {
        let p = Place::new("extraer");
        p.file("uno.zip", zip(&[("ñandú 日本.txt", "1")]));
        p.file("fotos.zip", zip(&[("Las mías/", ""), ("Las mías/más/b.txt", "b"), ("Las mías/a.txt", "a")]));
        p.file(r"d\varios.zip", zip(&[("a.txt", "a"), ("c/d.txt", "d")]));
        p.file("hueco.zip", zip(&[("nada/", "")]));
        // Este nombre se lo guarda Windows.
        p.file("raro.zip", zip(&[("CON", "r")]));
        let zips = ["uno.zip", "fotos.zip", r"d\varios.zip", "hueco.zip", "raro.zip"];
        let mut before = others(&p);
        for number in ["", " (2)"] {
            let start = Instant::now();
            let out = run(Job::Unpack(p.all(&zips)));
            println!("{:?}: {}", start.elapsed(), others(&p));
            let own = |name: &str| name.replace('#', number);
            let made = ["ñandú 日本#.txt", "Las mías#", r"d\varios#", "nada#", "raro#"].map(own);
            let steps: Vec<_> = zips.into_iter().zip(made.each_ref().map(String::as_str)).collect();
            assert_eq!(out, Outcome { steps: p.pairs(&steps), ..Outcome::default() });
            let news = [
                "ñandú 日本#.txt=1",
                r"Las mías#\ | Las mías#\a.txt=a | Las mías#\más\ | Las mías#\más\b.txt=b",
                r"d\varios#\ | d\varios#\a.txt=a | d\varios#\c\ | d\varios#\c\d.txt=d",
                r"nada#\",
                r"raro#\ | raro#\CON=r",
            ];
            let after = others(&p);
            let has = |all: &str, one: &str| all.split(" | ").any(|own| own == one);
            for one in news.map(own).iter().flat_map(|n| n.split(" | ")) {
                assert!(has(&after, one) && !has(&before, one), "{one}: {after}");
            }
            before = after;
        }

        // Lo que no se puede abrir, lo que no lleva nada, o nada que vea Windows, y lo que ya no está. Lo demás sale.
        p.file("roto.zip", "esto no es un zip");
        p.file("vacío.zip", zip(&[]));
        p.file("oculto.zip", zip(&[("punto.", "1")]));
        p.file("con.zip", zip(&[("a.txt", "a"), ("b.txt", "b")]));
        fs::write(route::long(&p.at("punto.zip.")), zip(&[("a.txt", "a")])).unwrap();
        let paths = p.all(&["roto.zip", "nada.zip", "vacío.zip", "oculto.zip", "uno.zip", "punto.zip.", "con.zip"]);
        let left = p.all(&["roto.zip", "vacío.zip", "oculto.zip"]);
        let (gone, odd) = (p.all(&["nada.zip"]), p.all(&["punto.zip."]));
        let steps = p.pairs(&[("uno.zip", "ñandú 日本 (3).txt"), ("con.zip", "con (2)")]);
        assert_eq!(run(Job::Unpack(paths)), Outcome { steps, left, gone, odd, ..Outcome::default() });
    }

    /// Los demás que sabe abrir Windows.
    #[test]
    fn se_extrae_lo_que_no_es_un_zip() {
        let p = Place::new("extraer otros");
        p.file(r"o\a.txt", "a");
        p.file(r"o\c\d.txt", "d");
        for ext in ["tar", "7z", "tgz", "tar.gz", "tar.zst"] {
            let (path, from) = (p.at(&format!("cosas.{ext}")), p.at("o"));
            let args = ["-a", "-cf", &path, "-C", &from, "a.txt", "c"];
            assert!(Command::new(r"C:\Windows\System32\tar.exe").args(args).status().unwrap().success());
            let out = run(Job::Unpack(vec![path.clone()]));
            assert_eq!(out, Outcome { steps: vec![(path.clone(), p.at("cosas"))], ..Outcome::default() });
            fs::remove_file(path).unwrap();
            let own = r"cosas\ | cosas\a.txt=a | cosas\c\ | cosas\c\d.txt=d";
            assert_eq!(p.tree(), format!("{own} | {}", own.replace("cosas", "o")), "{ext}");
            fs::remove_dir_all(p.at("cosas")).unwrap();
        }
    }

    /// Se llama como lo primero que lleva, y al extraerlo sale lo mismo. Todo en una: Windows dice que ha acabado por
    /// un solo sitio para todo el proceso.
    #[test]
    fn se_comprime() {
        let p = Place::new("comprimir");
        p.file(r"v1.2\ñandú 日本.txt", "1");
        p.file(r"v1.2\más\b.txt", "b");
        p.folder(r"v1.2\más\nada");
        for name in ["a.txt", "a (7).txt", ".con punto", "LEEME", "doble.tar.gz"] {
            p.file(name, name);
        }
        fs::write(route::long(&p.at("raro.")), "r").unwrap();
        let before = p.tree();
        for (paths, name) in [
            (&["v1.2"][..], "v1.2.zip"),
            (&["v1.2"], "v1.2 (2).zip"),
            (&["a.txt", "v1.2", "LEEME"], "a.zip"),
            (&["a.txt"], "a (2).zip"),
            (&["a.zip"], "a (3).zip"),
            (&["a (7).txt"], "a (7).zip"),
            (&[".con punto"], ".con punto.zip"),
            (&["LEEME"], "LEEME.zip"),
            (&["doble.tar.gz"], "doble.tar.zip"),
        ] {
            let start = Instant::now();
            let out = run(Job::Pack(p.all(paths)));
            println!("{name}: {:?}", start.elapsed());
            assert_eq!(out, Outcome { steps: p.pairs(&[("", name)]), ..Outcome::default() });
        }
        assert_eq!(others(&p), before);

        let out = run(Job::Unpack(p.all(&["v1.2 (2).zip", "a.zip"])));
        let steps = p.pairs(&[("v1.2 (2).zip", "v1.2 (2)"), ("a.zip", "a")]);
        assert_eq!(out, Outcome { steps, ..Outcome::default() });
        let of = |folder: &str| -> Vec<String> {
            let (tree, root) = (p.tree(), format!(r"{folder}\"));
            let inside = tree.split(" | ").filter_map(|own| own.strip_prefix(&root));
            inside.filter(|own| !own.is_empty()).map(String::from).collect()
        };
        assert_eq!((of("v1.2 (2)"), of(r"a\v1.2")), (of("v1.2"), of("v1.2")));
        assert_eq!(
            of("a").iter().filter(|own| !own.contains('\\')).collect::<Vec<_>>(),
            ["a.txt=a.txt", "LEEME=LEEME"]
        );

        // Los que ya no están y los que Windows no entiende no estorban a los demás.
        let out = run(Job::Pack(p.all(&["nada", "raro.", "LEEME"])));
        let steps = p.pairs(&[("", "LEEME (2).zip")]);
        let own = Outcome { steps, gone: p.all(&["nada"]), odd: p.all(&["raro."]), ..Outcome::default() };
        assert_eq!(out, own);
        assert_eq!(run(Job::Pack(p.all(&["nada"]))), Outcome { gone: p.all(&["nada"]), ..Outcome::default() });
    }

    /// Lo que se saca de la Papelera de Windows recupera su nombre, y al deshacerlo vuelve a ella.
    #[test]
    fn se_saca_de_la_papelera_de_windows() {
        let _alone = BIN.lock();
        let _com = Com::new();
        let p = Place::new("sacar");
        p.file("a.txt", "a");
        p.file(r"c\x.txt", "x");
        let to = p.folder("d");
        let many = binned(&p);
        let kept: Vec<_> = run(Job::Bin(p.all(&["a.txt", "c"]))).steps.into_iter().map(|s| s.1).collect();
        let bin: IShellItem =
            unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }.unwrap();
        let at = |i: &IShellItem| kept.iter().position(|p| *p == called(i));
        let mut own = inside(&bin);
        own.retain(|i| at(i).is_some());
        own.sort_by_key(at);
        let out = take(carried(&own), &to, true, &|| ()).unwrap();
        let steps: Vec<_> = kept.iter().cloned().zip(p.all(&[r"d\a.txt", r"d\c"])).collect();
        assert_eq!(out, Outcome { steps, ..Outcome::default() });
        assert_eq!((p.tree().as_str(), binned(&p)), (r"d\ | d\a.txt=a | d\c\ | d\c\x.txt=x", many));

        let undo = Job::Move { paths: kept, to }.reverse(&out).unwrap();
        let out = run(undo.clone());
        assert_eq!((p.tree().as_str(), binned(&p)), (r"d\", many + 2));
        quick::run(undo.reverse(&out).unwrap(), None);
        assert_eq!(binned(&p), many);
    }
}
