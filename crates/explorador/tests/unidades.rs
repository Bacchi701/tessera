//! Las unidades que se pueden quitar del equipo: un disco puesto en su lector y uno de los que no se cambian. Se expulsan
//! desde el panel de al lado y desde el inicio, y lo que se estuviera viendo de ellas se deja de ver.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::tab;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que lleva el disco. En uno así los nombres van en mayúsculas.
const INSIDE: &str = "DENTRO.TXT";
const EJECT: &str = "Expulsar";

#[test]
fn se_expulsan_las_unidades() {
    let dir = Place::new("explorador-unidades");
    let iso = dir.at("disco.iso");
    std::fs::write(&iso, image("PRUEBA", INSIDE, b"dentro")).unwrap();
    let disc = Disc::new(&iso);
    let e = Aparte::explorador(DEFAULT, Some(Path::new(&disc.root)));
    e.when("delante", |v| v["front"] == true);
    assert_eq!(names(&at(&e, Path::new(&disc.root))), [INSIDE]);

    // Con la unidad en la pestaña que se ve.
    let place = act(Act::To(tab::Place::Folder(disc.root.clone())));
    let (x, y) = e.button(&place);
    right_click(x, y);
    let v = e.when("el menú de la unidad", |v| items(v).contains(&EJECT));
    assert_eq!(items(&v)[4], EJECT, "{:?}", items(&v));
    wait(300);
    capture("e-menu");
    let start = Instant::now();
    e.choose(EJECT);
    until("sin la unidad", || !Path::new(&disc.root).exists());
    println!("expulsada en {:?}", start.elapsed());
    let v = e.when("en el inicio, y sin ella en el panel", |v| v["path"] == Value::Null && !shows(v, &place));
    println!("y visto en {:?}: {}", start.elapsed(), v["title"]);

    // Desde el inicio, con ella elegida, y con otra ventana dentro.
    let disk = Disk::new(dir.at("disco.vhdx"));
    std::fs::write(format!("{DISK}a.txt"), "a").unwrap();
    pick(&e, DISK);
    tap(VK_APPS);
    let v = e.when("el menú de lo elegido", |v| items(v).contains(&EJECT));
    println!("{:?}", items(&v));
    let start = Instant::now();
    e.choose(EJECT);
    until("sin la unidad", || !Path::new(DISK).exists());
    println!("expulsada en {:?}", start.elapsed());
    let place = act(Act::To(tab::Place::Folder(DISK.into())));
    let v = e.when("sin ella en el inicio ni en el panel", |v| !names(v).contains(&DISK) && !shows(v, &place));
    assert_eq!(v["note"], Value::Null);
    // El de Windows no se ofrece.
    pick(&e, r"C:\");
    tap(VK_APPS);
    let v = e.when("su menú", |v| !items(v).is_empty());
    assert!(!items(&v).contains(&EJECT), "{:?}", items(&v));
    tap(VK_ESCAPE);

    drop(disk);
    dir.is_silent(&["disco.", "PRUEBA", "DENTRO", "a.txt"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Ese botón se ve.
fn shows(v: &Value, own: &str) -> bool {
    v["buttons"].as_array().unwrap().iter().any(|b| b["act"] == own)
}

/// Un disco puesto en un lector que hace Windows. Se quita al acabar.
struct Disc {
    iso: String,
    root: String,
}

impl Disc {
    fn new(iso: &Path) -> Self {
        let iso = iso.to_str().unwrap().to_string();
        let letter = shell(&format!("(Mount-DiskImage -ImagePath '{iso}' -PassThru | Get-Volume).DriveLetter"));
        Self { iso, root: format!(r"{}:\", letter.trim()) }
    }
}

impl Drop for Disc {
    fn drop(&mut self) {
        shell(&format!("Dismount-DiskImage -ImagePath '{}' | Out-Null", self.iso));
    }
}

/// Dónde se pone el que no se cambia.
const DISK: &str = r"V:\";

/// Un disco de los que no se cambian, dentro de un archivo. Se quita al acabar.
struct Disk(PathBuf);

impl Disk {
    fn new(file: PathBuf) -> Self {
        let own = Self(file);
        own.does(
            "create vdisk file=\"FILE\" maximum=64 type=expandable\r\nselect vdisk file=\"FILE\"\r\nattach vdisk\r\n\
             create partition primary\r\nformat fs=ntfs quick label=Suelto\r\nassign letter=V\r\n",
        );
        until("con el disco puesto", || Path::new(DISK).exists());
        own
    }

    fn does(&self, what: &str) {
        let script = self.0.with_extension("txt");
        std::fs::write(&script, what.replace("FILE", self.0.to_str().unwrap())).unwrap();
        let out = Command::new("diskpart").arg("/s").arg(&script).output().unwrap();
        println!("{}", String::from_utf8_lossy(&out.stdout).trim());
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        // Lo normal es que ya esté quitado.
        self.does("select vdisk file=\"FILE\"\r\ndetach vdisk\r\n");
    }
}

fn shell(what: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", what]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Lo que mide cada parte de un disco.
const SECTOR: usize = 2048;

/// Lo más sencillo que Windows tiene por un disco (ISO 9660), con un solo archivo.
fn image(label: &str, name: &str, with: &[u8]) -> Vec<u8> {
    /// Los números van dos veces: del derecho y del revés.
    fn both(n: u32) -> Vec<u8> {
        [n.to_le_bytes(), n.to_be_bytes()].concat()
    }
    fn both16(n: u16) -> Vec<u8> {
        [n.to_le_bytes(), n.to_be_bytes()].concat()
    }
    /// Lo que se apunta de una carpeta o de un archivo: dónde empieza y lo que mide.
    fn record(name: &[u8], at: u32, long: u32, is_folder: bool) -> Vec<u8> {
        let when = [126, 12, 31, 12, 0, 0, 0];
        let rest = [&[0][..], &both(at), &both(long), &when, &[2 * u8::from(is_folder), 0, 0], &both16(1)].concat();
        let mut own = [&[0][..], &rest, &[name.len() as u8], name].concat();
        own.resize(own.len().next_multiple_of(2), 0);
        own[0] = own.len() as u8;
        own
    }
    const PATHS: [u32; 2] = [18, 19];
    const FOLDER: u32 = 20;
    const FILE: u32 = 21;
    const ALL: u32 = 512;
    let mut all = vec![0; ALL as usize * SECTOR];
    let mut put = |sector: u32, at: usize, what: &[u8]| {
        let from = sector as usize * SECTOR + at;
        all[from..from + what.len()].copy_from_slice(what);
    };
    // El primer descriptor, y el que dice que no hay más.
    put(16, 0, b"\x01CD001\x01");
    put(16, 8, &[b' '; 64]);
    put(16, 40, label.as_bytes());
    put(16, 80, &both(ALL));
    put(16, 120, &both16(1));
    put(16, 124, &both16(1));
    put(16, 128, &both16(SECTOR as u16));
    put(16, 132, &both(10));
    put(16, 140, &PATHS[0].to_le_bytes());
    put(16, 148, &PATHS[1].to_be_bytes());
    put(16, 156, &record(&[0], FOLDER, SECTOR as u32, true));
    put(16, 190, &[b' '; 623]);
    for at in [813, 830, 847, 864] {
        put(16, at, b"0000000000000000\0");
    }
    put(16, 881, &[1]);
    put(17, 0, b"\xffCD001\x01");
    // Las carpetas: solo la de dentro del disco.
    put(PATHS[0], 0, &[&[1, 0][..], &FOLDER.to_le_bytes(), &1u16.to_le_bytes(), &[0, 0]].concat());
    put(PATHS[1], 0, &[&[1, 0][..], &FOLDER.to_be_bytes(), &1u16.to_be_bytes(), &[0, 0]].concat());
    let long = SECTOR as u32;
    let file = record(format!("{name};1").as_bytes(), FILE, with.len() as u32, false);
    put(FOLDER, 0, &[record(&[0], FOLDER, long, true), record(&[1], FOLDER, long, true), file].concat());
    put(FILE, 0, with);
    all
}
