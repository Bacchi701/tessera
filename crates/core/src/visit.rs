//! Lo que se le pide al explorador de archivos al abrirlo, desde la línea de órdenes o desde otra ventana.

use crate::route::{self, Typed};
use crate::tab::Place;

/// Detrás de esta orden van cosas que no se abren: se enseñan elegidas en su carpeta.
pub const PICK: &str = "--elegir";
/// Así se marcan esas al pasárselas a otra ventana. Ningún nombre puede llevarlo.
const MARK: char = '*';

/// Un sitio que se quiere ver, y los nombres de lo que hay que elegir en él.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub place: Place,
    pub names: Vec<String>,
}

/// Las rutas que hay en una línea de órdenes, que se dan estando en la carpeta `here`, y lo que solo sabe
/// abrir el explorador de Windows. `long` les quita los nombres cortos, como «CARPET~1».
pub fn asked(args: &[String], here: &str, long: impl Fn(String) -> String) -> (Vec<String>, Vec<String>) {
    let (picks, args) = match args.split_first() {
        Some((first, rest)) if first == PICK => (true, rest),
        _ => (false, args),
    };
    let (mut paths, mut windows) = (vec![], vec![]);
    for arg in args {
        // Un nombre puede llevar «%», y aquí nadie escribe variables a mano.
        match route::typed(arg, Some(here), |_| None) {
            Some(Typed::Windows(what)) => windows.push(what),
            Some(Typed::Path(path)) => paths.push(path),
            Some(Typed::Console(_)) => paths.push(route::join(here, arg.trim())),
            None => {}
        }
    }
    let mark = if picks { String::from(MARK) } else { String::new() };
    (paths.into_iter().map(|p| mark.clone() + &long(p)).collect(), windows)
}

/// A qué sitios llevan unas rutas de esas.
pub fn visits(paths: &[String]) -> Vec<Visit> {
    let mut all: Vec<Visit> = vec![];
    for path in paths {
        let picked = path.strip_prefix(MARK);
        // Tiene que ser una ruta entera.
        let Some(Typed::Path(path)) = route::typed(picked.unwrap_or(path), None, |_| None) else { continue };
        let path = path.as_str();
        let (place, name) = match (picked, route::parent(path)) {
            (Some(_), Some(folder)) => (Place::Folder(folder.into()), Some(route::name(path))),
            // Una unidad se elige en el inicio, donde se llama por su ruta.
            (Some(_), None) if !path.starts_with('\\') => (Place::Home, Some(path)),
            _ => (Place::Folder(path.into()), None),
        };
        let known = all.iter().position(|v| v.place.is(&place)).unwrap_or_else(|| {
            all.push(Visit { place, names: vec![] });
            all.len() - 1
        });
        all[known].names.extend(name.map(String::from));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(args: &[&str]) -> (Vec<String>, Vec<String>) {
        let long = |p: String| p.replace("LARGA~1", "Larga de verdad");
        asked(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), r"C:\aquí", long)
    }

    #[test]
    fn las_rutas_de_la_linea_de_ordenes() {
        let paths = |args: &[&str]| {
            let (paths, windows) = asks(args);
            assert!(windows.is_empty(), "{windows:?}");
            paths.join(" ")
        };
        assert_eq!(paths(&[r"C:\uno", r"D:\dos\"]), r"C:\uno D:\dos");
        // Así llega una unidad que venga entre comillas.
        assert_eq!(paths(&["C:\""]), r"C:\");
        assert_eq!(paths(&["fotos", r".\a", "..", "."]), r"C:\aquí\fotos C:\aquí\a C:\ C:\aquí");
        assert_eq!(paths(&[r"\\equipo\fotos\"]), r"\\equipo\fotos");
        // Estos nombres los puede llevar cualquier carpeta: aquí no son una consola ni una variable.
        assert_eq!(paths(&["cmd", "wt.exe", "%TEMP%", "~"]), r"C:\aquí\cmd C:\aquí\wt.exe C:\aquí\%TEMP% C:\aquí\~");
        assert_eq!(paths(&[PICK, r"C:\uno\a.txt", "b"]), r"*C:\uno\a.txt *C:\aquí\b");
        assert_eq!(paths(&[r"D:\LARGA~1\a"]), r"D:\Larga de verdad\a");
        assert_eq!(paths(&[PICK, r"D:\LARGA~1\a"]), r"*D:\Larga de verdad\a");
        // Solo cuenta delante de todo.
        assert_eq!(paths(&["a", PICK]), r"C:\aquí\a C:\aquí\--elegir");
        assert_eq!((paths(&[]), paths(&["", " "]), paths(&[PICK])), Default::default());
        // Lo de Windows va por su lado.
        let (paths, windows) = asks(&["shell:RecycleBinFolder", r"C:\uno", r"\\equipo"]);
        assert_eq!(
            (paths.join(" ").as_str(), windows.join(" ").as_str()),
            (r"C:\uno", r"shell:RecycleBinFolder \\equipo")
        );
    }

    #[test]
    fn a_que_sitios_llevan() {
        let to = |paths: &[&str]| {
            let all = visits(&paths.iter().map(|p| p.to_string()).collect::<Vec<_>>());
            let say = |v: Visit| format!("{} [{}]", v.place.path().unwrap_or("inicio"), v.names.join(", "));
            all.into_iter().map(say).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(to(&[r"C:\uno", r"C:\dos"]), r"C:\uno [] C:\dos []");
        // Lo de una misma carpeta se elige de una vez, aunque no venga seguido.
        assert_eq!(to(&[r"*C:\uno\a", r"*C:\dos\b", r"*c:\UNO\c", r"C:\uno"]), r"C:\uno [a, c] C:\dos [b]");
        assert_eq!(to(&[r"C:\uno", r"*C:\uno\a", r"C:\uno"]), r"C:\uno [a]");
        // Una unidad se elige en el inicio, donde se llaman por su ruta.
        assert_eq!(to(&[r"*C:\", r"*D:\"]), r"inicio [C:\, D:\]");
        assert_eq!(to(&[r"*\\equipo\fotos", r"*\\equipo\fotos\a"]), r"\\equipo\fotos [a]");
        assert_eq!(to(&["", "*"]), "");
        // Lo que otra ventana pase mal hecho no rompe nada.
        assert_eq!(to(&["**C:\\a", "a"]), "");
    }
}
