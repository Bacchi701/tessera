//! Cómo se ordena la lista de programas del inicio: a qué grupo va cada uno, cuáles
//! son herramientas del propio Windows y qué no es un programa.
//!
//! Separar las herramientas por la carpeta del menú Inicio y por los identificadores
//! de las carpetas de Windows se aprendió de WinRust (MIT, © 2026 Lemxy).

use crate::search::fold;
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};

/// En el orden en que se enseñan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Games,
    Internet,
    Media,
    Design,
    Office,
    Code,
    Utilities,
    #[default]
    Other,
    Windows,
}

impl Group {
    pub const ALL: [Group; 9] = [
        Group::Games,
        Group::Internet,
        Group::Media,
        Group::Design,
        Group::Office,
        Group::Code,
        Group::Utilities,
        Group::Other,
        Group::Windows,
    ];

    /// Por el nombre con el que se guarda.
    pub fn parse(name: &str) -> Option<Group> {
        let read: Result<Group, serde::de::value::Error> = Group::deserialize(name.into_deserializer());
        read.ok()
    }

    pub fn title(self, spanish: bool) -> &'static str {
        let (es, en) = match self {
            Group::Games => ("Juegos", "Games"),
            Group::Internet => ("Internet y comunicación", "Internet and chat"),
            Group::Media => ("Música, vídeo y fotos", "Music, video and photos"),
            Group::Design => ("Diseño y creación", "Design and creation"),
            Group::Office => ("Oficina y estudio", "Office and study"),
            Group::Code => ("Programación", "Development"),
            Group::Utilities => ("Utilidades", "Utilities"),
            Group::Other => ("Otros", "Other"),
            Group::Windows => ("Herramientas de Windows", "Windows tools"),
        };
        if spanish { es } else { en }
    }
}

/// Lo que cuenta Windows de un elemento de su lista de programas.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts<'a> {
    pub name: &'a str,
    /// Con lo que se abre: un paquete, una ruta o una dirección.
    pub id: &'a str,
    /// Archivo que abre su acceso directo, si se sabe.
    pub target: &'a str,
    /// Carpeta del menú Inicio en la que está, con su nombre en el disco.
    pub folder: &'a str,
    /// Tiene un acceso directo en el menú Inicio.
    pub shortcut: bool,
    pub windir: &'a str,
}

/// Carpetas del menú Inicio que Windows reserva para sus herramientas.
const TOOLS: &[&str] = &[
    "accessibility",
    "accessories",
    "administrative tools",
    "maintenance",
    "system tools",
    "windows accessories",
    "windows administrative tools",
    "windows ease of access",
    "windows powershell",
    "windows system",
];

/// System32, SysWOW64 y Windows, tal como salen en los identificadores.
const WINDOWS: &[&str] = &[
    "{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}",
    "{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}",
    "{f38bf404-1d43-42f2-9305-67de0b28fc23}",
];

/// Editor de los componentes de Windows que son paquetes.
const SYSTEM: &str = "_cw5n1h2txyewy";

/// Donde las tiendas instalan juegos.
const GAMES: &[&str] = &[
    r"\steamapps\common\",
    r"\xboxgames\",
    r"\riot games\",
    r"\epic games\",
    r"\gog games\",
    r"\gog galaxy\games\",
    r"\ea games\",
    r"\origin games\",
    r"\rockstar games\",
    r"\ubisoft game launcher\games\",
];

/// Lo que no se abre como un programa.
const PAPERS: &[&str] =
    &["chm", "doc", "docx", "hlp", "htm", "html", "ini", "log", "md", "msi", "nfo", "pdf", "rtf", "txt", "url", "xps"];

/// Abren cosas distintas según lo que se les pida: no dicen de qué programa se trata.
const HOSTS: &[&str] = &[
    "cmd",
    "control",
    "conhost",
    "cscript",
    "explorer",
    "java",
    "javaw",
    "mmc",
    "msiexec",
    "powershell",
    "pwsh",
    "python",
    "pythonw",
    "rundll32",
    "update",
    "wscript",
    "wt",
];

/// Un juego de Steam es la única dirección que se admite en la lista.
pub fn is_steam_game(id: &str) -> bool {
    let number = id.strip_prefix("steam://rungameid/").unwrap_or_default();
    (1..=20).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
}

/// Minúsculas, sin tildes y con un solo espacio entre palabras.
fn words(text: &str) -> String {
    let split = |c: char| !c.is_alphanumeric() && !matches!(c, '+' | '#');
    fold(text).split(split).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn file_name(path: &str) -> &str {
    path.trim_matches('"').rsplit(['\\', '/']).next().unwrap_or_default()
}

/// Lo que abre depende de lo que se le pida, como Python o la consola.
pub fn is_host(path: &str) -> bool {
    let name = file_name(path).to_lowercase();
    HOSTS.contains(&name.rsplit_once('.').map_or(name.as_str(), |n| n.0))
}

/// Los programas conocidos y su grupo.
pub struct Catalog {
    keys: Vec<(Group, &'static str)>,
}

impl Default for Catalog {
    fn default() -> Self {
        let mut keys = vec![];
        let mut group = Group::Other;
        for line in include_str!("programas.txt").lines().filter(|l| !l.starts_with('#')) {
            match line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                Some(name) => group = Group::parse(name).unwrap_or_default(),
                None => keys.extend(line.split(',').map(str::trim).filter(|k| !k.is_empty()).map(|k| (group, k))),
            }
        }
        Self { keys }
    }
}

impl Catalog {
    /// Grupo de un programa, o ninguno si no lo es: manuales, enlaces, desinstaladores.
    pub fn group(&self, f: &Facts) -> Option<Group> {
        let (id, target, folder) = (f.id.to_lowercase(), f.target.to_lowercase(), f.folder.to_lowercase());
        let name = words(f.name);
        let game = is_steam_game(&id);
        let file = if target.is_empty() && id.contains('\\') { file_name(&id) } else { file_name(&target) };
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        let noise = name.is_empty()
            || id.is_empty()
            || ["uninstall", "desinstalar"].iter().any(|n| name.starts_with(n))
            || stem.starts_with("unins")
            || PAPERS.contains(&ext)
            || (!game && (id.contains("://") || target.contains("://")))
            || folder == "startup"
            // Abre la carpeta que aquí es un grupo.
            || id == "microsoft.windows.administrativetools";
        if noise {
            return None;
        }

        // Un nombre que coincide entero no deja dudas.
        let package = if id.contains('\\') || game { "" } else { id.split(['_', '!']).next().unwrap_or_default() };
        let own = package.rsplit('.').next().unwrap_or_default();
        let exact = [words(if HOSTS.contains(&stem) { "" } else { stem }), words(own), name.clone()];
        if let Some(k) = self.keys.iter().find(|k| exact.iter().any(|e| e == k.1)) {
            return Some(k.0);
        }
        if game || GAMES.iter().any(|g| target.contains(g)) {
            return Some(Group::Games);
        }
        let windir = f.windir.to_lowercase();
        let inside = !windir.is_empty() && target.strip_prefix(&windir).is_some_and(|r| r.starts_with('\\'));
        let bare = !f.shortcut && (inside || WINDOWS.iter().any(|w| id.starts_with(w)));
        if TOOLS.contains(&folder.as_str()) || bare || id.contains(SYSTEM) || id.starts_with("microsoft.windows.") {
            return Some(Group::Windows);
        }
        Some(self.like(&name).or_else(|| self.like(&words(&folder))).unwrap_or(Group::Other))
    }

    /// La clave más larga que aparece en un texto. Una sola palabra corta solo vale al
    /// principio: «code» dice mucho en «Code 1.9» y nada en «QR Code Maker».
    fn like(&self, text: &str) -> Option<Group> {
        let spaced = format!(" {text} ");
        let fits = |k: &str| match spaced.find(&format!(" {k} ")) {
            Some(0) => true,
            Some(_) => k.contains(' ') || k.len() >= 6,
            None => false,
        };
        self.keys.iter().filter(|k| fits(k.1)).max_by_key(|k| k.1.len()).map(|k| k.0)
    }
}

/// Carpetas en las que conviven programas que no tienen que ver.
const SHARED: &[&str] = &[
    "",
    "appdata",
    "desktop",
    "downloads",
    "local",
    "program files",
    "program files (x86)",
    "programdata",
    "programs",
    "roaming",
    "temp",
    "users",
];

/// De qué programa de la lista es un ejecutable que no está en ella: del único que vive en
/// su misma carpeta o en una de más arriba. Steam, por ejemplo, enseña sus ventanas con
/// otro. Un juego, en cambio, no es parte de la tienda que lo instaló. `targets` son los
/// archivos de cada programa, o su carpeta acabada en barra.
pub fn housed<'a>(path: &str, targets: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    let path = path.to_lowercase();
    let game = GAMES.iter().find(|g| path.contains(**g));
    let mut best = (0, None);
    for (i, target) in targets.into_iter().enumerate() {
        let target = target.to_lowercase();
        let dir = &target[..target.rfind('\\').map_or(0, |n| n + 1)];
        let mut up = dir.trim_end_matches('\\').rsplit('\\');
        let (last, above) = (up.next().unwrap_or_default(), up.next().unwrap_or_default());
        let shared = SHARED.contains(&last) || last.ends_with(':') || above == "users" || dir.contains(r":\windows\");
        if shared || dir.len() < best.0 || !path.starts_with(dir) || game.is_some_and(|g| !dir.contains(g)) {
            continue;
        }
        // Con dos a la misma altura no se sabe de cuál es.
        best = (dir.len(), (dir.len() > best.0).then_some(i));
    }
    best.1
}

/// Cuánto se usa un programa según lo que apunta Windows (UserAssist): las veces que
/// se abrió y el rato que estuvo delante. Lo de hace un mes cuenta la mitad. `now` y la
/// última vez van en centenas de nanosegundos, como las da Windows.
pub fn usage(data: &[u8], now: u64) -> Option<f32> {
    let number = |at: usize| data.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let last = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    if last == 0 {
        return None;
    }
    const DAY: f32 = 864e9;
    // Cinco minutos delante valen como abrirlo una vez.
    let times = number(4)? as f32 + number(12)? as f32 / 300_000.0;
    Some(faded(times, now.saturating_sub(last) as f32 / DAY))
}

/// Lo que queda de un uso pasados unos días.
pub fn faded(times: f32, days: f32) -> f32 {
    times * 0.5f32.powf(days / 30.0)
}

/// Windows guarda esos nombres con las letras cambiadas de sitio.
pub fn rot13(text: &str) -> String {
    let turn = |c: char, a: u8| (((c as u8 - a) + 13) % 26 + a) as char;
    text.chars()
        .map(|c| match c {
            'a'..='z' => turn(c, b'a'),
            'A'..='Z' => turn(c, b'A'),
            c => c,
        })
        .collect()
}

/// Los pares «clave» «valor» de los archivos de Steam y a qué profundidad están.
pub fn steam_pairs(text: &str) -> Vec<(usize, String, String)> {
    let (mut out, mut depth, mut key) = (vec![], 0usize, None::<String>);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => (depth, key) = (depth + 1, None),
            '}' => (depth, key) = (depth.saturating_sub(1), None),
            '"' => {
                let mut word = String::new();
                while let Some(c) = chars.next().filter(|c| *c != '"') {
                    word.extend(if c == '\\' { chars.next() } else { Some(c) });
                }
                match key.take() {
                    Some(k) => out.push((depth, k, word)),
                    None => key = Some(word),
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const X64: &str = "{6D809377-6AF0-444B-8957-A3773F02200E}";
    const SYS: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";

    fn place(name: &str, id: &str, target: &str, folder: &str) -> Option<Group> {
        let shortcut = !folder.is_empty() || !target.is_empty();
        Catalog::default().group(&Facts { name, id, target, folder, shortcut, windir: r"C:\WINDOWS" })
    }

    #[test]
    fn la_tabla_esta_bien_escrita() {
        let c = Catalog::default();
        assert!(c.keys.len() > 800, "{}", c.keys.len());
        for (g, k) in &c.keys {
            assert_eq!(words(k), *k, "{k} nunca acertaría");
            let same: Vec<_> = c.keys.iter().filter(|o| o.1 == *k).collect();
            assert_eq!(same.len(), 1, "{k} está repetida: {same:?} {g:?}");
        }
        for g in Group::ALL {
            assert_eq!(c.keys.iter().any(|k| k.0 == g), g != Group::Other, "{g:?}");
        }
    }

    /// Lo que había en el inicio de un Windows 11 de verdad.
    #[test]
    fn cada_programa_en_su_grupo() {
        let vs = r"C:\Windows\system32\cmd.exe";
        let auto = "Microsoft.AutoGenerated.{923DD477-5846-686B-A659-0FCCD73851A8}";
        for (name, id, target, folder, want) in [
            (
                "7-Zip File Manager",
                r"{X}\7-Zip\7zFM.exe",
                r"C:\Program Files\7-Zip\7zFM.exe",
                "7-Zip",
                Group::Utilities,
            ),
            ("Acceso por voz", auto, r"C:\Windows\System32\VoiceAccess.exe", "Accessibility", Group::Windows),
            (
                "Administración de equipos",
                auto,
                r"C:\Windows\system32\compmgmt.msc",
                "Administrative Tools",
                Group::Windows,
            ),
            ("Administrador de tareas", auto, r"C:\Windows\system32\taskmgr.exe", "System Tools", Group::Windows),
            ("Antigravity", "Google.Antigravity", r"C:\Users\x\Antigravity\Antigravity.exe", "", Group::Code),
            (
                "Application Verifier (WOW)",
                auto,
                r"C:\Windows\SysWOW64\appverif.exe",
                "Application Verifier",
                Group::Code,
            ),
            ("Bloc de notas", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "", "", Group::Utilities),
            (
                "Brave",
                "Brave",
                r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
                "",
                Group::Internet,
            ),
            ("Calculadora", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "", "", Group::Utilities),
            ("Claude", "Claude_pzs8sxrjxfjjc!Claude", "", "", Group::Office),
            ("Click to Do", "MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy!ClickToDo", "", "", Group::Windows),
            (
                "Configuración",
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
                "",
                "",
                Group::Utilities,
            ),
            ("Conexión a Escritorio remoto", auto, r"C:\Windows\system32\mstsc.exe", "Accessories", Group::Windows),
            ("Copias de seguridad", "MicrosoftWindows.Client.CBS_cw5n1h2txyewy!WindowsBackup", "", "", Group::Windows),
            ("Cámara", "Microsoft.WindowsCamera_8wekyb3d8bbwe!App", "", "", Group::Media),
            (
                "Desfragmentar y optimizar unidades",
                auto,
                r"C:\Windows\system32\dfrgui.exe",
                "Administrative Tools",
                Group::Windows,
            ),
            ("Developer Command Prompt for VS 2022", auto, vs, "Visual Studio 2022", Group::Code),
            ("x64 Native Tools Command Prompt for VS 2022", auto, vs, "Visual Studio 2022", Group::Code),
            (
                "Discord",
                "com.squirrel.Discord.Discord",
                r"C:\Users\x\AppData\Local\Discord\Update.exe",
                "Discord Inc",
                Group::Internet,
            ),
            ("Explorador de archivos", "Microsoft.Windows.Explorer", "", "", Group::Utilities),
            ("Panel de control", "Microsoft.Windows.ControlPanel", "", "System Tools", Group::Windows),
            ("Print Management", r"{S}\printmanagement.msc", "", "", Group::Windows),
            ("Python 3.12 (64-bit)", auto, r"C:\Python312\python.exe", "Python 3.12", Group::Code),
            ("Module Docs", auto, r"C:\Python312\python.exe", "Python 3.12", Group::Code),
            ("Steam", "{X}\\Steam\\steam.exe", r"C:\Program Files (x86)\Steam\Steam.exe", "Steam", Group::Games),
            ("Paint the Town Red", auto, r"D:\SteamLibrary\steamapps\common\PTTR\game.exe", "", Group::Games),
            ("Counter-Strike 2", "steam://rungameid/730", "", "Steam", Group::Games),
            ("Blender", "steam://rungameid/365670", "", "", Group::Design),
            (
                "Visual Studio Code",
                "Microsoft.VisualStudioCode",
                r"C:\Users\x\Microsoft VS Code\Code.exe",
                "",
                Group::Code,
            ),
            (
                "Notepad++",
                "{X}\\Notepad++\\notepad++.exe",
                r"C:\Program Files\Notepad++\notepad++.exe",
                "",
                Group::Code,
            ),
            ("Adobe Photoshop 2026", auto, r"C:\Program Files\Adobe\Photoshop.exe", "", Group::Design),
            ("QR Code Maker", auto, r"C:\Program Files\QR\qr.exe", "", Group::Other),
            ("Algo que nadie conoce", auto, r"C:\Algo\algo.exe", "Algo", Group::Other),
        ] {
            let id = id.replace("{X}", X64).replace("{S}", SYS);
            assert_eq!(place(name, &id, target, folder), Some(want), "{name}");
        }
    }

    #[test]
    fn lo_que_no_es_un_programa_no_sale() {
        for (name, id, target) in [
            ("Uninstall 7-Zip", "a", r"C:\7-Zip\x.exe"),
            ("Desinstalar Algo", "a", r"C:\Algo\x.exe"),
            ("Quitar Algo", "a", r"C:\Algo\unins000.exe"),
            ("Manual", "a", r"C:\Algo\manual.CHM"),
            ("Léeme", r"C:\Algo\readme.txt", ""),
            ("Página web", "https://example.com/", ""),
            ("Otra dirección", "steam://run/1?x", ""),
            ("Con órdenes", "steam://rungameid/730//-exec malo", ""),
            ("Herramientas de Windows", "Microsoft.Windows.AdministrativeTools", ""),
            ("", "a", ""),
        ] {
            assert_eq!(place(name, id, target, ""), None, "{name}");
        }
        assert_eq!(place("Algo", "a", r"C:\Algo\algo.exe", "StartUp"), None);
        assert!(!is_steam_game("steam://rungameid/"));
        assert!(!is_steam_game(&format!("steam://rungameid/{}", "9".repeat(21))));
    }

    #[test]
    fn un_ejecutable_suelto_es_del_programa_de_su_carpeta() {
        let targets = [
            r"C:\Program Files (x86)\Steam\Steam.exe",
            r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\",
            r"C:\Program Files (x86)\Battle.net\Battle.net Launcher.exe",
            r"C:\Program Files\Git\git-bash.exe",
            r"C:\Program Files\Git\git-cmd.exe",
            r"C:\Program Files\Git\cmd\git-gui.exe",
            r"C:\Windows\System32\charmap.exe",
            r"C:\Program Files\suelto.exe",
            r"C:\Users\x\portable.exe",
            r"D:\algo.exe",
            "",
        ];
        for (path, want) in [
            (r"C:\Program Files (x86)\Steam\bin\cef\cef.win64\steamwebhelper.exe", Some(0)),
            (r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe", Some(1)),
            (r"C:\Program Files (x86)\Steam\steamapps\common\Otro juego\otro.exe", None),
            (r"C:\Program Files (x86)\Battle.net\Battle.net.exe", Some(2)),
            (r"C:\Program Files\Git\usr\bin\mintty.exe", None),
            (r"C:\Program Files\Git\cmd\algo.exe", Some(5)),
            (r"C:\Windows\System32\notepad.exe", None),
            (r"C:\Program Files\Otro\otro.exe", None),
            (r"C:\Users\x\AppData\Local\Otro\otro.exe", None),
            (r"D:\Otro\otro.exe", None),
            (r"C:\Program Files (x86)\Steam2\otro.exe", None),
            ("", None),
        ] {
            assert_eq!(housed(path, targets), want, "{path}");
        }
        assert!(is_host(r"C:\Python312\pythonw.exe") && is_host("CMD.EXE") && !is_host(r"C:\Algo\algo.exe"));
    }

    #[test]
    fn el_uso_cuenta_veces_rato_y_antiguedad() {
        let day = 864_000_000_000u64;
        let entry = |runs: u32, ms: u32, last: u64| {
            let mut d = vec![0u8; 72];
            d[4..8].copy_from_slice(&runs.to_le_bytes());
            d[12..16].copy_from_slice(&ms.to_le_bytes());
            d[60..68].copy_from_slice(&last.to_le_bytes());
            d
        };
        let now = 1000 * day;
        assert_eq!(usage(&entry(8, 0, now), now), Some(8.0));
        assert_eq!(usage(&entry(0, 600_000, now), now), Some(2.0));
        assert!((usage(&entry(8, 0, now - 30 * day), now).unwrap() - 4.0).abs() < 0.01);
        assert_eq!(usage(&entry(8, 0, 0), now), None, "nunca se abrió");
        assert_eq!(usage(&[0; 40], now), None);
        assert_eq!(rot13(r"{6Q809377-6NS0-444O-8957-N3773S02200R}\7-Mvc\7mSZ.rkr"), format!(r"{X64}\7-Zip\7zFM.exe"));
    }

    #[test]
    fn se_leen_los_archivos_de_steam() {
        let text = r#""AppState"
{
	"appid"		"730"
	"name"		"Counter-Strike \"2\""
	"StateFlags"		"4"
	"InstalledDepots" { "731" { "manifest" "9" } }
	"suelta"
}"#;
        let p = steam_pairs(text);
        let top = |k: &str| p.iter().find(|p| p.0 == 1 && p.1 == k).map(|p| p.2.as_str());
        assert_eq!((top("appid"), top("name")), (Some("730"), Some("Counter-Strike \"2\"")));
        assert_eq!(top("manifest"), None);
        let libs = steam_pairs(r#""libraryfolders" { "0" { "path" "D:\\Juegos\\Steam" "apps" { "730" "1" } } }"#);
        assert_eq!(libs[0], (2, "path".into(), r"D:\Juegos\Steam".into()));
        // Cortado a la mitad o con cualquier cosa dentro.
        for bad in ["", "{{{", "}}}\"", "\"a\" \"b", "\"a\\"] {
            steam_pairs(bad);
        }
    }
}
