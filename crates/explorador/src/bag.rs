//! Algo que trae otro programa y aún no es ningún archivo, para las pruebas: en su mano está cómo dar cada cosa, y no
//! darla.
#![allow(dead_code)]

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tessera_app::clipboard::{self, Block};
use tessera_app::drag::kind;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY};
use windows::Win32::System::Com::StructuredStorage::StgCreateDocfile;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Shell::*;
use windows::core::{BOOL, HRESULT, PCWSTR, Ref, Result, implement, w};

/// Cómo da lo que lleva dentro una cosa.
#[derive(Clone, Copy)]
pub enum How {
    Folder,
    /// En memoria, con tantos bytes de más.
    Block(usize),
    /// A trozos como mucho así de largos, y lo que tarda en dar cada uno.
    Parts(usize, Duration),
    /// A trozos, y al llegar a tantos bytes falla.
    Breaks(usize),
    /// Con otras dentro, como los correos de Outlook.
    Storage,
    /// Dice que la tiene y no la da.
    Never,
}

#[derive(Clone)]
pub struct Thing {
    pub name: String,
    pub what: Vec<u8>,
    pub how: How,
    /// Dice cómo es y cuánto ocupa.
    pub is_sized: bool,
    /// De cuándo dice que es.
    pub when: Option<FILETIME>,
}

impl Thing {
    pub fn new(name: &str, what: impl AsRef<[u8]>, how: How) -> Self {
        Self { name: name.into(), what: what.as_ref().into(), how, is_sized: true, when: None }
    }
}

#[implement(IDataObject)]
#[derive(Default)]
pub struct Bag {
    pub things: Vec<Thing>,
    /// Lo que lleva además, con el nombre de su clase.
    pub others: Vec<(u16, Vec<u8>)>,
    /// Lo que da a quien se lo pide, pero sin decir que lo lleva.
    pub quiet: Vec<(u16, Vec<u8>)>,
    /// Los archivos que dice que lleva, y cuándo los da.
    pub later: Option<(Instant, Vec<String>)>,
    /// Ya no lo tiene nadie.
    pub is_free: Arc<AtomicBool>,
}

impl Drop for Bag {
    fn drop(&mut self) {
        self.is_free.store(true, Relaxed);
    }
}

fn medium(tymed: TYMED, u: STGMEDIUM_0) -> STGMEDIUM {
    STGMEDIUM { tymed: tymed.0 as u32, u, pUnkForRelease: ManuallyDrop::new(None) }
}

fn block(all: &[u8]) -> STGMEDIUM {
    let mut own = HGLOBAL::default();
    Block::new(all.len(), all.iter().copied()).unwrap().pass(|m| {
        own = m;
        true
    });
    medium(TYMED_HGLOBAL, STGMEDIUM_0 { hGlobal: own })
}

impl Bag {
    pub fn of(things: &[Thing]) -> Self {
        let mut own = Self::default();
        own.things = things.to_vec();
        own
    }

    /// Con algo más de esa clase.
    pub fn with(mut self, name: PCWSTR, what: &[u8]) -> Self {
        self.others.push((kind(name), what.into()));
        self
    }

    fn notes(&self) -> Vec<u8> {
        let mut out = (self.things.len() as u32).to_le_bytes().to_vec();
        for t in &self.things {
            let mut d = FILEDESCRIPTORW { dwFlags: FD_UNICODE.0 as u32, ..Default::default() };
            let mut name = [0; MAX_PATH as usize];
            t.name.encode_utf16().zip(&mut name).for_each(|(u, to)| *to = u);
            d.cFileName = name;
            // Quien no dice cómo es puede dejar ahí cualquier cosa.
            d.dwFileAttributes = FILE_ATTRIBUTE_DIRECTORY.0;
            if t.is_sized {
                d.dwFlags |= (FD_FILESIZE.0 | FD_ATTRIBUTES.0) as u32;
                d.nFileSizeLow = t.what.len() as u32;
                if !matches!(t.how, How::Folder) {
                    d.dwFileAttributes = FILE_ATTRIBUTE_READONLY.0;
                }
            }
            if let Some(when) = t.when {
                d.dwFlags |= FD_WRITESTIME.0 as u32;
                d.ftLastWriteTime = when;
            }
            // SAFETY: son números y letras, uno detrás de otro.
            out.extend(unsafe { std::slice::from_raw_parts((&raw const d).cast::<u8>(), size_of_val(&d)) });
        }
        out
    }

    fn give(&self, t: &Thing) -> Result<STGMEDIUM> {
        let parts = |most, wait, until| {
            // Lo da como lo daría quien lo acaba de escribir, sin volver al principio.
            let own = Parts { at: AtomicUsize::new(t.what.len()), all: t.what.clone(), most, wait, until };
            Ok(medium(TYMED_ISTREAM, STGMEDIUM_0 { pstm: ManuallyDrop::new(Some(own.into())) }))
        };
        match t.how {
            How::Folder | How::Never => Err(E_FAIL.into()),
            How::Block(more) => Ok(block(&[t.what.clone(), vec![b'?'; more]].concat())),
            How::Parts(most, wait) => parts(most, wait, usize::MAX),
            How::Breaks(until) => parts(1000, Duration::ZERO, until),
            How::Storage => unsafe {
                let how = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
                let own = StgCreateDocfile(PCWSTR::null(), how | STGM_DELETEONRELEASE, None)?;
                let inside = own.CreateStream(w!("dentro"), how, 0, 0)?;
                inside.Write(t.what.as_ptr().cast(), t.what.len() as u32, None).ok()?;
                Ok(medium(TYMED_ISTORAGE, STGMEDIUM_0 { pstg: ManuallyDrop::new(Some(own)) }))
            },
        }
    }

    fn kinds(&self) -> Vec<(u16, TYMED)> {
        let some = TYMED(TYMED_HGLOBAL.0 | TYMED_ISTREAM.0 | TYMED_ISTORAGE.0);
        let things = [(kind(CFSTR_FILEDESCRIPTORW), TYMED_HGLOBAL), (kind(CFSTR_FILECONTENTS), some)];
        let others = self.others.iter().map(|o| (o.0, TYMED_HGLOBAL));
        let files = self.later.iter().map(|_| (CF_HDROP.0, TYMED_HGLOBAL));
        things.into_iter().take(if self.things.is_empty() { 0 } else { 2 }).chain(others).chain(files).collect()
    }
}

impl IDataObject_Impl for Bag_Impl {
    fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
        let f = unsafe { &*f };
        if let Some((_, all)) = self.others.iter().chain(&self.quiet).find(|o| o.0 == f.cfFormat) {
            return Ok(block(all));
        }
        match f.cfFormat {
            n if n == kind(CFSTR_FILEDESCRIPTORW) && !self.things.is_empty() => Ok(block(&self.notes())),
            n if n == kind(CFSTR_FILECONTENTS) => self.give(self.things.get(f.lindex as usize).ok_or(DV_E_LINDEX)?),
            n if n == CF_HDROP.0 => match &self.later {
                Some((when, paths)) if Instant::now() > *when => Ok(block(&clipboard::files_as(paths))),
                _ => Err(DV_E_FORMATETC.into()),
            },
            _ => Err(DV_E_FORMATETC.into()),
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
        let f = unsafe { &*f };
        let is = |(n, tymed): &(u16, TYMED)| *n == f.cfFormat && tymed.0 as u32 & f.tymed != 0;
        if self.kinds().iter().any(is) { S_OK } else { DV_E_FORMATETC }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
        let one = |(n, tymed): (u16, TYMED)| FORMATETC { tymed: tymed.0 as u32, ..tessera_app::drag::shape(n) };
        let all: Vec<_> = self.kinds().into_iter().map(one).collect();
        unsafe { SHCreateStdEnumFmtEtc(&all) }
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

#[implement(IStream)]
struct Parts {
    all: Vec<u8>,
    at: AtomicUsize,
    most: usize,
    wait: Duration,
    until: usize,
}

impl ISequentialStream_Impl for Parts_Impl {
    fn Read(&self, to: *mut c_void, room: u32, many: *mut u32) -> HRESULT {
        std::thread::sleep(self.wait);
        let at = self.at.load(Relaxed);
        if at >= self.until {
            return STG_E_READFAULT;
        }
        let some = &self.all[at..];
        let some = &some[..some.len().min(room as usize).min(self.most)];
        unsafe {
            std::ptr::copy_nonoverlapping(some.as_ptr(), to.cast(), some.len());
            if !many.is_null() {
                *many = some.len() as u32;
            }
        }
        self.at.store(at + some.len(), Relaxed);
        if some.len() < room as usize { S_FALSE } else { S_OK }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Parts_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let start = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.at.load(Relaxed),
            _ => self.all.len(),
        };
        let at = (start as i64 + by).clamp(0, self.all.len() as i64);
        self.at.store(at as usize, Relaxed);
        if !now.is_null() {
            unsafe { *now = at as u64 };
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Stat(&self, _: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}
