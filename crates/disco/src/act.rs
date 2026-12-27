//! Mandar algo a la Papelera. Lo hace otro proceso, que siempre pregunta antes. Desde aquí nada se
//! borra para siempre: si no puede ir, lo único que se ofrece es abrir su carpeta.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use tessera_app::programs::{self, How};
use tessera_app::trash::{Doomed, End, No};
use tessera_app::{frame, log, replace};
use tessera_core::disk::Guard;
use tessera_core::disk_view::{question, refusal};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Result};

const ORDER: &str = "--papelera";
/// Con este código termina el proceso si se ha borrado para siempre: Windows lo ofrece cuando ve que
/// al final no cabe.
const GONE: i32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    pub size: u64,
    /// Los archivos que lleva dentro, si es una carpeta.
    pub files: Option<u32>,
}

impl Target {
    pub fn parse(args: &[OsString]) -> Option<Target> {
        let [order, size, files, path] = args else { return None };
        let number = |s: &OsStr| s.to_str()?.parse().ok();
        let files = if files == "-" { None } else { Some(number(files)? as u32) };
        (order == ORDER).then_some(Target { path: path.into(), size: number(size)?, files })
    }

    fn args(&self) -> [OsString; 4] {
        let files = self.files.map_or("-".into(), |n| n.to_string());
        [ORDER.into(), self.size.to_string().into(), files.into(), self.path.clone().into()]
    }
}

/// Manda hacerlo y avisa cuando termina: en qué ha quedado, si se sabe.
pub fn start(target: Target, done: impl FnOnce(Target, End) + Send + 'static) {
    let body = move || {
        let args = target.args();
        let (code, _) = programs::errand(&args.each_ref().map(|a| a.as_os_str()));
        let end = match code {
            Some(0) => End::Binned,
            Some(GONE) => End::Gone,
            _ => End::Kept,
        };
        done(target, end);
    };
    let _ = std::thread::Builder::new().name("encargo".into()).spawn(body);
}

/// El trabajo de ese proceso. Devuelve con qué código termina.
pub fn run(t: &Target) -> i32 {
    match ask(t) {
        Ok(End::Binned) => 0,
        Ok(End::Kept) => 1,
        Ok(End::Gone) => GONE,
        Err(e) => {
            log::line(&format!("papelera: {}", e.message()));
            1
        }
    }
}

fn ask(t: &Target) -> Result<End> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
    let own = Doomed::new(programs::owner()?, HSTRING::from(t.path.as_path()))?;
    // Lo que Windows compara es lo que dice medir, aunque en el disco ocupe menos.
    let long = std::fs::metadata(&t.path).map_or(0, |m| if m.is_file() { m.len() } else { 0 });
    let name = t.path.file_name().unwrap_or(t.path.as_os_str()).to_string_lossy();
    let spanish = frame::settings().spanish;
    let yes = |text: &str| replace::say(text, MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK;
    let Some(no) = own.refused(t.size.max(long)) else {
        let go = yes(&question(&name, t.size, t.files, spanish));
        return if go { own.bin() } else { Ok(End::Kept) };
    };
    let most = if let No::Room(most) = no { Some(most) } else { None };
    if yes(&refusal(&name, t.size.max(long), most, spanish)) {
        programs::open_here(How::Folder, &t.path.to_string_lossy())?;
    }
    Ok(End::Kept)
}

/// Lo que no se ofrece borrar en este equipo.
pub fn guard() -> Guard {
    let place = |id: &GUID| unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        path
    };
    let all = |ids: &[GUID]| ids.iter().filter_map(place).collect::<Vec<_>>();
    // De los datos de los programas, los de Windows y los de las aplicaciones de la Tienda.
    let own = [
        (FOLDERID_LocalAppData, "Microsoft"),
        (FOLDERID_LocalAppData, "Packages"),
        (FOLDERID_RoamingAppData, "Microsoft"),
        (FOLDERID_LocalAppDataLow, "Microsoft"),
    ];
    let own = own.iter().filter_map(|(id, name)| place(id).map(|p| format!(r"{p}\{name}")));
    let closed = [FOLDERID_Windows, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_ProgramData];
    let kept = [
        FOLDERID_UserProfiles,
        FOLDERID_Profile,
        FOLDERID_Public,
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
        FOLDERID_OneDrive,
        FOLDERID_LocalAppData,
        FOLDERID_LocalAppDataLow,
        FOLDERID_RoamingAppData,
    ];
    Guard::new(all(&closed).into_iter().chain(own), all(&kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ni_lo_de_windows_ni_las_carpetas_de_cada_uno_se_ofrecen_borrar() {
        let g = guard();
        let at = |name: &str, rest: &str| format!("{}{rest}", std::env::var(name).unwrap());
        for no in [
            at("SystemRoot", ""),
            at("SystemRoot", r"\System32\drivers"),
            at("ProgramFiles", r"\Algo"),
            at("ProgramData", r"\Algo"),
            at("USERPROFILE", ""),
            at("USERPROFILE", r"\Desktop"),
            at("APPDATA", ""),
            at("APPDATA", r"\Microsoft\Windows"),
            at("LOCALAPPDATA", ""),
            at("LOCALAPPDATA", r"\Packages\Algo"),
        ] {
            assert!(!g.allows(&no), "{no}");
        }
        for yes in
            [at("USERPROFILE", r"\Desktop\viejo.zip"), at("LOCALAPPDATA", r"\Temp\algo"), r"D:\Juegos\uno".into()]
        {
            assert!(g.allows(&yes), "{yes}");
        }
    }

    #[test]
    fn lo_que_se_manda_borrar_va_y_vuelve() {
        for files in [None, Some(0), Some(1_234_567)] {
            let t = Target { path: r"D:\Copias\Ñandú 2019".into(), size: 45 << 30, files };
            assert_eq!(Target::parse(&t.args()), Some(t));
        }
        let args = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>();
        for bad in [
            &[r"D:\"][..],
            &["--papelera", r"D:\x"],
            &["--papelera", "x", "-", r"D:\x"],
            &["--papelera", "5", "x", r"D:\x"],
            &["--otra", "5", "-", r"D:\x"],
        ] {
            assert_eq!(Target::parse(&args(bad)), None, "{bad:?}");
        }
    }
}
