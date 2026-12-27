//! Lo que el visor le pide a Windows, cada cosa en un proceso que termina con ella. Cambia el fondo
//! de pantalla y la Papelera de la cuenta con la que se prueba, y para un momento la cola de
//! impresión, que pide ser administrador. Lo deja todo como estaba.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod muestras;

use comun::*;
use muestras::*;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use tessera_app::win::{self, hwnd};
use windows::Win32::Foundation::{HANDLE, NTSTATUS};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR};

/// Un encargo en marcha, y las ventanas que ya se veían.
struct Job(Child, Vec<isize>);

impl Job {
    fn start(order: &str, target: &Path) -> Job {
        let before = seen();
        let mut c = Command::new(exe("tessera-fotos.exe"));
        // Con una tecla recién pulsada, lo que se lance puede ponerse delante.
        press(MOUSE_EVENT_FLAGS(0));
        Job(c.arg(order).arg(target).stdout(Stdio::piped()).spawn().unwrap(), before)
    }
    /// Ha sacado una ventana y está delante. La primera es solo de quién sale, y no tiene tamaño.
    fn shows(&self) -> bool {
        let h = front();
        !self.1.contains(&h) && win::window_rect(hwnd(h)).is_some_and(|r| r.w > 0 && r.h > 0)
    }
    fn window(&self, what: &str) -> isize {
        until(what, || self.shows());
        wait(500);
        front()
    }
    fn is_done(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }
    /// Espera a que termine. Con qué código, y la ruta que contesta.
    fn end(mut self) -> (i32, Option<PathBuf>) {
        until("que termine", || self.is_done());
        let out = self.0.wait_with_output().unwrap();
        let units: Vec<u16> = out.stdout.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        (out.status.code().unwrap(), (!units.is_empty()).then(|| OsString::from_wide(&units).into()))
    }
}

/// Un servicio parado, que sigue al soltarlo.
struct Stopped(HANDLE);

impl Stopped {
    fn new(service: &str) -> Stopped {
        let out = Command::new("sc").args(["queryex", service]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let pid = text.lines().find(|l| l.contains("PID")).and_then(|l| l.rsplit(':').next()?.trim().parse().ok());
        unsafe {
            let it = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid.unwrap_or_else(|| panic!("{text}"))).unwrap();
            NtSuspendProcess(it).ok().unwrap();
            Stopped(it)
        }
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = unsafe { NtResumeProcess(self.0) };
    }
}

windows::core::link!("ntdll.dll" "system" fn NtSuspendProcess(process: HANDLE) -> NTSTATUS);
windows::core::link!("ntdll.dll" "system" fn NtResumeProcess(process: HANDLE) -> NTSTATUS);

fn seen() -> Vec<isize> {
    win::top_level().into_iter().map(win::id).filter(|h| visible(*h)).collect()
}

#[test]
fn encargos() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let dir = Place::new("encargos");
    let photo = dir.at("una foto.jpg");
    jpeg(&photo, (2400, 1600), &quarters(2400, 1600));
    dir.put("otra.png", &png(400, 300, 8, 2, &quarters(400, 300), &[]));

    // El asistente de Windows para imprimir fotos, sea cual sea el programa que las abre.
    let job = Job::start("--imprimir", &photo);
    let h = job.window("el asistente");
    assert_eq!(win::pid(hwnd(h)), job.0.id(), "lo enseña otro programa");
    capture("e-imprimir");
    tap(VK_ESCAPE);
    assert_eq!(job.end().0, 0);
    // Tampoco se queda esperando a una impresora que no contesta.
    let job = Job::start("--imprimir", &photo);
    job.window("el asistente otra vez");
    let queue = Stopped::new("spooler");
    tap(VK_ESCAPE);
    assert_eq!(job.end().0, 0);
    drop(queue);

    let job = Job::start("--abrir-con", &photo);
    job.window("con qué abrirla");
    capture("e-abrir-con");
    tap(VK_ESCAPE);
    assert_eq!(job.end().0, 0);

    // Elegir otra, y no elegir ninguna.
    let job = Job::start("--elegir", &dir.at(""));
    job.window("elegir");
    capture("e-elegir");
    write("otra.png");
    tap(VK_RETURN);
    // Windows da los nombres enteros, y la carpeta de la prueba puede venir abreviada.
    let real = |p: &Path| p.canonicalize().unwrap();
    let (code, chosen) = job.end();
    assert_eq!((code, real(&chosen.unwrap())), (0, real(&dir.at("otra.png"))));
    let job = Job::start("--elegir", &dir.at(""));
    job.window("elegir otra vez");
    tap(VK_ESCAPE);
    assert_eq!(job.end(), (1, None));

    let desktop: IDesktopWallpaper = unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }.unwrap();
    let now = || unsafe { desktop.GetWallpaper(PCWSTR::null()).unwrap().to_string().unwrap() };
    let before = now();
    assert_eq!(Job::start("--fondo", &photo).end().0, 0);
    assert_eq!(real(Path::new(&now())), real(&photo));
    unsafe { desktop.SetWallpaper(None, &HSTRING::from(before)) }.unwrap();

    papelera(&dir);
    assert!(photo.is_file(), "ninguno toca la foto");
}

/// Ahí va lo que se borra. Si no puede ir, Windows pregunta siempre antes.
fn papelera(dir: &Place) {
    let bin = || {
        let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(None, &mut info) }.unwrap();
        info.i64NumItems
    };
    let new = |name: &str, long: usize| dir.put(name, &vec![7; long]);
    let before = bin();
    let photo = new("borrada.jpg", 1000);
    assert_eq!(Job::start("--papelera", &photo).end().0, 0);
    assert!(!photo.exists() && bin() == before + 1);

    let refuse = |what: &str, photo: &Path| {
        let mut job = Job::start("--papelera", photo);
        until(what, || job.is_done() || job.shows());
        wait(500);
        capture(&format!("e-{}", what.replace(' ', "-")));
        assert!(photo.exists() && !job.is_done(), "{what}: borrada sin preguntar");
        tap(VK_ESCAPE);
        assert_eq!(job.end().0, 1);
        assert!(photo.exists(), "{what}: borrada sin permiso");
    };
    // Por la red no hay Papelera.
    let there = new("de la red.jpg", 1000).display().to_string().replacen("C:", r"\\localhost\C$", 1);
    refuse("de la red", Path::new(&there));

    let volumes = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let _back = Kept::new(volumes, &dir.at("papelera.reg"));
    let list = Command::new("reg").args(["query", volumes]).output().unwrap();
    let list = String::from_utf8_lossy(&list.stdout).to_string();
    let set = |what: &str, n: &str| {
        for volume in list.lines().filter(|l| l.contains('{')) {
            reg(&["add", volume.trim(), "/v", what, "/t", "REG_DWORD", "/d", n, "/f"]);
        }
    };
    set("MaxCapacity", "1");
    refuse("no cabe", &new("grande.jpg", 30 << 20));
    set("MaxCapacity", "9000");
    // «No mover archivos a la Papelera», en sus propiedades.
    set("NukeOnDelete", "1");
    let photo = new("sin papelera.jpg", 1000);
    refuse("apagada", &photo);
    // Y si se le dice que sí, la borra y lo cuenta como es. Lo que ya está elegido es que no.
    let job = Job::start("--papelera", &photo);
    job.window("apagada otra vez");
    tap(VK_LEFT);
    tap(VK_RETURN);
    assert_eq!(job.end().0, 2);
    assert!(!photo.exists() && bin() == before + 1);
}

fn reg(args: &[&str]) {
    let out = Command::new("reg").args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// Una clave del registro que vuelve a como estaba, también si la prueba falla.
struct Kept(String);

impl Kept {
    fn new(key: &str, file: &Path) -> Kept {
        let file = file.display().to_string();
        reg(&["export", key, &file, "/y"]);
        Kept(file)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = Command::new("reg").args(["import", &self.0]).output();
    }
}
