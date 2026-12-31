//! Red de seguridad. Si Tessera se cierra a la fuerza, sus ventanas ocultas y la
//! barra de Windows quedarían perdidas.
//!
//! De devolverlas se encarga el Programador de tareas de Windows: es él quien abre
//! Tessera y, en cuanto ese proceso termina, por el motivo que sea, ejecuta un
//! repaso que dura un instante. Mientras tanto no hay ningún otro proceso en
//! marcha. La tarea es del usuario, sin permisos de administrador y sin horario.
//! Donde no se pueda usar vigila un proceso dormido.

use crate::{folders, log, paths, recovery, win};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{BSTR, w};

/// Con esta orden abre Tessera la tarea, y con la otra hace el repaso.
pub const BY_TASK: &str = "--tarea";
pub const TIDY: &str = "--repaso";

/// Si quien ha abierto este proceso es la tarea, y por tanto Windows lo vigila.
pub fn by_task() -> bool {
    std::env::args().nth(1).as_deref() == Some(BY_TASK)
}

// ---------------------------------------------------------------- con la tarea

fn definition(exe: &Path, sid: &str) -> String {
    let safe = |s: String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let home = safe(std::env::var("USERPROFILE").unwrap_or_default());
    let exe = safe(exe.display().to_string());
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Version>HUELLA</Version>
    <Description>Abre Tessera y, si se cierra a la fuerza, devuelve la barra de Windows y las ventanas a su sitio. La crea y la usa Tessera; no tiene horario ni permisos de administrador.</Description>
  </RegistrationInfo>
  <Principals><Principal id="U"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="U">
    <Exec><Command>"{exe}"</Command><Arguments>{BY_TASK}</Arguments><WorkingDirectory>{home}</WorkingDirectory></Exec>
    <Exec><Command>"{exe}"</Command><Arguments>{TIDY}</Arguments><WorkingDirectory>{home}</WorkingDirectory></Exec>
  </Actions>
</Task>"#
    );
    xml.replace("HUELLA", &mark(&xml))
}

fn mark(xml: &str) -> String {
    format!("{:016x}", paths::fingerprint(xml))
}

/// Dónde están las tareas y cómo se llama la de este usuario.
fn scheduler(sid: &str) -> windows::core::Result<(ITaskFolder, BSTR)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        Ok((service.GetFolder(&BSTR::from("\\"))?, BSTR::from(format!("Tessera-{sid}"))))
    }
}

/// Deja la tarea al día y le pide que abra Tessera.
fn run_task(exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let sid = win::user_sid()?;
        let (root, name) = scheduler(&sid)?;
        let none = VARIANT::default();
        let wanted = definition(exe, &sid);
        // La huella dice si la que hay es esta misma, sin volver a escribirla.
        let ours = wanted.split("Version>").nth(1).and_then(|v| v.split('<').next()).unwrap_or_default().to_string();
        let known =
            root.GetTask(&name).ok().filter(|t| t.Xml().is_ok_and(|x| String::from_utf16_lossy(&x).contains(&ours)));
        let task = match known {
            Some(t) => t,
            None => {
                let (flags, logon) = (TASK_CREATE_OR_UPDATE.0, TASK_LOGON_INTERACTIVE_TOKEN);
                root.RegisterTask(&name, &BSTR::from(wanted), flags, &none, &none, logon, &none)?
            }
        };
        task.Run(&none).map(drop)
    }
}

/// Quita la tarea, si la hay.
pub fn remove_task() -> Result<(), String> {
    let gone = win::user_sid().and_then(|sid| {
        let (root, name) = scheduler(&sid)?;
        match unsafe { root.DeleteTask(&name, 0) } {
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
            r => r,
        }
    });
    gone.map_err(|e| format!("no se pudo quitar la tarea programada: {}", e.message()))
}

/// Abre Tessera a través de la tarea. `false` si no se pudo y hay que seguir aquí.
pub fn hand_over() -> bool {
    // Con carpetas propias, que es como se prueba, la tarea no las conocería.
    if ["TESSERA_CONFIG_DIR", "TESSERA_STATE_DIR"].iter().any(|v| std::env::var_os(v).is_some()) {
        return false;
    }
    let Ok(me) = std::env::current_exe() else { return false };
    if paths::is_temporary(&me) {
        return false;
    }
    let running = || unsafe { FindWindowW(crate::app::CLASS_MAIN, None) }.ok();
    let before = running();
    if before.is_some_and(|h| win::exe_path(h).eq_ignore_ascii_case(&me.display().to_string())) {
        return true;
    }
    let before = before.map_or(0, win::pid);
    if let Err(e) = run_task(&me) {
        log::line(&format!("sin tarea programada, vigila otro proceso: {}", e.message()));
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if running().map_or(0, win::pid) != before && running().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    log::line("la tarea programada no llegó a abrir Tessera");
    false
}

/// El repaso: Tessera acaba de terminar.
pub fn tidy() {
    unsafe {
        // Otro Tessera ya en marcha se ocupa de los restos por su cuenta; si llega
        // ahora, espera a que se suelte esto.
        let Ok(m) = CreateMutexW(None, true, w!(r"Local\Tessera")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        if recovery::get(|s| s.pending()) {
            log::line("Tessera terminó sin despedirse; se devuelve todo a su sitio");
            recovery::rescue_from_disk();
        }
        if let Err(e) = folders::leave() {
            log::line(&format!("carpetas: {e}"));
        }
        let _ = ReleaseMutex(m);
        let _ = CloseHandle(m);
    }
}

// -------------------------------------------------------------- con un proceso

fn launch(what: &str, pid: u32) -> std::io::Result<()> {
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.args([what, &pid.to_string()]).creation_flags(0x0800_0000).spawn().map(drop)
}

/// Pide el guardián a un proceso intermedio que termina enseguida. Así no es hijo de
/// Tessera, y cerrarla con todo su árbol de procesos no se lo lleva por delante.
pub fn start() -> std::io::Result<()> {
    if by_task() { Ok(()) } else { launch("--guardia", std::process::id()) }
}

/// Trabajo del intermedio.
pub fn detach(pid: u32) {
    if let Err(e) = launch("--vigila", pid) {
        log::line(&format!("sin proceso guardián: {e}"));
    }
}

/// Trabajo del guardián.
pub fn run(pid: u32) {
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(p) => {
                // Va a dormir mucho tiempo: devuelve la memoria usada al arrancar.
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                WaitForSingleObject(p, INFINITE);
                let _ = CloseHandle(p);
            }
            // Terminó mientras arrancaba este.
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
            Err(_) => return,
        }
    }
    tidy();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tarea_cambia_si_cambia_el_programa() {
        let xml = |exe: &str| definition(Path::new(exe), "S-1-5-21-1");
        let version = |x: &str| x.split("Version>").nth(1).unwrap().to_string();
        assert_eq!(xml(r"C:\a\tessera.exe"), xml(r"C:\a\tessera.exe"));
        assert_ne!(version(&xml(r"C:\a\tessera.exe")), version(&xml(r"C:\b\tessera.exe")));
        let odd = xml(r"C:\yo & <tú>\tessera.exe");
        assert!(odd.contains(r#"<Command>"C:\yo &amp; &lt;tú&gt;\tessera.exe"</Command>"#), "{odd}");
        assert!(!odd.contains("HUELLA"));
    }
}
