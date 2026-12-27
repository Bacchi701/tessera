//! Mandar algo a la Papelera. Con ella apagada Windows lo borraría para siempre sin preguntar: por
//! eso aquí se mira primero si iría.

use crate::win::wide;
use std::path::{Component, Path};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tessera_core::disk::No;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement, w};

/// En qué ha quedado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// En la Papelera.
    Binned,
    /// Borrado para siempre.
    Gone,
    /// Donde estaba: alguien ha dicho que no.
    Kept,
}

/// Si Windows entiende una ruta tal como está. A los nombres les quita los puntos y los espacios del
/// final, y lo que se le pidiera para esa lo haría con otra.
pub fn is_exact(path: &Path) -> bool {
    let kept = |part: Component| !matches!(part.as_os_str().as_encoded_bytes().last(), Some(b'.' | b' '));
    path.components().all(kept) && std::path::absolute(path).is_ok_and(|p| p == path)
}

/// Algo que se quiere borrar.
pub struct Doomed {
    owner: HWND,
    item: IShellItem,
    path: HSTRING,
}

impl Doomed {
    /// Con COM iniciado en este hilo. Lo que pregunte Windows sale delante de `owner`.
    pub fn new(owner: HWND, path: HSTRING) -> Result<Self> {
        if !is_exact(path.to_os_string().as_ref()) {
            return Err(ERROR_INVALID_NAME.into());
        }
        let item = unsafe { SHCreateItemFromParsingName(&path, None) }?;
        Ok(Self { owner, item, path })
    }

    /// Por qué no iría a la Papelera, si ocupa `size`. No borra nada.
    pub fn refused(&self, size: u64) -> Option<No> {
        let trial = Arc::new(Fate { trial: true, ..Default::default() });
        let _ = self.perform(&trial, FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NO_UI);
        if !trial.recycles.load(Relaxed) {
            return Some(if self.path.len() < MAX_PATH as usize { No::Bin } else { No::Long });
        }
        capacity(&self.path).filter(|most| size > *most).map(No::Room)
    }

    /// Si al final no cabe, Windows pregunta si se borra para siempre.
    pub fn bin(&self) -> Result<End> {
        self.end(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING)
    }

    /// Para siempre y sin preguntar.
    pub fn erase(&self) -> Result<End> {
        self.end(FOF_NOCONFIRMATION)
    }

    fn end(&self, how: FILEOPERATION_FLAGS) -> Result<End> {
        let fate = Arc::new(Fate::default());
        match self.perform(&fate, how) {
            Ok(true) => Ok(End::Kept),
            Ok(false) if fate.binned.load(Relaxed) => Ok(End::Binned),
            Ok(false) => Ok(End::Gone),
            Err(e) if [ERROR_CANCELLED.to_hresult(), COPYENGINE_E_USER_CANCELLED].contains(&e.code()) => Ok(End::Kept),
            Err(e) => Err(e),
        }
    }

    /// Devuelve si se ha parado a medias.
    fn perform(&self, fate: &Arc<Fate>, how: FILEOPERATION_FLAGS) -> Result<bool> {
        unsafe {
            let all: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            all.SetOperationFlags(how)?;
            all.SetOwnerWindow(self.owner)?;
            all.DeleteItem(&self.item, &IFileOperationProgressSink::from(Watch(fate.clone())))?;
            all.PerformOperations()?;
            Ok(all.GetAnyOperationsAborted()?.as_bool())
        }
    }
}

/// Lo que admite la Papelera del disco en el que está algo. Nada si Windows aún no lo ha decidido:
/// entonces ya preguntará.
fn capacity(path: &HSTRING) -> Option<u64> {
    let (mut root, mut volume) = ([0u16; 261], [0u16; 64]);
    unsafe {
        GetVolumePathNameW(path, &mut root).ok()?;
        GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).ok()?;
    }
    // `\\?\Volume{…}\`
    let volume = String::from_utf16_lossy(&volume);
    let id = &volume[volume.find('{')?..=volume.find('}')?];
    let key = wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{id}"));
    let (mut most, mut long) = (0u32, 4u32);
    let to = Some((&raw mut most).cast());
    let read = unsafe {
        let key = PCWSTR(key.as_ptr());
        RegGetValueW(HKEY_CURRENT_USER, key, w!("MaxCapacity"), RRF_RT_REG_DWORD, None, to, Some(&mut long))
    };
    read.is_ok().then_some((most as u64) << 20)
}

/// Lo que Windows dice de un borrado.
#[derive(Default)]
struct Fate {
    /// Solo se quería saber qué haría: se le para antes de que borre nada.
    trial: bool,
    recycles: AtomicBool,
    binned: AtomicBool,
}

#[implement(IFileOperationProgressSink)]
struct Watch(Arc<Fate>);

type Item<'a> = Ref<'a, IShellItem>;

impl IFileOperationProgressSink_Impl for Watch_Impl {
    fn PreDeleteItem(&self, how: u32, _: Item) -> Result<()> {
        self.0.recycles.store(how & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0, Relaxed);
        if self.0.trial { Err(E_ABORT.into()) } else { Ok(()) }
    }
    fn PostDeleteItem(&self, _: u32, _: Item, _: HRESULT, binned: Item) -> Result<()> {
        self.0.binned.store(binned.is_some(), Relaxed);
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Item, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Item) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Así Windows no cambia nada de una ruta.
    fn exact(path: &Path) -> PathBuf {
        format!(r"\\?\{}", path.display()).into()
    }

    /// Windows quita los puntos y los espacios del final: pedirle que borre «raro.» borraba «raro».
    #[test]
    fn no_se_borra_otra_cosa_con_casi_el_mismo_nombre() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = std::env::temp_dir().join(format!("tessera-papelera-{}", std::process::id()));
        let doomed = |p: &Path| Doomed::new(HWND::default(), HSTRING::from(p)).is_ok();
        for (good, bad) in [("raro", "raro."), ("raro", "raro "), ("nota.txt", "nota.txt. ."), (r"en\uno", r"en \uno")]
        {
            for name in [good, bad] {
                let path = exact(&dir.join(name));
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "x").unwrap();
            }
            assert!(doomed(&dir.join(good)), "{good}");
            assert!(!doomed(&dir.join(bad)), "{bad}");
        }
        std::fs::remove_dir_all(exact(&dir)).unwrap();
    }
}
