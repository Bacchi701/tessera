//! Con qué abre Windows las carpetas: mientras Tessera está en marcha, con su explorador. Da igual quién lo pida: el
//! escritorio, Windows+R u otro programa que quiera enseñar dónde ha dejado algo.
//!
//! Se escribe en la cuenta del usuario, sin permisos de administrador, y solo para las carpetas (`Directory`) y las
//! unidades (`Drive`). Hay una clave que vale para las dos (`Folder`), y no se toca: por ella pasan también la
//! Papelera o un móvil, que no tienen ruta, y los antivirus la vigilan porque hay virus que la cambian.
//!
//! Lo que se escribe es el puente ([`crate::bridge`]) y no el explorador, que otro programa podría cambiar: hay
//! partes de Windows que abren carpetas con permisos de administrador. Si Tessera se cerrase a la fuerza, abriría el
//! de Windows hasta que se recogiera todo.
//!
//! Si ya las abre otro programa, no se toca nada.

use crate::openers::{put, remove, written};
use crate::programs::EXPLORER;
use crate::win::{self, wide};
use crate::{helper, log, replace};
use std::path::Path;
use std::sync::Mutex;
use tessera_core::bridge::{Whose, value, whose};
use tessera_core::config::Tools;
use windows::Win32::System::Registry::*;
use windows::core::PCWSTR;

const CLASSES: &str = r"Software\Classes";
const PLACES: [&str; 2] = ["Directory", "Drive"];
/// El segundo es el que piden algunos programas antiguos.
const VERBS: [&str; 2] = ["open", "explore"];
/// Con este valor, algo que se puede pedir no sale en el menú: «Explorar» sobraría al lado de «Abrir».
const UNSEEN: &str = "ProgrammaticAccessOnly";

/// Cómo le pide Windows una carpeta al puente. Él cambia `%1` por la ruta.
fn ask() -> String {
    format!(r#"{} "%1""#, EXPLORER.key)
}

/// Con qué se abre algo de esa clase, según esa rama del registro.
fn order(hive: HKEY, classes: &str, place: &str, verb: &str) -> String {
    let key = format!(r"{classes}\{place}\shell\{verb}\command");
    // Lo segundo manda sobre lo primero.
    ["", "DelegateExecute"].map(|name| win::registry_text(hive, &key, PCWSTR(wide(name).as_ptr()))).concat()
}

/// Lo que se hace con un doble clic, si lo dice.
fn usual(hive: HKEY, classes: &str, place: &str) -> String {
    win::registry_text(hive, &format!(r"{classes}\{place}\shell"), PCWSTR::null())
}

/// Otro programa abre las carpetas, según esa rama. `dir` es donde está el puente.
fn is_taken(hive: HKEY, classes: &str, dir: &str) -> bool {
    let ask = ask();
    PLACES.iter().any(|place| {
        let orders = VERBS.map(|verb| order(hive, classes, place, verb));
        let [open, explore] = orders.each_ref().map(|o| whose(o, dir, &ask));
        let is_other = |w: &Whose| matches!(w, Whose::Other(_));
        // Windows trae «none»: lo que se haga con todas.
        let is_usual = match usual(hive, classes, place).as_str() {
            "" | "none" => true,
            verb => verb == VERBS[0] && matches!(open, Whose::Ours(_)),
        };
        is_other(&open) || is_other(&explore) || !is_usual
    })
}

/// Ningún otro programa abre las carpetas, ni para este usuario ni para todos.
pub fn are_free() -> bool {
    let Some(dir) = helper::dir().map(|d| d.display().to_string()) else { return false };
    // Los que cambian de explorador suelen hacerlo aquí.
    let all = VERBS.iter().any(|verb| !order(HKEY_CURRENT_USER, CLASSES, "Folder", verb).is_empty());
    !all && !is_taken(HKEY_CURRENT_USER, CLASSES, &dir) && !is_taken(HKEY_LOCAL_MACHINE, CLASSES, &dir)
}

/// Lo que se escribe, por orden: hasta lo último de cada una Windows no lo usa.
fn entries(base: &str, bridge: &Path) -> Vec<(String, String, String)> {
    let order = value(&bridge.display().to_string(), &ask());
    let of = |place: &str| {
        let shell = format!(r"{base}\Classes\{place}\shell");
        let orders = VERBS.map(|verb| (format!(r"{shell}\{verb}\command"), String::new(), order.clone()));
        let unseen = (format!(r"{shell}\{}", VERBS[1]), UNSEEN.into(), String::new());
        orders.into_iter().chain([unseen, (shell, String::new(), VERBS[0].into())])
    };
    PLACES.into_iter().flat_map(of).collect()
}

/// Lo que hay de Tessera, en el orden en que se quita: al revés.
fn ours(base: &str, dir: &str) -> Vec<(String, String, String)> {
    let (hive, classes, ask) = (HKEY_CURRENT_USER, format!(r"{base}\Classes"), ask());
    let of = |place: &str| {
        let shell = format!(r"{classes}\{place}\shell");
        let own = |verb: &&str| matches!(whose(&order(hive, &classes, place, verb), dir, &ask), Whose::Ours(_));
        let [open, explore] = VERBS.each_ref().map(own);
        let command = |verb: &str| (format!(r"{shell}\{verb}\command"), "");
        [
            (open && usual(hive, &classes, place) == VERBS[0]).then(|| (shell.clone(), "")),
            explore.then(|| (format!(r"{shell}\{}", VERBS[1]), UNSEEN)),
            explore.then(|| command(VERBS[1])),
            open.then(|| command(VERBS[0])),
        ]
    };
    PLACES.into_iter().flat_map(of).flatten().map(|(key, name)| (key, name.into(), String::new())).collect()
}

/// Las deja para el puente, o como estaban si no se dice ninguno. Devuelve si ha cambiado algo.
fn set(base: &str, dir: &str, bridge: Option<&Path>) -> Result<bool, String> {
    // Dos cambios seguidos no deben mezclarse.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock();
    if let Some(bridge) = bridge {
        let list = entries(base, bridge);
        if written(&list) {
            return Ok(false);
        }
        let Err(e) = put(&list) else { return Ok(true) };
        let _ = remove(base, &ours(base, dir));
        return Err(e);
    }
    let ours = ours(base, dir);
    remove(base, &ours).map(|()| !ours.is_empty())
}

/// Se abren con el explorador de Tessera.
pub fn are_ours() -> bool {
    replace::here().is_some_and(|bridge| written(&entries("Software", &bridge)))
}

/// Las deja para el explorador de Tessera, si está encendido y puede ser. Si no, como estaban.
pub fn apply(tools: &Tools) -> Result<(), String> {
    let wanted = (EXPLORER.enabled)(tools) && EXPLORER.path().is_some() && are_free();
    // Con un puente que no se abriera, Windows se quedaría sin abrir ninguna: se prueba antes.
    let bridge = replace::here().filter(|b| wanted && (are_ours() || replace::opens(b)));
    settle(bridge.as_deref())
}

/// Las deja como estaban.
pub fn leave() -> Result<(), String> {
    settle(None)
}

fn settle(bridge: Option<&Path>) -> Result<(), String> {
    let Some(dir) = helper::dir() else { return Ok(()) };
    if set("Software", &dir.display().to_string(), bridge)? {
        let whose = if bridge.is_some() { "Tessera" } else { "Windows" };
        log::line(&format!("las carpetas se abren con el explorador de {whose}"));
    }
    Ok(())
}

/// Si falta el puente, porque se lo haya llevado un antivirus, las deja como estaban. Se mira cada vez que cambia la
/// ventana de delante, y una de ellas es el propio aviso de Windows de que no lo encuentra.
pub fn mind() {
    // Lo segundo es lo normal: no se ha puesto nunca.
    if replace::here().is_none() && !order(HKEY_CURRENT_USER, CLASSES, PLACES[0], VERBS[0]).is_empty() {
        let _ = leave().inspect_err(|e| log::line(&format!("carpetas: {e}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openers::tests::Branch;
    use crate::openers::write;

    const DIR: &str = r"C:\Program Files\Tessera";

    fn bridge(n: u32) -> std::path::PathBuf {
        Path::new(DIR).join(format!("puente-{n}.exe"))
    }

    #[test]
    fn se_ponen_y_se_quitan_sin_dejar_nada() {
        let b = Branch::new("carpetas");
        let classes = format!(r"{}\Classes", b.0);
        let taken = || is_taken(HKEY_CURRENT_USER, &classes, DIR);
        // Lo que había: el menú de otro programa, y otra cosa de las unidades.
        write(&format!(r"{classes}\Directory\shell\otro\command"), "", "otro.exe").unwrap();
        write(&format!(r"{classes}\Drive\shell"), "", "none").unwrap();
        assert!(!taken());

        assert_eq!(set(&b.0, DIR, Some(&bridge(3))), Ok(true));
        let open = r#""C:\Program Files\Tessera\puente-3.exe" --puente folder "%1""#;
        for place in PLACES {
            assert_eq!(b.read(&format!(r"Classes\{place}\shell"), "").as_deref(), Some("open"));
            for verb in VERBS {
                assert_eq!(b.read(&format!(r"Classes\{place}\shell\{verb}\command"), "").as_deref(), Some(open));
            }
            // En el menú de Windows sale «Abrir», y no «Explorar», que haría lo mismo.
            let unseen = |verb: &str| b.read(&format!(r"Classes\{place}\shell\{verb}"), "ProgrammaticAccessOnly");
            assert_eq!([unseen("open"), unseen("explore")], [None, Some(String::new())]);
        }
        assert!(!taken());
        // Otra vez no hay nada que hacer, y al cambiar de puente sí.
        assert_eq!(set(&b.0, DIR, Some(&bridge(3))), Ok(false));
        assert_eq!(set(&b.0, DIR, Some(&bridge(4))), Ok(true));
        assert!(!taken());

        assert_eq!(set(&b.0, DIR, None), Ok(true));
        assert!(!b.has(r"Classes\Drive"));
        for key in ["open", "explore"] {
            assert!(!b.has(&format!(r"Classes\Directory\shell\{key}")), "queda {key}");
        }
        assert_eq!(b.read(r"Classes\Directory\shell", ""), None);
        assert_eq!(b.read(r"Classes\Directory\shell\otro\command", "").as_deref(), Some("otro.exe"));
        assert_eq!(set(&b.0, DIR, None), Ok(false));
    }

    #[test]
    fn lo_de_otro_programa_no_se_toca() {
        let taken = |place: &str, name: &str, text: &str| {
            let b = Branch::new("carpetas-de-otro");
            let classes = format!(r"{}\Classes", b.0);
            write(&format!(r"{classes}\{place}"), name, text).unwrap();
            let taken = is_taken(HKEY_CURRENT_USER, &classes, DIR);
            // Quitar lo nuestro no se lo lleva.
            assert_eq!(set(&b.0, DIR, None), Ok(false));
            assert_eq!(b.read(&format!(r"Classes\{place}"), name).as_deref(), Some(text));
            taken
        };
        assert!(taken(r"Directory\shell\open\command", "", r#""C:\Otro\otro.exe" "%1""#));
        assert!(taken(r"Drive\shell\explore\command", "", r#""C:\Otro\otro.exe" "%1""#));
        assert!(taken(r"Drive\shell\open\command", "DelegateExecute", "{11dbb47c-a525-400b-9e80-a54615a090c0}"));
        assert!(taken(r"Directory\shell", "", "conotro"));
        // Lo dice, pero no con qué: no lo ha escrito Tessera.
        assert!(taken(r"Directory\shell", "", "open"));
        for (place, text) in [(r"Directory\shell", "none"), (r"Directory\shell\otro\command", "otro.exe")] {
            assert!(!taken(place, "", text), "{place}");
        }
    }

    #[test]
    fn a_medias_tambien_se_quita() {
        let b = Branch::new("carpetas-a-medias");
        let list = entries(&b.0, &bridge(3));
        for n in 1..=list.len() {
            put(&list[..n]).unwrap();
            // Lo último de cada una es lo que hace que cuente.
            assert_eq!(b.read(r"Classes\Directory\shell", "").is_some(), n >= 4, "{n}");
            assert!(!is_taken(HKEY_CURRENT_USER, &format!(r"{}\Classes", b.0), DIR), "{n}");
            assert_eq!(set(&b.0, DIR, None), Ok(true));
            assert!(!b.has(r"Classes\Directory") && !b.has(r"Classes\Drive"), "{n}");
        }
        // Si ahora son de otro, lo de Tessera se va y lo suyo se queda.
        put(&list).unwrap();
        let other = r"Classes\Directory\shell\open\command";
        write(&format!(r"{}\{other}", b.0), "", "otro.exe").unwrap();
        assert_eq!(set(&b.0, DIR, None), Ok(true));
        assert_eq!(b.read(other, "").as_deref(), Some("otro.exe"));
        assert_eq!(b.read(r"Classes\Directory\shell", "").as_deref(), Some("open"));
        assert!(!b.has(r"Classes\Directory\shell\explore") && !b.has(r"Classes\Drive"));
    }
}
