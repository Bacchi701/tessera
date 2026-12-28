//! Lista de programas instalados. Pedir los iconos al Explorador carga decenas de
//! MB que ya no se devuelven, así que lo hace un proceso aparte que termina: deja
//! la lista y los iconos en dos archivos y el programa principal lee solo lo que
//! enseña.

use crate::programs::{self, Extra, Own};
use crate::surface::Pixels;
use crate::win::{self, wide};
use crate::{frame, icons, paths, steam};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};
use tessera_core::catalog::{Catalog, Facts, Group, housed, is_host};
use tessera_core::search::fold;
use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::{Interface, PCWSTR};

const VERSION: u32 = 3;
const NAME: &str = "programas.json";
const MENU: &str = r"Microsoft\Windows\Start Menu\Programs";
/// Prioridad baja y sin ventana de consola.
const QUIET: u32 = 0x0000_4000 | 0x0800_0000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    /// Identificador con el que Windows lo abre.
    pub id: String,
    /// Ejecutable, si se sabe. De un juego de Steam, su carpeta.
    pub target: String,
    /// Se abre sin argumentos: es el programa y no un acceso a una parte de él.
    pub plain: bool,
    pub group: Group,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    version: u32,
    side: u32,
    icons: String,
    pub apps: Vec<App>,
    /// Lo que el usuario tiene anclado en la barra de Windows.
    pub pins: Vec<String>,
}

/// Los iconos de la lista, uno detrás de otro en su archivo.
pub struct Pictures {
    file: std::fs::File,
    side: u32,
}

impl Pictures {
    pub fn get(&mut self, i: usize) -> Option<Pixels> {
        let mut data = vec![0; (self.side * self.side * 4) as usize];
        self.file.seek(SeekFrom::Start((i * data.len()) as u64)).ok()?;
        self.file.read_exact(&mut data).ok()?;
        Some(Pixels { side: self.side, data })
    }
}

impl Index {
    pub fn load() -> Option<Index> {
        paths::load::<Index>(NAME).filter(|i| i.version == VERSION)
    }

    /// Los iconos se guardaron a este tamaño.
    pub fn fits(&self, side: u32) -> bool {
        self.side == side
    }

    pub fn pictures(&self) -> Option<Pictures> {
        // El nombre viene de un archivo: solo se admite uno de la propia carpeta.
        if self.icons.contains(['/', '\\', ':']) || !(16..=256).contains(&self.side) {
            return None;
        }
        let file = std::fs::File::open(paths::state_dir().join(&self.icons)).ok()?;
        Some(Pictures { file, side: self.side })
    }

    pub fn icon(&self, i: usize) -> Option<Pixels> {
        self.pictures()?.get(i)
    }

    pub fn by_id(&self, id: &str) -> Option<usize> {
        self.apps.iter().position(|a| a.id.eq_ignore_ascii_case(id))
    }

    fn by_target(&self, path: &str) -> Option<usize> {
        let same = |a: &App| !a.target.is_empty() && a.target.eq_ignore_ascii_case(path);
        // Un guion de Python no es el editor que se instala con él.
        let any = || self.apps.iter().position(|a| same(a) && !is_host(path));
        self.apps.iter().position(|a| a.plain && same(a)).or_else(any)
    }

    /// El de Windows al que reemplaza uno de Tessera.
    fn original(&self, own: &Own) -> Option<usize> {
        let same = |a: &App| own.is_original(&a.id, &a.target);
        self.apps.iter().position(|a| a.plain && same(a)).or_else(|| self.apps.iter().position(same))
    }

    /// El programa al que pertenece una ventana, por cómo se identifica y por su ejecutable.
    pub fn owner(&self, id: &str, path: &str) -> Option<usize> {
        let extra = || self.by_id(Extra::of(path)?.id);
        // Uno de Tessera cuenta como el de Windows al que reemplaza: mismo nombre y botón. Si no está,
        // no se busca más: los de Tessera están todos en la misma carpeta.
        if let Some(own) = Own::of(path) {
            return self.original(own).or_else(extra);
        }
        // El Explorador es el único que no dice quién es.
        let shell = win::windows_dir().join("explorer.exe");
        if id.is_empty() && path.eq_ignore_ascii_case(&shell.display().to_string()) {
            return self.by_id("Microsoft.Windows.Explorer");
        }
        let near = || housed(path, self.apps.iter().map(|a| a.target.as_str()));
        self.by_id(id).or_else(extra).or_else(|| self.by_target(path)).or_else(near)
    }
}

impl Index {
    /// El ejecutable que hay detrás de una dirección de la lista de programas, o la propia
    /// ruta. El identificador no lo dice cuando el acceso directo lleva argumentos.
    pub fn exe_of<'a>(&'a self, target: &'a str) -> &'a str {
        let id = target.strip_prefix(programs::LISTED);
        let known = id.and_then(|id| self.by_id(id)).map(|i| self.apps[i].target.as_str());
        known.filter(|t| !t.is_empty()).unwrap_or(target)
    }
}

/// Carpetas del menú Inicio, la de todos y la propia.
fn menus() -> impl Iterator<Item = PathBuf> {
    ["PROGRAMDATA", "APPDATA"].into_iter().filter_map(std::env::var_os).map(|v| PathBuf::from(v).join(MENU))
}

/// Se instaló o se quitó algo desde la última vez, o hace ya un día.
fn stale() -> bool {
    let changed = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(made) = changed(&paths::state_dir().join(NAME)) else { return true };
    let inside = |p: PathBuf| {
        let folders = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path());
        folders.filter(|p| p.is_dir()).chain([p.clone()]).collect::<Vec<_>>()
    };
    let packages = std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join("Packages"));
    let games = steam::home().map(|h| steam::libraries(&h)).unwrap_or_default();
    let mut places = menus().flat_map(inside).chain(packages).chain(games);
    let old = SystemTime::now().duration_since(made).unwrap_or_default() > Duration::from_secs(24 * 3600);
    old || places.any(|p| changed(&p).is_some_and(|t| t > made))
}

/// Mira en otro hilo si la lista está al día y, si no, la rehace otro proceso. Al
/// acabar dice si hay una nueva. `force` la rehace en todo caso.
pub fn refresh(side: u32, force: bool, done: impl FnOnce(bool) + Send + 'static) -> std::io::Result<()> {
    let remake = move || {
        let mut c = Command::new(std::env::current_exe()?);
        c.args(["--indice", &side.to_string()]).creation_flags(QUIET).status()
    };
    let body = move || done((force || stale()) && remake().is_ok_and(|s| s.success()));
    std::thread::Builder::new().name("programas".into()).stack_size(128 * 1024).spawn(body).map(drop)
}

fn prop(item: &IShellItem2, key: &PROPERTYKEY) -> String {
    unsafe { item.GetString(key) }.map(win::taken).unwrap_or_default()
}

fn text(item: &IShellItem2, kind: SIGDN) -> String {
    unsafe { item.GetDisplayName(kind) }.map(win::taken).unwrap_or_default()
}

fn parse(path: &Path) -> Option<IShellItem2> {
    let name = wide(&path.display().to_string());
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()
}

/// Cómo se llama un programa de la lista de instalados, por su identificador. Hace falta COM en el hilo.
pub fn named(id: &str) -> Option<String> {
    let item = parse(Path::new(&format!("{}{id}", programs::LISTED)))?;
    Some(text(&item, SIGDN_NORMALDISPLAY)).filter(|n| !n.is_empty())
}

/// En qué carpeta del menú Inicio está cada acceso directo, por el nombre con el que
/// se enseña. La lista de Windows no lo dice.
fn shortcuts() -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut left: Vec<(PathBuf, String)> = menus().map(|m| (m, String::new())).collect();
    let mut seen = 0;
    while let Some((dir, folder)) = left.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 5000 {
                return out;
            }
            let (path, name) = (e.path(), e.file_name().to_string_lossy().to_string());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                left.push((path, if folder.is_empty() { name } else { folder.clone() }));
            } else if let Some(item) = parse(&path) {
                out.entry(text(&item, SIGDN_NORMALDISPLAY).to_lowercase()).or_insert_with(|| folder.clone());
            }
        }
    }
    out
}

/// De dónde sale el icono de un programa.
enum Picture {
    Item(IShellItem2),
    File(Option<PathBuf>),
}

impl Picture {
    fn read(&self, side: u32) -> Pixels {
        let size = SIZE { cx: side as i32, cy: side as i32 };
        let own = match self {
            Picture::Item(item) => item
                .cast::<IShellItemImageFactory>()
                .and_then(|f| unsafe { f.GetImage(size, SIIGBF_ICONONLY) })
                .ok()
                .and_then(|b| icons::from_bitmap(b, side)),
            // Sin uno propio, un juego sale con el de Steam.
            Picture::File(path) => path.as_ref().and_then(|p| icons::of_picture(p, side)).or_else(|| {
                let steam = steam::home()?.join("steam.exe");
                icons::of_file(&steam.display().to_string(), side)
            }),
        };
        own.unwrap_or_else(|| icons::or_blank(0, "", side))
    }
}

/// Trabajo del proceso auxiliar.
pub fn build(side: u32) -> windows::core::Result<()> {
    let side = side.clamp(16, 256);
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let folder: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
    let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems)? };
    let (catalog, folders) = (Catalog::default(), shortcuts());
    let windir = win::windows_dir().display().to_string();
    let mut found: Vec<(App, Picture)> = vec![];
    loop {
        let mut one = [None];
        let mut n = 0;
        if unsafe { all.Next(&mut one, Some(&mut n)) }.is_err() || n == 0 {
            break;
        }
        let Some(item) = one[0].take().and_then(|i| i.cast::<IShellItem2>().ok()) else { continue };
        let (name, id) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING));
        let target = prop(&item, &PKEY_Link_TargetParsingPath);
        let folder = folders.get(&name.to_lowercase());
        let facts = Facts {
            name: &name,
            id: &id,
            target: &target,
            folder: folder.map_or("", |f| f.as_str()),
            shortcut: folder.is_some(),
            windir: &windir,
        };
        let Some(group) = catalog.group(&facts) else { continue };
        let plain = prop(&item, &PKEY_Link_Arguments).is_empty();
        found.push((App { name, id, target, plain, group }, Picture::Item(item)));
    }
    for g in steam::games() {
        // Los que tienen acceso directo ya están, y con un icono mejor.
        if found.iter().any(|(a, _)| a.id == g.id) {
            continue;
        }
        let facts = Facts { name: &g.name, id: &g.id, ..Default::default() };
        let Some(group) = catalog.group(&facts) else { continue };
        let app = App { name: g.name, id: g.id, target: g.folder, group, ..Default::default() };
        found.push((app, Picture::File(g.icon)));
    }
    let spanish = frame::settings().spanish;
    for e in programs::EXTRA {
        let Some(path) = e.path() else { continue };
        // El de Windows ya está, y al abrirlo sale el de Tessera.
        let own = Own::of(&path.display().to_string());
        if own.is_some_and(|o| found.iter().any(|(a, _)| o.is_original(&a.id, &a.target))) {
            continue;
        }
        let Some(item) = parse(&path) else { continue };
        let name = if spanish { e.name.0 } else { e.name.1 }.into();
        let app = App { name, id: e.id.into(), target: path.display().to_string(), plain: true, group: e.group };
        found.push((app, Picture::Item(item)));
    }
    found.sort_by_cached_key(|(a, _)| fold(&a.name));

    let mut pixels = Vec::with_capacity(found.len() * (side * side * 4) as usize);
    for (_, picture) in &found {
        pixels.extend(picture.read(side).data);
    }
    let mut index = Index {
        version: VERSION,
        side,
        icons: format!("iconos-{}.bin", std::process::id()),
        apps: found.into_iter().map(|f| f.0).collect(),
        pins: vec![],
    };
    index.pins = pinned(&index);

    let dir = paths::state_dir();
    std::fs::write(dir.join(&index.icons), pixels)?;
    let json = serde_json::to_vec(&index).map_err(std::io::Error::from)?;
    paths::write_atomic(&dir.join(NAME), &json)?;
    for e in std::fs::read_dir(&dir)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("iconos-") && name.ends_with(".bin") && name != index.icons {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(())
}

fn pinned(index: &Index) -> Vec<String> {
    let dir = r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";
    let Some(dir) = std::env::var_os("APPDATA").map(|v| PathBuf::from(v).join(dir)) else { return vec![] };
    let mut links: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|e| (e.metadata().and_then(|m| m.created()).ok(), e.path()))
        .collect();
    links.sort();
    let mut out: Vec<String> = vec![];
    for (_, path) in links {
        let Some(item) = parse(&path) else { continue };
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let found = index
            .by_id(&prop(&item, &PKEY_AppUserModel_ID))
            .or_else(|| index.by_target(&prop(&item, &PKEY_Link_TargetParsingPath)))
            .or_else(|| index.apps.iter().position(|a| a.name.eq_ignore_ascii_case(&stem)));
        if let Some(i) = found
            && !out.contains(&index.apps[i].id)
        {
            out.push(index.apps[i].id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uno_de_tessera_tiene_el_boton_del_de_windows() {
        let index = |apps: &[(&str, &str, bool)]| Index {
            apps: apps
                .iter()
                .map(|(id, target, plain)| App {
                    id: id.to_string(),
                    target: target.to_string(),
                    plain: *plain,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let here = |exe: &str| std::env::current_exe().unwrap().with_file_name(exe).display().to_string();
        let (tasks, calculator) = (here("tessera-tareas.exe"), here("tessera-calculadora.exe"));
        let notes = here("tessera-notas.exe");
        let (taskmgr, notepad) = (programs::TASKS.original(), programs::NOTES.original());
        let store = programs::CALCULATOR.listed.unwrap();

        let i = index(&[
            ("otro", r"C:\otro.exe", true),
            ("inicio", &taskmgr, false),
            ("tareas", &taskmgr, true),
            (store, "", true),
            ("notas", &notepad, true),
        ]);
        assert_eq!([&tasks, &calculator, &notes].map(|p| i.owner("", p)), [Some(2), Some(3), Some(4)]);
        // La de Windows, abierta de verdad, va al mismo.
        assert_eq!(i.owner(store, r"C:\Windows\System32\ApplicationFrameHost.exe"), Some(3));
        // Windows no tiene la suya: la de Tessera sale con su propio nombre.
        let i = index(&[("tessera:notas", &notes, true), ("tessera:calculadora", &calculator, true)]);
        assert_eq!([&calculator, &tasks, &notes].map(|p| i.owner("", p)), [Some(1), None, Some(0)]);
    }
}
