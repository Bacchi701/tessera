//! El brillo de la pantalla, que se le pide a ella por su cable, y qué se ve en cada una.

use super::Part;
use crate::win;
use std::time::Duration;
use tessera_core::center::{Ask, Screens, Tell};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, Result, s, w};

/// Una pantalla contesta despacio, y a veces a la primera no contesta.
const TRIES: usize = 3;
const PAUSE: Duration = Duration::from_millis(50);

type Count = unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL;
type Find = unsafe extern "system" fn(HMONITOR, u32, *mut PHYSICAL_MONITOR) -> BOOL;
type Read = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> i32;
type Write = unsafe extern "system" fn(HANDLE, u32) -> i32;

/// Lo que hace falta para hablar con una pantalla. Al cerrarse el proceso, Windows la suelta.
struct Panel {
    handle: HANDLE,
    read: Read,
    write: Write,
}

pub struct Screen {
    panel: Option<Panel>,
    /// Lo mínimo y lo máximo que admite, y cómo está de 0 a 100. Se le pregunta una vez.
    level: Option<(u32, u32, f32)>,
}

impl Screen {
    /// `screen`, el nombre de la pantalla de la que se quiere el brillo.
    pub fn open(screen: Option<String>) -> Self {
        let panel = screen.and_then(|name| Panel::open(&name));
        let level = panel.as_ref().and_then(Panel::level);
        Self { panel, level }
    }

    fn light(&mut self, to: f32) -> Result<()> {
        let (Some(p), Some((low, high, at))) = (&self.panel, &mut self.level) else {
            return Err(ERROR_NOT_SUPPORTED.into());
        };
        let to = to.clamp(0.0, 100.0);
        let value = *low + ((*high - *low) as f32 * to / 100.0).round() as u32;
        insist(|| unsafe { (p.write)(p.handle, value) } != 0).ok_or(ERROR_GEN_FAILURE)?;
        *at = to;
        Ok(())
    }
}

fn insist(mut f: impl FnMut() -> bool) -> Option<()> {
    (0..TRIES)
        .any(|i| {
            if i > 0 {
                std::thread::sleep(PAUSE);
            }
            f()
        })
        .then_some(())
}

impl Panel {
    fn open(name: &str) -> Option<Self> {
        let monitor = monitor(name)?;
        // Lo que habla con las pantallas solo se carga aquí.
        let dll = w!("dxva2.dll");
        unsafe {
            let count: Count = win::optional(dll, s!("GetNumberOfPhysicalMonitorsFromHMONITOR"))?;
            let find: Find = win::optional(dll, s!("GetPhysicalMonitorsFromHMONITOR"))?;
            let read: Read = win::optional(dll, s!("GetMonitorBrightness"))?;
            let write: Write = win::optional(dll, s!("SetMonitorBrightness"))?;
            let mut n = 0;
            count(monitor, &mut n).ok().ok()?;
            let mut all = vec![PHYSICAL_MONITOR::default(); n as usize];
            find(monitor, n, all.as_mut_ptr()).ok().ok()?;
            all.first().map(|p| Panel { handle: p.hPhysicalMonitor, read, write })
        }
    }

    fn level(&self) -> Option<(u32, u32, f32)> {
        let (mut low, mut at, mut high) = (0, 0, 0);
        insist(|| unsafe { (self.read)(self.handle, &mut low, &mut at, &mut high) } != 0)?;
        (high > low).then(|| (low, high, at.saturating_sub(low) as f32 * 100.0 / (high - low) as f32))
    }
}

fn monitor(name: &str) -> Option<HMONITOR> {
    struct Search<'a>(&'a str, Option<HMONITOR>);
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        let search = unsafe { &mut *(to.0 as *mut Search) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let read = unsafe { GetMonitorInfoW(m, &mut info as *mut _ as _) }.as_bool();
        let own = info.szDevice.split(|c| *c == 0).next().unwrap_or_default();
        if read && String::from_utf16_lossy(own) == search.0 {
            search.1 = Some(m);
        }
        search.1.is_none().into()
    }
    let mut search = Search(name, None);
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut search as *mut _ as isize)) };
    search.1
}

fn project(s: Screens) -> Result<()> {
    let how = match s {
        Screens::First => SDC_TOPOLOGY_INTERNAL,
        Screens::Same => SDC_TOPOLOGY_CLONE,
        Screens::Extend => SDC_TOPOLOGY_EXTEND,
        Screens::Second => SDC_TOPOLOGY_EXTERNAL,
    };
    WIN32_ERROR(unsafe { SetDisplayConfig(None, None, SDC_APPLY | how) } as u32).ok()
}

impl Part for Screen {
    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        say(Tell::Light(self.level.map(|l| l.2)));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        match a {
            Ask::Light(to) => self.light(*to),
            Ask::Project(s) => project(*s),
            _ => Ok(()),
        }
    }
}
