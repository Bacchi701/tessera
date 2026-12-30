//! Lo que suena: cómo se llama, su carátula y sus botones.

use super::{Part, Post};
use crate::{icons, index, log};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use tessera_core::center::{Ask, Cover, Playing, Sleeve, Tell};
use tessera_core::command::Media;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{
    ERROR_FILE_TOO_LARGE, ERROR_NOT_FOUND, ERROR_REQUEST_REFUSED, ERROR_UNRECOGNIZED_MEDIA,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::core::{HSTRING, Result};

/// Una carátula que ocupe más no se abre: la manda otro programa.
const BIG: u64 = 32 << 20;

pub struct Player {
    /// Los píxeles que mide la carátula.
    side: u32,
    sleeve: Sleeve,
    tap: Tap,
}

/// Por donde se sabe lo que suena.
struct Tap {
    post: Post,
    /// El programa ha dicho que suena otra cosa.
    turned: Arc<AtomicBool>,
    /// Por donde avisa Windows de que suena otro programa, y el que suena, que avisa de lo suyo. Al soltarlos se
    /// callan.
    manager: Option<Manager>,
    session: Option<Session>,
    /// Lo que distingue a ese programa, y cómo se llama: buscarlo cuesta más que todo lo demás.
    name: (HSTRING, String),
}

impl Player {
    pub fn open(post: Post, side: u32) -> Self {
        let sleeve = Sleeve::default();
        let tap = Tap { post, turned: sleeve.turned(), manager: None, session: None, name: Default::default() };
        Self { side, sleeve, tap }
    }
}

impl Tap {
    /// Lo que suena, o lo último que sonó, y su carátula. Ninguno si no dice qué es.
    ///
    /// Se le pregunta a Windows desde el principio cada vez. Si se reinicia el servicio que lleva la cuenta, a
    /// quien le hubiera preguntado antes le sigue diciendo que no suena nada, sin que nada falle. Lo de antes no se
    /// suelta hasta que avisa lo nuevo: de lo que cambiara en medio no se enteraría nadie.
    fn read(&mut self) -> Result<Option<(Playing, Option<IRandomAccessStreamReference>)>> {
        let manager = Manager::RequestAsync()?.join()?;
        let (moved, played, sung) = (self.post.clone(), self.post.clone(), self.post.clone());
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            moved.stir();
            Ok(())
        }))?;
        let session = match self.manager.insert(manager).GetCurrentSession() {
            // Si no hay ninguno lo dice como si fallara, pero sin decir en qué.
            Err(e) if e.code().is_ok() => {
                self.session = None;
                return Ok(None);
            }
            session => session?,
        };
        session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            played.stir();
            Ok(())
        }))?;
        let turned = self.turned.clone();
        session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            turned.store(true, Relaxed);
            sung.stir();
            Ok(())
        }))?;
        let session = self.session.insert(session);

        let song = session.TryGetMediaPropertiesAsync()?.join()?;
        let title = song.Title()?.to_string_lossy();
        if title.trim().is_empty() {
            return Ok(None);
        }
        let id = session.SourceAppUserModelId()?;
        if self.name.0 != id {
            self.name = (id.clone(), called(&id.to_string_lossy()));
        }
        let now = session.GetPlaybackInfo()?;
        let can = now.Controls()?;
        let playing = Playing {
            title,
            artist: song.Artist()?.to_string_lossy(),
            name: self.name.1.clone(),
            on: now.PlaybackStatus()? == Status::Playing,
            next: can.IsNextEnabled()?,
            previous: can.IsPreviousEnabled()?,
        };
        Ok(Some((playing, song.Thumbnail().ok())))
    }
}

/// Cómo se llama un programa por lo que lo distingue: su identificador, o su ejecutable si no tiene.
fn called(id: &str) -> String {
    index::named(id).unwrap_or_else(|| {
        let plain = id.strip_suffix(".exe").unwrap_or(id);
        let mut letters = plain.chars();
        letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
    })
}

fn cover(from: &IRandomAccessStreamReference, side: u32) -> Result<Cover> {
    let data = from.OpenReadAsync()?.join()?;
    if data.Size()? > BIG {
        return Err(ERROR_FILE_TOO_LARGE.into());
    }
    let data: IStream = unsafe { CreateStreamOverRandomAccessStream(&data) }?;
    let picture = icons::of_stream(&data, side).ok_or(ERROR_UNRECOGNIZED_MEDIA)?;
    Ok(Cover::new(picture.side, &picture.data))
}

impl Part for Player {
    /// De lo que cambia avisa Windows, pero no de que haya dejado de hacerlo.
    const EVERY: Option<Duration> = Some(Duration::from_secs(2));

    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        let lost = self.sleeve.look(|| self.tap.read(), |p| cover(&p, self.side), say);
        if let Some(e) = lost {
            // Solo el número: lo que suena no se apunta en ningún sitio.
            log::line(&format!("lo que suena: {:#010x}", e.code().0));
        }
    }

    fn again(&self) -> Option<Duration> {
        self.sleeve.again()
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        let Ask::Media(what) = a else { return Ok(()) };
        let session = self.tap.session.as_ref().ok_or(ERROR_NOT_FOUND)?;
        let done = match what {
            Media::Previous => session.TrySkipPreviousAsync(),
            Media::PlayPause => session.TryTogglePlayPauseAsync(),
            Media::Next => session.TrySkipNextAsync(),
        }?;
        if done.join()? { Ok(()) } else { Err(ERROR_REQUEST_REFUSED.into()) }
    }
}
