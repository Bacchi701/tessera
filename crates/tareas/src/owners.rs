//! Quién abrió cada proceso, y para qué procesador es.

use crate::services::Manager;
use std::collections::HashMap;
use std::io::Read;
use tessera_app::win;
use tessera_core::services::Account;
use tessera_core::tasks::{Id, Named, Owner, Process, Reading, bits, keeper, machine_of};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::core::{Owned, PWSTR};

/// Un alojador de servicios que Windows está preparando no contesta, ni sale en la lista de
/// servicios. Pasado este tiempo, uno que no contesta no lo hará nunca. En unidades de 100 ns.
const NEWBORN: u64 = 10 * 10_000_000;

/// A cada proceso se le pregunta una sola vez, salvo que esté naciendo.
#[derive(Default)]
pub struct Owners {
    known: HashMap<Id, Owner>,
    /// Cuándo se preguntó por última vez.
    asked: u64,
    /// Cómo se llama cada cuenta, por su identificador.
    accounts: HashMap<Vec<u8>, String>,
    /// Para qué procesador es cada archivo.
    files: HashMap<String, u16>,
    services: Option<Manager>,
}

impl Owners {
    pub fn of(&mut self, r: &Reading, names: &HashMap<Id, Named>) -> HashMap<Id, Owner> {
        let unsure = |p: &Process, o: &Owner| o.user.is_empty() && p.id.born + NEWBORN > self.asked;
        let new = r.all.iter().filter(|p| self.known.get(&p.id).is_none_or(|o| unsure(p, o)));
        let new: Vec<&Process> = new.collect();
        self.asked = now();
        // Qué cuenta usa el servicio que corre en cada proceso. Solo si alguno no se deja preguntar.
        let mut services = None;
        for p in new {
            let path = names.get(&p.id).map_or("", |n| n.path.as_str());
            let (sid, machine) = ask(p.id.pid);
            let user = match sid {
                Some(sid) => self.account(sid),
                None => {
                    let services = services.get_or_insert_with(|| self.of_services());
                    match services.get(&p.id.pid) {
                        Some(a) => self.of_service(a.clone()),
                        None if is_from_windows(path) => {
                            keeper(&p.file, p.session, &self.well_known(WinLocalSystemSid))
                        }
                        None => String::new(),
                    }
                }
            };
            let machine = match machine {
                Some(m) => m,
                None if path.is_empty() => 0,
                None => *self.files.entry(path.into()).or_insert_with(|| machine_in(path).unwrap_or_default()),
            };
            self.known.insert(p.id, Owner { user, bits: bits(machine) });
        }
        if self.known.len() > r.all.len() + 200 {
            let alive: std::collections::HashSet<Id> = r.all.iter().map(|p| p.id).collect();
            self.known.retain(|id, _| alive.contains(id));
        }
        self.known.clone()
    }

    fn account(&mut self, sid: Vec<u8>) -> String {
        self.accounts.entry(sid).or_insert_with_key(|sid| name_of(sid).unwrap_or_default()).clone()
    }

    fn well_known(&mut self, which: WELL_KNOWN_SID_TYPE) -> String {
        let (mut sid, mut n) = (vec![0u8; SECURITY_MAX_SID_SIZE as usize], SECURITY_MAX_SID_SIZE);
        match unsafe { CreateWellKnownSid(which, None, Some(PSID(sid.as_mut_ptr() as _)), &mut n) } {
            Ok(()) => {
                sid.truncate(n as usize);
                self.account(sid)
            }
            Err(_) => String::new(),
        }
    }

    fn of_services(&mut self) -> HashMap<u32, Account> {
        if self.services.is_none() {
            self.services = Manager::open().ok();
        }
        self.services.as_mut().and_then(|m| m.accounts().ok()).unwrap_or_default()
    }

    fn of_service(&mut self, a: Account) -> String {
        match a {
            Account::System => self.well_known(WinLocalSystemSid),
            Account::LocalService => self.well_known(WinLocalServiceSid),
            Account::NetworkService => self.well_known(WinNetworkServiceSid),
            Account::Other(name) => name,
        }
    }
}

/// La hora, contada como la de nacimiento de los procesos.
fn now() -> u64 {
    let t = unsafe { GetSystemTimeAsFileTime() };
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

fn is_from_windows(path: &str) -> bool {
    let dir = format!(r"{}\", win::windows_dir().display());
    path.is_empty() || path.get(..dir.len()).is_some_and(|p| p.eq_ignore_ascii_case(&dir))
}

/// La cuenta de un proceso y para qué procesador es, si se deja preguntar.
fn ask(pid: u32) -> (Option<Vec<u8>>, Option<u16>) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let p = Owned::new(p);
        let (mut machine, mut native) = Default::default();
        let known = IsWow64Process2(*p, &mut machine, Some(&mut native)).is_ok();
        let machine = match machine {
            _ if !known => None,
            // En un equipo ARM también es lo que se lee de uno de x64: lo dice su archivo.
            IMAGE_FILE_MACHINE_UNKNOWN if native == IMAGE_FILE_MACHINE_ARM64 => None,
            IMAGE_FILE_MACHINE_UNKNOWN => Some(native.0),
            m => Some(m.0),
        };
        (account_of(*p), machine)
    }
}

unsafe fn account_of(process: HANDLE) -> Option<Vec<u8>> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        // Un TOKEN_USER y, detrás, el identificador más largo que hay.
        let (mut data, mut n) = ([0u64; 12], 0u32);
        let to = data.as_mut_ptr() as *mut _;
        GetTokenInformation(*token, TokenUser, Some(to), size_of_val(&data) as u32, &mut n).ok()?;
        let sid = (*(data.as_ptr() as *const TOKEN_USER)).User.Sid;
        // SAFETY: Windows lo acaba de escribir en `data`, entero.
        Some(std::slice::from_raw_parts(sid.0 as *const u8, GetLengthSid(sid) as usize).to_vec())
    }
}

fn name_of(sid: &[u8]) -> Option<String> {
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut n, mut d, mut kind) = (name.len() as u32, domain.len() as u32, SID_NAME_USE::default());
    let (to, domain) = (PWSTR(name.as_mut_ptr()), PWSTR(domain.as_mut_ptr()));
    let sid = PSID(sid.as_ptr() as _);
    unsafe { LookupAccountSidW(None, sid, Some(to), &mut n, Some(domain), &mut d, &mut kind) }.ok()?;
    Some(String::from_utf16_lossy(&name[..(n as usize).min(name.len())]))
}

/// Lo que dice de sí mismo un ejecutable.
fn machine_in(path: &str) -> Option<u16> {
    let mut start = vec![];
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut start).ok()?;
    machine_of(&start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::{Names, read_once};
    use std::os::windows::io::AsRawHandle;
    use std::process::{Child, Command, Stdio};

    fn mine() -> String {
        std::env::var("USERNAME").unwrap()
    }

    #[test]
    fn dice_de_quien_es_cada_uno() {
        let (mut names, mut owners) = (Names::default(), Owners::default());
        let mut look = || {
            let r = read_once().unwrap();
            let names = r.all.iter().map(|p| (p.id, names.of(p))).collect();
            let all = owners.of(&r, &names);
            (r, all)
        };
        // Ningún alojador de servicios se queda sin cuenta. Uno que esté naciendo la tiene en la lectura siguiente.
        let without = |(r, all): &(Reading, HashMap<Id, Owner>)| {
            let host = |p: &&Process| p.file.eq_ignore_ascii_case("svchost.exe") && all[&p.id].user.is_empty();
            r.all.iter().find(host).cloned()
        };
        let mut seen = look();
        for _ in 0..20 {
            if without(&seen).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            seen = look();
        }
        assert_eq!(without(&seen), None);
        let (r, all) = seen;
        let of = |file: &str| {
            let p = r.all.iter().find(|p| p.file.eq_ignore_ascii_case(file)).unwrap();
            all[&p.id].clone()
        };
        let me = r.all.iter().find(|p| p.id.pid == std::process::id()).unwrap();
        assert_eq!(all[&me.id], Owner { user: mine(), bits: "x64" });
        // Los del sistema, lo digan ellos o no.
        let mut owners = Owners::default();
        let system = owners.well_known(WinLocalSystemSid);
        assert!(!system.is_empty());
        for file in ["System", "csrss.exe", "services.exe", "lsass.exe"] {
            assert_eq!(of(file).user, system, "{file}");
        }
        assert_eq!(of("services.exe").bits, "x64");
        let known = r.all.iter().filter(|p| p.id.pid != 0 && !all[&p.id].user.is_empty()).count();
        println!("{known} de {} con su cuenta", r.all.len() - 1);
        for p in r.all.iter().filter(|p| p.id.pid != 0 && all[&p.id].user.is_empty()) {
            println!("  sin cuenta: {}", p.file);
        }
    }

    /// Nadie puede preguntarle nada, o puede cualquiera. Lo primero es como están los alojadores de
    /// servicios mientras Windows los prepara.
    fn shut(p: &Child, shut: bool) {
        let nobody = ACL { AclRevision: ACL_REVISION.0 as u8, AclSize: size_of::<ACL>() as u16, ..Default::default() };
        let mut rules = SECURITY_DESCRIPTOR::default();
        let to = PSECURITY_DESCRIPTOR(&mut rules as *mut _ as _);
        unsafe {
            InitializeSecurityDescriptor(to, 1).unwrap();
            SetSecurityDescriptorDacl(to, true, shut.then_some(&nobody as *const _), false).unwrap();
            SetKernelObjectSecurity(HANDLE(p.as_raw_handle()), DACL_SECURITY_INFORMATION, to).unwrap();
        }
    }

    /// Con el permiso de depurar, que en algunas consolas viene encendido, se puede preguntar a
    /// cualquiera. Se quita solo en este hilo.
    fn without_privileges<T>(what: impl FnOnce() -> T) -> T {
        unsafe {
            ImpersonateSelf(SecurityImpersonation).unwrap();
            let mut token = HANDLE::default();
            OpenThreadToken(GetCurrentThread(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, false, &mut token).unwrap();
            AdjustTokenPrivileges(*Owned::new(token), true, None, 0, None, None).unwrap();
            let out = what();
            RevertToSelf().unwrap();
            out
        }
    }

    #[test]
    fn a_uno_que_acaba_de_nacer_se_le_vuelve_a_preguntar() {
        let mut child =
            Command::new("cmd").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let p = read_once().unwrap().all.into_iter().find(|p| p.id.pid == child.id()).unwrap();
        // El mismo, como si llevara abierto mucho tiempo.
        let old = Process { id: Id { born: 1, ..p.id }, ..p.clone() };
        let (new, old_id) = (p.id, old.id);
        let r = Reading { all: vec![p, old], ..Reading::default() };
        let mut owners = Owners::default();
        let mut of = || {
            let all = owners.of(&r, &HashMap::new());
            [new, old_id].map(|id| all[&id].user.clone())
        };
        let [before, after] = without_privileges(|| {
            [true, false].map(|closed| {
                shut(&child, closed);
                of()
            })
        });
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(before, ["", ""], "se dejan preguntar");
        assert_eq!(after, [mine(), String::new()]);
    }

    #[test]
    fn sin_permisos_se_sabe_por_su_servicio() {
        let mut owners = Owners::default();
        let services = owners.of_services();
        assert!(services.len() > 10, "{services:?}");
        let r = read_once().unwrap();
        for p in r.all.iter().filter(|p| services.contains_key(&p.id.pid)) {
            // Donde se pueden comprobar las dos cosas, dicen lo mismo.
            let (Some(sid), _) = ask(p.id.pid) else { continue };
            let (asked, told) = (owners.account(sid), owners.of_service(services[&p.id.pid].clone()));
            assert_eq!(asked.to_lowercase(), told.to_lowercase(), "{p:?}");
        }
    }

    #[test]
    fn un_ejecutable_dice_para_que_procesador_es() {
        let dir = win::windows_dir();
        let of = |f: &str| machine_in(&dir.join(f).display().to_string()).map(bits);
        assert_eq!(of(r"System32\cmd.exe"), Some("x64"));
        assert_eq!(of(r"SysWOW64\cmd.exe"), Some("x86"));
        assert_eq!(of("win.ini"), None);
    }
}
