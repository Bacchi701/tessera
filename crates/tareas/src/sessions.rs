//! Quién tiene la sesión abierta en este equipo.

use crate::act;
use tessera_app::programs;
use tessera_core::tasks::Session;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::core::PWSTR;

/// La de este programa.
pub fn own() -> u32 {
    let mut id = 0;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) };
    id
}

pub fn all() -> Vec<Session> {
    let (mut list, mut n) = (std::ptr::null_mut(), 0u32);
    let mut out = vec![];
    unsafe {
        if WTSEnumerateSessionsW(None, 0, 1, &mut list, &mut n).is_err() {
            return out;
        }
        // SAFETY: Windows ha escrito `n` seguidas, y son suyas hasta soltarlas.
        for s in std::slice::from_raw_parts(list, n as usize) {
            // La de los servicios y las que esperan a alguien no tienen usuario.
            if let Some(user) = user_of(s.SessionId).filter(|u| !u.is_empty()) {
                out.push(Session { id: s.SessionId, user, away: s.State == WTSDisconnected });
            }
        }
        WTSFreeMemory(list as _);
    }
    out
}

fn user_of(id: u32) -> Option<String> {
    let (mut text, mut n) = (PWSTR::null(), 0u32);
    unsafe {
        WTSQuerySessionInformationW(None, id, WTSUserName, &mut text, &mut n).ok()?;
        let user = text.to_string().ok();
        WTSFreeMemory(text.0 as _);
        user
    }
}

/// La deja abierta y vuelve a la pantalla de entrada. La de otro la desconecta un administrador.
pub fn disconnect(id: u32, window: isize) -> Result<(), String> {
    if id == own() {
        return unsafe { WTSDisconnectSession(None, id, false) }.map_err(|e| e.message());
    }
    ended(act::elevated("tsdiscon.exe", &id.to_string(), window)?)
}

/// La cierra con todo lo que tenga abierto.
pub fn sign_out(id: u32, window: isize) -> Result<(), String> {
    if id == own() {
        return programs::system_tool("shutdown.exe", &["/l"]);
    }
    ended(act::elevated("logoff.exe", &id.to_string(), window)?)
}

fn ended(code: u32) -> Result<(), String> {
    use windows::Win32::Foundation::WIN32_ERROR;
    if code == 0 { Ok(()) } else { Err(WIN32_ERROR(code).to_hresult().message()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sale_quien_esta_usando_el_equipo() {
        let all = all();
        let me = all.iter().find(|s| s.id == own()).unwrap_or_else(|| panic!("{all:?}"));
        assert!(me.user.eq_ignore_ascii_case(&std::env::var("USERNAME").unwrap()) && !me.away, "{all:?}");
        assert!(all.iter().all(|s| s.id != 0 && s.id < 65536), "{all:?}");
    }
}
