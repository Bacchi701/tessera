use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Volumen de la salida predeterminada.
#[derive(Default)]
pub struct Audio {
    enumerator: Option<IMMDeviceEnumerator>,
    /// Dispositivo actual y su control; se renueva si cambia la salida.
    endpoint: Option<(String, IAudioEndpointVolume)>,
}

impl Audio {
    fn control(&mut self) -> Option<IAudioEndpointVolume> {
        unsafe {
            if self.enumerator.is_none() {
                self.enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            }
            let dev = self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            let raw = dev.GetId().ok()?;
            let id = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as _));
            if self.endpoint.as_ref().is_none_or(|e| e.0 != id) {
                self.endpoint = Some((id, dev.Activate(CLSCTX_ALL, None).ok()?));
            }
            self.endpoint.as_ref().map(|e| e.1.clone())
        }
    }

    /// De 0 a 100, negativo si está silenciado.
    pub fn level(&mut self) -> Option<f32> {
        let c = self.control()?;
        unsafe {
            let v = c.GetMasterVolumeLevelScalar().ok()? * 100.0;
            Some(if c.GetMute().ok()?.as_bool() { -1.0 } else { v })
        }
    }

    pub fn change(&mut self, by: i32) {
        if let Some(c) = self.control() {
            unsafe {
                let v = c.GetMasterVolumeLevelScalar().unwrap_or(0.0) + by as f32 / 100.0;
                let _ = c.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
            }
        }
    }

    /// De 0 a 1. Ajustar el volumen también quita el silencio.
    pub fn set(&mut self, to: f32) {
        if let Some(c) = self.control() {
            unsafe {
                let _ = c.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null());
                let _ = c.SetMute(false, std::ptr::null());
            }
        }
    }

    pub fn toggle_mute(&mut self) {
        if let Some(c) = self.control() {
            unsafe {
                let muted = c.GetMute().is_ok_and(|m| m.as_bool());
                let _ = c.SetMute(!muted, std::ptr::null());
            }
        }
    }
}
