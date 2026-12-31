//! Imprimir y configurar la página. Las letras las coloca DirectWrite, como en la ventana, y a la impresora
//! se le dan una a una por donde siempre: así vale cualquiera.

use crate::dialogs::{Face, old, refused, say};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;
use tessera_app::letters::{Letters, Setter};
use tessera_app::{region, win};
use tessera_core::geom::Rect;
use tessera_core::page::Typist;
use tessera_core::paper::{About, INCH, Paper, Sheets, line};
use tessera_core::text::Text;
use tessera_core::ui::Font;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory, IDWriteFontFace, IDWriteGdiInterop,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, HRESULT, HSTRING, Interface, PCWSTR, Result, s, w};

/// Las partes de una pulgada que hay en un punto.
const SCALE: f32 = INCH as f32 / 96.0;
/// La última hoja que se puede pedir. Cuántas hay no se sabe hasta que se reparte el texto.
const LAST: u32 = 99_999;
/// Las letras que se le dan a la impresora de una vez, y los tipos distintos que se guardan preparados.
const MANY: usize = 1000;
const FONTS: usize = 64;

/// Lo que se imprime. El texto va aparte, que puede ser muy largo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub name: String,
    pub face: Face,
    pub paper: Paper,
    /// Lo que está elegido, si hay algo.
    pub picked: Option<Range<usize>>,
}

/// Una impresora lista para dibujar en ella.
struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// Lo que se ha elegido en la ventana de imprimir.
struct Choice {
    dc: Dc,
    /// De qué hoja a cuál. Sin nada, todas.
    sheets: Vec<(u32, u32)>,
    only_picked: bool,
}

/// Pregunta con qué impresora y lo imprime. `answered`, cuando la ventana ya se ha cerrado.
pub fn print(over: HWND, job: &Job, mut text: String, answered: impl FnOnce()) -> Result<()> {
    let choice = choose(over, job)?;
    answered();
    if let Some(own) = job.picked.clone().filter(|_| choice.only_picked) {
        text = text.get(own).unwrap_or_default().to_owned();
    }
    let done = press(choice.dc.0, job, &Text::new(text), &choice.sheets, PCWSTR::null());
    if let Err(e) = &done
        && ![ERROR_CANCELLED, ERROR_PRINT_CANCELLED].map(|e| e.to_hresult()).contains(&e.code())
    {
        let text = say("No se ha podido imprimir.", "Could not print.");
        let text = HSTRING::from(format!("{}\n\n{}", text.to_string_lossy(), e.message()));
        let owner = unsafe { IsWindow(Some(over)) }.as_bool().then_some(over);
        unsafe { MessageBoxW(owner, &text, w!("Tessera"), MB_ICONWARNING | MB_SETFOREGROUND) };
    }
    done.map(|_| ())
}

fn choose(over: HWND, job: &Job) -> Result<Choice> {
    type Show = unsafe extern "system" fn(*mut PRINTDLGEXW) -> HRESULT;
    unsafe {
        let show: Show = old(s!("PrintDlgExW"))?;
        let mut usual = Usual::new(&job.paper)?;
        let mut ranges = [PRINTPAGERANGE { nFromPage: 1, nToPage: 1 }; 16];
        let mut ask = PRINTDLGEXW {
            lStructSize: size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: over,
            hDevMode: usual.mode,
            hDevNames: usual.names,
            Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOCURRENTPAGE,
            nMaxPageRanges: ranges.len() as u32,
            lpPageRanges: ranges.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: LAST,
            nCopies: 1,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        if job.picked.is_none() {
            ask.Flags |= PD_NOSELECTION;
        }
        let done = show(&mut ask).ok();
        // La ventana los puede haber cambiado por otros.
        (usual.mode, usual.names) = (ask.hDevMode, ask.hDevNames);
        let dc = Dc(ask.hDC);
        done?;
        if ask.dwResultAction != PD_RESULT_PRINT {
            return Err(ERROR_CANCELLED.to_hresult().into());
        }
        let ranges = &ranges[..(ask.nPageRanges as usize).min(ranges.len())];
        let sheets = if ask.Flags.contains(PD_PAGENUMS) { ranges } else { &[] };
        Ok(Choice {
            dc,
            sheets: sheets.iter().map(|r| (r.nFromPage, r.nToPage)).collect(),
            only_picked: ask.Flags.contains(PD_SELECTION),
        })
    }
}

/// La impresora de siempre, con ese papel.
struct Usual {
    mode: HGLOBAL,
    names: HGLOBAL,
}

impl Usual {
    fn new(paper: &Paper) -> Result<Self> {
        unsafe {
            let show: unsafe extern "system" fn(*mut PRINTDLGW) -> BOOL = old(s!("PrintDlgW"))?;
            let mut ask = PRINTDLGW {
                lStructSize: size_of::<PRINTDLGW>() as u32,
                Flags: PD_RETURNDEFAULT | PD_NOWARNING,
                ..Default::default()
            };
            // Si no hay ninguna, lo dirá la ventana que se abra.
            let _ = show(&mut ask);
            let own = Self { mode: ask.hDevMode, names: ask.hDevNames };
            own.with(|m| {
                if paper.kind > 0 {
                    // Con un nombre o unas medidas, el número no cuenta.
                    m.dmFields &= !(DM_FORMNAME | DM_PAPERLENGTH | DM_PAPERWIDTH);
                    m.dmFields |= DM_PAPERSIZE;
                    m.Anonymous1.Anonymous1.dmPaperSize = paper.kind;
                }
                if paper.kind > 0 || paper.wide {
                    m.dmFields |= DM_ORIENTATION;
                    let way = if paper.wide { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT };
                    m.Anonymous1.Anonymous1.dmOrientation = way as i16;
                }
            });
            Ok(own)
        }
    }

    /// Hace algo con lo que tiene puesto la impresora, si hay alguna.
    fn with<T>(&self, f: impl FnOnce(&mut DEVMODEW) -> T) -> Option<T> {
        // SAFETY: es memoria de este proceso, y mientras está cogida no se mueve.
        unsafe {
            let m = GlobalLock(self.mode).cast::<DEVMODEW>().as_mut()?;
            let done = f(m);
            let _ = GlobalUnlock(self.mode);
            Some(done)
        }
    }
}

impl Drop for Usual {
    fn drop(&mut self) {
        for own in [self.mode, self.names].into_iter().filter(|h| !h.is_invalid()) {
            let _ = unsafe { GlobalFree(Some(own)) };
        }
    }
}

/// Una orden a la impresora. Si falla, por qué.
fn sent(n: i32) -> Result<()> {
    if n > 0 { Ok(()) } else { Err(Error::from_thread()) }
}

/// Imprime las hojas que se pidan. `to` es un archivo, para no gastar papel. Devuelve cuántas.
fn press(dc: HDC, job: &Job, text: &Text, wanted: &[(u32, u32)], to: PCWSTR) -> Result<usize> {
    let done = pages(dc, job, text, wanted, to);
    match done {
        Ok(0) => {}
        Ok(_) => sent(unsafe { EndDoc(dc) })?,
        Err(_) => {
            let _ = unsafe { AbortDoc(dc) };
        }
    }
    done
}

fn pages(dc: HDC, job: &Job, text: &Text, wanted: &[(u32, u32)], to: PCWSTR) -> Result<usize> {
    let caps = |what| unsafe { GetDeviceCaps(Some(dc), what) };
    // En las hojas todo va en partes de pulgada, y cada impresora tiene sus puntos.
    let [across, down] = [caps(LOGPIXELSX), caps(LOGPIXELSY)].map(|n| n.max(1));
    let part = |what, dots| (i64::from(caps(what)) * i64::from(INCH) / i64::from(dots)) as i32;
    let size = (part(PHYSICALWIDTH, across), part(PHYSICALHEIGHT, down));
    let (x, y) = (part(PHYSICALOFFSETX, across), part(PHYSICALOFFSETY, down));
    let free = Rect::new(x, y, part(HORZRES, across), part(VERTRES, down));

    let f = &job.face;
    let font = Font { family: f.family.clone(), size: f.size * 96.0 / 72.0, weight: f.weight, italic: f.italic };
    let letters = Letters::whole()?;
    let setter = letters.setter(&font, SCALE);
    let (row, sheet) = (setter.row, job.paper.sheet(size, free, setter.row));
    let (wide, [time, date]) = (sheet.text.w as f32 / SCALE, region::now());
    let about = About { name: &job.name, date: &date, time: &time };
    let name = HSTRING::from(&job.name);
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(name.as_ptr()),
        lpszOutput: to,
        ..Default::default()
    };
    let mut pen = Pen::new(dc)?;
    let mut done = 0;
    for (n, strips) in (1u32..).zip(Sheets::new(text, &setter, wide, sheet.rows)) {
        if !wanted.is_empty() && !wanted.iter().any(|(from, to)| (*from..=*to).contains(&n)) {
            if wanted.iter().all(|(_, to)| *to < n) {
                break;
            }
            continue;
        }
        unsafe {
            if done == 0 {
                sent(StartDocW(dc, &info))?;
            }
            sent(StartPage(dc))?;
            SetMapMode(dc, MM_ANISOTROPIC);
            let _ = SetWindowExtEx(dc, INCH, INCH, None);
            let _ = SetViewportExtEx(dc, across, down, None);
            // La impresora empieza a contar donde puede pintar, y las hojas, en su esquina.
            let _ = SetViewportOrgEx(dc, -caps(PHYSICALOFFSETX), -caps(PHYSICALOFFSETY), None);
            SetTextAlign(dc, TA_BASELINE | TA_LEFT);
            SetBkMode(dc, TRANSPARENT);
        }
        letters.turn();
        for s in strips {
            let y = sheet.text.y + (s.to as i32 - s.rows.start as i32) * row;
            pen.write(&setter, &text.read(s.at), wide, s.rows, (sheet.text.x, y));
        }
        for (what, y) in [(&job.paper.header, sheet.header), (&job.paper.footer, sheet.footer)] {
            let Some(y) = y else { continue };
            for (side, part) in line(what, &about, n as usize).iter().enumerate().filter(|p| !p.1.is_empty()) {
                let laid = setter.lay(part, Some(wide));
                // Lo que no cabe se corta donde acaba su renglón.
                let left = if laid.rows() > 1 { 0.0 } else { (wide - laid.wide()).max(0.0) };
                let x = sheet.text.x + (left * SCALE * side as f32 / 2.0).round() as i32;
                pen.write(&setter, part, wide, 0..1, (x, y));
            }
        }
        sent(unsafe { EndPage(dc) })?;
        done += 1;
    }
    Ok(done)
}

/// Quien pone las letras en el papel, con un tipo de los de antes por cada uno de los de ahora.
struct Pen {
    dc: HDC,
    gdi: IDWriteGdiInterop,
    /// Cada tipo y tamaño. Se guarda el de ahora para que nadie más tenga su mismo sitio en la memoria.
    fonts: HashMap<(usize, i32), (IDWriteFontFace, HFONT)>,
}

impl Pen {
    fn new(dc: HDC) -> Result<Self> {
        let write: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        Ok(Self { dc, gdi: unsafe { write.GetGdiInterop() }?, fonts: HashMap::new() })
    }

    /// Escribe unos renglones de un texto. `at` es la esquina del texto entero.
    fn write(&mut self, s: &Setter, text: &str, wide: f32, rows: Range<usize>, at: (i32, i32)) {
        s.spell(text, Some(wide), rows, &mut |face, size, glyphs| self.put(face, size.round() as i32, glyphs, at));
    }

    fn put(&mut self, face: &IDWriteFontFace, size: i32, glyphs: &[(u16, i32, i32)], at: (i32, i32)) {
        self.take(face, size);
        // Las que están a la misma altura van juntas y de izquierda a derecha, se lean como se lean.
        let mut all = glyphs.to_vec();
        all.sort_by_key(|(_, x, y)| (*y, *x));
        for all in all.chunk_by(|a, b| a.2 == b.2).flat_map(|same| same.chunks(MANY)) {
            let ids: Vec<u16> = all.iter().map(|g| g.0).collect();
            let next = all.iter().skip(1).chain(all.last());
            let steps: Vec<i32> = all.iter().zip(next).map(|(a, b)| b.1 - a.1).collect();
            let (x, y) = (at.0 + all[0].1, at.1 + all[0].2);
            // SAFETY: de las dos listas hay tantos como se dice.
            let _ = unsafe {
                let ids = PCWSTR(ids.as_ptr());
                ExtTextOutW(self.dc, x, y, ETO_GLYPH_INDEX, None, ids, all.len() as u32, Some(steps.as_ptr()))
            };
        }
    }

    /// Escribe con ese tipo desde ahora.
    fn take(&mut self, face: &IDWriteFontFace, size: i32) {
        let key = (face.as_raw() as usize, size);
        if !self.fonts.contains_key(&key) {
            if self.fonts.len() >= FONTS {
                self.forget();
            }
            let mut f = LOGFONTW::default();
            let _ = unsafe { self.gdi.ConvertFontFaceToLOGFONT(face, &mut f) };
            (f.lfHeight, f.lfWidth) = (-size, 0);
            self.fonts.insert(key, (face.clone(), unsafe { CreateFontIndirectW(&f) }));
        }
        unsafe { SelectObject(self.dc, self.fonts[&key].1.into()) };
    }

    fn forget(&mut self) {
        unsafe {
            SelectObject(self.dc, GetStockObject(SYSTEM_FONT));
            for (_, (_, font)) in self.fonts.drain() {
                let _ = DeleteObject(font.into());
            }
        }
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        self.forget();
    }
}

/// Lo que se añade a la ventana de configurar la página, y lo que se escribe en ello.
struct Lines {
    texts: [String; 2],
    fields: [HWND; 2],
}

/// Pregunta cómo son las hojas.
pub fn setup(over: HWND, now: &Paper) -> Result<Paper> {
    unsafe {
        let show: unsafe extern "system" fn(*mut PAGESETUPDLGW) -> BOOL = old(s!("PageSetupDlgW"))?;
        let mut usual = Usual::new(now)?;
        // En lo que se mida aquí: centésimas de milímetro o milésimas de pulgada.
        let (unit, per) = match region::is_metric() {
            true => (PSD_INHUNDREDTHSOFMILLIMETERS, 100.0),
            false => (PSD_INTHOUSANDTHSOFINCHES, 1000.0 / 25.4),
        };
        let [left, top, right, bottom] = now.margins.map(|mm| (mm * per).round() as i32);
        let mut lines = Lines { texts: [now.header.clone(), now.footer.clone()], fields: Default::default() };
        let mut ask = PAGESETUPDLGW {
            lStructSize: size_of::<PAGESETUPDLGW>() as u32,
            hwndOwner: over,
            hDevMode: usual.mode,
            hDevNames: usual.names,
            Flags: PSD_MARGINS | PSD_ENABLEPAGESETUPHOOK | unit,
            rtMargin: RECT { left, top, right, bottom },
            lCustData: LPARAM(&raw mut lines as isize),
            lpfnPageSetupHook: Some(hook),
            ..Default::default()
        };
        let done = show(&mut ask).as_bool();
        (usual.mode, usual.names) = (ask.hDevMode, ask.hDevNames);
        if !done {
            return Err(refused());
        }
        let r = ask.rtMargin;
        let (kind, way) = usual
            .with(|m| (m.Anonymous1.Anonymous1.dmPaperSize, m.Anonymous1.Anonymous1.dmOrientation))
            .unwrap_or((now.kind, if now.wide { DMORIENT_LANDSCAPE as i16 } else { 0 }));
        let [header, footer] = lines.texts;
        let margins = [r.left, r.top, r.right, r.bottom].map(|v| v as f32 / per);
        Ok(Paper { kind, wide: way == DMORIENT_LANDSCAPE as i16, margins, header, footer }.tidy())
    }
}

/// Lo que mide en píxeles algo de esa ventana, que cuenta en partes de sus letras.
fn span(dlg: HWND, x: i32, y: i32, w: i32, h: i32) -> RECT {
    let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    let _ = unsafe { MapDialogRect(dlg, &mut r) };
    r
}

/// Dónde está algo dentro de una ventana.
fn within(dlg: HWND, h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
        MapWindowPoints(None, Some(dlg), std::slice::from_raw_parts_mut((&raw mut r).cast::<POINT>(), 2));
    }
    r
}

/// Le hace sitio al encabezado y al pie, y se queda con lo que se escriba al aceptar.
unsafe extern "system" fn hook(dlg: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> usize {
    unsafe {
        if msg == WM_INITDIALOG {
            let lines = (*(lp.0 as *const PAGESETUPDLGW)).lCustData.0;
            SetWindowLongPtrW(dlg, GWLP_USERDATA, lines);
            add(dlg, &mut *(lines as *mut Lines));
        } else if msg == WM_COMMAND
            && wp.0 & 0xFFFF == IDOK.0 as usize
            && let Some(lines) = (GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut Lines).as_mut()
        {
            lines.texts = lines.fields.map(win::title);
        }
    }
    0
}

/// Los dos campos van entre lo que ya hay y los botones, que bajan con la orilla de la ventana.
unsafe fn add(dlg: HWND, lines: &mut Lines) {
    /// Lo que ocupa cada renglón.
    const ROW: i32 = 18;
    unsafe {
        let Ok(ok) = GetDlgItem(Some(dlg), IDOK.0) else { return };
        let (line, foot) = (within(dlg, ok).top, span(dlg, 0, 0, 0, 3 * ROW - 2).bottom);
        let mut child = GetWindow(dlg, GW_CHILD);
        while let Ok(h) = child {
            let r = within(dlg, h);
            if r.top >= line {
                let _ = SetWindowPos(h, None, r.left, r.top + foot, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            child = GetWindow(h, GW_HWNDNEXT);
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(dlg, &mut r);
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(dlg, None, 0, 0, r.right - r.left, r.bottom - r.top + foot, flags);

        let font = WPARAM(SendMessageW(dlg, WM_GETFONT, None, None).0 as usize);
        let make = |class: PCWSTR, text: &HSTRING, style: WINDOW_STYLE, more: WINDOW_EX_STYLE, r: RECT| {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let style = style | WS_CHILD | WS_VISIBLE;
            let new =
                CreateWindowExW(more, class, text, style, r.left, line + r.top, w, h, Some(dlg), None, None, None);
            let new = new.unwrap_or_default();
            SendMessageW(new, WM_SETFONT, Some(font), None);
            // Justo antes de los botones, que es por donde pasa el tabulador.
            let last = GetWindow(ok, GW_HWNDPREV).ok();
            let _ = SetWindowPos(new, last, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            new
        };
        let names = [say("&Encabezado:", "&Header:"), say("&Pie:", "&Footer:")];
        for (i, name) in names.iter().enumerate() {
            let y = i as i32 * ROW;
            make(w!("Static"), name, WINDOW_STYLE(0), WINDOW_EX_STYLE(0), span(dlg, 8, y + 2, 52, 9));
            let style = WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
            let text = HSTRING::from(&lines.texts[i]);
            lines.fields[i] = make(w!("Edit"), &text, style, WS_EX_CLIENTEDGE, span(dlg, 62, y, 170, 13));
            SendMessageW(lines.fields[i], EM_SETLIMITTEXT, Some(WPARAM(200)), None);
        }
        let keys = say(
            "&&f nombre, &&p página, &&d fecha, &&t hora. &&l, &&c y &&r: izquierda, centro y derecha.",
            "&&f name, &&p page, &&d date, &&t time. &&l, &&c and &&r: left, center and right.",
        );
        make(w!("Static"), &keys, WINDOW_STYLE(0), WINDOW_EX_STYLE(0), span(dlg, 8, 2 * ROW, 226, 16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn job(name: &str) -> Job {
        let face = Face { family: "Consolas".into(), size: 11.0, weight: 400, italic: false };
        let paper =
            Paper { header: "&lA la izquierda&c&f&r&d".into(), footer: "Página &p".into(), ..Paper::default() };
        Job { name: name.into(), face, paper, picked: None }
    }

    /// La que trae Windows, que escribe un archivo en lugar de gastar papel. En algún equipo puede faltar.
    fn printer() -> Option<Dc> {
        let dc = unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), None, None) };
        (!dc.is_invalid()).then_some(Dc(dc))
    }

    /// Lo que ha quedado escrito, cuando la cola termine.
    fn written(path: &std::path::Path) -> Vec<u8> {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let all = std::fs::read(path).unwrap_or_default();
            if all.trim_ascii_end().ends_with(b"%%EOF") {
                return all;
            }
            assert!(Instant::now() < end, "{} bytes", all.len());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Cuántas hojas tiene uno de esos archivos.
    fn sheets(all: &[u8]) -> usize {
        let is_page = |w: &&[u8]| w.starts_with(b"/Type /Page") && !w.starts_with(b"/Type /Pages");
        all.windows(12).filter(is_page).count()
    }

    #[test]
    fn se_imprime_lo_que_se_pide() {
        let Some(dc) = printer() else { return println!("sin impresora con la que probar") };
        let dir = std::env::temp_dir();
        let some = "El veloz murciélago hindú comía feliz cardillo y kiwi, y la cigüeña tocaba el saxofón.\r\n\
                    \tuna\tdos\t\ttres\r\n日本語の文章です。 😀 a שלום עולם b عربي c\r\n\r\n";
        let text: String = (1..=60).map(|n| format!("{n}. {some}")).collect();
        let text = Text::new(text);
        let print = |name: &str, wanted: &[(u32, u32)]| {
            let path = dir.join(format!("tessera-{name}.pdf"));
            let _ = std::fs::remove_file(&path);
            let to = HSTRING::from(path.as_path());
            let start = Instant::now();
            let n = press(dc.0, &job(&format!("{name}.txt")), &text, wanted, PCWSTR(to.as_ptr())).unwrap();
            println!("{name}: {n} hojas en {:?}", start.elapsed());
            (n, path)
        };
        // 300 renglones, y en una hoja caben unos 50.
        let (n, path) = print("impreso-todo", &[]);
        assert!((5..9).contains(&n), "{n}");
        assert_eq!(sheets(&written(&path)), n);
        let (two, path) = print("impreso-dos", &[(2, 2), (4, 4), (90, 99)]);
        assert_eq!((two, sheets(&written(&path))), (2, 2));
        // Si no hay ninguna de esas, no se manda nada.
        let (none, path) = print("impreso-nada", &[(90, 99)]);
        assert_eq!((none, path.exists()), (0, false));
    }

    #[test]
    fn el_papel_que_se_pide_llega_a_la_impresora() {
        let wide = Paper { kind: 11, wide: true, ..Paper::default() };
        let read = |u: &Usual| {
            u.with(|m| unsafe { (m.Anonymous1.Anonymous1.dmPaperSize, m.Anonymous1.Anonymous1.dmOrientation) })
        };
        let got = Usual::new(&wide).unwrap();
        println!("{:?}", read(&got));
        assert!(read(&got).is_none_or(|got| got == (11, DMORIENT_LANDSCAPE as i16)));
        assert!(
            read(&Usual::new(&Paper { wide: false, ..wide }).unwrap())
                .is_none_or(|got| got.1 == DMORIENT_PORTRAIT as i16)
        );
    }
}
