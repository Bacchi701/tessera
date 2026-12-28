//! Enterarse de que algo cambia en una carpeta, sin estorbar a nadie.
//!
//! Lo corriente es dejarla abierta y que Windows avise, y mientras tanto nadie puede cambiarle el nombre a la
//! que la contiene. Aquí se abre con un permiso de los que Windows retira en cuanto alguien hace algo con ella:
//! quien quiera cambiarle el nombre espera a que se suelte, y para soltarla se cierra. Donde no hay de esos,
//! como en la red, se hace lo corriente.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{DeviceIoControl, OVERLAPPED};
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{GUID_IO_VOLUME_DISMOUNT, GUID_IO_VOLUME_LOCK};
use windows::core::HSTRING;

/// Lo que ha pasado con la carpeta desde que se vigila. A la primera ya no se vigila más.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Still,
    /// Ha cambiado algo de dentro.
    Changed,
    /// Alguien le cambia el nombre o la mueve, a ella o a otra que la contiene, y espera a que se suelte.
    Wanted,
    /// Van a quitar el disco.
    Leaving,
}

/// Lo más que se espera a que Windows acabe con lo que se le había pedido, en milisegundos.
const LAST: u32 = 2000;
/// Lo que cabe de lo que cuenta la red. Con saber que algo ha cambiado sobra.
const ROOM: u32 = 4096;

/// Aquí escribe Windows cuando algo pasa, así que no se puede mover ni quitar hasta que acabe.
struct Own {
    /// La carpeta abierta, o 0 si ya no lo está.
    folder: AtomicIsize,
    leaving: AtomicBool,
    /// Se enciende cuando pasa algo.
    bell: HANDLE,
    over: UnsafeCell<OVERLAPPED>,
    left: UnsafeCell<REQUEST_OPLOCK_OUTPUT_BUFFER>,
    /// Vacío si hay permiso.
    changes: UnsafeCell<Vec<u32>>,
}

impl Own {
    /// Cierra la carpeta, si no lo está. Con eso se acaba lo que hubiera pendiente.
    fn shut(&self) {
        let folder = self.folder.swap(0, SeqCst);
        if folder != 0 {
            let _ = unsafe { CloseHandle(HANDLE(folder as _)) };
        }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        self.shut();
        let _ = unsafe { CloseHandle(self.bell) };
    }
}

pub struct Watch {
    own: *mut Own,
    notice: HCMNOTIFICATION,
}

impl Watch {
    /// La ruta, con el principio que las deja ser largas. Nada si no está, o si no hay forma de vigilarla.
    pub fn new(folder: &HSTRING) -> Option<Self> {
        Self::with(folder, false).or_else(|| Self::with(folder, true))
    }

    fn with(folder: &HSTRING, plain: bool) -> Option<Self> {
        let access = if plain { FILE_LIST_DIRECTORY } else { FILE_READ_ATTRIBUTES };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let how = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        unsafe {
            let bell = CreateEventW(None, true, false, None).ok()?;
            let own = Box::new(Own {
                folder: AtomicIsize::new(0),
                leaving: AtomicBool::new(false),
                bell,
                over: OVERLAPPED { hEvent: bell, ..Default::default() }.into(),
                left: UnsafeCell::default(),
                changes: vec![0; if plain { ROOM as usize / 4 } else { 0 }].into(),
            });
            let open = CreateFileW(folder, access.0, share, None, OPEN_EXISTING, how, None).ok()?;
            own.folder.store(open.0 as isize, SeqCst);
            let own = Box::into_raw(own);
            let asked = if plain { (*own).ask_plain(open) } else { (*own).ask(open) };
            if !asked {
                drop(Box::from_raw(own));
                return None;
            }
            // Para que se pueda quitar el disco. Donde no se puede, tampoco hay nada que avisar.
            let mut what = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, ..Default::default() };
            what.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE;
            what.u.DeviceHandle.hTarget = open;
            let mut notice = HCMNOTIFICATION::default();
            if CM_Register_Notification(&what, Some(own as _), Some(noticed), &mut notice) != CR_SUCCESS {
                notice = HCMNOTIFICATION::default();
            }
            Some(Self { own, notice })
        }
    }

    /// Se enciende en cuanto pasa algo.
    pub fn bell(&self) -> HANDLE {
        unsafe { (*self.own).bell }
    }

    pub fn state(&self) -> State {
        let own = unsafe { &*self.own };
        if own.leaving.load(SeqCst) {
            State::Leaving
        } else if unsafe { WaitForSingleObject(own.bell, 0) } != WAIT_OBJECT_0 {
            State::Still
        } else if unsafe { (*own.left.get()).NewOplockLevel & OPLOCK_LEVEL_CACHE_READ != 0 } {
            State::Wanted
        } else {
            State::Changed
        }
    }
}

impl Own {
    /// Pide el permiso. Mientras nadie haga nada, la petición se queda esperando.
    unsafe fn ask(&self, folder: HANDLE) -> bool {
        let long = size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u32;
        let what = REQUEST_OPLOCK_INPUT_BUFFER {
            StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
            StructureLength: long as u16,
            RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ | OPLOCK_LEVEL_CACHE_HANDLE,
            Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
        };
        let (from, to) = (Some(&raw const what as *const c_void), Some(self.left.get() as *mut c_void));
        let room = size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>() as u32;
        let over = Some(self.over.get());
        let r = unsafe { DeviceIoControl(folder, FSCTL_REQUEST_OPLOCK, from, long, to, room, None, over) };
        r.is_err_and(|e| e.code() == ERROR_IO_PENDING.to_hresult())
    }

    unsafe fn ask_plain(&self, folder: HANDLE) -> bool {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        unsafe {
            let (to, over) = ((*self.changes.get()).as_mut_ptr().cast(), Some(self.over.get()));
            ReadDirectoryChangesW(folder, to, ROOM, false, what, None, over, None).is_ok()
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            (*self.own).shut();
            if !self.notice.is_invalid() {
                CM_Unregister_Notification(self.notice);
            }
            // Si Windows no contesta, mejor perder esta memoria que dejarle escribir donde ya haya otra cosa.
            if WaitForSingleObject((*self.own).bell, LAST) == WAIT_OBJECT_0 {
                drop(Box::from_raw(self.own));
            }
        }
    }
}

/// Le pasa algo al disco de una carpeta. Windows lo dice desde un hilo suyo.
unsafe extern "system" fn noticed(
    _: HCMNOTIFICATION,
    own: *const c_void,
    action: CM_NOTIFY_ACTION,
    about: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    let is_custom = action == CM_NOTIFY_ACTION_DEVICECUSTOMEVENT;
    if !is_custom
        || [GUID_IO_VOLUME_LOCK, GUID_IO_VOLUME_DISMOUNT].contains(unsafe { &(*about).u.DeviceHandle.EventGuid })
    {
        let own = unsafe { &*own.cast::<Own>() };
        own.leaving.store(true, SeqCst);
        own.shut();
    }
    ERROR_SUCCESS.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Place, mark};
    use std::fs;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tessera_core::route;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    /// Cuentan los manejadores de todo el proceso y lo que se tarda: de una en una.
    static ALONE: Mutex<()> = Mutex::new(());

    fn over(path: &str) -> Watch {
        Watch::new(&HSTRING::from(route::long(path))).expect("se puede vigilar")
    }

    fn waits(w: &Watch, ms: u32) -> bool {
        unsafe { WaitForSingleObject(w.bell(), ms) == WAIT_OBJECT_0 }
    }

    /// Vigila `a\b`, que tiene un archivo y una carpeta, hace algo y dice qué se ha sabido. En cuanto se sabe se
    /// suelta, como hace quien lee.
    fn after(place: &Place, act: impl FnOnce(&Place) + Send) -> State {
        let _ = fs::remove_dir_all(place.at("a"));
        place.folder(r"a\b\c");
        place.file(r"a\b\f.txt", "hola");
        let w = over(&place.at(r"a\b"));
        assert_eq!(w.state(), State::Still);
        std::thread::scope(|s| {
            let start = Instant::now();
            let act = s.spawn(move || act(place));
            // Quien lo hace puede estar esperando a que se suelte.
            waits(&w, 3000);
            let state = w.state();
            drop(w);
            act.join().unwrap();
            assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
            state
        })
    }

    #[test]
    fn se_entera_de_todo_y_no_estorba() {
        let _alone = ALONE.lock();
        let p = Place::new("vigilar");
        let own = |from: &'static str, to: &'static str| {
            move |p: &Place| {
                let t = Instant::now();
                fs::rename(p.at(from), p.at(to)).unwrap();
                println!("{from} a {to}: {:?}", t.elapsed());
            }
        };
        p.folder("otra");
        // Lo que no se puede hacer con lo corriente: cambiarle el nombre a la que la contiene.
        assert_eq!(after(&p, own("a", "a2")), State::Wanted);
        assert!(p.0.join(r"a2\b\f.txt").exists() && !p.0.join("a").exists());
        assert_eq!(after(&p, own(r"a", r"otra\a")), State::Wanted);
        assert_eq!(after(&p, own(r"a\b", r"a\b2")), State::Wanted);
        // Lo de dentro.
        for (what, act) in [
            ("crear un archivo", (|p| drop(p.file(r"a\b\n.txt", "x"))) as fn(&Place)),
            ("crear una carpeta", |p| drop(p.folder(r"a\b\n"))),
            ("escribir en uno", |p| drop(p.file(r"a\b\f.txt", "más largo"))),
            ("borrar uno", |p| fs::remove_file(p.at(r"a\b\f.txt")).unwrap()),
            ("borrar una carpeta", |p| fs::remove_dir(p.at(r"a\b\c")).unwrap()),
            ("cambiar un nombre", |p| fs::rename(p.at(r"a\b\f.txt"), p.at(r"a\b\F.TXT")).unwrap()),
            ("cambiar el de una carpeta", |p| fs::rename(p.at(r"a\b\c"), p.at(r"a\b\d")).unwrap()),
            ("sacar uno", |p| fs::rename(p.at(r"a\b\f.txt"), p.at(r"a\f.txt")).unwrap()),
            ("esconder uno", |p| mark(&p.at(r"a\b\f.txt"), FILE_ATTRIBUTE_HIDDEN)),
        ] {
            assert_eq!(after(&p, act), State::Changed, "{what}");
        }
        // Y al borrarla no queda a medias: se puede volver a hacer en el acto.
        let state = after(&p, |p| {
            fs::remove_dir_all(p.at(r"a\b")).unwrap();
        });
        assert_ne!(state, State::Still);
        fs::create_dir(p.at(r"a\b")).unwrap();
        assert_ne!(after(&p, |p| fs::remove_dir_all(p.at("a")).unwrap()), State::Still);
        assert!(!p.0.join("a").exists());
    }

    #[test]
    fn mirar_no_es_cambiar() {
        let _alone = ALONE.lock();
        let p = Place::new("mirar");
        p.folder("a");
        let file = p.file(r"a\f.txt", "hola");
        let w = over(&p.at("a"));
        assert_eq!(fs::read_dir(p.at("a")).unwrap().count(), 1);
        fs::read(&file).unwrap();
        fs::metadata(p.at("a")).unwrap();
        // Otra ventana con la misma carpeta.
        let other = over(&p.at("a"));
        assert!(!waits(&w, 200) && w.state() == State::Still && other.state() == State::Still);
        // Lo que pasa fuera de ella tampoco es suyo.
        p.file("fuera.txt", "x");
        assert!(!waits(&w, 100));
        // Y si cambia algo se enteran las dos.
        fs::remove_file(file).unwrap();
        assert!(waits(&w, 1000) && waits(&other, 1000));
        assert_eq!((w.state(), other.state()), (State::Changed, State::Changed));
    }

    #[test]
    fn al_soltarla_no_queda_nada() {
        let _alone = ALONE.lock();
        let p = Place::new("soltar");
        p.folder(r"a\b");
        let count = || {
            let mut n = 0;
            unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) }.unwrap();
            n
        };
        drop(over(&p.at(r"a\b")));
        let (before, start) = (count(), Instant::now());
        for _ in 0..200 {
            drop(over(&p.at(r"a\b")));
        }
        let each = start.elapsed() / 200;
        println!("vigilar y soltar: {each:?}; manejadores: {before} y {}", count());
        // Las demás pruebas también abren los suyos.
        assert!(count() < before + 100 && each < Duration::from_millis(5));
        fs::rename(p.at("a"), p.at("a2")).unwrap();
        // Lo que no está, o no es una carpeta de verdad, no se vigila.
        assert!(Watch::new(&HSTRING::from(route::long(&p.at("a")))).is_none());
        assert!(Watch::new(&HSTRING::from(r"\\?\C:\no está\nada")).is_none());
    }

    /// En la red no hay de esos permisos.
    #[test]
    fn en_la_red_tambien() {
        let _alone = ALONE.lock();
        let p = Place::new("red");
        let far = format!(r"\\localhost\{}", p.at("a").replacen(':', "$", 1));
        p.folder("a");
        if fs::read_dir(&far).is_err() {
            return println!("aquí no se puede");
        }
        assert!(Watch::with(&HSTRING::from(route::long(&far)), false).is_none());
        let w = over(&far);
        assert!(!waits(&w, 100) && w.state() == State::Still);
        p.file(r"a\n.txt", "x");
        assert!(waits(&w, 2000) && w.state() == State::Changed);
        drop(w);
        let (w, start) = (over(&far), Instant::now());
        drop(w);
        assert!(start.elapsed() < Duration::from_millis(500), "{:?}", start.elapsed());
    }
}
