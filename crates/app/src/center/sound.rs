//! El sonido: el volumen de cada programa, por dónde sale y entra, y el micrófono. No hay que preguntar
//! cada poco: Windows avisa de lo que cambia.

use super::{Part, Post, every};
use crate::programs::{address, description, plain};
use crate::{index, win};
use std::collections::{BTreeMap, HashSet};
use tessera_core::center::{Ask, Device, Level, Sound, Tell, Voice, Who, in_order};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, ERROR_REQUEST_REFUSED, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::core::*;

/// Con lo que se firma lo que se cambia aquí, que no hace falta volver a mirar.
const OWN: GUID = GUID::from_u128(0x6b1f0d3e_52c4_4f7a_9d18_3a0c7be4915d);

/// Elegir por dónde sale el sonido no está documentado: todos los programas que lo hacen usan esto.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn other_1(&self) -> HRESULT;
    fn other_2(&self) -> HRESULT;
    fn other_3(&self) -> HRESULT;
    fn other_4(&self) -> HRESULT;
    fn other_5(&self) -> HRESULT;
    fn other_6(&self) -> HRESULT;
    fn other_7(&self) -> HRESULT;
    fn other_8(&self) -> HRESULT;
    fn other_9(&self) -> HRESULT;
    fn other_10(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

// ---------------------------------------------------------------- lo que avisa

/// Lo que Windows llama, desde sus hilos, cuando algo cambia.
#[implement(IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents, IAudioEndpointVolumeCallback)]
struct Ear(Post);

impl Ear {
    fn hear(&self, by: *const GUID) -> Result<()> {
        if unsafe { by.as_ref() } != Some(&OWN) {
            self.0.stir();
        }
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.hear(std::ptr::null())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.hear(std::ptr::null())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.hear(std::ptr::null())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.hear(std::ptr::null())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.hear(std::ptr::null())
    }
}

impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, by: *const GUID) -> Result<()> {
        self.hear(by)
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, by: *const GUID) -> Result<()> {
        self.hear(by)
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> {
        // Que empiece o deje de sonar no cambia nada de lo que se ve.
        if state == AudioSessionStateExpired { self.hear(std::ptr::null()) } else { Ok(()) }
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.hear(std::ptr::null())
    }
}

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.hear(if data.is_null() { std::ptr::null() } else { unsafe { &raw const (*data).guidEventContext } })
    }
}

// ------------------------------------------------------------------- lo que hay

/// Lo que suena de un programa en una salida: puede haber varias.
struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    ear: IAudioSessionEvents,
    voice: Voice,
}

impl Session {
    fn open(control: &IAudioSessionControl2, ear: &IMMNotificationClient) -> Result<Self> {
        let (control, ear) = (control.clone(), ear.cast()?);
        let s = Self { volume: control.cast()?, voice: voice(&control)?, control, ear };
        unsafe { s.control.RegisterAudioSessionNotification(&s.ear)? };
        Ok(s)
    }

    /// Cómo se llama y a qué volumen está. El nombre puede ponérselo cuando ya suena.
    fn read(&self) -> Result<Voice> {
        let mut v = self.voice.clone();
        unsafe {
            let said = self.control.GetDisplayName().map(win::taken).unwrap_or_default();
            // Con arroba no es el nombre, sino dónde está.
            if !v.key.is_empty() && !said.trim().is_empty() && !said.starts_with('@') {
                v.name = said;
            }
            v.level = Level { at: self.volume.GetMasterVolume()? * 100.0, muted: self.volume.GetMute()?.as_bool() };
        }
        Ok(v)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { self.control.UnregisterAudioSessionNotification(&self.ear) };
    }
}

/// De qué programa es una sesión.
fn voice(s: &IAudioSessionControl2) -> Result<Voice> {
    unsafe {
        if s.IsSystemSoundsSession() == S_OK {
            return Ok(Voice::default());
        }
        let pid = s.GetProcessId()?;
        let store = win::store_id(pid);
        if !store.is_empty() {
            let (name, path) = (index::named(&store), address(&store));
            return Ok(Voice { name: name.unwrap_or_else(|| store.clone()), path, key: store, ..Default::default() });
        }
        let mut path = win::path_of(pid);
        if path.is_empty() {
            // De un programa que no se deja mirar se sabe dónde está por la sesión misma.
            let id = win::taken(s.GetSessionIdentifier()?);
            let own = id.split('|').nth(1).and_then(|p| p.split("%b").next()).filter(|p| p.contains('\\'));
            path = own.ok_or(ERROR_NOT_FOUND)?.into();
        }
        let name = description(&path).unwrap_or_else(|| plain(&path));
        Ok(Voice { key: path.to_lowercase(), name, path, ..Default::default() })
    }
}

struct Mic {
    id: String,
    volume: IAudioEndpointVolume,
    ear: IAudioEndpointVolumeCallback,
}

impl Mic {
    fn open(id: &str, device: &IMMDevice, ear: &IMMNotificationClient) -> Result<Self> {
        let volume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let m = Self { id: id.into(), volume, ear: ear.cast()? };
        unsafe { m.volume.RegisterControlChangeNotify(&m.ear)? };
        Ok(m)
    }

    fn level(&self) -> Result<Level> {
        let v = &self.volume;
        unsafe { Ok(Level { at: v.GetMasterVolumeLevelScalar()? * 100.0, muted: v.GetMute()?.as_bool() }) }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.ear) };
    }
}

pub struct Sounds {
    ear: IMMNotificationClient,
    /// Ninguno si el sonido de Windows no funciona.
    all: Option<IMMDeviceEnumerator>,
    /// Quién suena en cada salida, por su [`Device::id`].
    outputs: BTreeMap<String, IAudioSessionManager2>,
    sessions: BTreeMap<String, Session>,
    mic: Option<Mic>,
}

impl Sounds {
    pub fn open(post: Post) -> Self {
        let ear: IMMNotificationClient = Ear(post).into();
        let all: Option<IMMDeviceEnumerator> = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        if let Some(all) = &all {
            let _ = unsafe { all.RegisterEndpointNotificationCallback(&ear) };
        }
        Self { ear, all, outputs: BTreeMap::new(), sessions: BTreeMap::new(), mic: None }
    }

    fn read(&mut self) -> Result<Sound> {
        let all = self.all.as_ref().ok_or(ERROR_NOT_FOUND)?;
        let (outputs, inputs) = (devices(all, eRender)?, devices(all, eCapture)?);

        self.outputs.retain(|id, _| outputs.iter().any(|(d, _)| d.id == *id));
        for (d, device) in &outputs {
            if !self.outputs.contains_key(&d.id)
                && let Ok(m) = who_sounds(device, &self.ear)
            {
                self.outputs.insert(d.id.clone(), m);
            }
        }
        let mut there = HashSet::new();
        for s in self.outputs.values().filter_map(|m| sessions(m).ok()).flatten() {
            let id = win::taken(unsafe { s.GetSessionInstanceIdentifier()? });
            if !self.sessions.contains_key(&id)
                && let Ok(s) = Session::open(&s, &self.ear)
            {
                self.sessions.insert(id.clone(), s);
            }
            there.insert(id);
        }
        self.sessions.retain(|id, _| there.contains(id));

        let used = inputs.iter().find(|(d, _)| d.chosen);
        self.mic = self.mic.take().filter(|m| used.is_some_and(|(d, _)| d.id == m.id));
        if self.mic.is_none() {
            self.mic = used.and_then(|(d, device)| Mic::open(&d.id, device, &self.ear).ok());
        }
        let only = |all: Vec<(Device, _)>| all.into_iter().map(|(d, _)| d).collect();
        Ok(Sound {
            outputs: only(outputs),
            voices: self.voices(),
            inputs: only(inputs),
            mic: self.mic.as_ref().and_then(|m| m.level().ok()),
        })
    }

    /// Las sesiones de cada programa, juntas: al volumen de la que más, y en silencio si lo están todas.
    fn voices(&self) -> Vec<Voice> {
        let mut all: Vec<Voice> = vec![];
        for v in self.sessions.values().filter_map(|s| s.read().ok()) {
            match all.iter_mut().find(|o| o.key == v.key) {
                Some(o) => {
                    o.level.at = o.level.at.max(v.level.at);
                    o.level.muted &= v.level.muted;
                }
                None => all.push(v),
            }
        }
        in_order(&mut all);
        all
    }

    fn set(&self, who: &Who, to: Option<f32>, muted: bool) -> Result<()> {
        let to = to.map(|v| v.clamp(0.0, 100.0) / 100.0);
        match who {
            Who::Mic => unsafe {
                let v = &self.mic.as_ref().ok_or(ERROR_NOT_FOUND)?.volume;
                to.map_or(Ok(()), |to| v.SetMasterVolumeLevelScalar(to, &OWN))?;
                v.SetMute(muted, &OWN)
            },
            Who::Voice(key) => {
                let mut all = self.sessions.values().filter(|s| s.voice.key == *key).peekable();
                all.peek().ok_or(ERROR_NOT_FOUND)?;
                let set = |v: &ISimpleAudioVolume| unsafe {
                    to.map_or(Ok(()), |to| v.SetMasterVolume(to, &OWN))?;
                    v.SetMute(muted, &OWN)
                };
                every(all.map(|s| set(&s.volume)))
            }
        }
    }

    fn choose(&self, flow: EDataFlow, id: &str) -> Result<()> {
        let all = self.all.as_ref().ok_or(ERROR_NOT_FOUND)?;
        // La de las llamadas también, si no se había elegido otra para eso.
        let together = used(all, flow, eMultimedia) == used(all, flow, eCommunications);
        let name = HSTRING::from(id);
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
            for role in [eConsole, eMultimedia].into_iter().chain(together.then_some(eCommunications)) {
                policy.set_default_endpoint(PCWSTR(name.as_ptr()), role).ok()?;
            }
        }
        if used(all, flow, eMultimedia) == id { Ok(()) } else { Err(ERROR_REQUEST_REFUSED.into()) }
    }
}

/// La que se usa para algo. Vacío si no hay ninguna.
fn used(all: &IMMDeviceEnumerator, flow: EDataFlow, role: ERole) -> String {
    unsafe { all.GetDefaultAudioEndpoint(flow, role).and_then(|d| d.GetId()) }.map(win::taken).unwrap_or_default()
}

/// Las salidas o los micrófonos que funcionan.
fn devices(all: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<(Device, IMMDevice)>> {
    let chosen = used(all, flow, eMultimedia);
    let read = |d: IMMDevice| unsafe {
        let id = win::taken(d.GetId()?);
        let name = PropVariantToStringAlloc(&d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?)?;
        Result::Ok((Device { chosen: id == chosen, id, name: win::taken(name) }, d))
    };
    unsafe {
        let list = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        Ok((0..list.GetCount()?).filter_map(|i| read(list.Item(i).ok()?).ok()).collect())
    }
}

/// Lo que dice quién suena en una salida, y avisa si empieza otro.
fn who_sounds(d: &IMMDevice, ear: &IMMNotificationClient) -> Result<IAudioSessionManager2> {
    unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        // Windows no avisa si no se han mirado antes los que hay.
        m.GetSessionEnumerator()?.GetCount()?;
        m.RegisterSessionNotification(&ear.cast::<IAudioSessionNotification>()?)?;
        Ok(m)
    }
}

/// Las que siguen vivas.
fn sessions(m: &IAudioSessionManager2) -> Result<Vec<IAudioSessionControl2>> {
    unsafe {
        let list = m.GetSessionEnumerator()?;
        let all = (0..list.GetCount()?).filter_map(|i| list.GetSession(i).ok()?.cast::<IAudioSessionControl2>().ok());
        Ok(all.filter(|s| s.GetState().is_ok_and(|s| s != AudioSessionStateExpired)).collect())
    }
}

impl Part for Sounds {
    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        say(Tell::Sound(self.read().unwrap_or_default()));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        match a {
            // Mover el volumen de algo en silencio también se lo quita.
            Ask::Level(who, to) => self.set(who, Some(*to), false),
            Ask::Hush(who, on) => self.set(who, None, *on),
            Ask::Output(id) => self.choose(eRender, id),
            Ask::Input(id) => self.choose(eCapture, id),
            _ => Ok(()),
        }
    }
}
