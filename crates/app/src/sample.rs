//! Lectura de datos del sistema. Solo se consulta lo que algún widget muestra.

use crate::audio::Audio;
use crate::win::wide;
use std::collections::BTreeSet;
use std::time::Instant;
use tessera_core::center::Level;
use tessera_core::cpu::{Counts, Meter, Past};
use tessera_core::template::{Snapshot, Source, Time};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::PCWSTR;

pub fn now() -> Time {
    let t = unsafe { GetLocalTime() };
    Time {
        year: t.wYear,
        month: t.wMonth,
        day: t.wDay,
        weekday: t.wDayOfWeek,
        hour: t.wHour,
        minute: t.wMinute,
        second: t.wSecond,
    }
}

/// Milisegundos hasta el próximo segundo o minuto en punto.
pub fn until_next(every_second: bool) -> u32 {
    let t = unsafe { GetLocalTime() };
    let ms = t.wMilliseconds as u32;
    // El margen evita despertar un instante antes del cambio.
    20 + if every_second { 1000 - ms } else { 60_000 - (t.wSecond as u32 * 1000 + ms).min(59_999) }
}

pub fn battery_saver() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.SystemStatusFlag == 1
}

fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

/// Lo que llevan contado los contadores del procesador.
pub fn counts() -> Option<Counts> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // El tiempo de núcleo ya incluye el inactivo.
    Some(Counts { ms: unsafe { GetTickCount64() }, idle: ticks(idle), total: ticks(kernel) + ticks(user) })
}

/// Los bytes que han bajado y subido por la red del equipo desde que se encendió.
pub fn network() -> Option<(u64, u64)> {
    let (mut down, mut up) = (0, 0);
    unsafe {
        let mut table = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            // Bit 0: adaptador físico. Los filtros virtuales repiten el tráfico.
            if r.OperStatus == IfOperStatusUp && r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                down += r.InOctets;
                up += r.OutOctets;
            }
        }
        FreeMibTable(table as *const _);
    }
    Some((down, up))
}

/// Un volumen como lo leen la barra y los widgets: negativo si está silenciado.
pub fn shown(l: Level) -> f32 {
    if l.muted { -1.0 } else { l.at }
}

#[derive(Default)]
pub struct Sampler {
    pub cpu: Meter,
    net: Option<(Instant, u64, u64)>,
    pub audio: Audio,
}

impl Sampler {
    /// El de algo que se abre ahora: lo que cuesta abrirlo no se cuenta.
    pub fn opening(past: &Past<Counts>) -> Sampler {
        let cpu = counts().map_or_else(Meter::default, |now| Meter::opening(past, now));
        Sampler { cpu, ..Sampler::default() }
    }

    /// Tras una pausa las diferencias acumuladas no representan nada.
    pub fn forget(&mut self) {
        self.cpu.forget();
        self.net = None;
    }

    pub fn read(&mut self, wanted: &BTreeSet<Source>, s: &mut Snapshot) {
        let has = |f: fn(&Source) -> bool| wanted.iter().any(f);
        if has(|s| matches!(s, Source::Cpu)) {
            self.cpu(s);
        }
        if has(|s| matches!(s, Source::Ram | Source::RamUsed | Source::RamTotal)) {
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
                s.ram_total = m.ullTotalPhys;
                s.ram_used = m.ullTotalPhys - m.ullAvailPhys;
            }
        }
        if has(Source::is_network) {
            self.net(s);
        }
        if has(|s| matches!(s, Source::Battery)) {
            let mut p = SYSTEM_POWER_STATUS::default();
            let ok = unsafe { GetSystemPowerStatus(&mut p) }.is_ok();
            s.battery = (ok && p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent as f32);
        }
        if has(|s| matches!(s, Source::Uptime)) {
            s.uptime_s = unsafe { GetTickCount64() } / 1000;
        }
        if has(|s| matches!(s, Source::Volume)) {
            s.volume = self.audio.level().map(shown);
        }
        s.disks.clear();
        for d in wanted.iter() {
            if let Source::Disk(c) = d {
                let (mut free, mut total) = (0, 0);
                let root = wide(&format!("{c}:\\"));
                let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), None) }
                    .is_ok();
                if ok && total > 0 {
                    s.disks.push((*c, ((total - free.min(total)) as f64 * 100.0 / total as f64) as f32));
                }
            }
        }
    }

    fn cpu(&mut self, s: &mut Snapshot) {
        if let Some(v) = counts().and_then(|now| self.cpu.read(now)) {
            s.cpu = v;
        }
    }

    fn net(&mut self, s: &mut Snapshot) {
        let Some((down, up)) = network() else { return };
        let at = Instant::now();
        if let Some((t0, d0, u0)) = self.net.replace((at, down, up)) {
            let dt = at.duration_since(t0).as_secs_f64();
            if dt > 0.05 {
                s.net_down = (down.saturating_sub(d0) as f64 / dt) as u64;
                s.net_up = (up.saturating_sub(u0) as f64 / dt) as u64;
            }
        }
    }
}
