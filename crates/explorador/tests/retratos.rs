//! El proceso que hace los iconos y las miniaturas, hablándole como le habla la ventana.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod documentos;
#[path = "../../fotos/tests/muestras/mod.rs"]
mod muestras;

use comun::*;
use documentos::{BOX, DRAWN, locked, pdf, repeated, sound};
use muestras::{png, points};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tessera_core::album::{Disk, Want, What};
use tessera_core::browse_facts::Fact;
use tessera_core::browse_prefs::Known;

/// El mismo icono, según por dónde se le pida a Windows, puede venir con algún punto un poco distinto.
fn is_like(a: &Image, b: &Image) -> bool {
    a.side == b.side && a.dots.iter().zip(&b.dots).all(|(a, b)| a.abs_diff(*b) <= 3)
}

/// Una imagen: lo que mide de ancho, lo que ocupa si es una foto y sus puntos.
struct Image {
    side: u32,
    photo: (u32, u32),
    dots: Vec<u8>,
}

impl Image {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        *self.dots[((y * self.side + x) * 4) as usize..].first_chunk().unwrap()
    }

    /// Lo que mide de ancho y de alto lo que se ve.
    fn span(&self) -> (u32, u32) {
        let seen = |n: &u32| self.at(n % self.side, n / self.side)[3] > 0;
        let all: Vec<_> = (0..self.side * self.side).filter(seen).map(|n| (n % self.side, n / self.side)).collect();
        let long = |of: fn(&(u32, u32)) -> u32| {
            all.iter().map(of).max().map_or(0, |n| n + 1) - all.iter().map(of).min().unwrap_or(0)
        };
        (long(|p| p.0), long(|p| p.1))
    }
}

struct Maker {
    child: Child,
    /// De cuál es, cómo ha ido y lo que viene.
    heard: Receiver<(u64, u8, Image)>,
    last: u64,
}

impl Maker {
    fn new() -> Self {
        let mut c = Command::new(exe("tessera-explorador.exe"));
        let mut child = c.arg("--retratos").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (mut out, (to, heard)) = (child.stdout.take().unwrap(), channel());
        std::thread::spawn(move || {
            let mut head = [0; 21];
            while out.read_exact(&mut head).is_ok() {
                let [side, w, h] = [9, 13, 17].map(|at| u32::from_le_bytes(*head[at..].first_chunk().unwrap()));
                // Las grandes no van en un cuadro, de cada página de un documento son dos números, y de lo que se sabe
                // de un archivo viene lo que ocupa.
                let (side, long) = match head[8] {
                    2 => (w, w * h * 4),
                    3 => (side, side * 8),
                    5 => (side, side),
                    _ => (side, side * side * 4),
                };
                let mut dots = vec![0; long as usize];
                out.read_exact(&mut dots).unwrap();
                let id = u64::from_le_bytes(*head.first_chunk().unwrap());
                let _ = to.send((id, head[8], Image { side, photo: (w, h), dots }));
            }
        });
        Self { child, heard, last: 0 }
    }

    fn ask(&mut self, what: What, of: &str, side: u32) -> u64 {
        self.last += 1;
        let line = serde_json::to_string(&Want { id: self.last, what, of: of.into(), side }).unwrap();
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
        self.last
    }

    fn hear(&self) -> (u64, u8, Image) {
        self.heard.recv_timeout(Duration::from_secs(20)).expect("contesta")
    }

    fn next(&self) -> (u64, Option<Image>) {
        let (id, how, image) = self.hear();
        assert!(how <= 2);
        (id, (how != 0).then_some(image))
    }

    fn one(&mut self, what: What, of: &str, side: u32) -> Option<Image> {
        let (id, (got, image)) = (self.ask(what, of, side), self.next());
        assert_eq!(got, id);
        assert!(image.as_ref().is_none_or(|i| i.side == side), "{what:?} «{of}» a {side}");
        image
    }

    fn own(&mut self, path: &Path) -> Option<Image> {
        self.one(What::Own, path.to_str().unwrap(), 32)
    }

    /// Lo que hay en un archivo, para verlo en grande en ese hueco.
    fn look(&mut self, path: &Path, (w, h): (u32, u32)) -> Option<Image> {
        let id = self.ask(What::Look(w, h), path.to_str().unwrap(), w.max(h));
        let (got, image) = self.next();
        assert_eq!(got, id);
        image
    }

    /// Lo que miden las páginas de un documento o, si no se sabe, cómo ha ido.
    fn pages(&mut self, path: &Path) -> Result<Vec<[f32; 2]>, u8> {
        let id = self.ask(What::Pages, path.to_str().unwrap(), 0);
        let (got, how, all) = self.hear();
        assert_eq!(got, id);
        let long = |b: &[u8; 4]| f32::from_le_bytes(*b);
        let one = |b: &[u8; 8]| [long(b.first_chunk().unwrap()), long(b.last_chunk().unwrap())];
        if how == 3 { Ok(all.dots.as_chunks().0.iter().map(one).collect()) } else { Err(how) }
    }

    /// Una de ellas, de ese tamaño.
    fn page(&mut self, path: &Path, n: u32, (w, h): (u32, u32)) -> Option<Image> {
        let id = self.ask(What::Page(n, w, h), path.to_str().unwrap(), w.max(h));
        let (got, image) = self.next();
        assert_eq!(got, id);
        image
    }

    /// Lo que sabe Windows de un archivo: lo que es cada cosa, sin «System.», y lo que dice.
    fn facts(&mut self, path: &Path) -> Vec<(String, String)> {
        let start = Instant::now();
        let id = self.ask(What::Facts, path.to_str().unwrap(), 0);
        let (got, how, all) = self.hear();
        assert_eq!((got, how), (id, 5));
        let all: Vec<Fact> = serde_json::from_slice(&all.dots).unwrap();
        println!("de «{}», en {:?}: {all:?}", path.file_name().unwrap().display(), start.elapsed());
        all.into_iter().map(|own| (own.key.trim_start_matches("System.").into(), own.text)).collect()
    }
}

impl Drop for Maker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-retratos-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(tessera_app::copies::long(dir))
    }
    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        std::fs::write(self.0.join(name), data).unwrap();
        self.0.join(name)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn los_que_valen_para_muchos() {
    let mut m = Maker::new();
    let start = Instant::now();
    let known = [Known::Desktop, Known::Documents, Known::Downloads, Known::Music, Known::Pictures, Known::Videos];
    let disks = [Disk::Windows, Disk::Fixed, Disk::Removable, Disk::Net, Disk::Disc, Disk::Memory];
    let mut all: Vec<_> = known.map(What::Known).into_iter().chain(disks.map(What::Disk)).map(|w| (w, "")).collect();
    all.extend([(What::Folder, ""), (What::Arrow, "")]);
    // De los que no abre el bloc de notas de Tessera, salvo uno: con él en las listas de Windows comparten dibujo.
    all.extend(["", "txt", "exe", "dll", "zip", "jpg", "bat", "html"].map(|ext| (What::Kind, ext)));
    let mut seen = HashSet::new();
    for (what, of) in &all {
        for side in [16, 20, 24, 32, 48, 72, 96, 128, 256] {
            let i = m.one(*what, of, side).unwrap_or_else(|| panic!("{what:?} «{of}» a {side}"));
            assert_eq!(i.photo, (0, 0));
            // Ocupa su sitio, y no es uno pequeño en medio de un hueco. La flecha solo tiene la esquina.
            let (w, h) = i.span();
            assert!(
                w.max(h) * 10 >= side * if *what == What::Arrow { 2 } else { 7 },
                "{what:?} «{of}»: {w}×{h} de {side}"
            );
            // Hay Windows en los que un USB tiene el de un disco.
            if side == 32 && *what != What::Disk(Disk::Removable) {
                assert!(seen.insert(i.dots), "{what:?} «{of}» es como otro");
            }
        }
        if seen.len() == 1 {
            println!("el primero, en {:?}", start.elapsed());
        }
    }
    println!("{} de nueve tamaños en {:?}", all.len(), start.elapsed());
    // De lo que Windows no conoce, el de una hoja en blanco.
    let blank = m.one(What::Kind, "", 32).unwrap().dots;
    assert!(m.one(What::Kind, "zzqq", 32).unwrap().dots == blank);
}

/// Los que llevan el suyo dentro, y los accesos directos, que tienen el de a dónde llevan.
#[test]
fn los_de_cada_archivo() {
    let (mut m, p) = (Maker::new(), Place::new("suyos"));
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap());
    let (notepad, regedit) = (windows.join("notepad.exe"), windows.join("regedit.exe"));
    let [note, reg] = [&notepad, &regedit].map(|path| m.own(path).unwrap());
    let kind = m.one(What::Kind, "exe", 32).unwrap();
    assert!(!is_like(&note, &reg) && !is_like(&note, &kind) && !is_like(&reg, &kind));
    // Uno que solo lo parece tiene el de su tipo.
    assert!(m.own(&p.file("falso.exe", b"nada")).is_none_or(|i| is_like(&i, &kind)));
    assert!(m.own(&p.0.join("no está.exe")).is_none());

    let far = r"\\127.0.0.1\c$\Windows\regedit.exe";
    let make = |name: &str, to: &str, icon: &str| {
        let script = "$l=(New-Object -ComObject WScript.Shell).CreateShortcut($env:DESDE); $l.TargetPath=$env:HASTA; \
                      if ($env:ICONO) { $l.IconLocation=$env:ICONO }; $l.Save()";
        let at = p.0.join(name);
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", script]).env("DESDE", &at).env("HASTA", to).env("ICONO", icon);
        assert!(c.status().unwrap().success());
        at
    };
    let text = |path: &Path| path.to_str().unwrap().to_string();
    assert!(is_like(&m.own(&make("a.lnk", &text(&notepad), "")).unwrap(), &note));
    // El que diga él, antes que el de a dónde lleva.
    let own = make("b.lnk", &text(&notepad), &format!("{},0", text(&regedit)));
    assert!(is_like(&m.own(&own).unwrap(), &reg));
    let folder = m.one(What::Folder, "", 32).unwrap();
    assert!(is_like(&m.own(&make("c.lnk", &text(&windows), "")).unwrap(), &folder));
    // A una hoja de texto, el de las hojas de texto.
    let sheet = p.file("hoja.txt", b"hola");
    let txt = m.one(What::Kind, "txt", 32).unwrap();
    assert!(is_like(&m.own(&make("d.lnk", &text(&sheet), "")).unwrap(), &txt));
    // Y a un programa que no lleva ninguno, el de los programas.
    let bare = windows.join(r"System32\ping.exe");
    assert!(m.own(&bare).is_none_or(|i| is_like(&i, &kind)));
    assert!(is_like(&m.own(&make("g.lnk", &text(&bare), "")).unwrap(), &kind));
    // Lo que está en otro equipo no se mira: ni el icono ni a dónde lleva.
    assert!(m.own(&make("e.lnk", far, "")).is_none());
    assert!(is_like(&m.own(&make("f.lnk", &text(&notepad), &format!("{far},0"))).unwrap(), &note));
    assert!(m.own(&p.file("roto.lnk", b"nada")).is_none());

    let page = |name: &str, icon: &str| {
        p.file(name, format!("[InternetShortcut]\r\nURL=https://example.com/\r\n{icon}").as_bytes())
    };
    let icon = |file: &str| format!("IconFile={file}\r\nIconIndex=0\r\n");
    assert!(is_like(&m.own(&page("a.url", &icon(&text(&regedit)))).unwrap(), &reg));
    for other in ["", &icon(far), &icon("https://example.com/favicon.ico")] {
        assert!(m.own(&page("b.url", other)).is_none(), "{other}");
    }
}

/// Las bibliotecas que tiene cargadas un programa.
fn libraries(pid: u32) -> HashSet<String> {
    use windows::Win32::Foundation::{CloseHandle, HMODULE};
    use windows::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleBaseNameW};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};
    let (mut all, mut long) = ([HMODULE::default(); 512], 0);
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).unwrap();
        EnumProcessModules(h, all.as_mut_ptr(), size_of_val(&all) as u32, &mut long).unwrap();
        let name = |m: &HMODULE| {
            let mut name = [0; 260];
            let n = GetModuleBaseNameW(h, Some(*m), &mut name) as usize;
            String::from_utf16_lossy(&name[..n]).to_lowercase()
        };
        let names = all[..long as usize / size_of::<HMODULE>()].iter().map(name).collect();
        let _ = CloseHandle(h);
        names
    }
}

/// Para el de un programa basta con leer su archivo. El Explorador de Windows da el mismo, pero solo cargarlo cuesta
/// más que todo lo demás.
#[test]
fn el_de_un_programa_es_barato() {
    let mut m = Maker::new();
    let regedit = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("regedit.exe");
    for side in [16, 20, 32, 48] {
        assert!(m.one(What::Own, regedit.to_str().unwrap(), side).is_some(), "{side}");
    }
    let has = |m: &Maker| libraries(m.child.id()).contains("windows.storage.dll");
    assert!(!has(&m), "{:?}", libraries(m.child.id()));
    // Para los demás sí hace falta.
    assert!(m.one(What::Kind, "txt", 16).is_some() && has(&m));
}

/// Una foto lisa, sin comprimir.
fn photo(w: u32, h: u32, [r, g, b]: [u8; 3]) -> Vec<u8> {
    let row: Vec<u8> =
        (0..w).flat_map(|_| [b, g, r]).chain([0; 3]).take((w * 3).next_multiple_of(4) as usize).collect();
    let data = row.repeat(h as usize);
    let mut out = b"BM".to_vec();
    out.extend([54 + data.len() as u32, 0, 54, 40, w, h].iter().flat_map(|n| n.to_le_bytes()));
    out.extend([1, 0, 24, 0]);
    out.extend([0; 24]);
    out.extend(data);
    out
}

#[test]
fn lo_que_hay_dentro() {
    let (mut m, p) = (Maker::new(), Place::new("fotos"));
    let mut see = |path: &Path, side| m.one(What::Inside, path.to_str().unwrap(), side);
    let red = [200, 30, 20];
    for (name, w, h, want) in
        [("ancha.bmp", 300, 200, (96, 64)), ("alta.bmp", 100, 400, (24, 96)), ("ñandú 日本.bmp", 500, 500, (96, 96))]
    {
        let i = see(&p.file(name, &photo(w, h, red)), 96).unwrap();
        assert_eq!((i.photo, i.span()), (want, want), "{name}");
        // En medio, y del color que es.
        let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
        let [b, g, r, a] = i.at(48, 48);
        assert!(near(r, red[0]) && near(g, red[1]) && near(b, red[2]) && a == 255, "{name}: {:?}", i.at(48, 48));
    }
    // Las pequeñas no se agrandan.
    assert_eq!(see(&p.file("chica.bmp", &photo(20, 10, red)), 96).unwrap().photo, (20, 10));
    // Al cambiar el archivo cambia la suya.
    let one = p.file("cambia.bmp", &photo(50, 50, red));
    let first = see(&one, 48).unwrap();
    wait(1100);
    p.file("cambia.bmp", &photo(50, 50, [10, 60, 200]));
    assert!(see(&one, 48).unwrap().dots != first.dots);
    for (name, data) in [("rota.bmp", &b"nada"[..]), ("rota.jpg", b"nada"), ("hoja.txt", b"hola"), ("vacia.jpg", b"")] {
        assert!(see(&p.file(name, data), 96).is_none(), "{name}");
    }
    assert!(see(&p.0.join("no está.jpg"), 96).is_none());
}

/// Lo que ocupan en el disco las miniaturas grandes que guarda Windows.
fn stored() -> Vec<u64> {
    let dir = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join(r"Microsoft\Windows\Explorer");
    let long = |side: &str| std::fs::metadata(dir.join(format!("thumbcache_{side}.db"))).map_or(0, |m| m.len());
    ["768", "1280", "1920", "2560", "custom_stream", "sr"].map(long).to_vec()
}

/// Para verlo en grande cabe en el hueco, con su forma, y no queda guardado en ningún sitio.
#[test]
fn lo_que_hay_en_grande() {
    let (mut m, p) = (Maker::new(), Place::new("grandes"));
    let (red, room, was) = ([200, 30, 20], (900, 500), stored());
    for (name, (w, h), want) in [
        ("ancha.bmp", (3000, 1000), (900, 300)),
        ("alta.bmp", (1000, 3000), (167, 500)),
        ("justa.bmp", (900, 500), (900, 500)),
        // Las pequeñas no se agrandan.
        ("chica.bmp", (20, 10), (20, 10)),
    ] {
        let i = m.look(&p.file(name, &photo(w, h, red)), room).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(i.photo, want, "{name}");
        let near = |[b, g, r, a]: [u8; 4]| [r, g, b].iter().zip(red).all(|(a, b)| a.abs_diff(b) <= 3) && a == 255;
        for (x, y) in [(0, 0), (want.0 / 2, want.1 / 2), (want.0 - 1, want.1 - 1)] {
            assert!(near(i.at(x, y)), "{name}, en {x},{y}: {:?}", i.at(x, y));
        }
    }
    // Lo que se ve a través de una, también: la mitad de la izquierda es roja y a la derecha no hay nada.
    let dots = points(40, 20, |x, _| if x < 20 { vec![255, 0, 0, 255] } else { vec![0; 4] });
    let i = m.look(&p.file("clara.png", &png(40, 20, 8, 6, &dots, &[])), room).unwrap();
    assert_eq!((i.photo, i.at(5, 5), i.at(35, 5)), ((40, 20), [0, 0, 255, 255], [0; 4]));
    for (name, data) in [("rota.jpg", &b"nada"[..]), ("vacia.jpg", b""), ("hoja.txt", b"hola"), ("x.exe", b"MZ")] {
        assert!(m.look(&p.file(name, data), room).is_none(), "{name}");
    }
    assert!(m.look(&p.0.join("no está.jpg"), room).is_none());
    assert_eq!(stored(), was);
}

/// En un hueco pequeño, como el del panel de detalles, sale de las que Windows guarda.
#[test]
fn lo_que_hay_en_pequeno() {
    let (mut m, p) = (Maker::new(), Place::new("panel"));
    let (red, room) = ([200, 30, 20], (232, 174));
    for (name, (w, h), want) in [
        ("ancha.bmp", (3000, 1000), (232, 77)),
        ("alta.bmp", (1000, 3000), (58, 174)),
        ("mediana.bmp", (240, 180), (232, 174)),
        ("chica.bmp", (20, 10), (20, 10)),
    ] {
        let path = p.file(name, &photo(w, h, red));
        for _ in 0..2 {
            let start = Instant::now();
            let i = m.look(&path, room).unwrap_or_else(|| panic!("{name}"));
            println!("«{name}», en {:?}", start.elapsed());
            assert_eq!(i.photo, want, "{name}");
            let near = |[b, g, r, a]: [u8; 4]| [r, g, b].iter().zip(red).all(|(a, b)| a.abs_diff(b) <= 3) && a == 255;
            for (x, y) in [(0, 0), (want.0 / 2, want.1 / 2), (want.0 - 1, want.1 - 1)] {
                assert!(near(i.at(x, y)), "{name}, en {x},{y}: {:?}", i.at(x, y));
            }
        }
    }
    assert!(m.look(&p.file("rota.bmp", b"nada"), room).is_none());
}

/// Lo que sabe Windows de un archivo, sin lo que ya dice la lista.
#[test]
fn lo_que_sabe_windows() {
    let (mut m, p) = (Maker::new(), Place::new("datos"));
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap());
    let own =
        |all: &[(&str, &str)]| all.iter().map(|(key, text)| (key.to_string(), text.to_string())).collect::<Vec<_>>();
    let dots = points(40, 20, |_, _| vec![255, 0, 0, 255]);
    let picture = m.facts(&p.file("ñandú 日本.png", &png(40, 20, 8, 6, &dots, &[])));
    assert_eq!(picture, own(&[("Image.Dimensions", "40 x 20")]));
    let sound = m.facts(&p.file("diez.wav", &sound(10)));
    assert_eq!(sound, own(&[("Media.Duration", "00:00:10"), ("Audio.EncodingBitrate", "64kbps")]));
    let program = m.facts(&windows.join("regedit.exe"));
    let keys: Vec<_> = program.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["FileDescription", "Company", "FileVersion"]);
    assert_eq!(program[1].1, "Microsoft Corporation");
    // De estos no hay más que decir.
    for (name, data) in [("hoja.txt", &b"hola"[..]), ("rota.jpg", b"nada"), ("roto.wav", b"RIFF"), ("x.exe", b"MZ")] {
        assert_eq!(m.facts(&p.file(name, data)), [], "{name}");
    }
    assert_eq!(m.facts(&p.0.join("no está.jpg")), []);
    // Los tipos de letra los tiene Windows en un sitio aparte, y ahí no contesta.
    m.facts(&windows.join(r"Fonts\arial.ttf"));
}

#[test]
fn las_paginas_de_un_documento() {
    let (mut m, p) = (Maker::new(), Place::new("documentos"));
    let path = p.file("ñandú 日本.pdf", &pdf(&[(BOX, DRAWN), ("", "")]));
    let start = Instant::now();
    let [first, second] = m.pages(&path).unwrap()[..] else { panic!("son dos") };
    println!("lo que miden, en {:?}", start.elapsed());
    assert!((first[0] - 400.0).abs() < 0.01 && (first[1] - 266.67).abs() < 0.01, "{first:?}");
    assert_eq!(second, [816.0, 1056.0]);
    for size in [(400, 267), (801, 534)] {
        let start = Instant::now();
        let i = m.page(&path, 0, size).unwrap();
        println!("una a {size:?}, en {:?}, con {:.1} MB", start.elapsed(), memory(m.child.id()));
        assert_eq!(i.photo, size);
        let (blue, red, white) = ([255, 0, 0, 255], [0, 0, 255, 255], [255; 4]);
        let dots = [(5, 5), (size.0 - 5, 5), (5, size.1 - 5), (size.0 - 5, size.1 - 5)].map(|(x, y)| i.at(x, y));
        assert_eq!(dots, [blue, blue, red, white], "{size:?}");
    }
    // Una muy larga también cabe.
    assert_eq!(m.page(&path, 1, (30, 16_000)).unwrap().photo, (30, 16_000));
    assert!(m.page(&path, 2, (30, 30)).is_none());
    // Mientras se mira no está en uso.
    std::fs::remove_file(&path).unwrap();
    assert!(m.page(&path, 0, (30, 30)).is_none());
    assert_eq!(m.pages(&path), Err(0));
    assert_eq!(m.pages(&p.file("roto.pdf", b"nada")), Err(0));
    assert_eq!(m.pages(&p.file("clave.pdf", &locked())), Err(4));
}

/// Uno de 2 KB hecho con mala idea, con cien millones de páginas: no llena la memoria del equipo.
#[test]
fn un_documento_sin_fin() {
    let (mut m, p) = (Maker::new(), Place::new("sin fin"));
    let path = p.file("sin fin.pdf", &repeated(4, 100));
    let (start, pid, mut most) = (Instant::now(), m.child.id(), 0.0f64);
    m.ask(What::Pages, path.to_str().unwrap(), 0);
    // O contesta que no se puede, o se acaba y la ventana sabe qué hacer.
    let said = loop {
        most = most.max(try_memory(pid).unwrap_or(0.0));
        if let Ok((_, how, _)) = m.heard.try_recv() {
            break how;
        }
        if m.child.try_wait().unwrap().is_some() {
            break 0;
        }
        assert!(start.elapsed() < Duration::from_secs(10) && most < 1000.0, "sigue, con {most:.0} MB");
        std::thread::sleep(Duration::from_millis(30));
    };
    println!("lo deja a los {:?}, con {most:.0} MB como mucho", start.elapsed());
    assert_eq!(said, 0);
}

/// Lo que se está mirando no espera a las miniaturas de toda una carpeta.
#[test]
fn las_grandes_van_delante() {
    let (mut m, p) = (Maker::new(), Place::new("delante"));
    let all: Vec<_> = (0..30).map(|i| p.file(&format!("{i}.bmp"), &photo(2000, 1500, [i * 8, 90, 90]))).collect();
    all.iter().for_each(|path| _ = m.ask(What::Inside, path.to_str().unwrap(), 128));
    let looks: Vec<_> = all[..2].iter().map(|path| m.ask(What::Look(900, 500), path.to_str().unwrap(), 900)).collect();
    let order: Vec<_> = (0..32).map(|_| m.next().0).collect();
    let at = |id: &u64| order.iter().position(|own| own == id).unwrap();
    println!("en qué orden: {order:?}");
    // Alguna ya estaba a medias, y se hacen de dos en dos.
    assert!(looks.iter().all(|id| at(id) < 8));
}

/// Al cerrarse la ventana acaba lo que tiene a medias y no se queda.
#[test]
fn termina_solo() {
    let p = Place::new("termina");
    let start = Instant::now();
    let mut m = Maker::new();
    let all: Vec<_> = (0..40).map(|i| p.file(&format!("{i}.bmp"), &photo(2000, 1500, [i * 6, 90, 90]))).collect();
    m.one(What::Folder, "", 32).unwrap();
    println!("arranca y hace uno en {:?}, con {:.1} MB", start.elapsed(), memory(m.child.id()));
    let start = Instant::now();
    for path in &all {
        m.ask(What::Inside, path.to_str().unwrap(), 128);
    }
    let first = m.next();
    println!("la primera foto, en {:?}", start.elapsed());
    assert!(first.1.is_some());
    println!("haciendo fotos, {:.1} MB", memory(m.child.id()));
    let start = Instant::now();
    drop(m.child.stdin.take());
    until("termina", || m.child.try_wait().unwrap().is_some());
    println!("termina en {:?}", start.elapsed());
    let more = std::iter::from_fn(|| m.heard.recv_timeout(Duration::from_secs(1)).ok()).count();
    println!("y ha hecho {} de 40", more + 1);

    // Con lo que no se entiende no hace nada.
    let mut m = Maker::new();
    writeln!(m.child.stdin.as_mut().unwrap(), "nada\n{{\"id\": 1}}\n").unwrap();
    assert!(m.one(What::Folder, "", 16).is_some());
    let start = Instant::now();
    drop(m.child.stdin.take());
    until("termina", || m.child.try_wait().unwrap().is_some());
    println!("sin nada a medias, en {:?}", start.elapsed());
}
