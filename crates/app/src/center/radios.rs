//! El Wi-Fi, el Bluetooth y los datos móviles: encenderlos y apagarlos.

use super::{Part, Post, every};
use crate::{log, paths};
use serde::{Deserialize, Serialize};
use tessera_core::center::{self, Ask, Tell};
use windows::Devices::Radios::*;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_NOT_SUPPORTED};
use windows::core::Result;

/// Las que apagó el modo avión, para volver a encender esas y no otras.
const OFF: &str = "radios.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Wifi,
    Bluetooth,
    Mobile,
}

pub struct Radios(Vec<(Kind, Radio)>);

impl Radios {
    pub fn open(post: Post) -> Self {
        let all = find().unwrap_or_default();
        for (_, r) in &all {
            let post = post.clone();
            let _ = r.StateChanged(&TypedEventHandler::new(move |_, _| {
                post.stir();
                Ok(())
            }));
        }
        Self(all)
    }

    /// Ninguno si el equipo no la tiene. Con dos iguales, encendida si lo está alguna.
    fn is(&self, kind: Kind) -> Option<bool> {
        let own = self.0.iter().filter(|(k, _)| *k == kind);
        own.map(|(_, r)| r.State().is_ok_and(|s| s == RadioState::On)).reduce(|a, b| a || b)
    }

    fn set(&self, kinds: &[Kind], on: bool) -> Result<()> {
        let to = if on { RadioState::On } else { RadioState::Off };
        let mut own = self.0.iter().filter(|(k, _)| kinds.contains(k)).peekable();
        own.peek().ok_or(ERROR_NOT_SUPPORTED)?;
        let set = |r: &Radio| match r.SetStateAsync(to)?.join()? {
            RadioAccessStatus::Allowed => Ok(()),
            _ => Err(E_ACCESSDENIED.into()),
        };
        every(own.map(|(_, r)| set(r)))
    }

    fn airplane(&self, on: bool) -> Result<()> {
        const ALL: [Kind; 3] = [Kind::Wifi, Kind::Bluetooth, Kind::Mobile];
        if on {
            let lit: Vec<Kind> = ALL.into_iter().filter(|k| self.is(*k) == Some(true)).collect();
            if let Err(e) = paths::save(OFF, &lit) {
                log::line(&format!("modo avión: {e}"));
            }
            return self.set(&lit, false);
        }
        let lit = paths::load::<Vec<Kind>>(OFF).filter(|k| k.iter().any(|k| self.is(*k).is_some()));
        self.set(lit.as_deref().unwrap_or(&ALL), true)
    }
}

/// Las que tiene el equipo, si Windows deja tocarlas.
fn find() -> Result<Vec<(Kind, Radio)>> {
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Err(E_ACCESSDENIED.into());
    }
    let named = |r: Radio| match r.Kind() {
        Ok(RadioKind::WiFi) => Some((Kind::Wifi, r)),
        Ok(RadioKind::Bluetooth) => Some((Kind::Bluetooth, r)),
        Ok(RadioKind::MobileBroadband) => Some((Kind::Mobile, r)),
        _ => None,
    };
    Ok(Radio::GetRadiosAsync()?.join()?.into_iter().filter_map(named).collect())
}

impl Part for Radios {
    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        let is = |k| self.is(k);
        say(Tell::Radios(center::Radios {
            wifi: is(Kind::Wifi),
            bluetooth: is(Kind::Bluetooth),
            mobile: is(Kind::Mobile),
        }));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        match a {
            Ask::Wifi(on) => self.set(&[Kind::Wifi], *on),
            Ask::Bluetooth(on) => self.set(&[Kind::Bluetooth], *on),
            Ask::Airplane(on) => self.airplane(*on),
            _ => Ok(()),
        }
    }
}
