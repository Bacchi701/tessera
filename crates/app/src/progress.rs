//! Lo que Windows va contando mientras copia, mueve, cambia de nombre o borra archivos.

use crate::win;
use std::sync::Arc;
use windows::Win32::UI::Shell::*;
use windows::core::{HRESULT, PCWSTR, Ref, Result, implement};

/// Quien lo escucha.
pub trait Follow: Send + Sync {
    /// Windows va a empezar con una cosa. Al crear algo aún no la hay, y al borrar no va a ninguna carpeta. El nombre,
    /// solo si es nuevo, y `how` son las marcas de `TSF_…`. Con un error se para antes de tocarla.
    fn before(&self, how: u32, item: Option<&IShellItem>, to: Option<&IShellItem>, name: Option<String>) -> Result<()>;

    /// Ha acabado con ella, y así se llama ahora si está en alguna parte.
    fn after(&self, item: Option<&IShellItem>, code: HRESULT, new: Option<&IShellItem>);
}

/// Lo que hay que darle a Windows para que se lo cuente.
pub fn sink(to: Arc<dyn Follow>) -> IFileOperationProgressSink {
    Sink(to).into()
}

/// La ruta de una cosa, si está en un disco.
pub fn path(item: &IShellItem) -> Option<String> {
    unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.map(win::taken).ok()
}

#[implement(IFileOperationProgressSink)]
struct Sink(Arc<dyn Follow>);

type Item<'a> = Ref<'a, IShellItem>;

fn text(name: &PCWSTR) -> Option<String> {
    if name.is_null() { None } else { unsafe { name.to_string() }.ok().filter(|n| !n.is_empty()) }
}

impl Sink_Impl {
    fn done(&self, item: Item, code: HRESULT, new: Item) -> Result<()> {
        self.0.after(item.as_ref(), code, new.as_ref());
        Ok(())
    }
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreRenameItem(&self, how: u32, item: Item, name: &PCWSTR) -> Result<()> {
        self.0.before(how, item.as_ref(), None, text(name))
    }
    fn PostRenameItem(&self, _: u32, item: Item, _: &PCWSTR, code: HRESULT, new: Item) -> Result<()> {
        self.done(item, code, new)
    }
    fn PreMoveItem(&self, how: u32, item: Item, to: Item, name: &PCWSTR) -> Result<()> {
        self.0.before(how, item.as_ref(), to.as_ref(), text(name))
    }
    fn PostMoveItem(&self, _: u32, item: Item, _: Item, _: &PCWSTR, code: HRESULT, new: Item) -> Result<()> {
        self.done(item, code, new)
    }
    fn PreCopyItem(&self, how: u32, item: Item, to: Item, name: &PCWSTR) -> Result<()> {
        self.0.before(how, item.as_ref(), to.as_ref(), text(name))
    }
    fn PostCopyItem(&self, _: u32, item: Item, _: Item, _: &PCWSTR, code: HRESULT, new: Item) -> Result<()> {
        self.done(item, code, new)
    }
    fn PreDeleteItem(&self, how: u32, item: Item) -> Result<()> {
        self.0.before(how, item.as_ref(), None, None)
    }
    fn PostDeleteItem(&self, _: u32, item: Item, code: HRESULT, new: Item) -> Result<()> {
        self.done(item, code, new)
    }
    fn PreNewItem(&self, how: u32, to: Item, name: &PCWSTR) -> Result<()> {
        self.0.before(how, None, to.as_ref(), text(name))
    }
    fn PostNewItem(&self, _: u32, _: Item, _: &PCWSTR, _: &PCWSTR, _: u32, code: HRESULT, new: Item) -> Result<()> {
        self.0.after(None, code, new.as_ref());
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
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
