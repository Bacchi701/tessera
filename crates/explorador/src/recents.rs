//! Lo que Windows recuerda que se ha usado: los archivos recientes y los favoritos, y las carpetas ancladas de su
//! explorador. Se lee de las listas que guarda en el disco: preguntárselo tarda bastante más, y mete en el programa el
//! código de otros.

use crate::reader::{as_raw, each, is_near, within};
use crate::{here, links};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::time::Duration;
use tessera_core::folder::Raw;
use tessera_core::jumps::{self, Jump};
use tessera_core::link;
use tessera_core::route::{self, Typed};
use windows::Win32::Storage::FileSystem::FindExSearchNameMatch;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::UI::Shell::{FOLDERID_Recent, SHARD_PATHW, SHAddToRecentDocs};
use windows::core::{GUID, HSTRING};

/// Su lista de archivos, y la de carpetas.
const FILES: &str = "5f7b5f1e01b83767";
const FOLDERS: &str = "f01b4d95cf55d32a";
/// Los que enseña Windows en su inicio. A los que no salen ahí no se les puede quitar de la lista.
const MOST: usize = 20;
/// Las veces que se mira una lista que no se entiende, por si Windows la está escribiendo, y lo que se espera entre una y
/// otra.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(20);
/// Las que se mira si ya ha quitado uno de ella.
const GOES: u32 = 100;

/// Un archivo que está en su sitio, con su ruta.
type One = (String, Raw<'static>);

/// Los archivos del inicio.
#[derive(Debug, Default)]
pub struct Files {
    pub stars: Vec<One>,
    pub recent: Vec<One>,
}

impl Files {
    /// Los favoritos y los recientes, como los quiere el núcleo.
    pub fn raws(&self) -> [Vec<Raw<'_>>; 2] {
        [&self.stars, &self.recent].map(|all| all.iter().map(|(path, r)| Raw { name: path, ..*r }).collect())
    }

    /// Quita unos de una de las dos, sin esperar a que lo haga Windows.
    pub fn forget(&mut self, paths: &[String], stars: bool) {
        let list = if stars { &mut self.stars } else { &mut self.recent };
        list.retain(|(own, _)| !is_among(own, paths));
    }
}

fn is_among(own: &str, paths: &[String]) -> bool {
    paths.iter().any(|p| route::is_same(p, own))
}

/// Le dice a Windows que se ha usado un archivo.
pub fn add(path: &str) {
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(HSTRING::from(path).as_ptr().cast())) };
}

/// Las carpetas que hay ancladas en el explorador de Windows, en su orden y sin mirar si siguen ahí, que podría tardar.
/// Nada si no se sabe cuáles son.
pub fn pins() -> Option<Vec<String>> {
    let all = list(&folder()?, FOLDERS, 1)?;
    Some(jumps::pinned(all).iter().filter_map(|own| place(own)).collect())
}

/// Las carpetas de la persona las apunta con el número que les da Windows.
fn place(own: &str) -> Option<String> {
    match own.strip_prefix("knownfolder:") {
        Some(id) => here::place(&GUID::try_from(id.trim_matches(['{', '}'])).ok()?),
        None => whole(own, |_| None),
    }
}

/// Los archivos que enseña Windows en su inicio, los que siguen en su sitio. Puede tardar, si un disco está dormido.
pub fn files() -> Files {
    // Una unidad sin disco no tiene que sacar un aviso.
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
    folder().map(|folder| files_in(&folder)).unwrap_or_default()
}

fn files_in(folder: &str) -> Files {
    let Some(all) = list(folder, FILES, TRIES) else {
        return Files { stars: vec![], recent: there(leads(folder).into_iter().map(|(_, to)| to)) };
    };
    Files { stars: there(jumps::pinned(all.clone())), recent: there(jumps::latest(all, MOST)) }
}

/// Espera a que Windows los quite de sus recientes, o de sus favoritos. Si no se sabe cómo es su lista, quita lo que se
/// enseña en su lugar. Dice si ya no están.
pub fn is_rid_of(paths: &[String], stars: bool) -> bool {
    let Some(folder) = folder() else { return false };
    (0..GOES).any(|n| {
        if n > 0 {
            std::thread::sleep(PAUSE);
        }
        let Some(all) = list(&folder, FILES, TRIES) else {
            drop_leads(&folder, paths);
            return true;
        };
        !all.iter().any(|j| if stars { j.pin.is_some() } else { !j.gone } && is_among(&j.path, paths))
    })
}

/// Dónde guarda Windows lo que se ha usado.
fn folder() -> Option<String> {
    here::place(&FOLDERID_Recent)
}

fn list(folder: &str, name: &str, tries: u32) -> Option<Vec<Jump>> {
    let path = format!(r"{folder}\AutomaticDestinations\{name}.automaticDestinations-ms");
    for n in 0..tries {
        if n > 0 {
            std::thread::sleep(PAUSE);
        }
        match std::fs::read(&path) {
            Ok(file) => {
                if let Some(all) = jumps::read(&file) {
                    return Some(all);
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    None
}

/// Los accesos directos que deja Windows cada vez que se abre un archivo, de lo último a lo primero, y a dónde llevan. Es
/// lo que queda si no se entiende su lista: de los que se llaman igual solo está el último.
fn leads(folder: &str) -> Vec<(String, String)> {
    let mut all = vec![];
    let _ = each(&within(folder, "*.lnk"), FindExSearchNameMatch, |f, name| {
        let when = (f.ftLastWriteTime.dwHighDateTime, f.ftLastWriteTime.dwLowDateTime);
        all.extend(String::from_utf16(name).ok().map(|name| (when, name)));
        true
    });
    all.sort_by(|a, b| b.cmp(a));
    let leads = all.into_iter().filter_map(|(_, name)| {
        let own = route::join(folder, &name);
        let lead = link::read(&links::read(&own)?, links::old)?;
        Some((own, whole(&lead.path.filter(|_| !lead.is_folder)?, here::var)?))
    });
    leads.take(MOST).collect()
}

fn drop_leads(folder: &str, paths: &[String]) {
    for (own, _) in leads(folder).iter().filter(|(_, to)| is_among(to, paths)) {
        let _ = std::fs::remove_file(own);
    }
}

/// Lo apuntado, si es una ruta. También puede ser una dirección de internet, o algo que solo entiende Windows.
fn whole(own: &str, var: impl Fn(&str) -> Option<String>) -> Option<String> {
    match route::typed(own, None, var)? {
        Typed::Path(path) => Some(path),
        _ => None,
    }
}

/// Los que siguen en su sitio, cada uno una vez. De los de la red no se sabe sin ir a preguntarle.
fn there(all: impl IntoIterator<Item = String>) -> Vec<One> {
    let mut seen = HashSet::new();
    let paths = all.into_iter().filter_map(|own| whole(&own, |_| None));
    paths.filter(|p| is_near(p) && seen.insert(route::key(p))).filter_map(|p| one(&p)).collect()
}

fn one(path: &str) -> Option<One> {
    let folder = route::parent(path)?;
    let mut out = None;
    let _ = each(&HSTRING::from(route::long(path)), FindExSearchNameMatch, |f, name| {
        out =
            as_raw(folder, f, name, None, |Raw { name, odd, folder: is_folder, bits, size, changed, made, .. }| {
                let own = Raw { odd, bits, size, changed, made, ..Raw::default() };
                (!is_folder).then(|| (route::join(folder, name), own))
            });
        false
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Com, OPTIONS, Place, link, mark, used};
    use std::time::{Instant, SystemTime};
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
    use windows::Win32::UI::Shell::FOLDERID_Downloads;

    #[test]
    fn las_carpetas_ancladas() {
        let start = Instant::now();
        let all = pins().unwrap();
        println!("{all:#?}\nen {:?}", start.elapsed());
        // En una cuenta sin tocar son las de la persona.
        assert_eq!(all, here::usual(true).into_iter().map(|u| u.path).collect::<Vec<_>>());
        assert_eq!(place("knownfolder:{374DE290-123F-4565-9164-39C4925E467B}"), here::place(&FOLDERID_Downloads));
        assert_eq!(place(r"D:\una\otra").as_deref(), Some(r"D:\una\otra"));
        // Puede haber cosas que no son carpetas, o que aquí no se conocen.
        for other in ["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "https://a.b/c", "knownfolder:{una}", "knownfolder:"]
        {
            assert_eq!(place(other), None, "{other}");
        }
    }

    #[test]
    fn los_archivos_que_se_han_usado() {
        let (_alone, _com) = (OPTIONS.lock(), Com::new());
        let p = Place::new("usados");
        let [a, b, c, d] = ["a.txt", "Ñandú 日本.txt", r"dentro\a.txt", "d.txt"].map(|name| p.file(name, name));
        [&a, &b, &c].into_iter().for_each(|path| used(path));
        p.remembers(&[], &[r"dentro\a.txt", "Ñandú 日本.txt", "a.txt"]);
        let start = Instant::now();
        println!("{:#?}\nen {:?}", files(), start.elapsed());
        // El último que se usa va delante, y se sabe cómo está ahora. Windows no cuenta volver a usar uno enseguida.
        mark(&d, FILE_ATTRIBUTE_HIDDEN);
        used(&d);
        let all = p.remembers(&[], &["d.txt", r"dentro\a.txt", "Ñandú 日本.txt", "a.txt"]);
        let own = &all.recent[0].1;
        assert_eq!((own.size, own.bits & FILE_ATTRIBUTE_HIDDEN.0, own.folder), (5, FILE_ATTRIBUTE_HIDDEN.0, false));
        assert!(own.changed > 0 && own.made > 0);
        // Los que ya no están y las carpetas no salen.
        std::fs::remove_file(b).unwrap();
        used(&p.folder("carpeta"));
        p.remembers(&[], &["d.txt", r"dentro\a.txt", "a.txt"]);
    }

    #[test]
    fn si_no_se_entiende_la_lista() {
        let _com = Com::new();
        let p = Place::new("sin lista");
        let folder = p.folder("recientes");
        for name in ["a.txt", "b.txt", "c.txt"] {
            p.file(name, name);
        }
        p.folder("una");
        for (n, name) in ["c.txt", "a.txt", "una", "no está.txt", "b.txt"].into_iter().enumerate() {
            let at = p.at(&format!(r"recientes\{name}.lnk"));
            link(&at, &p.at(name));
            // Cada uno, un minuto después que el anterior.
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + 60 * n as u64);
            std::fs::File::options().write(true).open(at).unwrap().set_modified(when).unwrap();
        }
        let is = |want: &[&str]| {
            let got = files_in(&folder);
            assert_eq!(got.recent.into_iter().map(|own| own.0).collect::<Vec<_>>(), p.all(want));
            assert!(got.stars.is_empty());
        };
        // No la hay, y luego hay una que no se entiende.
        is(&["b.txt", "a.txt", "c.txt"]);
        let list = format!(r"recientes\AutomaticDestinations\{FILES}.automaticDestinations-ms");
        p.file(&list, "de otra manera");
        is(&["b.txt", "a.txt", "c.txt"]);
        drop_leads(&folder, &[p.at("A.TXT")]);
        is(&["b.txt", "c.txt"]);
        assert!(["a.txt", &list].iter().all(|name| std::path::Path::new(&p.at(name)).exists()));
    }
}
