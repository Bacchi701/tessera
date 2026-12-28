//! Lo que se pregunta con las ventanas de Windows: qué archivos se abren, dónde se guarda, con qué letra se
//! escribe, cómo son las hojas y con qué impresora. Cada pregunta la hace otro proceso que termina con ella,
//! porque cargan decenas de bibliotecas, y mientras tanto la ventana sigue viva.
//!
//! Lo que se le dice y lo que contesta no va en la orden, que la ve cualquiera.

use crate::print::{self, Job};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read, Write};
use tessera_app::{frame, log, programs, win};
use tessera_core::codec::Code;
use tessera_core::notes_menu::{code_name, codes};
use tessera_core::paper::Paper;
use tessera_core::text::Text;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::LOGFONTW;
use windows::Win32::System::ApplicationInstallationAndServicing::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WindowsProgramming::{
    ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, ACTCTX_FLAG_RESOURCE_NAME_VALID,
};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{BOOL, Error, HSTRING, Interface, PCSTR, PCWSTR, Result, s, w};

/// Con esta orden pregunta, delante de la ventana que se diga detrás.
pub const ORDER: &str = "--preguntar";
/// Los que casi siempre son texto. Los demás se ven eligiendo «todos».
const TEXTS: &str = "*.txt;*.log;*.md;*.csv;*.tsv;*.json;*.xml;*.yaml;*.yml;*.toml;*.ini;*.inf;*.cfg;*.conf;\
                     *.reg;*.bat;*.cmd;*.ps1;*.vbs;*.sh;*.html;*.htm;*.css;*.js;*.ts;*.py;*.rs;*.c;*.h;*.cpp;\
                     *.cs;*.java;*.php;*.lua;*.sql;*.srt;*.vtt;*.nfo";

/// La letra de la hoja.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub family: String,
    /// En puntos de imprenta.
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// Qué archivos se abren, empezando por una carpeta.
    Open {
        dir: Option<String>,
    },
    /// Dónde se guarda y cómo. `ansi` es la codificación de antes de Unicode de este equipo.
    Save {
        name: String,
        dir: Option<String>,
        code: Code,
        ansi: u16,
    },
    Font(Face),
    /// Cómo son las hojas.
    Paper(Paper),
    /// Con qué impresora, y se imprime. Detrás va el texto.
    Print(Job),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Open(Vec<String>),
    Save(String, Code),
    Font(Face),
    Paper(Paper),
    /// Ya se está imprimiendo. Lo acaba quien ha preguntado, aunque se cierre el bloc de notas.
    Printing,
}

/// Lo pregunta delante de una ventana, que mientras tanto no se puede usar, y avisa cuando se contesta. Sin
/// respuesta, es que no se ha querido dar.
pub fn start(ask: &Ask, text: Text, over: HWND, done: impl FnOnce(Option<Answer>) + Send + 'static) {
    let (over, ask) = ((over.0 as usize).to_string(), serde_json::to_vec(ask).unwrap_or_default());
    let body = move || {
        let tell = move |to: &mut std::process::ChildStdin| {
            to.write_all(&ask)?;
            to.write_all(b"\n")?;
            text.pieces(0..text.len()).try_for_each(|t| to.write_all(t.as_bytes()))
        };
        let out = programs::question(&[ORDER.as_ref(), over.as_ref()], tell);
        done(serde_json::from_slice(&out).ok());
    };
    let _ = std::thread::Builder::new().name("pregunta".into()).spawn(body);
}

/// El trabajo de ese proceso.
pub fn run(over: &str) {
    let over = HWND(over.parse::<usize>().unwrap_or_default() as _);
    let (mut said, mut text) = (vec![], String::new());
    let mut from = std::io::stdin().lock();
    let heard = from.read_until(b'\n', &mut said).and_then(|_| from.read_to_string(&mut text));
    let (Ok(_), Ok(ask)) = (heard, serde_json::from_slice(&said)) else { return };
    modern();
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok();
    let done = ready.and_then(|_| match ask {
        Ask::Open { dir } => open(over, dir.as_deref()).map(|paths| answer(&Answer::Open(paths))),
        Ask::Save { name, dir, code, ansi } => {
            save(over, &name, dir.as_deref(), code, ansi).map(|(path, code)| answer(&Answer::Save(path, code)))
        }
        Ask::Font(face) => font(over, &face).map(|f| answer(&Answer::Font(f))),
        Ask::Paper(paper) => print::setup(over, &paper).map(|p| answer(&Answer::Paper(p))),
        Ask::Print(job) => print::print(over, &job, text, || answer(&Answer::Printing)),
    });
    match done {
        // Cerrarla sin contestar no es un fallo.
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => {
            log::line(&format!("bloc de notas: no se pudo preguntar: {}", e.message()));
        }
        _ => {}
    }
}

fn answer(a: &Answer) {
    let _ = std::io::stdout().write_all(&serde_json::to_vec(a).unwrap_or_default());
    programs::answered();
}

/// Con los botones y los campos de ahora: si no se pide, en las ventanas de antes salen los de Windows 95. Lo
/// pide solo quien pregunta, con el permiso que lleva dentro una biblioteca de Windows.
fn modern() {
    let dir = win::windows_dir().join("System32");
    let (dir, source) = (HSTRING::from(dir.as_path()), HSTRING::from(dir.join("shell32.dll").as_path()));
    let ask = ACTCTXW {
        cbSize: size_of::<ACTCTXW>() as u32,
        dwFlags: ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID,
        lpSource: PCWSTR(source.as_ptr()),
        lpAssemblyDirectory: PCWSTR(dir.as_ptr()),
        lpResourceName: PCWSTR(124 as _),
        ..Default::default()
    };
    unsafe {
        if let Ok(new) = CreateActCtxW(&ask) {
            let _ = ActivateActCtx(Some(new), &mut 0);
        }
    }
}

/// Las ventanas de antes están en una biblioteca que solo le hace falta a quien pregunta. Con ella en la lista
/// del programa la cargaría siempre el bloc de notas.
///
/// # Safety
/// `T` debe ser un puntero a función con la firma exacta de la que se llama así.
pub unsafe fn old<T: Copy>(name: PCSTR) -> Result<T> {
    unsafe { win::optional(w!("comdlg32.dll"), name) }.ok_or_else(|| E_NOTIMPL.into())
}

pub fn say(es: &'static str, en: &'static str) -> HSTRING {
    if frame::settings().spanish { es } else { en }.into()
}

/// Las dos clases de archivos que se pueden ver, y cuál de ellas primero. Empieza en una carpeta, si está, o
/// en la última en la que se estuvo.
fn prepare(ask: &IFileDialog, texts: (HSTRING, &str), is_text: bool, dir: Option<&str>) -> Result<()> {
    let all = say("Todos los archivos", "All files");
    let spec = HSTRING::from(texts.1);
    let kinds = [
        COMDLG_FILTERSPEC { pszName: PCWSTR(texts.0.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) },
        COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: w!("*.*") },
    ];
    unsafe {
        ask.SetFileTypes(&kinds)?;
        ask.SetFileTypeIndex(if is_text { 1 } else { 2 })?;
        // Para la primera vez. Si no, enseñaría la carpeta de trabajo, que es la de Windows.
        if let Ok(own) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_Documents, KF_FLAG_DEFAULT, None) {
            let _ = ask.SetDefaultFolder(&own);
        }
        if let Some(Ok(at)) = dir.map(|d| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(d), None)) {
            let _ = ask.SetFolder(&at);
        }
    }
    Ok(())
}

fn path_of(item: &IShellItem) -> Result<String> {
    unsafe {
        let path = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let out = String::from_utf16_lossy(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(out)
    }
}

fn open(over: HWND, dir: Option<&str>) -> Result<Vec<String>> {
    unsafe {
        let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        prepare(&ask, (say("Archivos de texto", "Text files"), TEXTS), true, dir)?;
        ask.SetOptions(ask.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT)?;
        ask.Show(Some(over))?;
        let all = ask.GetResults()?;
        (0..all.GetCount()?).map(|i| path_of(&all.GetItemAt(i)?)).collect()
    }
}

/// Lo que se añade a la ventana de guardar.
const GROUP: u32 = 1;
const CODES: u32 = 2;

fn save(over: HWND, name: &str, dir: Option<&str>, code: Code, ansi: u16) -> Result<(String, Code)> {
    unsafe {
        let ask: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let is_text = name.is_empty() || name.to_lowercase().ends_with(".txt");
        prepare(&ask, (say("Documentos de texto (*.txt)", "Text documents (*.txt)"), "*.txt"), is_text, dir)?;
        ask.SetOptions(ask.GetOptions()? | FOS_FORCEFILESYSTEM)?;
        // Con «todos» no se añade: se guarda con el nombre que se escriba.
        ask.SetDefaultExtension(w!("txt"))?;
        ask.SetFileName(&HSTRING::from(name))?;
        let (all, spanish) = (codes(ansi, code), frame::settings().spanish);
        let more: IFileDialogCustomize = ask.cast()?;
        more.StartVisualGroup(GROUP, &say("Codificación:", "Encoding:"))?;
        more.AddComboBox(CODES)?;
        for (i, c) in all.iter().enumerate() {
            more.AddControlItem(CODES, i as u32, &HSTRING::from(code_name(*c, spanish)))?;
        }
        more.SetSelectedControlItem(CODES, all.iter().position(|c| *c == code).unwrap_or(0) as u32)?;
        more.EndVisualGroup()?;
        more.MakeProminent(GROUP)?;
        ask.Show(Some(over))?;
        let code = all.get(more.GetSelectedControlItem(CODES)? as usize).copied().unwrap_or(code);
        Ok((path_of(&ask.GetResult()?)?, code))
    }
}

/// Las de antes de estas no dicen nada si se cierran sin contestar.
pub fn refused() -> Error {
    let why = unsafe { old::<unsafe extern "system" fn() -> COMMON_DLG_ERRORS>(s!("CommDlgExtendedError")) };
    match why.map(|why| unsafe { why() }.0) {
        Ok(0) => ERROR_CANCELLED.to_hresult().into(),
        Ok(n) => Error::new(E_FAIL, format!("CommDlgExtendedError {n:#x}")),
        Err(e) => e,
    }
}

fn font(over: HWND, now: &Face) -> Result<Face> {
    unsafe {
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let gdi = write.GetGdiInterop()?;
        let mut face = LOGFONTW { lfWeight: now.weight.into(), lfItalic: now.italic.into(), ..Default::default() };
        // Esa ventana no entiende de familias con muchos gruesos: cada uno tiene su nombre.
        if let Ok(own) = find(&write, now) {
            let _ = gdi.ConvertFontToLOGFONT(&own, &mut face, &mut BOOL(0));
        }
        face.lfHeight = -(now.size * GetDpiForSystem() as f32 / 72.0).round() as i32;
        let mut ask = CHOOSEFONTW {
            lStructSize: size_of::<CHOOSEFONTW>() as u32,
            hwndOwner: over,
            lpLogFont: &mut face,
            // Solo las que se pueden dibujar a cualquier tamaño, y sin las que van de arriba abajo.
            Flags: CF_INITTOLOGFONTSTRUCT | CF_FORCEFONTEXIST | CF_TTONLY | CF_NOVERTFONTS | CF_NOSCRIPTSEL,
            ..Default::default()
        };
        let show: unsafe extern "system" fn(*mut CHOOSEFONTW) -> BOOL = old(s!("ChooseFontW"))?;
        if !show(&mut ask).as_bool() {
            return Err(refused());
        }
        let own = gdi.CreateFontFromLOGFONT(&face)?;
        let names = own.GetFontFamily()?.GetFamilyNames()?;
        let (mut at, mut is_there) = (0, BOOL(0));
        names.FindLocaleName(w!("en-us"), &mut at, &mut is_there)?;
        let at = if is_there.as_bool() { at } else { 0 };
        let mut name = vec![0; names.GetStringLength(at)? as usize + 1];
        names.GetString(at, &mut name)?;
        name.pop();
        Ok(Face {
            family: String::from_utf16_lossy(&name),
            size: ask.iPointSize as f32 / 10.0,
            weight: own.GetWeight().0 as u16,
            italic: own.GetStyle() != DWRITE_FONT_STYLE_NORMAL,
        })
    }
}

fn find(write: &IDWriteFactory, f: &Face) -> Result<IDWriteFont> {
    unsafe {
        let mut all = None;
        write.GetSystemFontCollection(&mut all, false)?;
        let all = all.ok_or(E_FAIL)?;
        let (mut at, mut is_there) = (0, BOOL(0));
        all.FindFamilyName(&HSTRING::from(&f.family), &mut at, &mut is_there)?;
        let style = if f.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let weight = DWRITE_FONT_WEIGHT(f.weight.into());
        is_there.ok()?;
        all.GetFontFamily(at)?.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style)
    }
}
