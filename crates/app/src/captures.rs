//! Saber si alguien captura la pantalla, como al compartirla en una llamada. Windows no se lo cuenta a nadie, pero
//! la sesión de cada usuario tiene un servicio para eso, `CaptureService_…`, que arranca con la primera captura y se
//! para al acabar la última. De él solo se mira si está en marcha, y avisa Windows: no se pregunta cada rato.
//! Quién captura, qué y para qué no se sabe ni hace falta.
//!
//! No sirve para decidir nada que se vea en la pantalla: basta con que un programa se guarde lo que usó para capturar
//! para que el servicio siga en marcha, aunque ya no capture nadie.

use crate::log;
use std::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::System::Services::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Owned, Result};

const NAME: &str = "CaptureService_";

/// A qué ventana se avisa de que puede haber cambiado, y con qué mensaje.
type Tell = (isize, u32);

unsafe extern "system" fn on_change(_: u32, to: *const c_void) {
    // SAFETY: es el de `Watch`, que se da de baja antes de soltarlo.
    let (window, message) = unsafe { *to.cast::<Tell>() };
    let _ = unsafe { PostMessageW(Some(crate::win::hwnd(window)), message, WPARAM(0), LPARAM(0)) };
}

/// Mientras vive, avisa.
pub struct Watch {
    // El orden importa: primero la baja, luego el servicio y al final a quién se avisa.
    notices: Vec<Notice>,
    services: Vec<Owned<SC_HANDLE>>,
    _to: Box<Tell>,
}

struct Notice(PSC_NOTIFICATION_REGISTRATION);

impl Drop for Notice {
    fn drop(&mut self) {
        // Espera a que acabe el aviso que esté en marcha.
        unsafe { UnsubscribeServiceChangeNotifications(self.0) };
    }
}

impl Watch {
    pub fn new(window: HWND, message: u32) -> Watch {
        let mut watch = Watch { notices: vec![], services: vec![], _to: Box::new((crate::win::id(window), message)) };
        if let Err(e) = watch.listen() {
            log::line(&format!("no se sabrá si alguien captura la pantalla: {}", e.message()));
        }
        watch
    }

    fn listen(&mut self) -> Result<()> {
        unsafe {
            let all = Owned::new(OpenSCManagerW(None, None, SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?);
            for name in names(*all)? {
                let service = Owned::new(OpenServiceW(*all, &HSTRING::from(name), SERVICE_QUERY_STATUS)?);
                let mut notice = PSC_NOTIFICATION_REGISTRATION::default();
                let to = (&raw const *self._to).cast();
                let done = SubscribeServiceChangeNotifications(
                    *service,
                    SC_EVENT_STATUS_CHANGE,
                    Some(on_change),
                    Some(to),
                    &mut notice,
                );
                WIN32_ERROR(done).ok()?;
                self.notices.push(Notice(notice));
                self.services.push(service);
            }
        }
        if self.services.is_empty() { Err(ERROR_SERVICE_DOES_NOT_EXIST.into()) } else { Ok(()) }
    }

    /// Puede que alguien capture ahora la pantalla, o alguna ventana. Si no, seguro que nadie.
    pub fn is_on(&self) -> bool {
        let mut now = SERVICE_STATUS::default();
        let mut is_up = |s: &Owned<SC_HANDLE>| {
            let known = unsafe { QueryServiceStatus(**s, &mut now) };
            known.is_ok() && matches!(now.dwCurrentState, SERVICE_START_PENDING | SERVICE_RUNNING)
        };
        self.services.iter().any(&mut is_up)
    }
}

/// El de cada usuario que ha entrado. El que se llama sin nada detrás es el molde, que nunca está en marcha.
fn names(all: SC_HANDLE) -> Result<Vec<String>> {
    // Alineado para lo que escribe Windows en él.
    let (mut room, mut out, mut next) = (vec![0u64; 8 * 1024], vec![], 0);
    loop {
        let (mut need, mut n) = (0, 0);
        // SAFETY: es el mismo búfer, visto en bytes.
        let bytes = unsafe { std::slice::from_raw_parts_mut(room.as_mut_ptr().cast(), room.len() * 8) };
        let kinds = SERVICE_USER_OWN_PROCESS | SERVICE_USER_SHARE_PROCESS;
        let (info, which, next) = (SC_ENUM_PROCESS_INFO, SERVICE_STATE_ALL, Some(&raw mut next));
        let read =
            unsafe { EnumServicesStatusExW(all, info, kinds, which, Some(bytes), &mut need, &mut n, next, None) };
        let is_more = match read {
            Ok(()) => false,
            Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() && n > 0 => true,
            Err(e) => return Err(e),
        };
        // SAFETY: Windows ha escrito `n` seguidos, y sus textos en el mismo búfer.
        let some: &[ENUM_SERVICE_STATUS_PROCESSW] =
            unsafe { std::slice::from_raw_parts(room.as_ptr().cast(), n as usize) };
        let read = some.iter().filter_map(|s| unsafe { s.lpServiceName.to_string() }.ok());
        out.extend(read.filter(|name| name.starts_with(NAME)));
        if !is_more {
            return Ok(out);
        }
    }
}
