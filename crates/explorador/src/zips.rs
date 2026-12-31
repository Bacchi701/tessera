//! Los comprimidos. Windows sabe abrirlos como si fueran carpetas, y hacerlos con lo que tiene en «Enviar a».

use crate::shell::{Held, Ids};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use tessera_app::{programs, win};
use tessera_core::route;
use windows::Win32::Foundation::{E_INVALIDARG, HWND, POINTL, S_OK};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, IDropTarget};
use windows::Win32::System::SystemServices::{MK_LBUTTON, SFGAO_FOLDER};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, Interface, Result};

/// Quién abre los zip y quién todos los demás. Se les llama por su código: el tipo puede habérselo quedado un programa.
const ZIPS: GUID = GUID::from_u128(0xe88dcce0_b7b3_11d1_a9f0_00aa0060fa31);
const OTHERS: GUID = GUID::from_u128(0x0c1fd748_b888_443d_9ec3_ad7e22d48808);
/// Quién los hace.
const SENDS: GUID = GUID::from_u128(0x888dca60_fc0a_11cf_8f0f_00c04fd7d062);

/// Lo que se espera a que empiece a hacer uno. Lo hace en otro hilo, y si no llega a empezar no lo dice.
const BEGINS: Duration = Duration::from_secs(10);

/// Lo que lleva dentro uno, sin contar lo de sus carpetas.
pub fn inside(zip: &str) -> Result<Vec<IShellItem>> {
    let ids = Ids::new(&[zip.into()])?;
    let own = *ids.0.first().ok_or(E_INVALIDARG)?;
    let who = if route::ext(zip) == "zip" { &ZIPS } else { &OTHERS };
    let how = SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | SHCONTF_INCLUDEHIDDEN.0 | SHCONTF_INCLUDESUPERHIDDEN.0;
    let mut all = vec![];
    unsafe {
        let folder: IShellFolder = CoCreateInstance(who, None, CLSCTX_INPROC_SERVER)?;
        folder.cast::<IPersistFolder>()?.Initialize(own)?;
        let mut names = None;
        folder.EnumObjects(HWND::default(), how as u32, &mut names).ok()?;
        let mut one = [null_mut()];
        while names.as_ref().is_some_and(|n| n.Next(&mut one, None) == S_OK) {
            let item = SHCreateItemWithParent(Some(own), &folder, one[0]);
            ILFree(Some(one[0]));
            all.push(item?);
        }
    }
    Ok(all)
}

/// Cómo se llama una de esas cosas, y si es una carpeta.
pub fn name(item: &IShellItem) -> Result<(String, bool)> {
    let name = unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) }.map(win::taken)?;
    Ok((name, unsafe { item.GetAttributes(SFGAO_FOLDER) }?.contains(SFGAO_FOLDER)))
}

/// Hace uno con todo eso, y espera a que esté. Queda en la carpeta de lo primero, si se puede y la persona no lo para:
/// Windows no dice cómo le ha ido.
pub fn pack(paths: &[String]) -> Result<()> {
    let (held, mut how) = (Held::new()?, DROPEFFECT_COPY);
    unsafe {
        let data = Ids::new(paths)?.together()?;
        let to: IDropTarget = CoCreateInstance(&SENDS, None, CLSCTX_INPROC_SERVER)?;
        to.DragEnter(&data, MK_LBUTTON, POINTL::default(), &mut how)?;
        to.Drop(&data, MK_LBUTTON, POINTL::default(), &mut how)?;
    }
    // Va leyendo lo que se le ha dado, que es de este hilo.
    let start = Instant::now();
    while !held.is_busy() && start.elapsed() < BEGINS {
        programs::attend(1);
    }
    while held.is_busy() {
        programs::attend(50);
    }
    Ok(())
}
