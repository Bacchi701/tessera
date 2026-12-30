//! Buscar por el nombre en las carpetas que hay dentro de una. Solo mira cómo se llama lo que hay en ellas: no abre ningún
//! archivo, no baja nada de la nube y no apunta en ningún sitio lo que se busca.

use crate::names::{self, Names};
use crate::reader::{PART, as_raw, each, is_near, within};
use std::time::Instant;
use tessera_core::browse_seek::Search;
use tessera_core::dive::Dive;
use tessera_core::folder::{Draft, Listing};
use tessera_core::route;
use tessera_core::tab::Stage;
use windows::Win32::Storage::FileSystem::*;

/// Lo que llevan en su marca los accesos que llevan a otro sitio, como las uniones.
const ELSEWHERE: u32 = 0x2000_0000;

/// Va contando con `say` lo que encuentra y, al final, cómo ha acabado. Si `stop` dice que se deje, no cuenta nada más.
pub fn run(ask: &Search, names: &Names, spanish: bool, stop: impl Fn() -> bool, say: impl Fn(Listing, Stage)) {
    let (start, near) = (Instant::now(), is_near(&ask.folder).then_some(names));
    let mut dive = Dive::new(ask.what.clone(), &names.folder(spanish));
    let list = |all: Draft| all.found(|ext| names.kind(ext, spanish), names::key);
    while let Some(way) = dive.enter() {
        let (path, mut n) = (route::join(&ask.folder, &way), 0);
        // Las que no dejan mirar se saltan.
        let _ = each(&within(&path, "*"), FindExSearchNameMatch, |f, name| {
            n += 1;
            as_raw(&path, f, name, near, |r| dive.see(r, is_shut(f))) && (n % PART != 0 || !stop())
        });
        if stop() {
            return;
        }
        dive.leave(names::key);
        if let Some(some) = dive.batch(start.elapsed().as_secs_f64()) {
            say(list(some), Stage::Going);
        }
    }
    let (rest, stage) = dive.end();
    say(list(rest), stage);
}

/// No se entra en los accesos que llevan a otro sitio, que pueden dar vueltas sin fin, ni en lo que está solo en la nube,
/// que se bajaría.
pub fn is_shut(f: &WIN32_FIND_DATAW) -> bool {
    let is = |what: FILE_FLAGS_AND_ATTRIBUTES| f.dwFileAttributes & what.0 != 0;
    is(FILE_ATTRIBUTE_RECALL_ON_OPEN) || is(FILE_ATTRIBUTE_REPARSE_POINT) && f.dwReserved0 & ELSEWHERE != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Place, mark, without_backup};
    use std::cell::{Cell, RefCell};
    use std::process::Command;
    use tessera_core::folder::Wanted;
    use tessera_core::tab::Sought;

    fn ask(folder: &str, text: &str) -> Search {
        let what = Sought { text: Wanted::new(text), hidden: false, guarded: false };
        Search { turn: 1, folder: folder.into(), what }
    }

    /// Lo que cuenta: cada tanda, cómo iba y a los cuántos segundos.
    fn told(ask: &Search, stop: impl Fn() -> bool) -> Vec<(Listing, Stage, f64)> {
        let (all, start) = (RefCell::new(vec![]), Instant::now());
        let say = |got, stage| all.borrow_mut().push((got, stage, start.elapsed().as_secs_f64()));
        run(ask, &Names::default(), true, stop, say);
        all.into_inner()
    }

    /// Todo lo encontrado, y cómo ha acabado.
    fn found(ask: &Search) -> (Vec<String>, Stage) {
        let all = told(ask, || false);
        let names = |l: &Listing| (0..l.len() as u32).map(|i| l.name(i).to_string()).collect::<Vec<_>>();
        assert!(all.iter().rev().skip(1).all(|(_, stage, _)| *stage == Stage::Going));
        (all.iter().flat_map(|(l, ..)| names(l)).collect(), all.last().unwrap().1)
    }

    fn finds(p: &Place, text: &str) -> String {
        let (all, stage) = found(&ask(&p.at(""), text));
        assert_eq!(stage, Stage::Done);
        all.join(" ")
    }

    #[test]
    fn en_las_carpetas_de_dentro() {
        let p = Place::new("buscar");
        for file in ["nota.txt", r"b\Nota10.txt", r"b\nota2.txt", r"b\cálculo\ñu.txt", r"a\sub\nota.jpg", r"a\pan"] {
            p.file(file, "hola");
        }
        assert_eq!(finds(&p, "nota"), r"b\nota2.txt b\Nota10.txt a\sub\nota.jpg");
        assert_eq!(finds(&p, "calculo"), r"b\cálculo");
        assert_eq!((finds(&p, "ñu"), finds(&p, "nada")), (r"b\cálculo\ñu.txt".into(), String::new()));
        let all = told(&ask(&p.at(""), "pan"), || false);
        let [(l, Stage::Done, _)] = &all[..] else { panic!("en varias veces") };
        assert_eq!((l.name(0), l.at(0).size, l.is_folder(0), l.kind(0).name.as_str()), (r"a\pan", 4, false, "Archivo"));
        assert!(l.at(0).changed > 0 && l.at(0).made > 0);
        // Desde la raíz de una unidad, que ya acaba en barra.
        let subst = |to: &str| assert!(Command::new("subst").args(["W:", to]).output().unwrap().status.success());
        subst(&p.at(""));
        let (all, _) = found(&ask(r"W:\", "nota"));
        subst("/d");
        assert_eq!(all, [r"b\nota2.txt", r"b\Nota10.txt", r"a\sub\nota.jpg"]);
        // Donde no hay nada, o no se puede mirar.
        assert_eq!(found(&ask(&p.at("no está"), "a")), (vec![], Stage::Done));
    }

    #[test]
    fn donde_no_se_entra() {
        let p = Place::new("buscar cerradas");
        for file in [r"a\x", r"a\sub\x", r"escondida\x", r"cerrada\x", r"larga\x"] {
            p.file(file, "");
        }
        // Una que lleva a la de partida: dentro de ella estaría todo otra vez, sin fin.
        let out = Command::new("cmd").args(["/c", "mklink", "/J", &p.at(r"a\vuelta"), &p.at("")]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(finds(&p, "vuelta"), r"a\vuelta");
        mark(&p.at("escondida"), FILE_ATTRIBUTE_HIDDEN);
        // Con ese nombre Windows iría a otra, así que se ve y no se entra.
        let odd = format!(r"\\?\{}", p.at(r"a\punto x."));
        std::fs::create_dir(&odd).unwrap();
        std::fs::write(format!(r"{odd}\x"), "").unwrap();
        without_backup();
        let who = std::env::var("USERNAME").unwrap();
        let acl = |how: [&str; 2]| {
            assert!(Command::new("icacls").arg(p.at("cerrada")).args(how).output().unwrap().status.success());
        };
        acl(["/deny", &format!("{who}:(RD)")]);
        let seen = finds(&p, "x");
        acl(["/remove:d", &who]);
        assert_eq!(seen, r"a\punto x. a\x larga\x a\sub\x");
        assert_eq!(finds(&p, "x"), r"a\punto x. a\x cerrada\x larga\x a\sub\x");
        let also = Search { what: Sought { hidden: true, ..ask("", "x").what }, ..ask(&p.at(""), "") };
        assert_eq!(found(&also).0.join(" "), r"a\punto x. a\x cerrada\x escondida\x larga\x a\sub\x");
        let _ = std::fs::remove_dir_all(odd);
    }

    #[test]
    fn llega_a_las_rutas_largas() {
        let p = Place::new("buscar lejos");
        let way = [&*"a".repeat(120); 4].join(r"\");
        std::fs::create_dir_all(format!(r"\\?\{}\{way}", p.at(""))).unwrap();
        std::fs::write(format!(r"\\?\{}\{way}\hondo", p.at("")), "").unwrap();
        assert_eq!(finds(&p, "hondo"), format!(r"{way}\hondo"));
    }

    #[test]
    fn se_deja_cuando_se_diga() {
        let p = Place::new("buscar a medias");
        (0..600).for_each(|n| _ = p.file(&format!(r"a\{n}"), ""));
        p.file(r"a\b\1", "");
        // Mira si tiene que dejarlo al acabar cada carpeta, y cada pocos elementos.
        for when in 1..=5 {
            let asked = Cell::new(0);
            let all = told(&ask(&p.at(""), "1"), || {
                asked.set(asked.get() + 1);
                asked.get() >= when
            });
            // Una vez más, para saber por qué se ha dejado la carpeta.
            assert!((when..=when + 1).contains(&asked.get()), "a la {when}: {}", asked.get());
            assert!(all.iter().all(|(_, stage, _)| *stage == Stage::Going), "a la {when}");
        }
        // Si no hay que dejarlo salen todos, aunque se mire varias veces en la misma carpeta.
        let (all, stage) = found(&ask(&p.at(""), "1"));
        let want = (0..600).filter(|n: &i32| n.to_string().contains('1')).count() + 1;
        assert_eq!((all.len(), stage), (want, Stage::Done));
    }

    /// Con muchas carpetas, las que tiene Windows de verdad.
    #[test]
    fn en_un_sitio_enorme() {
        let folder = tessera_app::win::windows_dir().to_string_lossy().into_owned();
        for text in ["nada se llama así", "tessera", ".dll", "*"] {
            let (start, all) = (Instant::now(), told(&ask(&folder, text), || false));
            let (long, many) = (start.elapsed(), all.iter().map(|(l, ..)| l.len()).sum::<usize>());
            let when: Vec<_> = all.iter().map(|(l, _, at)| format!("{} a los {at:.2}", l.len())).collect();
            println!("«{text}»: {many} en {long:?}, {:?}: {}", all.last().unwrap().1, when.join(", "));
            assert_eq!(all.last().unwrap().1 == Stage::Full, many == 10_000);
            // Cada vez más espaciadas, para que la ventana no ordene lo mismo muchas veces.
            assert!(all.len() as f64 <= 6.0 + 2.0 * long.as_secs_f64(), "{when:?}");
        }
    }
}
