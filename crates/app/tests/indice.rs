//! El proceso que busca, con el índice de Windows de verdad: qué nombres encuentra y cuánto
//! tarda.
#![cfg(windows)]

mod comun;

use comun::*;
use std::cell::Cell;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;
use tessera_app::files::Search;
use tessera_core::files::{Answer, Question};

fn powershell(script: &str) -> i32 {
    let status = Command::new("powershell").args(["-NoProfile", "-Command", script]).status();
    status.ok().and_then(|s| s.code()).unwrap_or(-1)
}

/// La búsqueda de Windows, que en la integración continua viene apagada, y unos archivos en
/// Documentos. Al acabar queda todo como estaba.
struct Index {
    woken: bool,
    files: Vec<PathBuf>,
    dir: PathBuf,
}

impl Index {
    fn on(names: &[&str], dir: PathBuf) -> Self {
        let wake = "if ((Get-Service wsearch).StartType -eq 'Disabled') { \
            Set-Service wsearch -StartupType Manual; Start-Service wsearch; exit 3 }";
        let woken = powershell(wake) == 3;
        let docs = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        let files: Vec<PathBuf> = names.iter().map(|n| docs.join(n)).collect();
        files.iter().for_each(|f| std::fs::write(f, "hola").unwrap());
        Self { woken, files, dir }
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        self.files.iter().for_each(|f| drop(std::fs::remove_file(f)));
        if self.woken {
            powershell("Stop-Service wsearch -Force; Set-Service wsearch -StartupType Disabled");
        }
        eprintln!("--- registro\n{}", std::fs::read_to_string(self.dir.join("tessera.log")).unwrap_or_default());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn indice() {
    let dir = std::env::temp_dir().join(format!("tessera-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    unsafe { std::env::set_var("TESSERA_STATE_DIR", &dir) };

    let start = Instant::now();
    let s = Search::open(exe("tessera.exe"), || {});
    let last = Cell::new(0);
    // Las respuestas a una pregunta: una o dos.
    let ask = |text: &str| -> Vec<Answer> {
        let n = last.replace(last.get() + 1) + 1;
        s.ask(Question { n, text: text.into(), now: false }).unwrap();
        let mut got = vec![];
        until("contesta", || {
            got.extend(s.answer().filter(|a| a.n == n));
            got.last().is_some_and(|a| !a.more)
        });
        got
    };
    let off = ask("prueba")[0].off;
    println!("primera respuesta a los {} ms, con la búsqueda apagada: {off}", start.elapsed().as_millis());

    let odd = "tessera_prueba #1 100%25 l'été ñandú.txt";
    // De estos, el índice no separa todas las palabras.
    let names = [
        odd,
        "tessera-guion.txt",
        "informe-tessera-2026-12-27.txt",
        "acta-reunión tessera.txt",
        "TESSERA_7654.txt",
        "notaDeTessera2024.txt",
    ];
    let index = Index::on(&names, dir);
    assert_eq!(off, index.woken, "sabe si está apagada");
    let has = |a: &Answer, name: &str| a.found.iter().any(|f| f.path.ends_with(name));
    let finds = |text: &str, name: &str| has(ask(text).last().unwrap(), name);
    for name in names {
        let start = Instant::now();
        until_ms(60_000, name, || finds(name, name));
        println!("«{name}» en el índice a los {} ms", start.elapsed().as_millis());
    }
    let mut lost = vec![];
    for (i, texts) in [
        &["tessera_prueba", "TESSERA prueba", "l'été", "l'ete", "nandu", "100%", "#1 ñandú", "tessera txt"][..],
        &["guion", "tessera guion", "tessera-guion", "tessera-g", "-guion", "sera-gui"],
        &["informe tessera", "tessera-2026", "2026", "2026-12-27", "12-27", "informe 27"],
        &["reunion", "reunión", "REUNION", "acta-reu", "union", "acta tessera"],
        &["7654", "tessera_76", "654", "tessera 7654"],
        &["notade", "detessera", "a2024", "2024"],
    ]
    .into_iter()
    .enumerate()
    {
        for text in texts {
            let start = Instant::now();
            let got = ask(text);
            let (soon, found) = (has(&got[0], names[i]), has(got.last().unwrap(), names[i]));
            println!("«{text}»: {found} en {} ms, a la primera {soon}", start.elapsed().as_millis());
            if !found {
                lost.push((*text, names[i]));
            }
        }
    }
    assert!(lost.is_empty(), "{lost:?}");
    // Lo que guardan los programas y el menú Inicio también está en el índice.
    for text in ["txt", "lnk", "settings", "microsoft"] {
        let all = ask(text).pop().unwrap().found;
        let bad = all.iter().find(|f| f.path.contains(r"\AppData\") || f.path.contains(r"\ProgramData\"));
        println!("«{text}»: {}", all.len());
        assert!(bad.is_none(), "{bad:?}");
    }
    std::fs::remove_file(&index.files[0]).unwrap();
    assert!(!finds("prueba", odd), "lo borrado no sale");
    println!("quien busca ocupa {:.1} MB", memory(s.pid().unwrap()));
}
