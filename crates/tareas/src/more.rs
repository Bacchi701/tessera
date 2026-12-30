//! Lo que solo se mira de los procesos mientras se ve su columna: lo que les pasa por la red, lo que usan de la tarjeta
//! gráfica, si van en modo de eficiencia, con qué orden se abrieron y quién hace cada programa.

use crate::act::is_thrifty;
use crate::engines::Cards;
use crate::processes::born;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tessera_app::{log, programs, sample};
use tessera_core::columns::Columns;
use tessera_core::table::Sort;
use tessera_core::tasks::{Id, More, Named, Reading, whole_net};
use windows::Wdk::System::Threading::*;
use windows::Win32::Foundation::{HANDLE, UNICODE_STRING};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::Owned;

/// Lo que se guarda de una orden, en letras. Las hay de miles, y en su columna no caben ni cincuenta.
const LONG: usize = 200;
/// Los que ya no están se quitan cuando sobran unos cuantos.
const SPARE: usize = 200;

#[derive(Default)]
pub struct Extras {
    /// Las tarjetas, si hacen falta. Dentro, nada si Windows no deja leerlas.
    cards: Option<Option<Cards>>,
    /// Lo que pasa por la red de todo el equipo.
    net: Option<u64>,
    lines: Arc<HashMap<Id, String>>,
    makers: Arc<HashMap<String, String>>,
}

impl Extras {
    /// Mira lo que llevan unas columnas, y suelta lo de las que no están. `before` es la lectura con la que se compara.
    pub fn read(&mut self, own: &Columns, now: &mut Reading, before: Option<&Reading>, at: u64) -> More {
        let [net, state, line] = [Sort::Network, Sort::State, Sort::Line].map(|s| own.has(s));
        let (mut thrifty, mut new) = (HashSet::new(), vec![]);
        for p in &mut now.all {
            // Con qué orden se abrió no cambia.
            let line = line && !self.lines.contains_key(&p.id);
            if !(net || state || line) {
                continue;
            }
            // Los de otra cuenta no se dejan.
            let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.id.pid) };
            let Ok(h) = open.map(|h| unsafe { Owned::new(h) }) else { continue };
            if net {
                p.net = net_of(*h);
            }
            if state && is_thrifty(*h) == Some(true) {
                thrifty.insert(p.id);
            }
            // Mientras tanto, su número puede haber pasado a otro.
            if line && born(*h) == Some(p.id.born) {
                new.push((p.id, line_of(*h).unwrap_or_default()));
            }
        }
        if !line {
            self.lines = Arc::default();
        } else if !new.is_empty() {
            let lines = Arc::make_mut(&mut self.lines);
            lines.extend(new);
            if lines.len() > now.all.len() + SPARE {
                let alive: HashSet<Id> = now.all.iter().map(|p| p.id).collect();
                lines.retain(|id, _| alive.contains(id));
            }
        }
        if !own.has(Sort::Maker) {
            self.makers = Arc::default();
        }
        self.net = if net {
            now.net = sample::network().map(|(down, up)| down + up);
            before.and_then(|b| whole_net(b, now)).or(self.net)
        } else {
            None
        };
        let engines = if own.has(Sort::Gpu) || own.has(Sort::Engine) {
            let why =
                |e| log::line(&format!("administrador de tareas: Windows no da lo de la tarjeta gráfica ({e:#x})"));
            self.cards.get_or_insert_with(|| Cards::open().map_err(why).ok()).as_mut().and_then(|c| c.read(at))
        } else {
            self.cards = None;
            None
        };
        More { net: self.net, engines, thrifty, lines: self.lines.clone(), makers: self.makers.clone() }
    }

    /// Los programas de los que falta saber quién los hace.
    pub fn unknown(&self, own: &Columns, found: &HashMap<Id, Named>) -> HashSet<String> {
        let paths = found.values().map(|n| &n.path).filter(|_| own.has(Sort::Maker));
        paths.filter(|p| !p.is_empty() && !self.makers.contains_key(*p)).cloned().collect()
    }

    /// Lo averigua. Hay que abrir sus archivos: mejor después de enseñar la lista.
    pub fn find_makers(&mut self, unknown: HashSet<String>) {
        if !unknown.is_empty() {
            let maker = |p: String| {
                let maker = programs::maker(&p).unwrap_or_default();
                (p, maker)
            };
            Arc::make_mut(&mut self.makers).extend(unknown.into_iter().map(maker));
        }
    }
}

/// Los bytes que ha recibido y enviado desde que nació, también los que se manda dentro del equipo.
fn net_of(p: HANDLE) -> Option<u64> {
    /// `ProcessNetworkIoCounters`, sin documentar.
    const NET: PROCESSINFOCLASS = PROCESSINFOCLASS(114);
    let (mut both, mut need) = ([0u64; 2], 0);
    let size = size_of_val(&both) as u32;
    unsafe { NtQueryInformationProcess(p, NET, (&raw mut both).cast(), size, &mut need) }.is_ok().then_some(())?;
    both[0].checked_add(both[1])
}

/// Con qué orden se abrió, por el principio.
fn line_of(p: HANDLE) -> Option<String> {
    let (class, mut need) = (ProcessCommandLineInformation, 0);
    let _ = unsafe { NtQueryInformationProcess(p, class, std::ptr::null_mut(), 0, &mut need) };
    let mut buf = vec![0u64; (need as usize).div_ceil(8)];
    let size = size_of_val(&buf[..]);
    if size < size_of::<UNICODE_STRING>() {
        return None;
    }
    let to = buf.as_mut_ptr().cast();
    unsafe { NtQueryInformationProcess(p, class, to, size as u32, &mut need) }.is_ok().then_some(())?;
    // SAFETY: cabe, y Windows lo acaba de escribir. Detrás va el texto.
    let text = unsafe { std::ptr::read(buf.as_ptr().cast::<UNICODE_STRING>()) };
    let from = (text.Buffer.0 as usize).checked_sub(buf.as_ptr() as usize)? / 2;
    let all = unsafe { buf.align_to::<u16>() }.1;
    let text = all.get(from..from + text.Length as usize / 2)?;
    let text = String::from_utf16_lossy(&text[..text.len().min(LONG)]);
    Some(text.replace(|c: char| c.is_control(), " ").trim().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::act::set_efficiency;
    use crate::processes::{Names, read_once};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    fn columns(names: &[&str]) -> Columns {
        Columns::named(names.iter().copied())
    }

    fn read(e: &mut Extras, own: &[&str], before: Option<&Reading>) -> (Reading, More) {
        let mut now = read_once().unwrap();
        let at = now.at_ms;
        let more = e.read(&columns(own), &mut now, before, at);
        (now, more)
    }

    /// Se cierra al soltarlo.
    struct Ping(Child);

    impl Ping {
        fn new(args: &[&str]) -> Ping {
            let mut c = Command::new("ping.exe");
            Ping(c.args(args).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap())
        }

        fn id(&self, r: &Reading) -> Id {
            r.all.iter().find(|p| p.id.pid == self.0.id()).unwrap().id
        }
    }

    impl Drop for Ping {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn solo_se_mira_lo_que_se_ve() {
        let mut e = Extras::default();
        let (now, more) = read(&mut e, &["cpu", "memory", "disk", "pid", "file"], None);
        assert!(now.net.is_none() && now.all.iter().all(|p| p.net.is_none()));
        assert!(more == More::default() && e.cards.is_none());
        let mut names = Names::default();
        let found: HashMap<Id, Named> = now.all.iter().map(|p| (p.id, names.of(p))).collect();
        assert!(e.unknown(&columns(&["cpu"]), &found).is_empty());
        // Lo que se pide.
        let own = ["maker", "line", "network", "gpu"];
        let (now, more) = read(&mut e, &own, None);
        assert!(now.net.is_some() && !more.lines.is_empty() && e.cards.is_some());
        let unknown = e.unknown(&columns(&own), &found);
        assert!(unknown.len() > 10, "{unknown:?}");
        e.find_makers(unknown);
        assert!(e.unknown(&columns(&own), &found).is_empty());
        let (_, more) = read(&mut e, &own, Some(&now));
        assert!(more.makers.values().any(|m| m == "Microsoft Corporation"), "{:?}", more.makers);
        // Y al dejar de verlo se suelta.
        let (_, more) = read(&mut e, &["cpu"], Some(&now));
        assert!(more == More::default() && e.cards.is_none());
    }

    /// Diez megas por dentro del equipo, que cuentan al salir y al llegar.
    #[test]
    fn la_red_de_un_proceso() {
        const MANY: usize = 10 << 20;
        let me = |r: &Reading| r.all.iter().find(|p| p.id.pid == std::process::id()).unwrap().net.unwrap();
        let mut e = Extras::default();
        let (before, more) = read(&mut e, &["network"], None);
        assert_eq!(more.net, None);
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut to = TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let mut from = server.accept().unwrap().0;
        let sent = std::thread::spawn(move || to.write_all(&vec![7; MANY]).unwrap());
        from.read_exact(&mut vec![0; MANY]).unwrap();
        sent.join().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let (now, more) = read(&mut e, &["network"], Some(&before));
        let new = me(&now) - me(&before);
        println!("{new} de {}, y por la de todo el equipo {:?}", 2 * MANY, more.net);
        assert!((2 * MANY as u64..3 * MANY as u64).contains(&new), "{new}");
        assert!(more.net.is_some());
        // Sin con qué comparar, lo último que se supo.
        assert_eq!(read(&mut e, &["network"], None).1.net, more.net);
    }

    #[test]
    fn con_que_orden_se_abrio() {
        let long = "9".repeat(900);
        let all = [vec!["-n", "60", "127.0.0.1"], vec!["-n", "60", "-l", "3", "127.0.0.1"]].map(|a| Ping::new(&a));
        // Uno que no se entiende dura muy poco: se para nada más nacer.
        let mut c = Command::new("ping.exe");
        let stopped =
            c.args(["-n", &long]).stdout(Stdio::null()).creation_flags(0x0800_0004).spawn().map(Ping).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let mut e = Extras::default();
        let (now, more) = read(&mut e, &["line"], None);
        let line = |p: &Ping| more.lines[&p.id(&now)].as_str();
        assert!(line(&all[0]).ends_with("-n 60 127.0.0.1"), "{}", line(&all[0]));
        assert!(line(&all[1]).ends_with("-n 60 -l 3 127.0.0.1"), "{}", line(&all[1]));
        // De las muy largas, el principio.
        assert!(line(&stopped).contains("-n 999") && line(&stopped).chars().count() == LONG, "{}", line(&stopped));
        // Si no hay ninguno nuevo, no se vuelve a preguntar nada.
        let mut lines = || read(&mut e, &["line"], None).1.lines;
        assert!((0..20).any(|_| Arc::ptr_eq(&lines(), &lines())));
    }

    #[test]
    fn quien_va_en_modo_de_eficiencia() {
        let ping = Ping::new(&["-n", "60", "127.0.0.1"]);
        let own = ping.id(&read_once().unwrap());
        let mut e = Extras::default();
        for on in [false, true, false] {
            set_efficiency(own, on).unwrap();
            assert_eq!(read(&mut e, &["state"], None).1.thrifty.contains(&own), on);
        }
    }

    #[test]
    fn quien_hace_un_programa() {
        let system = tessera_app::win::windows_dir().join("explorer.exe").display().to_string();
        assert_eq!(programs::maker(&system).as_deref(), Some("Microsoft Corporation"));
        assert_eq!(programs::maker(r"C:\no\existe.exe"), None);
    }
}
