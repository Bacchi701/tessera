//! Lo que se recuerda de una vez para otra: las pestañas de cada ventana, y lo que no se guardó en
//! ningún archivo.
//!
//! Cada ventana abierta tiene un número, y un archivo con ese número en el que está su lista de
//! pestañas. Al cerrarla se queda ahí hasta que la recoge otra. Lo no guardado va aparte, en un archivo
//! por pestaña.

use crate::files;
use crate::pages::Windows;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tessera_app::{log, paths};
use tessera_core::codec::{self, Code};
use tessera_core::docs::{Keep, Session, Tab};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, Owned};

/// Lo que se espera a quien tenga la puerta, en milisegundos. Abrir una ventana tarda mucho menos.
const PATIENCE: u32 = 10_000;
/// Las ventanas que puede haber. Cada una coge el primer número libre.
const MOST: u32 = 1000;

/// Un nombre que comparten todas las copias del programa que usen esa carpeta.
fn shared(dir: &Path, name: &str) -> HSTRING {
    let mark = paths::fingerprint(&dir.to_string_lossy().to_lowercase());
    format!(r"Local\Tessera.notas.{mark:x}.{name}").into()
}

/// La puerta: quien la tiene decide a solas qué ventana se abre y qué recoge de las que ya no están.
pub struct Door(Owned<HANDLE>);

impl Door {
    /// Espera a que nadie la tenga. Si pasa demasiado, nada.
    pub fn take(dir: &Path) -> Option<Self> {
        let door = unsafe { Owned::new(CreateMutexW(None, false, &shared(dir, "puerta")).ok()?) };
        let got = unsafe { WaitForSingleObject(*door, PATIENCE) };
        matches!(got, WAIT_OBJECT_0 | WAIT_ABANDONED).then_some(Self(door))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(*self.0) };
    }
}

/// El número de una ventana. Es de alguien mientras exista, y Windows lo quita si el programa se cae.
struct Seat(u32, #[expect(dead_code)] OwnedHandle);

impl Seat {
    fn take(dir: &Path, n: u32) -> Option<Self> {
        let name = shared(dir, &n.to_string());
        let (made, is_new) = unsafe { (CreateMutexW(None, false, &name), GetLastError() != ERROR_ALREADY_EXISTS) };
        let seat = unsafe { OwnedHandle::from_raw_handle(made.ok()?.0) };
        is_new.then_some(Self(n, seat))
    }
}

/// Dónde está la lista de cada una, y de cuál es una lista.
fn list_of(n: u32) -> String {
    format!("ventana-{n}.json")
}

fn number(name: &str) -> Option<u32> {
    let n = name.strip_prefix("ventana-")?.strip_suffix(".json")?.parse().ok()?;
    (list_of(n) == name).then_some(n)
}

/// Un nombre de los que pone [`Docs`](tessera_core::docs::Docs) a lo no guardado. La lista la puede haber
/// cambiado cualquiera, y con otro nombre no se lee ni se borra nada.
fn is_aside(name: &str) -> bool {
    let name = name.strip_suffix(".txt").unwrap_or_default();
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn remove(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

pub struct Nest {
    pub dir: PathBuf,
    /// El suyo, hasta que se va.
    seat: Option<Seat>,
    /// Lo que hubiera en la suya ya se ha recogido.
    is_known: bool,
    /// Los de las que ya no están, mientras lo suyo no se apunte aquí.
    found: Vec<Seat>,
    /// Lo que sobra y aún no se ha borrado.
    late: BTreeSet<String>,
}

impl Nest {
    /// Con `fresh`, uno sin nada que recordar.
    pub fn new(dir: PathBuf, fresh: bool) -> Self {
        let is_free = |n: &u32| !fresh || !dir.join(list_of(*n)).exists();
        // Otra ha podido apuntar lo suyo e irse entre que se mira y se coge: se mira otra vez.
        let seat = (0..MOST).filter(is_free).find_map(|n| Seat::take(&dir, n).filter(|s| is_free(&s.0)));
        Self { dir, seat, is_known: fresh, found: vec![], late: BTreeSet::new() }
    }

    fn is_mine(&self, n: u32) -> bool {
        self.seat.iter().chain(&self.found).any(|s| s.0 == n)
    }

    /// Ninguna otra ventana usa esta carpeta.
    fn is_alone(&self) -> bool {
        (0..MOST).all(|n| self.is_mine(n) || Seat::take(&self.dir, n).is_some())
    }

    fn session(&self, n: u32) -> Option<Session> {
        let mut s: Session = serde_json::from_slice(&fs::read(self.dir.join(list_of(n))).ok()?).ok()?;
        for t in &mut s.tabs {
            t.aside = t.aside.take().filter(|a| is_aside(a));
        }
        Some(s)
    }

    /// Lo que dejaron las ventanas que ya no están, la última primero. Nadie más lo recoge mientras no se
    /// apunte como propio, con [`Nest::keep`].
    pub fn adopt(&mut self, _: &Door) -> Vec<Session> {
        let all = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let names: Vec<String> = all.filter_map(|f| f.file_name().into_string().ok()).collect();
        let (mut got, mut known) = (vec![], self.late.clone());
        for n in names.iter().filter_map(|name| number(name)) {
            let is_own = self.seat.as_ref().is_some_and(|s| s.0 == n);
            let is_new = if self.is_mine(n) { is_own && !self.is_known } else { true };
            if !self.is_mine(n) {
                let Some(seat) = Seat::take(&self.dir, n) else { continue };
                self.found.push(seat);
            }
            let Some(s) = self.session(n) else { continue };
            known.extend(s.tabs.iter().filter_map(|t| t.aside.clone()));
            if is_new && !s.tabs.is_empty() {
                let when = fs::metadata(self.dir.join(list_of(n))).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
                got.push((when, s));
            }
        }
        self.is_known = true;
        got.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
        let mut got: Vec<_> = got.into_iter().map(|(_, s)| s).collect();
        // Lo que no está en ninguna lista es de una que se cayó antes de escribirla, o lo está apuntando
        // otra ahora mismo.
        let loose: Vec<_> = names.iter().filter(|n| is_aside(n) && !known.contains(*n)).collect();
        let halves: Vec<_> = names.iter().filter(|n| n.ends_with(".tmp")).collect();
        if !(loose.is_empty() && halves.is_empty()) && self.is_alone() {
            halves.into_iter().for_each(|n| drop(remove(&self.dir.join(n))));
            let tab = |n: &String| Tab { aside: Some(n.clone()), ..Tab::default() };
            let tabs: Vec<_> = loose.into_iter().map(tab).collect();
            got.extend((!tabs.is_empty()).then_some(Session { at: 0, tabs }));
        }
        got
    }

    /// Lo que se apuntó aparte con ese nombre.
    pub fn text(&self, aside: &str) -> Option<String> {
        let bytes = is_aside(aside).then(|| fs::read(self.dir.join(aside)).ok())??;
        Some(String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
    }

    /// Lo escribe todo antes de borrar nada. Si no se puede, devuelve lo que sigue sobrando.
    pub fn keep(&mut self, k: Keep) -> Result<(), Vec<String>> {
        if let Err(e) = self.save(&k) {
            log::line(&format!("bloc de notas: no se pudo apuntar lo abierto: {e}"));
            return Err(k.gone);
        }
        self.is_known = true;
        // Lo de las que ya no están ya consta en la propia.
        self.late.extend(k.gone.into_iter().filter(|n| is_aside(n)));
        self.late.extend(self.found.iter().map(|s| list_of(s.0)));
        self.late.retain(|name| remove(&self.dir.join(name)).is_err());
        self.found.retain(|s| self.late.contains(&list_of(s.0)));
        Ok(())
    }

    fn save(&self, k: &Keep) -> io::Result<()> {
        let list = list_of(self.seat.as_ref().ok_or(io::ErrorKind::NotFound)?.0);
        let list = self.dir.join(list);
        fs::create_dir_all(&self.dir)?;
        for (name, text) in &k.texts {
            files::swap(&self.dir.join(name), codec::write(text, Code::default(), &Windows))?;
        }
        if k.session.tabs.is_empty() {
            return remove(&list);
        }
        files::swap(&list, [Some(serde_json::to_vec(&k.session)?.into())].into_iter())
    }

    /// La ventana se cierra y ya no va a apuntar nada: lo suyo lo puede recoger otra.
    pub fn leave(&mut self) {
        (self.seat, self.found) = (None, vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Dir;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;
    use tessera_core::docs::Tab;
    use tessera_core::text::Text;

    fn tab(path: &str, aside: &str) -> Tab {
        let some = |t: &str| Some(t.to_string()).filter(|t| !t.is_empty());
        Tab { path: some(path), aside: some(aside), ..Tab::default() }
    }

    fn list(tabs: &[(&str, &str)]) -> Session {
        Session { at: 0, tabs: tabs.iter().map(|t| tab(t.0, t.1)).collect() }
    }

    fn keep(texts: &[(&str, &str)], tabs: &[(&str, &str)], gone: &[&str]) -> Keep {
        let texts = texts.iter().map(|(n, t)| (n.to_string(), Text::new(t.to_string()))).collect();
        Keep { texts, session: list(tabs), gone: gone.iter().map(|n| n.to_string()).collect() }
    }

    fn open(d: &Dir) -> Nest {
        Nest::new(d.0.clone(), false)
    }

    fn adopt(n: &mut Nest, d: &Dir) -> Vec<Session> {
        n.adopt(&Door::take(&d.0).unwrap())
    }

    /// Los archivos tienen la hora de cuando se escriben, y hace falta que no sea la misma.
    fn later() {
        std::thread::sleep(Duration::from_millis(30));
    }

    #[test]
    fn lo_apuntado_esta_la_proxima_vez() {
        let d = Dir::new("nido");
        let mut n = open(&d);
        assert_eq!(adopt(&mut n, &d), []);
        let long = "Con eñes, 😀 y\r\nlíneas\n".repeat(10_000);
        n.keep(keep(&[("a1.txt", &long), ("a2.txt", "")], &[(r"C:\x.txt", ""), ("", "a1.txt"), ("", "a2.txt")], &[]))
            .unwrap();
        assert_eq!(d.names(), ["a1.txt", "a2.txt", "ventana-0.json"]);
        assert!(n.text("a1.txt").as_ref() == Some(&long) && n.text("a2.txt").as_deref() == Some(""));
        assert_eq!(n.text("a3.txt"), None);
        // Lo suyo no lo recoge otra vez.
        assert_eq!(adopt(&mut n, &d), []);
        drop(n);

        let mut n = open(&d);
        assert_eq!(adopt(&mut n, &d), [list(&[(r"C:\x.txt", ""), ("", "a1.txt"), ("", "a2.txt")])]);
        assert_eq!(adopt(&mut n, &d), []);
        assert!(n.text("a1.txt").as_ref() == Some(&long));
        // Lo que sobra se borra, y si no queda nada, tampoco la lista.
        n.keep(keep(&[("a1.txt", "otro")], &[("", "a1.txt")], &["a2.txt"])).unwrap();
        assert_eq!(
            (n.text("a1.txt").as_deref(), d.names()),
            (Some("otro"), vec!["a1.txt".into(), "ventana-0.json".into()])
        );
        n.keep(keep(&[], &[], &["a1.txt", "no-esta.txt"])).unwrap();
        assert_eq!(d.names(), [""; 0]);
    }

    #[test]
    fn cada_ventana_recuerda_lo_suyo() {
        let d = Dir::new("nidos");
        let [mut a, mut b, mut c] = [(); 3].map(|()| open(&d));
        a.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &[])).unwrap();
        later();
        c.keep(keep(&[("c.txt", "C")], &[("", "c.txt")], &[])).unwrap();
        later();
        b.keep(keep(&[("b.txt", "B")], &[("", "b.txt")], &[])).unwrap();
        // Lo de las que siguen abiertas no lo recoge nadie.
        assert_eq!(adopt(&mut a, &d), []);
        drop(b);
        drop(c);
        // Y lo de las cerradas, una sola, y lo último primero.
        let mut e = open(&d);
        assert_eq!(adopt(&mut e, &d), [list(&[("", "b.txt")]), list(&[("", "c.txt")])]);
        assert_eq!((adopt(&mut a, &d), adopt(&mut e, &d)), (vec![], vec![]));
        // Hasta que lo apunta como suyo, lo de antes sigue ahí, y sigue sin ser de nadie más.
        assert_eq!(d.names(), ["a.txt", "b.txt", "c.txt", "ventana-0.json", "ventana-1.json", "ventana-2.json"]);
        let mut f = open(&d);
        assert_eq!(adopt(&mut f, &d), []);
        e.keep(keep(&[], &[("", "b.txt"), ("", "c.txt")], &[])).unwrap();
        assert_eq!(d.names(), ["a.txt", "b.txt", "c.txt", "ventana-0.json", "ventana-1.json"]);
        f.keep(keep(&[("f.txt", "F")], &[("", "f.txt")], &[])).unwrap();
        assert_eq!(e.text("b.txt").as_deref(), Some("B"));
    }

    #[test]
    fn si_se_cae_al_recogerlo_sigue_ahi() {
        let d = Dir::new("caida");
        let [mut a, mut b] = [(); 2].map(|()| open(&d));
        a.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &[])).unwrap();
        later();
        b.keep(keep(&[("b.txt", "B")], &[("", "b.txt")], &[])).unwrap();
        drop((a, b));
        for _ in 0..2 {
            let mut n = open(&d);
            assert_eq!(adopt(&mut n, &d), [list(&[("", "b.txt")]), list(&[("", "a.txt")])]);
        }
    }

    #[test]
    fn la_que_se_cierra_deja_su_sitio() {
        let d = Dir::new("deja");
        let mut a = open(&d);
        a.keep(keep(&[], &[(r"C:\a.txt", "")], &[])).unwrap();
        a.leave();
        assert_eq!(adopt(&mut open(&d), &d), [list(&[(r"C:\a.txt", "")])]);
    }

    #[test]
    fn una_ventana_nueva_no_trae_nada() {
        let d = Dir::new("nueva");
        let mut a = open(&d);
        a.keep(keep(&[], &[(r"C:\a.txt", "")], &[])).unwrap();
        drop(a);
        let mut b = Nest::new(d.0.clone(), true);
        b.keep(keep(&[], &[(r"C:\b.txt", "")], &[])).unwrap();
        assert_eq!(d.names(), ["ventana-0.json", "ventana-1.json"]);
        // Si luego se le pide, sí.
        assert_eq!(adopt(&mut b, &d), [list(&[(r"C:\a.txt", "")])]);
    }

    #[test]
    fn lo_que_no_esta_en_ninguna_lista_se_recoge() {
        let d = Dir::new("sueltos");
        let mut a = open(&d);
        a.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &[])).unwrap();
        drop(a);
        // Un apagón entre escribir el texto y la lista, otro a medio escribir, y una lista que no se entiende.
        d.put("b.txt", b"B");
        d.put("c.tmp", b"C a med");
        d.put("nada que ver.txt", b"N");
        d.put("ventana-7.json", b"{\"tabs\": [{\"aside\": \"b.t");
        // Con otra abierta puede que lo esté apuntando ahora mismo.
        let mut other = Nest::new(d.0.clone(), true);
        assert_eq!(adopt(&mut open(&d), &d), [list(&[("", "a.txt")])]);
        other.leave();
        let mut n = open(&d);
        assert_eq!(adopt(&mut n, &d), [list(&[("", "a.txt")]), list(&[("", "b.txt")])]);
        n.keep(keep(&[], &[("", "a.txt"), ("", "b.txt")], &[])).unwrap();
        assert_eq!(d.names(), ["a.txt", "b.txt", "nada que ver.txt", "ventana-0.json"]);
        assert_eq!(adopt(&mut n, &d), []);
    }

    #[test]
    fn si_no_se_puede_escribir_no_se_borra_nada() {
        let d = Dir::new("sin-sitio");
        let mut n = Nest::new(d.0.join("dentro"), false);
        d.put("dentro", b"no es una carpeta");
        let gone = n.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &["b.txt"]));
        assert_eq!(gone, Err(vec!["b.txt".into()]));
        assert_eq!(fs::read(d.path("dentro")).unwrap(), b"no es una carpeta");
        fs::remove_file(d.path("dentro")).unwrap();
        n.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &["b.txt"])).unwrap();
        assert_eq!(n.text("a.txt").as_deref(), Some("A"));
    }

    #[test]
    fn lo_que_no_se_deja_borrar_se_borra_luego() {
        let d = Dir::new("cogido");
        let [mut a, mut n] = [(); 2].map(|()| open(&d));
        a.keep(keep(&[("a.txt", "A")], &[("", "a.txt")], &[])).unwrap();
        a.leave();
        assert_eq!(adopt(&mut n, &d), [list(&[("", "a.txt")])]);
        // Un antivirus que mira la lista y el texto.
        let hold = |name| fs::OpenOptions::new().read(true).share_mode(3).open(d.path(name)).unwrap();
        let held = [hold("a.txt"), hold("ventana-0.json")];
        n.keep(keep(&[], &[(r"C:\n.txt", "")], &["a.txt"])).unwrap();
        assert_eq!(d.names(), ["a.txt", "ventana-0.json", "ventana-1.json"]);
        // Mientras siga ahí no la recoge nadie, ni esta otra vez.
        assert_eq!((adopt(&mut open(&d), &d), adopt(&mut n, &d)), (vec![], vec![]));
        drop(held);
        n.keep(keep(&[], &[(r"C:\n.txt", "")], &[])).unwrap();
        assert_eq!(d.names(), ["ventana-1.json"]);
    }

    #[test]
    fn no_se_toca_lo_de_los_demas() {
        let d = Dir::new("ajeno");
        let other = d.put("ajeno.txt", b"de otro");
        fs::create_dir(d.0.join("dentro")).unwrap();
        let dir = Dir(d.0.join("dentro"));
        let (up, full) = (r"..\ajeno.txt", other.as_str());
        dir.put(
            "ventana-0.json",
            format!(r#"{{"tabs":[{{"aside":{up:?}}},{{"aside":{full:?},"path":"C:\\p"}}]}}"#).as_bytes(),
        );
        let mut n = open(&dir);
        assert_eq!(adopt(&mut n, &dir), [list(&[("", ""), (r"C:\p", "")])]);
        assert_eq!([up, full, "", ".txt", "ventana-0.json"].map(|name| n.text(name)), [const { None }; 5]);
        n.keep(keep(&[], &[], &[up, full])).unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"de otro");
    }

    #[test]
    fn por_la_puerta_pasa_uno_cada_vez() {
        let d = Dir::new("puerta");
        let door = Door::take(&d.0).unwrap();
        let dir = d.0.clone();
        let next = std::thread::spawn(move || drop(Door::take(&dir).unwrap()));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!next.is_finished());
        // La de otra carpeta es otra.
        drop(Door::take(&d.0.join("otra")).unwrap());
        drop(door);
        next.join().unwrap();
        // Quien la tenía se ha caído.
        let dir = d.0.clone();
        std::thread::spawn(move || std::mem::forget(Door::take(&dir).unwrap())).join().unwrap();
        assert!(Door::take(&d.0).is_some());
    }
}
