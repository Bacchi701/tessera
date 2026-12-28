//! Volumen de la salida predeterminada. Windows avisa cuando cambia, aquí o en
//! otro programa, así que no hace falta preguntárselo cada poco.

use crate::win::{self, id};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tessera_core::center::Level;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{PCWSTR, Result, implement};

/// Recibe los avisos en un hilo de Windows y solo los pasa al principal.
#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Listener {
    window: isize,
    message: u32,
    /// Ya hay un aviso sin atender.
    asked: Arc<AtomicBool>,
    /// La salida predeterminada es otra.
    moved: Arc<AtomicBool>,
}

impl Listener {
    fn tell(&self) {
        if !self.asked.swap(true, Relaxed) {
            let _ = unsafe { PostMessageW(Some(win::hwnd(self.window)), self.message, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.tell();
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.moved.store(true, Relaxed);
            self.tell();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Lo que se abre la primera vez que hace falta.
struct Link {
    enumerator: IMMDeviceEnumerator,
    volume: IAudioEndpointVolumeCallback,
    devices: IMMNotificationClient,
    /// Windows avisará si cambia la salida predeterminada.
    told: bool,
}

#[derive(Default)]
pub struct Audio {
    /// A quién avisar y con qué mensaje.
    notify: Option<(isize, u32)>,
    asked: Arc<AtomicBool>,
    moved: Arc<AtomicBool>,
    link: Option<Link>,
    /// Control de la salida actual y si avisa de sus cambios.
    endpoint: Option<(IAudioEndpointVolume, bool)>,
}

impl Audio {
    /// Desde ahora, los cambios de volumen llegan a `window` como `message`.
    pub fn listen(&mut self, window: HWND, message: u32) {
        self.notify = Some((id(window), message));
    }

    /// Los cambios llegan solos: no hace falta mirar cada poco.
    pub fn tells(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.told) && self.endpoint.as_ref().is_none_or(|e| e.1)
    }

    /// Hay que llamarla al atender el mensaje, antes de leer el volumen.
    pub fn heard(&self) {
        self.asked.store(false, Relaxed);
    }

    fn link(&mut self) -> Option<&Link> {
        if self.link.is_none() {
            let (window, message) = self.notify.unwrap_or_default();
            let listener = Listener { window, message, asked: self.asked.clone(), moved: self.moved.clone() };
            unsafe {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let volume: IAudioEndpointVolumeCallback = listener.into();
                let devices: IMMNotificationClient = windows::core::Interface::cast(&volume).ok()?;
                let told = window != 0 && enumerator.RegisterEndpointNotificationCallback(&devices).is_ok();
                self.link = Some(Link { enumerator, volume, devices, told });
            }
        }
        self.link.as_ref()
    }

    fn forget(&mut self) {
        if let (Some((e, true)), Some(l)) = (self.endpoint.take(), &self.link) {
            let _ = unsafe { e.UnregisterControlChangeNotify(&l.volume) };
        }
    }

    fn control(&mut self) -> Option<IAudioEndpointVolume> {
        let told = self.link()?.told;
        // Sin avisos no se sabe si la salida sigue siendo la misma.
        if self.moved.swap(false, Relaxed) || !told {
            self.forget();
        }
        if self.endpoint.is_none() {
            let l = self.link.as_ref()?;
            unsafe {
                let dev = l.enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
                let e: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
                let tells = told && e.RegisterControlChangeNotify(&l.volume).is_ok();
                self.endpoint = Some((e, tells));
            }
        }
        self.endpoint.as_ref().map(|e| e.0.clone())
    }

    /// Usa el control de la salida. Si dejó de valer, lo intenta con otro.
    fn with<T>(&mut self, f: impl Fn(&IAudioEndpointVolume) -> Result<T>) -> Option<T> {
        for _ in 0..2 {
            match f(&self.control()?) {
                Ok(v) => return Some(v),
                Err(_) => self.forget(),
            }
        }
        None
    }

    pub fn level(&mut self) -> Option<Level> {
        let read = |c: &IAudioEndpointVolume| unsafe {
            Ok(Level { at: c.GetMasterVolumeLevelScalar()? * 100.0, muted: c.GetMute()?.as_bool() })
        };
        self.with(read)
    }

    pub fn change(&mut self, by: i32) {
        self.with(|c| unsafe {
            let v = c.GetMasterVolumeLevelScalar()? + by as f32 / 100.0;
            c.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null())
        });
    }

    /// De 0 a 1. Ajustar el volumen también quita el silencio.
    pub fn set(&mut self, to: f32) {
        self.with(|c| unsafe {
            c.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null())?;
            // Devuelve `S_FALSE` si ya no estaba silenciado.
            let _ = c.SetMute(false, std::ptr::null());
            Ok(())
        });
    }

    pub fn toggle_mute(&mut self) {
        self.with(|c| unsafe {
            let muted = c.GetMute()?.as_bool();
            c.SetMute(!muted, std::ptr::null())
        });
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.forget();
        if let Some(l) = self.link.take().filter(|l| l.told) {
            let _ = unsafe { l.enumerator.UnregisterEndpointNotificationCallback(&l.devices) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;

    #[test]
    fn los_avisos_no_se_acumulan() {
        let (asked, moved) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let made: IAudioEndpointVolumeCallback =
            Listener { window: 0, message: 0, asked: asked.clone(), moved: moved.clone() }.into();
        unsafe {
            made.OnNotify(std::ptr::null_mut()).unwrap();
            assert!(asked.load(Relaxed) && !moved.load(Relaxed));
            let devices: IMMNotificationClient = made.cast().unwrap();
            devices.OnDefaultDeviceChanged(eCapture, eMultimedia, None).unwrap();
            assert!(!moved.load(Relaxed), "un micrófono no cuenta");
            devices.OnDefaultDeviceChanged(eRender, eMultimedia, None).unwrap();
            assert!(moved.load(Relaxed));
        }
    }

    #[test]
    fn sin_salida_de_audio_no_falla() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mut a = Audio::default();
        let _ = (a.level(), a.level());
        assert!(!a.tells(), "sin nadie a quien avisar hay que seguir mirando");
    }
}
