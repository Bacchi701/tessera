//! Lo que se le puede hacer a un proceso. Todo pasa por [`open`], que comprueba que el
//! número sigue siendo del mismo: mientras su manejador esté abierto, Windows no lo da a otro.

use crate::processes::{born, path_of};
use std::collections::HashMap;
use std::sync::Mutex;
use tessera_app::win::{self, wide};
use tessera_core::tasks::Id;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{BOOL, Owned, PCWSTR, w};

/// Quién puede terminarlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Yes,
    /// Hace falta que Windows pida permiso de administrador.
    Admin,
    /// Windows no funciona sin él.
    No,
}

/// Los de Windows que tumbarían la sesión o el equipo.
const VITAL: &[&str] = &["csrss", "dwm", "lsass", "lsaiso", "services", "smss", "svchost", "wininit", "winlogon"];

fn open(id: Id, access: PROCESS_ACCESS_RIGHTS) -> Result<Owned<HANDLE>, String> {
    let access = access | PROCESS_QUERY_LIMITED_INFORMATION;
    let h = unsafe { OpenProcess(access, false, id.pid).map(|h| Owned::new(h)) }.map_err(|e| e.message())?;
    if born(*h) == Some(id.born) { Ok(h) } else { Err("ese proceso ya había terminado".into()) }
}

pub fn can_end(id: Id) -> End {
    let Ok(h) = open(id, PROCESS_ACCESS_RIGHTS(0)) else { return End::No };
    let mut critical = BOOL::default();
    let vital = unsafe { IsProcessCritical(*h, &mut critical) }.is_err() || critical.as_bool();
    if vital || path_of(*h).is_none_or(|p| is_vital(&p)) {
        return End::No;
    }
    if open(id, PROCESS_TERMINATE).is_ok() { End::Yes } else { End::Admin }
}

fn is_vital(path: &str) -> bool {
    let (dir, path) = (win::windows_dir().display().to_string().to_lowercase(), path.to_lowercase());
    // Se mira la ruta entera: uno con el mismo nombre en otra carpeta sí se puede terminar.
    let Some(rest) = path.strip_prefix(&format!(r"{dir}\")) else { return !path.contains('\\') };
    let system = rest.strip_prefix(r"system32\").and_then(|f| f.strip_suffix(".exe"));
    rest == "explorer.exe" || system.is_some_and(|f| VITAL.contains(&f))
}

pub fn end(id: Id) -> Result<(), String> {
    let h = open(id, PROCESS_TERMINATE)?;
    unsafe { TerminateProcess(*h, 1) }.map_err(|e| e.message())
}

/// Le pide a Windows que lo termine como administrador. Sale su confirmación cada vez.
pub fn end_as_admin(id: Id, owner: HWND) -> Result<(), String> {
    // Se conserva abierto hasta el final, para que el número no pueda pasar a otro.
    let _held = open(id, PROCESS_ACCESS_RIGHTS(0))?;
    let tool = wide(&win::windows_dir().join(r"System32\taskkill.exe").display().to_string());
    let args = wide(&format!("/PID {} /F", id.pid));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(tool.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        ShellExecuteExW(&mut info).map_err(|e| e.message())?;
        let tool = Owned::new(info.hProcess);
        WaitForSingleObject(*tool, 3000);
    }
    Ok(())
}

/// Si está en modo de eficiencia. Nada si no se deja preguntar.
pub fn efficiency(id: Id) -> Option<bool> {
    let h = open(id, PROCESS_QUERY_INFORMATION).ok()?;
    let mut s =
        PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
    let size = size_of_val(&s) as u32;
    unsafe { GetProcessInformation(*h, ProcessPowerThrottling, &mut s as *mut _ as _, size) }.ok()?;
    Some(s.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0)
}

/// Pone o quita el modo de eficiencia, como el de Windows: procesador lento y la última
/// prioridad. Al quitarlo vuelve a la que tenía.
pub fn set_efficiency(id: Id, on: bool) -> Result<(), String> {
    static BEFORE: Mutex<Option<HashMap<Id, u32>>> = Mutex::new(None);
    let h = open(id, PROCESS_SET_INFORMATION)?;
    let flag = if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    // Sin máscara vuelve a decidir Windows.
    let s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: flag,
        StateMask: flag,
    };
    let size = size_of_val(&s) as u32;
    let mut before = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
    let before = before.get_or_insert_with(HashMap::new);
    unsafe {
        SetProcessInformation(*h, ProcessPowerThrottling, &s as *const _ as _, size).map_err(|e| e.message())?;
        let class = if on {
            let now = GetPriorityClass(*h);
            if now != 0 && now != IDLE_PRIORITY_CLASS.0 {
                before.insert(id, now);
            }
            IDLE_PRIORITY_CLASS
        } else {
            PROCESS_CREATION_FLAGS(before.remove(&id).unwrap_or(NORMAL_PRIORITY_CLASS.0))
        };
        SetPriorityClass(*h, class).map_err(|e| e.message())
    }
}

/// El Administrador de tareas de Windows.
pub fn windows_own() -> String {
    win::windows_dir().join(r"System32\Taskmgr.exe").display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::read_once;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    fn quiet(exe: &str) -> Child {
        let args = ["-n", "60", "127.0.0.1"];
        Command::new(exe).args(args).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap()
    }

    fn id_of(c: &Child) -> Id {
        read_once().unwrap().all.iter().find(|p| p.id.pid == c.id()).unwrap().id
    }

    #[test]
    fn termina_el_elegido() {
        let mut ping = quiet("ping.exe");
        end(id_of(&ping)).unwrap();
        assert_eq!(ping.wait().unwrap().code(), Some(1));
    }

    #[test]
    fn no_termina_a_otro_con_el_mismo_numero() {
        let mut ping = quiet("ping.exe");
        let real = id_of(&ping);
        let other = Id { born: real.born + 1, ..real };
        assert!(end(other).is_err() && set_efficiency(other, true).is_err());
        assert_eq!(can_end(other), End::No);
        assert!(ping.try_wait().unwrap().is_none());
        ping.kill().unwrap();
        let _ = ping.wait();
    }

    #[test]
    fn no_ofrece_lo_que_tumbaria_windows() {
        let all = read_once().unwrap().all;
        for name in ["csrss.exe", "lsass.exe", "svchost.exe", "explorer.exe", "System"] {
            let found = all.iter().filter(|p| p.file.eq_ignore_ascii_case(name));
            for p in found {
                assert_eq!(can_end(p.id), End::No, "{p:?}");
            }
        }
        // Un programa corriente que se hace pasar por uno de Windows.
        let copy = std::env::temp_dir().join(format!("tessera-{}", std::process::id())).join("svchost.exe");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::copy(win::windows_dir().join(r"System32\ping.exe"), &copy).unwrap();
        let mut fake = quiet(&copy.display().to_string());
        assert_eq!(can_end(id_of(&fake)), End::Yes);
        fake.kill().unwrap();
        let _ = fake.wait();
        let _ = std::fs::remove_dir_all(copy.parent().unwrap());
    }

    #[test]
    fn la_eficiencia_se_pone_y_se_quita() {
        let mut ping = quiet("ping.exe");
        let id = id_of(&ping);
        set_efficiency(id, true).unwrap();
        assert_eq!(efficiency(id), Some(true));
        set_efficiency(id, false).unwrap();
        assert_eq!(efficiency(id), Some(false));
        ping.kill().unwrap();
        let _ = ping.wait();
    }
}
