//! Lo que sabe Windows de un archivo: lo que mide una foto, lo que dura un vídeo, de quién es una canción. Se lo pregunta a
//! quien entiende de cada tipo, que puede ser otro programa: por eso lo hace [`portraits`](crate::portraits).

use tessera_app::win;
use tessera_core::browse_facts::{Fact, tidy};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::{PKEY_PropList_InfoTip, PKEY_PropList_PreviewDetails};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyDescription, IPropertyDescriptionList, PDFF_DEFAULT};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
use windows::core::{HSTRING, Result};

/// Lo que se ve de cada tipo en el panel de detalles de Windows, y lo que sale al dejar el ratón encima.
const LISTS: [PROPERTYKEY; 2] = [PKEY_PropList_PreviewDetails, PKEY_PropList_InfoTip];

/// Todo lo que cuenta de ese. Lo que no se pueda leer no está.
pub fn of(path: &str) -> Vec<Fact> {
    let item: Result<IShellItem2> = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) };
    let all = item.map(|item| LISTS.iter().flat_map(|list| read(&item, list).unwrap_or_default()).collect());
    all.map(tidy).unwrap_or_default()
}

fn read(item: &IShellItem2, list: &PROPERTYKEY) -> Result<Vec<Fact>> {
    let list: IPropertyDescriptionList = unsafe { item.GetPropertyDescriptionList(list) }?;
    let one = |i| -> Result<Option<Fact>> {
        let what: IPropertyDescription = unsafe { list.GetAt(i) }?;
        let mut key = PROPERTYKEY::default();
        unsafe { what.GetPropertyKey(&mut key) }?;
        let value = unsafe { item.GetProperty(&key) }?;
        if value.is_empty() {
            // También de lo que no hay tiene Windows algo que decir, como «Sin clasificar».
            return Ok(None);
        }
        let text = unsafe { what.FormatForDisplay(&value, PDFF_DEFAULT) }?;
        let [key, name] = unsafe { [what.GetCanonicalName()?, what.GetDisplayName()?] };
        Ok(Some(Fact { key: win::taken(key), name: win::taken(name), text: win::taken(text) }))
    };
    Ok((0..unsafe { list.GetCount() }?).filter_map(|i| one(i).ok().flatten()).collect())
}
