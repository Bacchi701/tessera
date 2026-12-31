//! Lo que se hace al momento, sin preguntar nada y sin llamar a nadie: cambiar un nombre, crear algo y mover de una
//! carpeta a otra de la misma unidad. Lo que no se pueda así, o pueda necesitar una pregunta, se le deja a Windows.

use crate::items::bits;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use tessera_core::browse_work::No;
use tessera_core::deeds::{Job, Outcome, Seed, is_binned};
use tessera_core::route;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::core::{BOOL, HSTRING, Result};

/// Lo hecho, y lo que no.
#[derive(Debug, PartialEq)]
pub struct Quick {
    pub out: Outcome,
    /// Lo que tiene que hacer Windows.
    pub rest: Option<Job>,
    /// Qué le pasa al nombre, si es por eso por lo que no se ha podido lo primero que no.
    pub why: Option<No>,
}

/// Lo que entra o sale de `cloud`, la carpeta de la nube, lo tiene que mover Windows, que pregunta y se lo cuenta.
pub fn run(job: Job, cloud: Option<&str>) -> Quick {
    let mut hand = Hand { cloud, folders: HashMap::new(), out: Outcome::default(), why: None };
    let rest = match job {
        Job::Move { mut paths, to } => {
            paths.retain(|p| has_page(p) || !hand.send(p, &route::join(&to, route::name(p)), false));
            Job::Move { paths, to }.tidy()
        }
        // Lo de detrás puede necesitar lo de delante.
        Job::Put(mut all) => {
            let done = all.iter().position(|(from, to)| !hand.put(from, to)).unwrap_or(all.len());
            all.drain(..done);
            Job::Put(all).tidy()
        }
        Job::Make { path, seed } => (!hand.make(&path, &seed)).then_some(Job::Make { path, seed }),
        Job::Copy { .. } | Job::Bin(_) | Job::Erase(_) | Job::Take { .. } => Some(job),
        Job::Link(_) | Job::Unpack(_) | Job::Pack(_) => Some(job),
    };
    leave_bin(&hand.out.steps);
    Quick { out: hand.out, rest, why: hand.why }
}

/// Al lado de cada cosa que va a la Papelera se apunta de dónde era. Al sacarla sobra, y su dibujo puede cambiar.
pub fn leave_bin(steps: &[(String, String)]) {
    windows_core::link!("shell32.dll" "system" fn SHUpdateRecycleBinIcon());
    let out: Vec<&String> = steps.iter().map(|s| &s.0).filter(|p| is_binned(p)).collect();
    for path in &out {
        if let (Some(folder), Some(name)) = (route::parent(path), route::name(path).strip_prefix("$R")) {
            let _ = fs::remove_file(route::long(&route::join(folder, &format!("$I{name}"))));
        }
    }
    if !out.is_empty() {
        unsafe { SHUpdateRecycleBinIcon() };
    }
}

/// Lo que una carpeta les pasa a las cosas que se crean en ella: si las comprime o las cifra, y sus permisos.
type Gifts = (u32, Vec<Vec<u8>>);

struct Hand<'a> {
    cloud: Option<&'a str>,
    /// Lo que pasa cada carpeta, si se sabe.
    folders: HashMap<String, Option<Gifts>>,
    out: Outcome,
    why: Option<No>,
}

fn own(path: &str) -> HSTRING {
    route::long(path).into()
}

fn no(why: WIN32_ERROR) -> Option<No> {
    match why {
        ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS => Some(No::There),
        ERROR_INVALID_NAME | ERROR_BAD_PATHNAME => Some(No::Name),
        ERROR_FILENAME_EXCED_RANGE | ERROR_BUFFER_OVERFLOW => Some(No::Long),
        _ => None,
    }
}

/// Le cambia el nombre a algo, o lo lleva a otra carpeta de la misma unidad. No lo pone encima de otro.
pub fn shift(from: &str, to: &str) -> Result<()> {
    let go = |from: &str, to: &str| unsafe { MoveFileExW(&own(from), &own(to), MOVE_FILE_FLAGS(0)) };
    go(from, to)?;
    let (was, name) = (route::name(from), route::name(to));
    if was == name || !route::is_same(from, to) || written(to).as_deref() != Some(was) {
        return Ok(());
    }
    // En una memoria, Windows dice que sí a cambiar solo las mayúsculas y no lo hace. Pasando por otro nombre, sí.
    let up = route::parent(to).unwrap_or_default();
    let is_taken = |name: &str| bits(&route::join(up, name)).is_some();
    let other = route::join(up, &route::free(name, false, is_taken));
    go(from, &other)?;
    go(&other, to).inspect_err(|_| _ = go(&other, from))
}

/// Con qué mayúsculas está escrito en el disco el nombre de algo.
fn written(path: &str) -> Option<String> {
    let mut found = WIN32_FIND_DATAW::default();
    unsafe { FindClose(FindFirstFileW(&own(path), &mut found).ok()?) }.ok()?;
    Some(String::from_utf16_lossy(found.cFileName.split(|u| *u == 0).next()?))
}

/// Crea algo con lo que lleve dentro. Nunca encima de otro, y si no sale no deja nada.
pub fn sow(path: &str, seed: &Seed) -> io::Result<()> {
    let own = route::long(path);
    let mut from: Box<dyn Read> = match seed {
        Seed::Folder => return fs::create_dir(own),
        Seed::Empty => Box::new(io::empty()),
        Seed::Bytes(bytes) => Box::new(bytes.as_slice()),
        Seed::Like(other) => Box::new(File::open(route::long(other))?),
    };
    let mut to = File::create_new(&own)?;
    io::copy(&mut from, &mut to).map(drop).inspect_err(|_| {
        drop(to);
        let _ = fs::remove_file(&own);
    })
}

impl Hand<'_> {
    fn make(&mut self, path: &str, seed: &Seed) -> bool {
        let done = sow(path, seed);
        let is_done = done.is_ok();
        match done {
            Ok(()) => self.out.steps.push((String::new(), path.into())),
            Err(e) => self.why = e.raw_os_error().and_then(|n| no(WIN32_ERROR(n as u32))),
        }
        is_done
    }

    /// Falso si tiene que hacerlo Windows, y con ello lo que venga detrás.
    fn put(&mut self, from: &str, to: &str) -> bool {
        if to.is_empty() {
            // Solo se quita si no tiene nada.
            if fs::remove_dir(route::long(from)).is_ok() {
                self.out.steps.push((from.into(), String::new()));
            }
            return true;
        }
        if !from.is_empty() {
            return self.send(from, to, true);
        }
        let is_there = fs::create_dir_all(route::long(to)).is_ok();
        if is_there {
            self.out.steps.push((String::new(), to.into()));
        }
        is_there
    }

    /// Lleva una cosa a su sitio. Con `makes`, hace antes la carpeta en la que va si no está.
    fn send(&mut self, from: &str, to: &str, makes: bool) -> bool {
        let Some(bits) = bits(from) else {
            let is_gone = [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].contains(&unsafe { GetLastError() });
            if is_gone {
                self.out.gone.push(from.into());
            }
            return is_gone;
        };
        if let Some(folder) = route::parent(to).filter(|_| makes) {
            let _ = fs::create_dir_all(route::long(folder));
        }
        if !self.is_simple(from, to, bits) {
            return false;
        }
        if let Err(e) = shift(from, to) {
            self.why = self.why.or(WIN32_ERROR::from_error(&e).and_then(no));
            return false;
        }
        self.out.steps.push((from.into(), to.into()));
        true
    }

    /// Si da igual que lo mueva Windows.
    fn is_simple(&mut self, from: &str, to: &str, bits: FILE_FLAGS_AND_ATTRIBUTES) -> bool {
        let is = |bit| bits.contains(bit);
        // Las carpetas con dibujo o nombre propios, como Documentos, van marcadas como de solo lectura.
        if is(FILE_ATTRIBUTE_SYSTEM) || is(FILE_ATTRIBUTE_DIRECTORY) && is(FILE_ATTRIBUTE_READONLY) {
            return false;
        }
        let (Some(a), Some(b)) = (route::parent(from), route::parent(to)) else { return false };
        if route::is_same(a, b) {
            return true;
        }
        let is_away = [FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS];
        let crosses = self.cloud.is_some_and(|c| route::is_in(from, c) != route::is_in(to, c));
        !crosses && !is_away.into_iter().any(is) && (is_binned(from) || self.are_alike(a, b))
    }

    /// Las dos les pasan lo mismo a las cosas que se crean en ellas. Lo que se mueve a mano se queda con lo que traía.
    fn are_alike(&mut self, a: &str, b: &str) -> bool {
        for folder in [a, b] {
            if !self.folders.contains_key(folder) {
                self.folders.insert(folder.into(), gifts(folder));
            }
        }
        self.folders[a].is_some() && self.folders[a] == self.folders[b]
    }
}

/// Una página guardada va con la carpeta de sus imágenes, «página_archivos», y al mover una Windows se lleva las dos.
fn has_page(path: &str) -> bool {
    let (start, kinds) = (path.len() - route::name(path).len(), ["htm", "html"]);
    if kinds.contains(&route::ext(&path[start..]).as_str()) {
        return true;
    }
    let Some(end) = path[start..].rfind(['_', '.', '-']) else { return false };
    let is_folder = bits(path).is_some_and(|b| b.contains(FILE_ATTRIBUTE_DIRECTORY));
    is_folder && kinds.iter().any(|ext| bits(&format!("{}.{ext}", &path[..start + end])).is_some())
}

fn gifts(folder: &str) -> Option<Gifts> {
    let (is, folder) = (bits(folder)?, own(folder));
    let (what, mut long) = (DACL_SECURITY_INFORMATION.0, 0);
    let mut all = vec![];
    unsafe {
        let _ = GetFileSecurityW(&folder, what, None, 0, &mut long);
        let mut held = vec![0u64; long.div_ceil(8) as usize];
        let d = PSECURITY_DESCRIPTOR(held.as_mut_ptr().cast());
        GetFileSecurityW(&folder, what, Some(d), long, &mut long).ok().ok()?;
        let (mut has, mut acl, mut usual) = (BOOL(0), std::ptr::null_mut(), BOOL(0));
        GetSecurityDescriptorDacl(d, &mut has, &mut acl, &mut usual).ok()?;
        let many = if has.as_bool() && !acl.is_null() { (*acl).AceCount } else { 0 };
        for n in 0..many {
            let mut at = std::ptr::null_mut();
            GetAce(acl, n.into(), &mut at).ok()?;
            let head: ACE_HEADER = *at.cast();
            let passes = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
            if u32::from(head.AceFlags) & passes.0 != 0 {
                let mut own = std::slice::from_raw_parts(at.cast::<u8>(), head.AceSize.into()).to_vec();
                // Da igual si la suya la ha puesto alguien o le viene de la de encima.
                own[1] &= !(INHERITED_ACE.0 as u8);
                all.push(own);
            }
        }
    }
    // Windows puede tener apuntado dos veces el mismo.
    all.sort();
    all.dedup();
    Some((is.0 & (FILE_ATTRIBUTE_COMPRESSED.0 | FILE_ATTRIBUTE_ENCRYPTED.0), all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Place, mark};
    use std::process::Command;
    use std::time::Instant;

    fn done(steps: Vec<(String, String)>) -> Quick {
        Quick { out: Outcome { steps, ..Outcome::default() }, rest: None, why: None }
    }

    #[test]
    fn se_cambia_el_nombre() {
        let p = Place::new("nombres al momento");
        let rename = |from: &str, to: &str| run(Job::Put(p.pairs(&[(from, to)])), None);
        p.file("a.txt", "a");
        p.file("b.txt", "b");
        p.file(r"car\x.txt", "x");
        mark(&p.file("leer.txt", "l"), FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN);
        fs::write(route::long(&p.at("raro.")), "r").unwrap();
        for (from, to) in [
            ("a.txt", "ñandú 日本.txt"),
            ("ñandú 日本.txt", "Ñandú 日本.TXT"),
            ("car", "CAR"),
            ("leer.txt", "leído.bin"),
            // Con ese nombre Windows no puede con él, y así vuelve a poder.
            ("raro.", "normal"),
        ] {
            assert_eq!(rename(from, to), done(p.pairs(&[(from, to)])), "{from}");
        }
        assert_eq!(p.tree(), r"b.txt=b | CAR\ | CAR\x.txt=x | leído.bin=l | normal=r | Ñandú 日本.TXT=a");

        // No se pone encima de otro, ni aunque sea de solo lectura.
        for (to, why) in [("leído.bin", No::There), ("b?.txt", No::Name)] {
            let q = rename("b.txt", to);
            assert_eq!((&q.out, q.why), (&Outcome::default(), Some(why)));
            assert_eq!(q.rest, Some(Job::Put(p.pairs(&[("b.txt", to)]))));
        }
        let q = rename("nada", "algo");
        assert_eq!((q.out, q.rest), (Outcome { gone: p.all(&["nada"]), ..Outcome::default() }, None));
        assert_eq!(p.tree(), r"b.txt=b | CAR\ | CAR\x.txt=x | leído.bin=l | normal=r | Ñandú 日本.TXT=a");
    }

    #[test]
    fn se_crea_vacio_y_sin_tocar_lo_que_hay() {
        let p = Place::new("crear al momento");
        for (name, seed) in [("c", Seed::Folder), ("a.txt", Seed::Empty)] {
            let job = || Job::Make { path: p.at(name), seed: seed.clone() };
            assert_eq!(run(job(), None), done(p.pairs(&[("", name)])));
            if seed == Seed::Empty {
                assert_eq!(fs::read(p.at(name)).unwrap(), b"");
                p.file(name, "algo");
            }
            let again = run(job(), None);
            assert_eq!(again, Quick { out: Outcome::default(), rest: Some(job()), why: Some(No::There) });
        }
        assert_eq!(p.tree(), r"a.txt=algo | c\");
    }

    #[test]
    fn se_crea_con_lo_que_lleva_dentro() {
        let p = Place::new("crear con algo");
        let model = p.file("modelo.dat", "del modelo");
        mark(&model, FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN);
        for (name, seed) in [("a.dat", Seed::Bytes(b"de unos bytes".to_vec())), ("b.dat", Seed::Like(model.clone()))] {
            let job = || Job::Make { path: p.at(name), seed: seed.clone() };
            assert_eq!(run(job(), None), done(p.pairs(&[("", name)])));
            // Es uno nuevo, y no tiene nada más del modelo.
            assert_eq!(bits(&p.at(name)), Some(FILE_ATTRIBUTE_ARCHIVE));
            let again = run(job(), None);
            assert_eq!(again, Quick { out: Outcome::default(), rest: Some(job()), why: Some(No::There) });
        }
        // Si no se puede leer el modelo, no queda nada a medias.
        for model in ["no está.dat", ""] {
            let job = || Job::Make { path: p.at("c.dat"), seed: Seed::Like(p.at(model)) };
            assert_eq!(run(job(), None), Quick { out: Outcome::default(), rest: Some(job()), why: None });
        }
        assert_eq!(p.tree(), "a.dat=de unos bytes | b.dat=del modelo | modelo.dat=del modelo");
        mark(&model, FILE_ATTRIBUTE_NORMAL);
    }

    #[test]
    fn se_mueve_lo_que_no_necesita_preguntas() {
        let p = Place::new("mover al momento");
        for (name, what) in [("a.txt", "a"), ("b.txt", "nuevo"), (r"c\x.txt", "x"), (r"d\b.txt", "viejo")] {
            p.file(name, what);
        }
        let shift = |names: &[&str], to: &str| Job::Move { paths: p.all(names), to: p.at(to) };
        let q = run(shift(&["a.txt", "b.txt", "nada", "c"], "d"), None);
        let steps = p.pairs(&[("a.txt", r"d\a.txt"), ("c", r"d\c")]);
        assert_eq!(q.out, Outcome { steps, gone: p.all(&["nada"]), ..Outcome::default() });
        // Si lo de allí se sustituye o no, lo pregunta Windows.
        assert_eq!((q.rest, q.why), (Some(shift(&["b.txt"], "d")), Some(No::There)));
        assert_eq!(p.tree(), r"b.txt=nuevo | d\ | d\a.txt=a | d\b.txt=viejo | d\c\ | d\c\x.txt=x");
        // A una que ya no está no se la inventa.
        let job = || shift(&["b.txt"], "no está");
        assert_eq!(run(job(), None).rest, Some(job()));
        for job in [Job::Copy { paths: p.all(&["b.txt"]), to: p.at("d") }, Job::Bin(p.all(&["b.txt"]))] {
            assert_eq!(run(job.clone(), None), Quick { out: Outcome::default(), rest: Some(job), why: None });
        }
        assert_eq!(p.tree(), r"b.txt=nuevo | d\ | d\a.txt=a | d\b.txt=viejo | d\c\ | d\c\x.txt=x");

        // Lo que tarda.
        let many: Vec<String> = (0..1000).map(|n| format!("{n}.dat")).collect();
        many.iter().for_each(|n| _ = p.file(n, "x"));
        let start = Instant::now();
        let q = run(shift(&many.iter().map(String::as_str).collect::<Vec<_>>(), "d"), None);
        println!("mover mil al momento: {:?}", start.elapsed());
        assert_eq!((q.out.steps.len(), q.rest), (1000, None));
    }

    #[test]
    fn cada_cosa_vuelve_a_su_sitio() {
        let p = Place::new("sitios al momento");
        for name in [r"d\x\uno.txt", r"d\dos.txt", r"d\tres.txt"] {
            p.file(name, "-");
        }
        let job = p.pairs(&[
            ("", r"vieja\y"),
            (r"d\x\uno.txt", r"vieja\y\uno.txt"),
            (r"d\nada", "nada"),
            // La carpeta en la que estaba ya no está.
            (r"d\dos.txt", r"otra\más\dos.txt"),
            (r"d\x", ""),
            ("d", ""),
        ]);
        let q = run(Job::Put(job.clone()), None);
        let steps = [0, 1, 3, 4].map(|i| job[i].clone()).to_vec();
        assert_eq!(q.out, Outcome { steps, gone: p.all(&[r"d\nada"]), ..Outcome::default() });
        // La que aún tiene algo no se quita.
        assert_eq!((q.rest, q.why), (None, None));
        let tree =
            r"d\ | d\tres.txt=- | otra\ | otra\más\ | otra\más\dos.txt=- | vieja\ | vieja\y\ | vieja\y\uno.txt=-";
        assert_eq!(p.tree(), tree);

        // En cuanto hay que preguntar, eso y todo lo de detrás lo hace Windows.
        p.file("uno.txt", "otro");
        let job = [
            (r"otra\más\dos.txt", r"d\dos.txt"),
            (r"vieja\y\uno.txt", "uno.txt"),
            (r"d\tres.txt", "tres.txt"),
            (r"otra\más", ""),
        ];
        let q = run(Job::Put(p.pairs(&job)), None);
        assert_eq!(q.out, Outcome { steps: p.pairs(&job[..1]), ..Outcome::default() });
        assert_eq!((q.rest, q.why), (Some(Job::Put(p.pairs(&job[1..]))), Some(No::There)));
        assert!(fs::exists(p.at(r"otra\más")).unwrap() && fs::exists(p.at(r"d\tres.txt")).unwrap());
    }

    #[test]
    fn lo_que_tiene_que_hacer_windows() {
        let p = Place::new("lo de windows");
        p.folder("a");
        p.folder("b");
        let nube = p.folder("nube");
        // En esta entra alguien más, y lo que se le pone dentro tiene que ser también para él.
        let args = [&p.folder("abierta"), "/grant", "*S-1-5-32-546:(OI)(CI)(M)"];
        assert!(Command::new("icacls").args(args).output().unwrap().status.success());
        let file = |name: &str| p.file(name, "x");
        file(r"a\normal.txt");
        mark(&file(r"a\sistema.txt"), FILE_ATTRIBUTE_SYSTEM);
        mark(&file(r"a\lejos.txt"), FILE_ATTRIBUTE_OFFLINE);
        mark(&p.folder(r"a\Documentos"), FILE_ATTRIBUTE_READONLY);
        file(r"a\página.html");
        p.folder(r"a\página_archivos");
        p.folder(r"a\mi-proyecto");
        file(r"nube\suyo.txt");
        file(r"abierta\dentro\suyo.txt");
        let before = p.tree();
        for (from, to) in [
            (r"a\sistema.txt", r"a\sistema 2.txt"),
            (r"a\Documentos", r"a\Mis cosas"),
            (r"a\normal.txt", r"abierta\normal.txt"),
            (r"a\lejos.txt", r"b\lejos.txt"),
            (r"a\normal.txt", r"nube\normal.txt"),
            (r"nube\suyo.txt", r"b\suyo.txt"),
        ] {
            let job = Job::Put(p.pairs(&[(from, to)]));
            let want = Quick { out: Outcome::default(), rest: Some(job.clone()), why: None };
            assert_eq!(run(job, Some(&nube)), want, "{from} a {to}");
        }
        // Al llevar a otra parte una página o la carpeta de sus imágenes, la otra va con ella.
        let page = |name| Job::Move { paths: p.all(&[name]), to: p.at("b") };
        // Y lo que aún no es un archivo hay que pedírselo a quien lo trae, que puede tardar.
        let loose = Job::Take { to: p.at("b"), moves: false, clip: None };
        for job in [page(r"a\página.html"), page(r"a\página_archivos"), loose] {
            assert_eq!(run(job.clone(), None), Quick { out: Outcome::default(), rest: Some(job), why: None });
        }
        assert_eq!(p.tree(), before);
        // Y lo que se le parece pero no lo necesita.
        for (from, to) in [
            (r"a\lejos.txt", r"a\lejos 2.txt"),
            (r"a\página.html", r"a\otra.html"),
            (r"a\página_archivos", r"a\página_files"),
            (r"a\otra.html", r"b\página.html"),
            (r"a\página_files", r"b\página_archivos"),
            (r"a\mi-proyecto", r"b\mi-proyecto"),
            (r"a\normal.txt", r"b\normal.txt"),
            (r"nube\suyo.txt", r"nube\más\suyo.txt"),
            // La de dentro deja entrar a los mismos, porque lo hace la de encima.
            (r"abierta\dentro\suyo.txt", r"abierta\suyo.txt"),
        ] {
            assert_eq!(run(Job::Put(p.pairs(&[(from, to)])), Some(&nube)), done(p.pairs(&[(from, to)])), "{from}");
        }
        let job = Job::Move { paths: p.all(&[r"a\mi-otro_proyecto.txt"]), to: p.at("b") };
        file(r"a\mi-otro_proyecto.txt");
        file(r"a\mi-otro.htm");
        assert_eq!(run(job, None).rest, None);
    }
}
