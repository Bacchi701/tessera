//! Contadores de la página Rendimiento. Se abren al entrar en ella y se cierran al salir;
//! el que falte en un equipo quita su sección, sin error.

use crate::processes::Names;
use std::collections::BTreeSet;
use tessera_app::sample::Sampler;
use tessera_app::win::wide;
use tessera_core::tasks::{Card, Disk, cards, disks};
use tessera_core::template::{Snapshot, Source};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Registry::*;
use windows::core::{PCWSTR, w};

/// Los programas que más usan la tarjeta que se enseñan.
const MOST: usize = 5;

/// Una lectura de todo.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    /// Casi todo sale de comparar con la lectura de antes. Sin ella solo valen la memoria y los nombres.
    pub is_ready: bool,
    pub cpu: Option<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub down: u64,
    pub up: u64,
    pub disks: Vec<Disk>,
    pub cards: Vec<Graphics>,
}

/// Una tarjeta gráfica, con su nombre y quién la usa más.
#[derive(Clone, Debug)]
pub struct Graphics {
    pub name: String,
    pub card: Card,
    pub by: Vec<(String, f32)>,
}

struct Query {
    query: PDH_HQUERY,
    idle: Option<PDH_HCOUNTER>,
    read: Option<PDH_HCOUNTER>,
    written: Option<PDH_HCOUNTER>,
    engines: Option<PDH_HCOUNTER>,
    memory: Option<PDH_HCOUNTER>,
}

pub struct Meters {
    sampler: Sampler,
    wanted: BTreeSet<Source>,
    snap: Snapshot,
    query: Option<Query>,
    names: Vec<(u64, String)>,
}

impl Meters {
    pub fn new() -> Meters {
        let wanted = [Source::Cpu, Source::RamUsed, Source::RamTotal, Source::NetDown, Source::NetUp];
        Meters {
            sampler: Sampler::default(),
            wanted: wanted.into(),
            snap: Snapshot::default(),
            query: Query::open(),
            names: card_names(),
        }
    }

    pub fn read(&mut self, names: &mut Names, is_ready: bool) -> Moment {
        self.sampler.read(&self.wanted, &mut self.snap);
        let mut now = Moment {
            is_ready,
            cpu: self.sampler.cpu.shown(),
            ram_used: self.snap.ram_used,
            ram_total: self.snap.ram_total,
            down: self.snap.net_down,
            up: self.snap.net_up,
            ..Moment::default()
        };
        let Some(q) = &self.query else { return now };
        if unsafe { PdhCollectQueryData(q.query) } != 0 {
            return now;
        }
        now.disks = disks(&values(q.idle), &values(q.read), &values(q.written));
        for c in cards(&values(q.engines), &values(q.memory)) {
            let name = self.names.iter().find(|(l, _)| *l == c.luid).map(|(_, n)| n.clone());
            let mut by: Vec<(u32, f32)> = c.by.iter().map(|(p, v)| (*p, *v)).filter(|(_, v)| *v >= 0.05).collect();
            by.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let by = by.into_iter().filter_map(|(p, v)| Some((names.of_pid(p)?.name, v))).take(MOST);
            let by = by.collect();
            // Windows tiene también una de mentira, sin memoria ni nombre, para cuando no hay otra.
            if name.is_some() || c.memory > 0 || c.load > 0.0 {
                now.cards.push(Graphics { name: name.unwrap_or_default(), card: c, by });
            }
        }
        now
    }
}

impl Query {
    fn open() -> Option<Query> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(None, 0, &mut query) } != 0 {
            return None;
        }
        // En inglés en cualquier idioma de Windows.
        let add = |path: PCWSTR| {
            let mut c = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut c) } == 0).then_some(c)
        };
        let q = Query {
            query,
            idle: add(w!(r"\PhysicalDisk(*)\% Idle Time")),
            read: add(w!(r"\PhysicalDisk(*)\Disk Read Bytes/sec")),
            written: add(w!(r"\PhysicalDisk(*)\Disk Write Bytes/sec")),
            engines: add(w!(r"\GPU Engine(*)\Utilization Percentage")),
            memory: add(w!(r"\GPU Adapter Memory(*)\Dedicated Usage")),
        };
        unsafe { PdhCollectQueryData(query) };
        Some(q)
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Cada instancia de un contador y su valor.
fn values(c: Option<PDH_HCOUNTER>) -> Vec<(String, f64)> {
    let Some(c) = c else { return vec![] };
    let (mut size, mut n) = (0u32, 0u32);
    unsafe {
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, None) != PDH_MORE_DATA {
            return vec![];
        }
        // Los nombres van detrás de los valores, en el mismo sitio.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let to = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, Some(to)) != 0 {
            return vec![];
        }
        let items = std::slice::from_raw_parts(to, n as usize);
        // 0 y 1: el valor vale, o vale y es nuevo.
        let good = items.iter().filter(|i| i.FmtValue.CStatus <= 1);
        good.map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)).collect()
    }
}

/// Las tarjetas que Windows tiene apuntadas, sin cargar DXGI: su número y su nombre.
pub fn card_names() -> Vec<(u64, String)> {
    const KEY: &str = r"SOFTWARE\Microsoft\DirectX";
    let mut out = vec![];
    unsafe {
        let mut key = HKEY::default();
        let path = wide(KEY);
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for i in 0..32 {
            let mut name = [0u16; 128];
            let mut len = name.len() as u32;
            let to = windows::core::PWSTR(name.as_mut_ptr());
            if RegEnumKeyExW(key, i, Some(to), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            let sub = PCWSTR(name.as_ptr());
            let (mut luid, mut size) = (0u64, 8u32);
            let to = Some(&mut luid as *mut u64 as _);
            if RegGetValueW(key, sub, w!("AdapterLuid"), RRF_RT_REG_QWORD, None, to, Some(&mut size)) != ERROR_SUCCESS {
                continue;
            }
            let mut text = [0u16; 256];
            let mut size = size_of_val(&text) as u32;
            let to = Some(text.as_mut_ptr() as _);
            if RegGetValueW(key, sub, w!("Description"), RRF_RT_REG_SZ, None, to, Some(&mut size)) == ERROR_SUCCESS {
                let n = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                out.push((luid, String::from_utf16_lossy(&text[..n])));
            }
        }
        let _ = RegCloseKey(key);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_lo_que_haya() {
        // La CI no tiene tarjeta gráfica: basta con que nada falle y haya memoria.
        let mut m = Meters::new();
        m.read(&mut Names::default(), false);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let now = m.read(&mut Names::default(), true);
        println!("{now:?} {:?}", m.names);
        assert!(now.ram_total > now.ram_used && now.ram_used > 0);
        assert!(now.disks.iter().all(|d| (0.0..=100.0).contains(&d.active)));
    }
}
