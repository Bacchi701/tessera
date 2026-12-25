//! Programas externos: comandos de atajos y datos definidos en `[[source]]`.
//! Siempre se lanzan directamente, sin `cmd` ni PowerShell de por medio.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::config::Program;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: u64 = 4096;

fn command(argv: &[String]) -> Command {
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]).stdin(Stdio::null()).stderr(Stdio::null());
    if let Some(home) = std::env::var_os("USERPROFILE") {
        c.current_dir(home);
    }
    c
}

pub fn launch(argv: &[String]) -> Result<(), String> {
    command(argv).stdout(Stdio::null()).spawn().map(drop).map_err(|e| format!("no se pudo abrir {}: {e}", argv[0]))
}

/// Herramienta de Windows, por su ruta completa y sin que asome una consola.
pub fn system_tool(name: &str, args: &[&str]) -> Result<(), String> {
    system(name, args).spawn().map(drop).map_err(|e| format!("no se pudo ejecutar {name}: {e}"))
}

/// Igual, pero espera a que termine y comprueba que salió bien.
pub fn system_wait(name: &str, args: &[&str]) -> Result<(), String> {
    match system(name, args).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name} terminó con {s}")),
        Err(e) => Err(format!("no se pudo ejecutar {name}: {e}")),
    }
}

fn system(name: &str, args: &[&str]) -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let path = std::path::Path::new(&root).join("System32").join(name);
    let mut c = Command::new(path);
    c.args(args).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Abre con la aplicación asociada, como un doble clic.
pub fn open(target: &str) -> Result<(), String> {
    let t = crate::win::wide(target);
    let r =
        unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as isize > 32 { Ok(()) } else { Err(format!("no se pudo abrir {target}")) }
}

/// Ejecuta en segundo plano y entrega la primera línea de la salida. `running`
/// se suelta cuando no queda ningún hilo esperando al programa.
pub fn collect(p: &Program, running: Arc<()>, done: impl FnOnce(String) + Send + 'static) {
    let argv = p.command.clone();
    let body = move || done(output(&argv, running).unwrap_or_default());
    let _ = std::thread::Builder::new().name("fuente".into()).stack_size(128 * 1024).spawn(body);
}

fn output(argv: &[String], running: Arc<()>) -> Option<String> {
    let mut child = command(argv).creation_flags(CREATE_NO_WINDOW).stdout(Stdio::piped()).spawn().ok()?;
    let out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        // Si el programa dejó un proceso hijo con la salida abierta, este hilo
        // sigue bloqueado aunque el programa ya se haya cerrado.
        let _running = running;
        let mut buf = Vec::new();
        let _ = out.take(MAX_OUTPUT).read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    while !reader.is_finished() && start.elapsed() < TIMEOUT {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Terminó, se pasó de tiempo o escribió de más: en todos los casos se cierra.
    let _ = child.kill();
    let _ = child.wait();
    if !reader.is_finished() {
        return None;
    }
    let buf = reader.join().ok()?;
    String::from_utf8_lossy(&buf).lines().next().map(|l| l.trim().chars().take(200).collect())
}
