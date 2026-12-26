//! Juegos instalados con Steam. Solo se leen los archivos que deja en el disco: ni se
//! abre Steam ni se pregunta nada por internet.

use crate::win::wide;
use std::path::{Path, PathBuf};
use tessera_core::catalog::{is_steam_game, steam_pairs};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::w;

/// Un archivo de Steam más grande que esto no es lo que parece.
const MAX_BYTES: u64 = 4 << 20;
const MAX_LIBRARIES: usize = 32;
/// Lo que Steam instala para otros juegos y no se abre.
const PARTS: &[&str] = &["Steamworks Common Redistributables", "Steam Linux Runtime", "Proton "];

pub struct Game {
    /// Dirección con la que Steam lo abre.
    pub id: String,
    pub name: String,
    /// Dónde está, para reconocer sus ventanas. Acaba en barra.
    pub folder: String,
    pub icon: Option<PathBuf>,
}

/// Carpeta en la que está instalado Steam.
pub fn home() -> Option<PathBuf> {
    let (mut buf, mut n) = ([0u16; 1024], 2048u32);
    let (key, name) = (w!(r"Software\Valve\Steam"), w!("SteamPath"));
    let to = Some(buf.as_mut_ptr() as _);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, to, Some(&mut n)) };
    let text = String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1).min(buf.len())]);
    (r == ERROR_SUCCESS).then(|| local(&text)).flatten()
}

/// Solo carpetas de un disco propio: una de red haría que Windows se presentara ante
/// otro equipo.
fn local(path: &str) -> Option<PathBuf> {
    let path = path.replace('/', r"\");
    let b = path.as_bytes();
    let disk = b.len() > 3 && b[0].is_ascii_alphabetic() && &b[1..3] == br":\" && wide(&path).len() < 260;
    disk.then(|| PathBuf::from(path))
}

fn read(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Carpetas con juegos: la de Steam y las que se añadieron en otros discos.
pub fn libraries(home: &Path) -> Vec<PathBuf> {
    let own = home.join("steamapps");
    let list = read(&own.join("libraryfolders.vdf")).unwrap_or_default();
    let mut all = vec![own];
    for (_, _, path) in steam_pairs(&list).into_iter().filter(|p| p.0 == 2 && p.1 == "path").take(MAX_LIBRARIES) {
        if let Some(dir) = local(&path).map(|p| p.join("steamapps"))
            && !all.iter().any(|a| a.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
        {
            all.push(dir);
        }
    }
    all
}

pub fn games() -> Vec<Game> {
    let Some(home) = home() else { return vec![] };
    let mut out: Vec<Game> = vec![];
    for file in libraries(&home).iter().flat_map(std::fs::read_dir).flatten().flatten() {
        let name = file.file_name().to_string_lossy().to_lowercase();
        if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
            continue;
        }
        let pairs = steam_pairs(&read(&file.path()).unwrap_or_default());
        let get = |k: &str| pairs.iter().find(|p| p.0 == 1 && p.1.eq_ignore_ascii_case(k)).map_or("", |p| p.2.as_str());
        let (app, name) = (get("appid"), get("name").trim());
        let id = format!("steam://rungameid/{app}");
        // El 4 es «instalado del todo»: lo que se está bajando todavía no se abre.
        let ready = get("StateFlags").parse::<u32>().is_ok_and(|f| f & 4 != 0);
        let part = PARTS.iter().any(|p| name.starts_with(p));
        if ready && !part && is_steam_game(&id) && !name.is_empty() && !out.iter().any(|g| g.id == id) {
            let name = name.chars().filter(|c| !c.is_control()).take(120).collect();
            let folder = file.path().with_file_name("common").join(get("installdir"));
            out.push(Game { icon: icon(&home, app), folder: format!(r"{}\", folder.display()), id, name });
        }
    }
    out
}

/// El dibujo pequeño que Steam enseña en su lista. Se llama como su huella.
fn icon(home: &Path, app: &str) -> Option<PathBuf> {
    let cache = home.join(r"appcache\librarycache");
    let hash = |p: &PathBuf| {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy();
        let jpg = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jpg"));
        jpg && stem.len() == 40 && stem.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let inside = std::fs::read_dir(cache.join(app)).into_iter().flatten().flatten().map(|e| e.path()).find(hash);
    inside.or_else(|| Some(cache.join(format!("{app}_icon.jpg"))).filter(|p| p.is_file()))
}
