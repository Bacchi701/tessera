//! Lo que se lee en un momento: el modo de energía, la luz nocturna y la red.

use super::{Part, Post};
use crate::win;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, UNIX_EPOCH};
use tessera_core::center::{Ask, Energy, Link, Net, Tell};
use tessera_core::night::Night;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;
use windows::core::{GUID, PCSTR, PCWSTR, Result, s, w};

pub struct State {
    net: Option<Net>,
    /// La red ha cambiado desde que se miró.
    moved: Arc<AtomicBool>,
}

impl State {
    pub fn open(post: Post) -> Self {
        let moved = Arc::new(AtomicBool::new(true));
        let mine = moved.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            mine.store(true, Relaxed);
            post.stir();
            Ok(())
        }));
        Self { net: None, moved }
    }
}

impl Part for State {
    /// Ni de la energía ni de la luz nocturna avisa Windows, y leerlas no cuesta nada.
    const EVERY: Option<Duration> = Some(Duration::from_secs(2));

    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        say(Tell::Energy(energy()));
        say(Tell::Night(night().map(|n| n.on)));
        if self.moved.swap(false, Relaxed) {
            self.net = Some(net().unwrap_or_default());
        }
        self.net.iter().for_each(|n| say(Tell::Net(n.clone())));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        match a {
            Ask::Energy(e) => set_energy(*e),
            Ask::Night(on) => set_night(*on),
            _ => Ok(()),
        }
    }
}

// ------------------------------------------------------------ energía

/// El único plan con el que Windows hace caso al modo de energía.
const BALANCED_PLAN: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const SAVER: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

/// Una función de Windows que puede faltar.
unsafe fn power<T: Copy>(name: PCSTR) -> Result<T> {
    unsafe { win::optional(w!("powrprof.dll"), name) }.ok_or(ERROR_PROC_NOT_FOUND.into())
}

/// Enchufado, o sin batería. Cada caso tiene su modo.
fn plugged() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.ACLineStatus != 0
}

fn balanced_plan() -> bool {
    type Active = unsafe extern "system" fn(HKEY, *mut *mut GUID) -> WIN32_ERROR;
    unsafe {
        let Ok(active) = power::<Active>(s!("PowerGetActiveScheme")) else { return false };
        let mut plan = std::ptr::null_mut();
        if active(HKEY::default(), &mut plan).is_err() || plan.is_null() {
            return false;
        }
        let is = *plan == BALANCED_PLAN;
        let _ = LocalFree(Some(HLOCAL(plan as _)));
        is
    }
}

fn energy() -> Option<Energy> {
    type Get = unsafe extern "system" fn(*mut GUID) -> WIN32_ERROR;
    let name =
        if plugged() { s!("PowerGetUserConfiguredACPowerMode") } else { s!("PowerGetUserConfiguredDCPowerMode") };
    let mut mode = GUID::zeroed();
    let read = unsafe { power::<Get>(name).map(|get| get(&mut mode)) };
    let known = |g| match g {
        SAVER => Energy::Saver,
        BEST => Energy::Best,
        _ => Energy::Balanced,
    };
    (read == Ok(ERROR_SUCCESS) && balanced_plan()).then(|| known(mode))
}

fn set_energy(e: Energy) -> Result<()> {
    type Set = unsafe extern "system" fn(*const GUID) -> WIN32_ERROR;
    let mode = match e {
        Energy::Saver => SAVER,
        Energy::Balanced => GUID::zeroed(),
        Energy::Best => BEST,
    };
    let name =
        if plugged() { s!("PowerSetUserConfiguredACPowerMode") } else { s!("PowerSetUserConfiguredDCPowerMode") };
    unsafe { power::<Set>(name)?(&mode) }.ok()
}

// -------------------------------------------------------- luz nocturna

const NIGHT: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

/// Ninguno si no la hay, o si Windows la guarda de una forma que aquí no se conoce.
fn night() -> Option<Night> {
    let (mut data, mut n) = ([0u8; 512], 512);
    let to = Some(data.as_mut_ptr().cast());
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT, w!("Data"), RRF_RT_REG_BINARY, None, to, Some(&mut n)) };
    (r == ERROR_SUCCESS).then(|| Night::read(&data[..n as usize])).flatten()
}

fn set_night(on: bool) -> Result<()> {
    let is = night().ok_or(ERROR_NOT_SUPPORTED)?;
    if is.on == on {
        return Ok(());
    }
    let data = is.turn(on, UNIX_EPOCH.elapsed().unwrap_or_default().as_secs()).write();
    let (from, n) = (Some(data.as_ptr().cast()), data.len() as u32);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, NIGHT, w!("Data"), REG_BINARY.0, from, n) }.ok()
}

// ------------------------------------------------------------------ red

/// Por dónde llega internet, según Windows. Falla si no hay ninguna red.
fn net() -> Result<Net> {
    let p = NetworkInformation::GetInternetConnectionProfile()?;
    let link = if p.IsWlanConnectionProfile()? {
        Link::Wifi
    } else if p.IsWwanConnectionProfile()? {
        Link::Mobile
    } else {
        Link::Wire
    };
    let internet = p.GetNetworkConnectivityLevel()? == NetworkConnectivityLevel::InternetAccess;
    Ok(Net { link, name: p.ProfileName()?.to_string_lossy(), internet })
}
