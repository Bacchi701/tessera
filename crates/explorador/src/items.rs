//! Las cosas de un disco como las entiende Windows. Se le da lo que ya se sabe de ellas para que no vuelva a buscarlo,
//! que con mil archivos son segundos.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use tessera_app::progress;
use tessera_core::route;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CreateBindCtx, IBindCtx};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Result, implement};

/// Cómo es lo que hay en una ruta. Nada si no hay nada o no se deja mirar, y entonces Windows dice por qué.
pub fn bits(path: &str) -> Option<FILE_FLAGS_AND_ATTRIBUTES> {
    let bits = unsafe { GetFileAttributesW(&HSTRING::from(route::long(path))) };
    (bits != INVALID_FILE_ATTRIBUTES).then_some(FILE_FLAGS_AND_ATTRIBUTES(bits))
}

/// Las que se van a dar a Windows de una vez.
pub struct Items {
    ctx: IBindCtx,
    own: IFileSystemBindData,
    /// Las carpetas en las que están o a las que van, y cómo las llama Windows.
    folders: HashMap<String, (IShellItem, String)>,
}

impl Items {
    /// Con COM iniciado en este hilo.
    pub fn new() -> Result<Self> {
        let own: IFileSystemBindData = Known(Mutex::default()).into();
        unsafe {
            let ctx = CreateBindCtx(0)?;
            ctx.RegisterObjectParam(STR_FILE_SYS_BIND_DATA, &own)?;
            Ok(Self { ctx, own, folders: HashMap::new() })
        }
    }

    /// Una carpeta, y la ruta que le da Windows, que puede escribirla de otra manera.
    pub fn folder(&mut self, path: &str) -> Result<&(IShellItem, String)> {
        if !self.folders.contains_key(path) {
            let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }?;
            let called = progress::path(&item).unwrap_or_else(|| path.into());
            self.folders.insert(path.into(), (item, called));
        }
        Ok(&self.folders[path])
    }

    /// Cualquiera de las que están, con la ruta que le va a dar Windows.
    pub fn of(&mut self, path: &str) -> Result<(IShellItem, String)> {
        let (Some(up), Some(data)) = (route::parent(path), data(path)) else { return self.folder(path).cloned() };
        let (folder, called) = self.folder(up)?.clone();
        let name = route::name(path);
        unsafe {
            self.own.SetFindData(&data)?;
            Ok((SHCreateItemFromRelativeName(&folder, &HSTRING::from(name), &self.ctx)?, route::join(&called, name)))
        }
    }
}

fn data(path: &str) -> Option<WIN32_FIND_DATAW> {
    let (path, mut d) = (HSTRING::from(route::long(path)), WIN32_FILE_ATTRIBUTE_DATA::default());
    unsafe { GetFileAttributesExW(&path, GetFileExInfoStandard, (&raw mut d).cast()) }.ok()?;
    Some(WIN32_FIND_DATAW {
        dwFileAttributes: d.dwFileAttributes,
        ftCreationTime: d.ftCreationTime,
        ftLastAccessTime: d.ftLastAccessTime,
        ftLastWriteTime: d.ftLastWriteTime,
        nFileSizeHigh: d.nFileSizeHigh,
        nFileSizeLow: d.nFileSizeLow,
        ..Default::default()
    })
}

/// Lo que se sabe de la que se está preparando.
#[implement(IFileSystemBindData)]
struct Known(Mutex<WIN32_FIND_DATAW>);

impl IFileSystemBindData_Impl for Known_Impl {
    fn SetFindData(&self, from: *const WIN32_FIND_DATAW) -> Result<()> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = unsafe { *from };
        Ok(())
    }

    fn GetFindData(&self, to: *mut WIN32_FIND_DATAW) -> Result<()> {
        unsafe { *to = *self.0.lock().unwrap_or_else(PoisonError::into_inner) };
        Ok(())
    }
}
