//! Archivos que el ratón lleva de una ventana a otra, con lo que trae Windows para eso. La otra puede ser de
//! cualquier programa.
//!
//! Lo que llega pasa por los métodos de [`Program`](crate::frame::Program) que empiezan en
//! [`enter`](crate::frame::Program::enter). Si es para moverlo lo mueve el programa: a quien lo trae nunca se le
//! dice que lo borre. Y al revés: diga lo que diga quien lo reciba, aquí no se borra nada.
//!
//! Puede que aún no sean archivos: la imagen de una página, algo de un comprimido, algo de la Papelera. Entonces no
//! hay rutas, y al soltarlo llega un [`Loose`].
//!
//! Lo que solo entienden las ventanas de un mismo programa, como una pestaña, va aparte: [`tug`].

use crate::board::{self, Picture};
use crate::clipboard::{self, Block};
use crate::{copies, frame, log, win};
use std::cell::{Cell, OnceCell, RefCell};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tessera_core::deeds::is_binned;
use tessera_core::drag::{Fate, Held, Load};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject};
use windows::Win32::System::Com::Marshal::CoMarshalInterface;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, HSTRING, Interface, PCWSTR, Ref, Result, implement, w};

/// Lo que espera la ventana, al cerrarse, a quien esté leyendo aún algo que salió de ella.
const PATIENCE: Duration = Duration::from_secs(10);

thread_local! {
    /// Quien pinta la imagen de lo que se lleva cuando pasa por encima de la ventana.
    static HELPER: OnceCell<Option<IDropTargetHelper>> = const { OnceCell::new() };
    /// Lo que pasa ahora por encima.
    static GUEST: RefCell<Option<Guest>> = const { RefCell::new(None) };
    /// Lo que se ha soltado y no ha llegado a su sitio, si quien lo trajo no se ha quedado esperando.
    static DEBTS: RefCell<Vec<Debt>> = const { RefCell::new(vec![]) };
    /// Lo que se está llevando desde esta misma ventana.
    static OWN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    /// Lo que pasa ahora por encima no son archivos, sino algo de una ventana como esta.
    static KIN: Cell<bool> = const { Cell::new(false) };
    /// Dónde está el puntero contando desde la esquina de la [`Card`], en píxeles.
    static HOLD: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// Por dónde iba el puntero la última vez que se le dijo a la ventana de debajo que pasa por ella lo que se lleva
    /// con [`tug`], y dónde se ha soltado, si ya se ha soltado.
    static TOLD: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static LEFT: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}
/// Cuántos están leyendo algo que salió de aquí.
static READERS: AtomicUsize = AtomicUsize::new(0);

// -------------------------------------------------------------------- lo que se lleva

/// Cómo se pide una de las clases de cosas que se pueden llevar, para tenerla en memoria.
pub fn shape(kind: u16) -> FORMATETC {
    let (aspect, tymed) = (DVASPECT_CONTENT.0, TYMED_HGLOBAL.0 as u32);
    FORMATETC { cfFormat: kind, ptd: std::ptr::null_mut(), dwAspect: aspect, lindex: -1, tymed }
}

/// El número de una de esas clases, que las hay con nombre.
pub fn kind(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

/// Dice que lo lleva, aunque puede que aún no lo dé.
pub fn has(data: &IDataObject, kind: u16) -> bool {
    unsafe { data.QueryGetData(&shape(kind)) == S_OK }
}

/// Con esto a uno, quien lo trae pide que no se lea nada junto al puntero.
fn mute() -> u16 {
    kind(w!("DisableDragText"))
}

/// Lo que da de una clase, si está todo en memoria.
pub fn block(data: &IDataObject, kind: u16) -> Option<Vec<u8>> {
    let mut m = unsafe { data.GetData(&shape(kind)) }.ok()?;
    let is_block = m.tymed == TYMED_HGLOBAL.0 as u32;
    let all = is_block.then(|| clipboard::bytes_in(unsafe { m.u.hGlobal }));
    unsafe { ReleaseStgMedium(&mut m) };
    all
}

/// Un número que tenga apuntado.
pub fn number(data: &IDataObject, kind: u16) -> Option<u32> {
    block(data, kind)?.first_chunk().map(|n| u32::from_le_bytes(*n))
}

/// Le apunta algo. Dice si se ha podido, que hay quien no lo admite.
fn put(data: &IDataObject, kind: u16, bytes: &[u8]) -> bool {
    let set = |memory| {
        let u = STGMEDIUM_0 { hGlobal: memory };
        let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u, pUnkForRelease: ManuallyDrop::new(None) };
        unsafe { data.SetData(&shape(kind), &m, true) }.is_ok()
    };
    Block::new(bytes.len(), bytes.iter().copied()).is_some_and(|b| b.pass(set))
}

/// Los archivos que lleva. Si es otra cosa, ninguno.
pub fn files(data: &IDataObject) -> Vec<String> {
    let Ok(mut m) = (unsafe { data.GetData(&shape(CF_HDROP.0)) }) else { return vec![] };
    let is_list = m.tymed == TYMED_HGLOBAL.0 as u32;
    let all = if is_list { clipboard::files_of(HDROP(unsafe { m.u.hGlobal }.0)) } else { vec![] };
    unsafe { ReleaseStgMedium(&mut m) };
    all.into_iter().map(|p| copies::long(p).to_string_lossy().into_owned()).collect()
}

/// Los archivos que lleva, y si lo que lleva hay que sacarlo de donde está para que sea alguno.
fn gist(data: &IDataObject) -> (Vec<String>, bool) {
    let (paths, is_item) = (files(data), || has(data, kind(CFSTR_SHELLIDLIST)));
    let is_loose = match paths.is_empty() {
        // Los navegadores no dicen la ruta de lo que se descarga hasta que se ha descargado.
        true => has(data, kind(CFSTR_FILEDESCRIPTORW)) || has(data, CF_HDROP.0) || is_item(),
        // En la Papelera cada cosa está con otro nombre, y solo Windows sabe devolverle el suyo.
        false => paths.iter().any(|p| is_binned(p)) && is_item(),
    };
    (if is_loose { vec![] } else { paths }, is_loose)
}

/// Cambia lo que se lee junto al puntero. Quien no lo admite se queda con el puntero de siempre.
fn tell(data: &IDataObject, fate: Option<&Fate>) {
    let mut all = DROPDESCRIPTION { r#type: DROPIMAGE_INVALID, ..Default::default() };
    if let Some(f) = fate {
        let line = |text: &str| {
            let mut out = [0; 260];
            // El último se queda a cero, que es como acaba.
            out[..259].iter_mut().zip(text.encode_utf16()).for_each(|(to, unit)| *to = unit);
            out
        };
        all.r#type = if f.moves { DROPIMAGE_MOVE } else { DROPIMAGE_COPY };
        (all.szMessage, all.szInsert) = (line(f.says), line(&f.name));
    }
    // SAFETY: son números uno detrás de otro, sin huecos.
    let bytes = unsafe { std::slice::from_raw_parts((&raw const all).cast::<u8>(), size_of_val(&all)) };
    put(data, kind(CFSTR_DROPDESCRIPTION), bytes);
}

// -------------------------------------------------------------------- recibir

/// Desde ahora se le pueden soltar archivos encima a una ventana de [`frame`], que es de este hilo.
pub fn receive(h: HWND) {
    let target = IDropTarget::from(Target(win::id(h)));
    if let Err(e) = unsafe { OleInitialize(None).and_then(|()| RegisterDragDrop(h, &target)) } {
        log::line(&format!("no se le pueden soltar archivos: {}", e.message()));
    }
}

/// Lo que pasa por encima de la ventana.
struct Guest {
    data: IDataObject,
    /// Lo que se le va a contar al programa en cuanto pueda atenderlo.
    load: Option<Load>,
    is_loose: bool,
    /// Lo que pasaría si se soltara donde está. Es lo que se lee junto al puntero.
    fate: Option<Fate>,
    /// Venía pidiendo que no se leyera nada. El Explorador de Windows lo pide para cuando se pasa por encima de él, y
    /// se va así a las demás ventanas.
    is_mute: bool,
}

/// Lo que se ha soltado y aún no es ningún archivo.
pub struct Loose(pub IDataObject);

impl Loose {
    /// Para dárselo a otro proceso, que lo abre con `CoUnmarshalInterface`: puede tardar lo que tarde en descargarse.
    pub fn pack(&self) -> Option<Vec<u8>> {
        let own = unsafe { SHCreateMemStream(None) }?;
        let (near, once) = (MSHCTX_LOCAL.0 as u32, MSHLFLAGS_NORMAL.0 as u32);
        let mut long = 0;
        unsafe {
            CoMarshalInterface(&own, &IDataObject::IID, &self.0, near, None, once).ok()?;
            own.Seek(0, STREAM_SEEK_CUR, Some(&mut long)).ok()?;
            own.Seek(0, STREAM_SEEK_SET, None).ok()?;
            let mut out = vec![0; long as usize];
            own.Read(out.as_mut_ptr().cast(), long as u32, None).ok().ok()?;
            Some(out)
        }
    }
}

/// Lo que se soltó, mientras se lleva a su sitio. Quien lo trajo lo tiene que conservar hasta que se le diga.
struct Debt {
    n: u64,
    data: IDataObject,
    aside: Option<IDataObjectAsyncCapability>,
    /// Lo que se le dirá que se ha hecho.
    effect: DROPEFFECT,
}

impl Debt {
    fn pay(self) {
        put(&self.data, kind(CFSTR_PERFORMEDDROPEFFECT), &self.effect.0.to_le_bytes());
        if let Some(a) = self.aside {
            let _ = unsafe { a.EndOperation(S_OK, None, self.effect.0) };
        }
    }
}

/// Se lo dice a quienes trajeron algo que ya está en su sitio. Devuelve si había alguno.
pub(crate) fn settle() -> bool {
    if DEBTS.with_borrow(Vec::is_empty) {
        return false;
    }
    let done: Vec<_> = DEBTS.with_borrow_mut(|all| all.extract_if(.., |d| !frame::is_landing(d.n)).collect());
    let has_some = !done.is_empty();
    done.into_iter().for_each(Debt::pay);
    has_some
}

/// La ventana se cierra: se acaba con lo que otros programas tienen a medias con ella.
pub(crate) fn finish() {
    let end = Instant::now() + PATIENCE;
    let is_read = || READERS.load(Relaxed) > 0 && Instant::now() < end;
    frame::stay_while(|| is_read() || !DEBTS.with_borrow(Vec::is_empty));
}

fn helper(f: impl FnOnce(&IDropTargetHelper) -> Result<()>) {
    let new = || unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
    HELPER.with(|h| h.get_or_init(new).as_ref().map(f));
}

fn held(keys: MODIFIERKEYS_FLAGS) -> Held {
    let has = |k| keys.contains(k);
    Held { ctrl: has(MK_CONTROL), shift: has(MK_SHIFT), alt: has(MODIFIERKEYS_FLAGS(MK_ALT)) }
}

/// La clase de lo que se pasan las ventanas de un mismo programa, que se llama como ellas.
fn kin(h: isize) -> u16 {
    kind(PCWSTR(HSTRING::from(win::class(win::hwnd(h))).as_ptr()))
}

/// Un sitio de la pantalla, en la ventana.
fn inside(at: &POINTL, w: &frame::Window) -> (i32, i32) {
    (at.x - w.origin().0, at.y - w.origin().1)
}

#[implement(IDropTarget)]
struct Target(isize);

impl Target {
    /// Qué pasaría si se soltara ahí.
    fn look(keys: MODIFIERKEYS_FLAGS, at: &POINTL) -> DROPEFFECT {
        // Mientras se le pregunta al programa no hay ninguno: al decírselo a otro proceso puede volver a pasar por aquí.
        let Some(mut g) = GUEST.take() else { return DROPEFFECT_NONE };
        let fate = frame::with_program(|p, w| {
            if let Some(load) = g.load.take() {
                p.enter(load, w);
            }
            p.over(inside(at, w), held(keys), w)
        });
        // Si la ventana está ocupada, lo de antes.
        if let Some(fate) = fate.filter(|f| *f != g.fate) {
            tell(&g.data, fate.as_ref());
            g.fate = fate;
        }
        let effect = match &g.fate {
            Some(f) if f.moves => DROPEFFECT_MOVE,
            Some(_) => DROPEFFECT_COPY,
            None => DROPEFFECT_NONE,
        };
        GUEST.set(Some(g));
        effect
    }

    /// Lo mismo, con lo que es de una ventana como esta. Sin sitio, se va.
    fn pass(at: Option<&POINTL>) -> DROPEFFECT {
        let stays = frame::with_program(|p, w| p.pass(at.map(|at| inside(at, w)), w));
        if stays == Some(true) { DROPEFFECT_MOVE } else { DROPEFFECT_NONE }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let (data, may) = (data.ok()?.clone(), unsafe { *effect });
        KIN.set(has(&data, kin(self.0)));
        if KIN.get() {
            unsafe { *effect = Target::pass(Some(at)) };
            return Ok(());
        }
        let (paths, is_loose) = OWN.with_borrow(Clone::clone).map_or_else(|| gist(&data), |own| (own, false));
        let (copies, moves) = (may.contains(DROPEFFECT_COPY), may.contains(DROPEFFECT_MOVE));
        let load = Some(Load { paths, is_loose, copies, moves, asks: keys.contains(MK_RBUTTON) });
        let is_mute = number(&data, mute()).is_some_and(|n| n != 0);
        if is_mute {
            put(&data, mute(), &0u32.to_le_bytes());
        }
        GUEST.set(Some(Guest { data: data.clone(), load, is_loose, fate: None, is_mute }));
        let does = Target::look(keys, at);
        helper(|h| unsafe { h.DragEnter(win::hwnd(self.0), &data, &POINT { x: at.x, y: at.y }, does) });
        unsafe { *effect = does };
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        if KIN.get() {
            unsafe { *effect = Target::pass(Some(at)) };
            return Ok(());
        }
        let does = Target::look(keys, at);
        helper(|h| unsafe { h.DragOver(&POINT { x: at.x, y: at.y }, does) });
        unsafe { *effect = does };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if KIN.take() {
            Target::pass(None);
            return Ok(());
        }
        if let Some(g) = GUEST.take() {
            tell(&g.data, None);
            if g.is_mute {
                // Se deja como estaba.
                put(&g.data, mute(), &1u32.to_le_bytes());
            }
        }
        frame::with_program(|p, w| p.off(w));
        helper(|h| unsafe { h.DragLeave() });
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if KIN.take() {
            let data = data.ok()?;
            // Se lo da la otra ventana, y mientras contesta esta tiene que poder atender a quien la llame.
            let all = block(data, kin(self.0)).unwrap_or_default();
            let stays = frame::with_program(|p, w| {
                let stays = p.adopt(&all, inside(at, w), w);
                if stays {
                    w.to_front();
                }
                stays
            });
            let does = if stays == Some(true) { DROPEFFECT_MOVE } else { DROPEFFECT_NONE };
            put(data, kind(CFSTR_PERFORMEDDROPEFFECT), &does.0.to_le_bytes());
            unsafe { *effect = does };
            return Ok(());
        }
        let does = Target::look(keys, at);
        let (data, own) = (data.ok()?.clone(), OWN.with_borrow(Clone::clone));
        let is_loose = GUEST.take().is_some_and(|g| g.is_loose);
        helper(|h| unsafe { h.Drop(&data, &POINT { x: at.x, y: at.y }, does) });
        let is_own = own.is_some();
        let (paths, loose) = match own {
            Some(paths) => (paths, None),
            // Para pedírselo aquí habría que esperar a que lo tenga.
            None if is_loose => (vec![], Some(Loose(data.clone()))),
            // Quien los saca de un archivo comprimido no los tiene hasta ahora, y antes daba otra ruta.
            None => (files(&data), None),
        };
        let n = frame::with_program(|p, w| {
            w.to_front();
            p.land(paths, loose, inside(at, w), held(keys), w)
        });
        let n = n.flatten();
        // Lo que se mueve lo mueve el programa: a quien lo trajo se le dice que no queda nada por hacer.
        let done = if n.is_some() && does == DROPEFFECT_COPY { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        unsafe { *effect = done };
        let Some(n) = n.filter(|_| !is_own) else { return Ok(()) };
        let aside = data
            .cast::<IDataObjectAsyncCapability>()
            .ok()
            .filter(|a| unsafe { a.GetAsyncMode().is_ok_and(|on| on.as_bool()) && a.StartOperation(None).is_ok() });
        let (waits, debt) = (aside.is_none(), Debt { n, data, aside, effect: done });
        if waits {
            // En cuanto se vuelva puede borrarlos.
            frame::stay_while(|| frame::is_landing(n));
            debt.pay();
        } else {
            DEBTS.with_borrow_mut(|all| all.push(debt));
        }
        Ok(())
    }
}

// -------------------------------------------------------------------- llevar

/// La imagen que acompaña al puntero, y dónde está él contando desde su esquina, en píxeles.
pub struct Sign {
    pub picture: Picture,
    pub at: (i32, i32),
}

/// Lo que se lleva, que es el objeto de Windows con algo más: dice que se puede leer sin prisa. Sin eso la ventana se
/// queda parada hasta que quien lo recibe acaba de copiarlo.
#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Parcel {
    own: Whole,
    is_read: AtomicBool,
}

struct Whole(IDataObject);

// SAFETY: solo se usa en el hilo de la ventana. Lo que piden otros programas, Windows lo pide desde ahí.
unsafe impl Send for Whole {}
unsafe impl Sync for Whole {}

impl Parcel {
    fn read(&self, on: bool) {
        if self.is_read.swap(on, Relaxed) != on {
            if on {
                READERS.fetch_add(1, Relaxed)
            } else {
                READERS.fetch_sub(1, Relaxed)
            };
        }
    }
}

impl Drop for Parcel {
    fn drop(&mut self) {
        self.read(false);
    }
}

impl IDataObject_Impl for Parcel_Impl {
    fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
        unsafe { self.own.0.GetData(f) }
    }
    fn GetDataHere(&self, f: *const FORMATETC, m: *mut STGMEDIUM) -> Result<()> {
        unsafe { self.own.0.GetDataHere(f, m) }
    }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
        unsafe { self.own.0.QueryGetData(f) }
    }
    fn GetCanonicalFormatEtc(&self, f: *const FORMATETC, to: *mut FORMATETC) -> HRESULT {
        unsafe { self.own.0.GetCanonicalFormatEtc(f, to) }
    }
    fn SetData(&self, f: *const FORMATETC, m: *const STGMEDIUM, gives: BOOL) -> Result<()> {
        unsafe { self.own.0.SetData(f, m, gives.as_bool()) }
    }
    fn EnumFormatEtc(&self, way: u32) -> Result<IEnumFORMATETC> {
        unsafe { self.own.0.EnumFormatEtc(way) }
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

impl IDataObjectAsyncCapability_Impl for Parcel_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn GetAsyncMode(&self) -> Result<BOOL> {
        Ok(true.into())
    }
    fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
        self.read(true);
        Ok(())
    }
    fn InOperation(&self) -> Result<BOOL> {
        Ok(self.is_read.load(Relaxed).into())
    }
    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> Result<()> {
        self.read(false);
        Ok(())
    }
}

/// Lleva unos archivos con el ratón hasta donde se suelten, y no vuelve hasta entonces: se llama desde
/// [`outside`](crate::frame::Window::outside). Quien los reciba es quien los copia, o quien los mueve si `moves`.
pub fn carry(h: isize, paths: Vec<String>, moves: bool, sign: Option<Sign>) {
    if !is_held() {
        return;
    }
    let done = parcel(&paths).and_then(|data| {
        if let Some(sign) = sign {
            dress(&data, sign);
        }
        let may = DROPEFFECT_COPY | DROPEFFECT_LINK | if moves { DROPEFFECT_MOVE } else { DROPEFFECT_NONE };
        OWN.set(Some(paths));
        let done = unsafe { SHDoDragDrop(Some(win::hwnd(h)), &data, None, may) };
        OWN.set(None);
        done
    });
    if let Err(e) = done {
        log::line(&format!("no se pudo arrastrar: {}", e.message()));
    }
}

/// En qué queda lo que se lleva con [`tug`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Se lo ha quedado una ventana.
    Taken,
    /// Se ha soltado en ese sitio de la pantalla, y ahí no se lo queda ninguna.
    Dropped((i32, i32)),
    /// Se ha dejado.
    Cancelled,
}

/// Lleva con el ratón algo que solo entienden las ventanas como `h`, que lo reciben por
/// [`pass`](crate::frame::Program::pass) y [`adopt`](crate::frame::Program::adopt), y no vuelve hasta que se suelta: se
/// llama desde [`outside`](crate::frame::Window::outside). Si no `goes_anywhere`, donde no se lo quede ninguna lo dice
/// el puntero.
pub fn tug(h: isize, all: &[u8], sign: Option<Sign>, goes_anywhere: bool) -> End {
    if !is_held() {
        // De un tirón, y ya se ha soltado.
        return End::Dropped(win::pointer());
    }
    let done = unsafe { SHCreateDataObject::<_, IDataObject>(None, None, None) }.and_then(|data| {
        if !put(&data, kin(h), all) {
            return Err(E_OUTOFMEMORY.into());
        }
        let card = Card::new(sign.as_ref())?;
        let hand = IDropSource::from(Hand { card: win::id(card.0), goes_anywhere });
        let mut effect = DROPEFFECT_NONE;
        let how = unsafe { DoDragDrop(&data, &hand, DROPEFFECT_MOVE, &mut effect) };
        how.ok()?;
        // Otro programa puede decir que lo mueve sin saber qué es.
        let is_taken = number(&data, kind(CFSTR_PERFORMEDDROPEFFECT)) == Some(DROPEFFECT_MOVE.0);
        Ok(match how {
            DRAGDROP_S_DROP if is_taken => End::Taken,
            DRAGDROP_S_DROP => End::Dropped(LEFT.get().unwrap_or_else(win::pointer)),
            _ => End::Cancelled,
        })
    });
    done.unwrap_or_else(|e| {
        log::line(&format!("no se pudo llevar a otra ventana: {}", e.message()));
        End::Cancelled
    })
}

/// La tarjeta que va con el puntero. La que pone Windows solo se ve encima de las ventanas que la pintan, y esta en
/// todas partes. El ratón pasa a través de ella.
struct Card(HWND);

impl Card {
    /// Sin dibujo no se ve.
    fn new(sign: Option<&Sign>) -> Result<Self> {
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let own = Some(win::instance());
        let h = unsafe { CreateWindowExW(ex, w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, own, None)? };
        HOLD.set(sign.map_or((0, 0), |s| s.at));
        TOLD.set(None);
        LEFT.set(None);
        unsafe {
            if let Some(s) = sign {
                let dc = CreateCompatibleDC(None);
                let before = SelectObject(dc, s.picture.bitmap.into());
                let _ = board::give(h, dc, s.picture.size, None);
                SelectObject(dc, before);
                let _ = DeleteDC(dc);
            }
            SetTimer(Some(h), 1, USER_TIMER_MINIMUM, Some(Self::tick));
        }
        Ok(Self(h))
    }

    /// La pone donde esté el puntero.
    fn follow(h: HWND) {
        let ((x, y), hold) = (win::pointer(), HOLD.get());
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = unsafe { SetWindowPos(h, None, x - hold.0, y - hold.1, 0, 0, how) };
    }

    /// Encima de las ventanas que no reciben nada, Windows no avisa de cada movimiento.
    unsafe extern "system" fn tick(h: HWND, _: u32, _: usize, _: u32) {
        Self::follow(h);
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Quien lleva algo con [`tug`]: decide cuándo se acaba y mueve la tarjeta.
#[implement(IDropSource)]
struct Hand {
    card: isize,
    goes_anywhere: bool,
}

impl IDropSource_Impl for Hand_Impl {
    /// Llega con cada aviso del ratón o del teclado, y de vez en cuando. Si sigue, se le dice a la ventana de debajo.
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.contains(MK_RBUTTON) {
            return DRAGDROP_S_CANCEL;
        }
        if LEFT.get().is_some() {
            return DRAGDROP_S_DROP;
        }
        let at = unsafe { GetMessagePos() };
        let at = Some((i32::from(at as i16), i32::from((at >> 16) as i16)));
        let was = TOLD.replace(at);
        if keys.contains(MK_LBUTTON) {
            return S_OK;
        }
        // Windows avisa a menudo de que se ha soltado antes que del movimiento que llevó hasta ahí, y para saber si la
        // ventana de debajo se lo queda vale lo que contestó la última vez. Si aún no sabe dónde está, se le dice antes.
        LEFT.set(at);
        if was == at { DRAGDROP_S_DROP } else { S_OK }
    }

    /// Llega cuando contesta la ventana de debajo.
    fn GiveFeedback(&self, effect: DROPEFFECT) -> HRESULT {
        Card::follow(win::hwnd(self.card));
        if effect == DROPEFFECT_NONE && !self.goes_anywhere {
            return DRAGDROP_S_USEDEFAULTCURSORS;
        }
        frame::Pointer::Arrow.show();
        S_OK
    }
}

/// Sigue apretado el botón. Si se acaba de soltar, el aviso puede estar esperando todavía.
fn is_held() -> bool {
    let is_down = |k: i32| unsafe { GetKeyState(k) } < 0;
    let waits = |m| unsafe { PeekMessageW(&mut MSG::default(), None, m, m, PM_NOREMOVE) }.as_bool();
    [VK_LBUTTON, VK_RBUTTON].iter().any(|k| is_down(k.0.into())) && ![WM_LBUTTONUP, WM_RBUTTONUP].into_iter().any(waits)
}

fn parcel(paths: &[String]) -> Result<IDataObject> {
    let own: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
    if !put(&own, CF_HDROP.0, &clipboard::files_as(paths)) {
        return Err(E_OUTOFMEMORY.into());
    }
    Ok(Parcel { own: Whole(own), is_read: AtomicBool::new(false) }.into())
}

/// Le pone la imagen que acompaña al puntero. Sin ella se lleva igual.
fn dress(data: &IDataObject, Sign { picture, at }: Sign) {
    let (size, bitmap) = (picture.size, picture.into_bitmap());
    let image = SHDRAGIMAGE {
        sizeDragImage: SIZE { cx: size.0, cy: size.1 },
        ptOffset: POINT { x: at.0, y: at.1 },
        hbmpDragImage: bitmap,
        crColorKey: COLORREF(u32::MAX),
    };
    let done = unsafe {
        let h: Result<IDragSourceHelper2> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER);
        h.and_then(|h| {
            // Al lado se lee lo que pasaría al soltarlo.
            h.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32)?;
            h.InitializeFromBitmap(&image, data)
        })
    };
    if done.is_err() {
        let _ = unsafe { DeleteObject(bitmap.into()) };
    }
}
