//! Lista de programas instalados. Pedir los iconos al Explorador carga decenas de
//! MB que ya no se devuelven, así que lo hace un proceso aparte que termina: deja
//! la lista y los iconos en dos archivos y el programa principal lee solo lo que
//! enseña.

use crate::surface::Pixels;
use crate::{icons, paths};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::{Interface, PCWSTR, PWSTR};

const VERSION: u32 = 1;
const NAME: &str = "programas.json";
/// Prioridad baja y sin ventana de consola.
const QUIET: u32 = 0x0000_4000 | 0x0800_0000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    /// Identificador con el que Windows lo abre.
    pub id: String,
    /// Ejecutable, si se sabe.
    pub target: String,
    /// Se abre sin argumentos: es el programa y no un acceso a una parte de él.
    pub plain: bool,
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

impl Index {
    pub fn load() -> Option<Index> {
        let data = std::fs::read(paths::state_dir().join(NAME)).ok()?;
        serde_json::from_slice::<Index>(&data).ok().filter(|i| i.version == VERSION)
    }

    /// Hace falta volver a leer los programas instalados.
    pub fn stale(&self, side: u32) -> bool {
        let changed = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let Some(made) = changed(paths::state_dir().join(NAME)) else { return true };
        let menu = r"Microsoft\Windows\Start Menu\Programs";
        let places = [("APPDATA", menu), ("PROGRAMDATA", menu), ("LOCALAPPDATA", "Packages")];
        let newer = places.iter().any(|(var, dir)| {
            let at = std::env::var_os(var).and_then(|v| changed(PathBuf::from(v).join(dir)));
            at.is_some_and(|t| t > made)
        });
        let old = SystemTime::now().duration_since(made).unwrap_or_default() > Duration::from_secs(24 * 3600);
        self.side != side || newer || old
    }

    pub fn icon(&self, i: usize) -> Option<Pixels> {
        // El nombre viene de un archivo: solo se admite uno de la propia carpeta.
        if self.icons.contains(['/', '\\', ':']) || !(16..=256).contains(&self.side) {
            return None;
        }
        let len = (self.side * self.side * 4) as usize;
        let mut f = std::fs::File::open(paths::state_dir().join(&self.icons)).ok()?;
        f.seek(SeekFrom::Start((i * len) as u64)).ok()?;
        let mut data = vec![0; len];
        f.read_exact(&mut data).ok()?;
        Some(Pixels { side: self.side, data })
    }

    pub fn by_id(&self, id: &str) -> Option<usize> {
        self.apps.iter().position(|a| a.id.eq_ignore_ascii_case(id))
    }

    pub fn by_target(&self, path: &str) -> Option<usize> {
        let same = |a: &App| !a.target.is_empty() && a.target.eq_ignore_ascii_case(path);
        self.apps.iter().position(|a| a.plain && same(a)).or_else(|| self.apps.iter().position(same))
    }
}

/// Lanza el proceso auxiliar y avisa cuando termina.
pub fn refresh(side: u32, done: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let mut child =
        Command::new(std::env::current_exe()?).args(["--indice", &side.to_string()]).creation_flags(QUIET).spawn()?;
    std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let _ = child.wait();
        done();
    })?;
    Ok(())
}

fn take(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as _)) };
    s
}

fn prop(item: &IShellItem2, key: &PROPERTYKEY) -> String {
    unsafe { item.GetString(key) }.map(take).unwrap_or_default()
}

/// Trabajo del proceso auxiliar.
pub fn build(side: u32) -> windows::core::Result<()> {
    let side = side.clamp(16, 256);
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let folder: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
    let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems)? };
    let mut found: Vec<(App, IShellItem2)> = vec![];
    loop {
        let mut one = [None];
        let mut n = 0;
        if unsafe { all.Next(&mut one, Some(&mut n)) }.is_err() || n == 0 {
            break;
        }
        let Some(item) = one[0].take().and_then(|i| i.cast::<IShellItem2>().ok()) else { continue };
        let text = |kind| unsafe { item.GetDisplayName(kind) }.map(take).unwrap_or_default();
        let app = App {
            name: text(SIGDN_NORMALDISPLAY),
            id: text(SIGDN_PARENTRELATIVEPARSING),
            target: prop(&item, &PKEY_Link_TargetParsingPath),
            plain: prop(&item, &PKEY_Link_Arguments).is_empty(),
        };
        let name = app.name.to_lowercase();
        // El menú Inicio también trae manuales, páginas web y desinstaladores.
        let kind = format!("{} {}", app.target, app.id).to_lowercase();
        let paper = [".chm", ".txt", ".url", ".htm", ".html", ".pdf", ".rtf", ".hlp"];
        let noise = ["uninstall", "desinstalar"].iter().any(|n| name.starts_with(n))
            || kind.split(' ').any(|k| paper.iter().any(|p| k.ends_with(p)));
        if !noise && !name.is_empty() && !app.id.is_empty() && !app.id.contains("://") {
            found.push((app, item));
        }
    }
    found.sort_by_key(|(a, _)| a.name.to_lowercase());

    let mut pixels = Vec::with_capacity(found.len() * (side * side * 4) as usize);
    let size = SIZE { cx: side as i32, cy: side as i32 };
    for (_, item) in &found {
        let icon = item
            .cast::<IShellItemImageFactory>()
            .and_then(|f| unsafe { f.GetImage(size, SIIGBF_ICONONLY) })
            .ok()
            .and_then(|b| icons::from_bitmap(b, side));
        match icon {
            Some(p) => pixels.extend(p.data),
            None => pixels.resize(pixels.len() + (side * side * 4) as usize, 0),
        }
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
    let previous = Index::load().map(|i| i.icons);
    std::fs::write(dir.join(&index.icons), pixels)?;
    let json = serde_json::to_vec(&index).map_err(std::io::Error::from)?;
    paths::write_atomic(&dir.join(NAME), &json)?;
    if let Some(old) = previous.filter(|o| *o != index.icons && o.starts_with("iconos-") && !o.contains(['/', '\\'])) {
        let _ = std::fs::remove_file(dir.join(old));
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
        let name = crate::win::wide(&path.display().to_string());
        let item: windows::core::Result<IShellItem2> =
            unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) };
        let Ok(item) = item else { continue };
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
