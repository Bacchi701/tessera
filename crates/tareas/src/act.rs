//! Lo que se le puede hacer a un proceso. Todo pasa por [`open`], que comprueba que el
//! número sigue siendo del mismo: mientras su manejador esté abierto, Windows no lo da a otro.

use crate::processes::{born, path_of, read_once};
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

/// `path` es dónde está, para el que no se deja abrir.
pub fn can_end(id: Id, path: &str) -> End {
    let Ok(h) = open(id, PROCESS_ACCESS_RIGHTS(0)) else {
        // Los de otra cuenta. Con la ruta vacía es una parte de Windows sin archivo propio.
        return if is_vital(path) || !is_same(id) { End::No } else { End::Admin };
    };
    let mut critical = BOOL::default();
    let vital = unsafe { IsProcessCritical(*h, &mut critical) }.is_err() || critical.as_bool();
    if vital || path_of(*h).is_none_or(|p| is_vital(&p)) {
        return End::No;
    }
    if open(id, PROCESS_TERMINATE).is_ok() { End::Yes } else { End::Admin }
}

/// El número sigue siendo del mismo proceso, aunque no se deje abrir.
fn is_same(id: Id) -> bool {
    read_once().is_ok_and(|r| r.all.iter().any(|p| p.id == id))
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
pub fn end_as_admin(id: Id, file: &str, window: isize) -> Result<(), String> {
    // Se conserva abierto hasta el final, para que el número no pueda pasar a otro. Si no se
    // deja, el nombre tiene que seguir siendo el mismo.
    let _held = open(id, PROCESS_ACCESS_RIGHTS(0));
    if !is_same(id) {
        return Err("ese proceso ya había terminado".into());
    }
    // Un nombre que cerrara las comillas podría añadir algo a la orden.
    let file = file.replace('"', "?");
    elevated("taskkill.exe", &format!("/PID {} /FI \"IMAGENAME eq {file}\" /F", id.pid), window).map(drop)
}

/// La ruta de una herramienta de Windows.
pub fn system_file(name: &str) -> String {
    win::windows_dir().join("System32").join(name).display().to_string()
}

/// Ejecuta una herramienta de Windows como administrador, si se concede en su confirmación, y
/// espera a que termine. Devuelve con qué código.
pub fn elevated(tool: &str, args: &str, window: isize) -> Result<u32, String> {
    let (tool, args) = (wide(&system_file(tool)), wide(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        hwnd: win::hwnd(window),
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
        let mut code = 0;
        if WaitForSingleObject(*tool, 60_000) != WAIT_OBJECT_0 {
            return Err("la herramienta de Windows no termina".into());
        }
        GetExitCodeProcess(*tool, &mut code).map_err(|e| e.message())?;
        Ok(code)
    }
}

/// Las prioridades que se ofrecen. La de tiempo real no: puede dejar el equipo sin responder.
pub const PRIORITIES: [(PROCESS_CREATION_FLAGS, (&str, &str)); 5] = [
    (HIGH_PRIORITY_CLASS, ("Alta", "High")),
    (ABOVE_NORMAL_PRIORITY_CLASS, ("Por encima de lo normal", "Above normal")),
    (NORMAL_PRIORITY_CLASS, ("Normal", "Normal")),
    (BELOW_NORMAL_PRIORITY_CLASS, ("Por debajo de lo normal", "Below normal")),
    (IDLE_PRIORITY_CLASS, ("Baja", "Low")),
];

/// Nada si no se deja preguntar.
pub fn priority(id: Id) -> Option<PROCESS_CREATION_FLAGS> {
    let h = open(id, PROCESS_ACCESS_RIGHTS(0)).ok()?;
    Some(PROCESS_CREATION_FLAGS(unsafe { GetPriorityClass(*h) })).filter(|p| p.0 != 0)
}

pub fn set_priority(id: Id, class: PROCESS_CREATION_FLAGS) -> Result<(), String> {
    let h = open(id, PROCESS_SET_INFORMATION)?;
    unsafe { SetPriorityClass(*h, class) }.map_err(|e| e.message())
}

/// En qué procesadores puede correr y cuáles hay, un bit por cada uno. Nada si no se deja
/// preguntar, o si el equipo tiene más de los que caben.
pub fn affinity(id: Id) -> Option<(usize, usize)> {
    let h = open(id, PROCESS_ACCESS_RIGHTS(0)).ok()?;
    let (mut own, mut all) = (0, 0);
    unsafe { GetProcessAffinityMask(*h, &mut own, &mut all) }.ok()?;
    (own != 0).then_some((own, all))
}

pub fn set_affinity(id: Id, mask: usize) -> Result<(), String> {
    let h = open(id, PROCESS_SET_INFORMATION)?;
    unsafe { SetProcessAffinityMask(*h, mask) }.map_err(|e| e.message())
}

/// Si está en modo de eficiencia. Nada si no se deja preguntar.
pub fn efficiency(id: Id) -> Option<bool> {
    is_thrifty(*open(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?)
}

/// Si lo está uno abierto.
pub fn is_thrifty(p: HANDLE) -> Option<bool> {
    let mut s =
        PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
    let size = size_of_val(&s) as u32;
    unsafe { GetProcessInformation(p, ProcessPowerThrottling, &mut s as *mut _ as _, size) }.ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::Names;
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
        assert_eq!(can_end(other, ""), End::No);
        assert!(set_priority(other, IDLE_PRIORITY_CLASS).is_err() && set_affinity(other, 1).is_err());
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
                assert_eq!(can_end(p.id, &Names::default().of(p).path), End::No, "{p:?}");
            }
        }
        // Un programa corriente que se hace pasar por uno de Windows.
        let copy = std::env::temp_dir().join(format!("tessera-{}", std::process::id())).join("svchost.exe");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::copy(win::windows_dir().join(r"System32\ping.exe"), &copy).unwrap();
        let mut fake = quiet(&copy.display().to_string());
        assert_eq!(can_end(id_of(&fake), ""), End::Yes);
        fake.kill().unwrap();
        let _ = fake.wait();
        let _ = std::fs::remove_dir_all(copy.parent().unwrap());
    }

    #[test]
    fn la_prioridad_y_los_procesadores_se_cambian() {
        let mut ping = quiet("ping.exe");
        let id = id_of(&ping);
        for (class, _) in PRIORITIES {
            set_priority(id, class).unwrap();
            assert_eq!(priority(id), Some(class));
        }
        let (own, all) = affinity(id).unwrap();
        assert_eq!(own, all);
        set_affinity(id, 1).unwrap();
        assert_eq!(affinity(id), Some((1, all)));
        assert!(set_affinity(id, 0).is_err());
        ping.kill().unwrap();
        let _ = ping.wait();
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
