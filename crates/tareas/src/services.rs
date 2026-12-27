//! Los servicios de Windows: cuáles hay, cómo están, y arrancarlos o pararlos.

use crate::act;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tessera_app::win::wide;
use tessera_core::services::{Account, Order, Service, State, account, group_of, is_plain};
use windows::Win32::Foundation::*;
use windows::Win32::System::Services::*;
use windows::core::{Owned, PCWSTR, PWSTR};

/// Lo que se le espera a un servicio.
const PATIENCE: Duration = Duration::from_secs(30);

/// Lo que no cambia de un servicio.
#[derive(Default)]
struct Config {
    group: String,
    /// Los de cada usuario corren con la cuenta de quien entró, que Windows no dice aquí.
    account: Option<Account>,
}

/// La lista de Windows. Lo que no cambia de cada servicio se pregunta una vez.
pub struct Manager {
    list: Owned<SC_HANDLE>,
    known: HashMap<String, Config>,
    room: Vec<u64>,
}

fn open(access: u32) -> Result<Owned<SC_HANDLE>, String> {
    unsafe { OpenSCManagerW(None, None, access).map(|h| Owned::new(h)) }.map_err(|e| e.message())
}

fn service(list: &Owned<SC_HANDLE>, id: &str, access: u32) -> windows::core::Result<Owned<SC_HANDLE>> {
    let id = wide(id);
    unsafe { OpenServiceW(**list, PCWSTR(id.as_ptr()), access).map(|h| Owned::new(h)) }
}

fn text(p: PWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() }
}

impl Manager {
    pub fn open() -> Result<Manager, String> {
        let list = open(SC_MANAGER_ENUMERATE_SERVICE)?;
        Ok(Manager { list, known: HashMap::new(), room: vec![0; 32 * 1024] })
    }

    /// Todos, con el proceso en el que corren.
    pub fn all(&mut self) -> Result<Vec<Service>, String> {
        let (mut out, mut next) = (vec![], 0u32);
        loop {
            let (mut need, mut n) = (0u32, 0u32);
            let size = self.room.len() * 8;
            let more = unsafe {
                // SAFETY: es el mismo búfer, alineado para lo que escribe Windows en él.
                let room = std::slice::from_raw_parts_mut(self.room.as_mut_ptr() as *mut u8, size);
                let (which, kind) = (SERVICE_STATE_ALL, SERVICE_WIN32);
                let to = Some(room);
                let r = EnumServicesStatusExW(
                    *self.list,
                    SC_ENUM_PROCESS_INFO,
                    kind,
                    which,
                    to,
                    &mut need,
                    &mut n,
                    Some(&mut next),
                    None,
                );
                match r {
                    Ok(()) => false,
                    Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() && n > 0 => true,
                    Err(e) => return Err(e.message()),
                }
            };
            // SAFETY: Windows ha escrito `n` seguidos, y sus textos en el mismo búfer.
            let all = unsafe {
                std::slice::from_raw_parts(self.room.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, n as usize)
            };
            for s in all {
                let (id, now) = (text(s.lpServiceName), s.ServiceStatusProcess);
                out.push(Service {
                    name: text(s.lpDisplayName),
                    pid: now.dwProcessId,
                    state: State::of(now.dwCurrentState.0),
                    group: String::new(),
                    stops: now.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0,
                    id,
                });
            }
            if !more {
                break;
            }
        }
        for s in &mut out {
            s.group = self.config(&s.id).group.clone();
        }
        Ok(out)
    }

    /// Con qué cuenta corre el servicio de cada proceso.
    pub fn accounts(&mut self) -> Result<HashMap<u32, Account>, String> {
        let all = self.all()?.into_iter().filter(|s| s.pid != 0);
        Ok(all.filter_map(|s| Some((s.pid, self.config(&s.id).account.clone()?))).collect())
    }

    fn config(&mut self, id: &str) -> &Config {
        let list = &self.list;
        self.known.entry(id.into()).or_insert_with(|| read_config(list, id).unwrap_or_default())
    }
}

fn read_config(list: &Owned<SC_HANDLE>, id: &str) -> Option<Config> {
    /// `SERVICE_USERSERVICE_INSTANCE`: el de uno de los usuarios que han entrado.
    const OF_USER: ENUM_SERVICE_TYPE = ENUM_SERVICE_TYPE(0x80);
    let s = service(list, id, SERVICE_QUERY_CONFIG).ok()?;
    // 8 KB es lo más que ocupa.
    let (mut data, mut need) = (vec![0u64; 1024], 0u32);
    let to = data.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
    unsafe {
        QueryServiceConfigW(*s, Some(to), 8192, &mut need).ok()?;
        let of_user = (*to).dwServiceType.contains(OF_USER);
        Some(Config {
            group: group_of(&text((*to).lpBinaryPathName)),
            account: (!of_user).then(|| account(&text((*to).lpServiceStartName))),
        })
    }
}

/// Si hay algún servicio en un proceso.
pub fn is_host(pid: u32) -> bool {
    Manager::open().and_then(|mut m| m.all()).is_ok_and(|all| all.iter().any(|s| s.pid == pid))
}

/// Por qué no se hizo.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// Otros que están en marcha lo necesitan.
    Needed(Vec<String>),
    /// Arrancó y se paró él solo: no tenía nada que hacer.
    Idle,
    /// No ha llegado a hacerlo.
    Late,
    Other(String),
}

impl From<windows::core::Error> for Trouble {
    fn from(e: windows::core::Error) -> Self {
        Trouble::Other(e.message())
    }
}

/// Lo arranca, lo para o las dos cosas, y espera a que esté hecho. Primero con los permisos que
/// se tengan; si no bastan, lo hace una herramienta de Windows, que pide confirmación.
pub fn order(id: &str, what: Order, window: isize) -> Result<(), Trouble> {
    let list = open(SC_MANAGER_CONNECT).map_err(Trouble::Other)?;
    if what != Order::Start {
        let on = needing(&list, id);
        if !on.is_empty() {
            return Err(Trouble::Needed(on));
        }
    }
    match direct(&list, id, what) {
        Err(e) if e.code() == E_ACCESSDENIED && is_plain(id) => {
            let (tool, args) = match what {
                Order::Start => ("sc.exe", format!("start \"{id}\"")),
                Order::Stop => ("sc.exe", format!("stop \"{id}\"")),
                // Las dos cosas con una sola confirmación. `net` espera a que pare del todo.
                Order::Restart => {
                    let net = act::system_file("net.exe");
                    ("cmd.exe", format!("/d /c \"\"{net}\" stop \"{id}\" <nul && \"{net}\" start \"{id}\"\""))
                }
            };
            let code = act::elevated(tool, &args, window).map_err(Trouble::Other)?;
            if code != 0 && what != Order::Restart {
                return Err(Trouble::Other(WIN32_ERROR(code).to_hresult().message()));
            }
        }
        r => r?,
    }
    let want = if what == Order::Stop { State::Stopped } else { State::Running };
    settle(&*service(&list, id, SERVICE_QUERY_STATUS)?, want, PATIENCE)
}

fn direct(list: &Owned<SC_HANDLE>, id: &str, what: Order) -> windows::core::Result<()> {
    // Los permisos de las dos mitades a la vez: que no se quede parado por faltar el segundo.
    let access = match what {
        Order::Start => SERVICE_START,
        Order::Stop => SERVICE_STOP,
        Order::Restart => SERVICE_START | SERVICE_STOP,
    };
    let s = service(list, id, access | SERVICE_QUERY_STATUS)?;
    unsafe {
        if what != Order::Start {
            ControlService(*s, SERVICE_CONTROL_STOP, &mut SERVICE_STATUS::default())?;
        }
        if what == Order::Restart {
            let _ = settle(&s, State::Stopped, PATIENCE);
        }
        if what != Order::Stop {
            StartServiceW(*s, None)?;
        }
    }
    Ok(())
}

/// Los que están en marcha y dependen de él.
fn needing(list: &Owned<SC_HANDLE>, id: &str) -> Vec<String> {
    let Ok(s) = service(list, id, SERVICE_ENUMERATE_DEPENDENTS) else { return vec![] };
    let (mut data, mut need, mut n) = (vec![0u64; 8 * 1024], 0u32, 0u32);
    let to = data.as_mut_ptr() as *mut ENUM_SERVICE_STATUSW;
    unsafe {
        // Con el búfer corto da los que caben, que para contarlo sobra.
        let _ = EnumDependentServicesW(*s, SERVICE_ACTIVE, Some(to), (data.len() * 8) as u32, &mut need, &mut n);
        std::slice::from_raw_parts(to, n as usize).iter().map(|s| text(s.lpDisplayName)).collect()
    }
}

/// Espera a que acabe de cambiar.
fn settle(s: &SC_HANDLE, want: State, patience: Duration) -> Result<(), Trouble> {
    let start = Instant::now();
    loop {
        let (mut now, mut need) = (SERVICE_STATUS_PROCESS::default(), 0u32);
        unsafe {
            // SAFETY: es una estructura de números, escrita por Windows.
            let to = std::slice::from_raw_parts_mut(&raw mut now as *mut u8, size_of_val(&now));
            QueryServiceStatusEx(*s, SC_STATUS_PROCESS_INFO, Some(to), &mut need)?;
        }
        let state = State::of(now.dwCurrentState.0);
        if state == want {
            return Ok(());
        }
        // Entre la orden y el cambio puede pasar un momento.
        if !state.is_changing() && start.elapsed() > Duration::from_secs(1) {
            return Err(match now.dwWin32ExitCode {
                0 if want == State::Running && state == State::Stopped => Trouble::Idle,
                0 => Trouble::Late,
                code => Trouble::Other(WIN32_ERROR(code).to_hresult().message()),
            });
        }
        if start.elapsed() > patience {
            return Err(Trouble::Late);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_con_su_proceso_y_su_grupo() {
        let mut m = Manager::open().unwrap();
        let all = m.all().unwrap();
        assert!(all.len() > 50, "{}", all.len());
        let events = all.iter().find(|s| s.id.eq_ignore_ascii_case("EventLog")).unwrap();
        assert!(events.state == State::Running && events.pid != 0 && events.name.len() > 5, "{events:?}");
        assert!(events.group.starts_with("LocalServiceNetworkRestricted"), "{events:?}");
        // Con un búfer pequeño salen los mismos.
        let mut small = Manager { room: vec![0; 512], ..Manager::open().unwrap() };
        let ids = |v: &[Service]| v.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&small.all().unwrap()), ids(&all));
        // La segunda vez no vuelve a preguntar lo que no cambia.
        let start = Instant::now();
        m.all().unwrap();
        println!("releerlos: {:?}", start.elapsed());
        assert!(is_host(events.pid) && !is_host(std::process::id()));
    }

    #[test]
    fn no_para_lo_que_otros_necesitan() {
        // El de las llamadas entre programas: sin él no funciona casi nada.
        let e = order("RpcSs", Order::Stop, 0).unwrap_err();
        assert!(matches!(&e, Trouble::Needed(v) if v.len() > 3), "{e:?}");
        let e = order("NoExisteTessera", Order::Start, 0).unwrap_err();
        assert!(matches!(&e, Trouble::Other(t) if !t.is_empty()), "{e:?}");
    }
}
