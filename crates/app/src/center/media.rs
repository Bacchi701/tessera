//! Lo que suena: cómo se llama, su carátula y sus botones.

use super::{Part, Post};
use crate::{icons, index};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tessera_core::center::{Ask, Cover, Playing, Tell};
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
use windows::core::Result;

/// Una carátula que ocupe más no se abre: la manda otro programa.
const BIG: u64 = 32 << 20;

pub struct Player {
    post: Post,
    /// Los píxeles que mide la carátula.
    side: u32,
    manager: Option<Manager>,
    source: Option<Source>,
    /// Suena otro programa.
    moved: Arc<AtomicBool>,
    /// Suena otra canción.
    turned: Arc<AtomicBool>,
}

impl Player {
    pub fn open(post: Post, side: u32) -> Self {
        let moved = Arc::new(AtomicBool::new(true));
        let manager = Manager::RequestAsync().and_then(|m| m.join()).ok();
        if let Some(m) = &manager {
            let (mine, post) = (moved.clone(), post.clone());
            let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                mine.store(true, Relaxed);
                post.stir();
                Ok(())
            }));
        }
        Self { post, side, manager, source: None, moved, turned: Default::default() }
    }

    /// El programa que suena ahora, o el último que sonó.
    fn find(&self) -> Option<Source> {
        let session = self.manager.as_ref()?.GetCurrentSession().ok()?;
        Some(Source::listen(session, &self.post, &self.turned))
    }
}

/// Un programa que suena. Al soltarlo se deja de escuchar.
struct Source {
    session: Session,
    name: String,
    heard: [Option<i64>; 2],
}

impl Source {
    fn listen(session: Session, post: &Post, turned: &Arc<AtomicBool>) -> Self {
        let (first, second, turned) = (post.clone(), post.clone(), turned.clone());
        let state = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            first.stir();
            Ok(())
        }));
        let song = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            turned.store(true, Relaxed);
            second.stir();
            Ok(())
        }));
        let name = session.SourceAppUserModelId().map(|id| called(&id.to_string_lossy())).unwrap_or_default();
        Self { heard: [state.ok(), song.ok()], session, name }
    }

    /// Lo que suena y su carátula. Ninguno si no dice qué es.
    fn read(&self) -> Result<Option<(Playing, Option<IRandomAccessStreamReference>)>> {
        let song = self.session.TryGetMediaPropertiesAsync()?.join()?;
        let title = song.Title()?.to_string_lossy();
        if title.trim().is_empty() {
            return Ok(None);
        }
        let now = self.session.GetPlaybackInfo()?;
        let can = now.Controls()?;
        let playing = Playing {
            title,
            artist: song.Artist()?.to_string_lossy(),
            name: self.name.clone(),
            on: now.PlaybackStatus()? == Status::Playing,
            next: can.IsNextEnabled()?,
            previous: can.IsPreviousEnabled()?,
        };
        Ok(Some((playing, song.Thumbnail().ok())))
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let [state, song] = self.heard;
        let _ = state.map(|t| self.session.RemovePlaybackInfoChanged(t));
        let _ = song.map(|t| self.session.RemoveMediaPropertiesChanged(t));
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
    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        if self.moved.swap(false, Relaxed) {
            self.source = self.find();
            self.turned.store(true, Relaxed);
        }
        let now = self.source.as_ref().and_then(|s| s.read().ok().flatten());
        let (playing, picture) = now.unzip();
        say(Tell::Playing(playing));
        // Tarda más, y puede no llegar.
        if self.turned.swap(false, Relaxed) {
            say(Tell::Cover(picture.flatten().and_then(|p| cover(&p, self.side).ok())));
        }
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        let Ask::Media(what) = a else { return Ok(()) };
        let session = &self.source.as_ref().ok_or(ERROR_NOT_FOUND)?.session;
        let done = match what {
            Media::Previous => session.TrySkipPreviousAsync(),
            Media::PlayPause => session.TryTogglePlayPauseAsync(),
            Media::Next => session.TrySkipNextAsync(),
        }?;
        if done.join()? { Ok(()) } else { Err(ERROR_REQUEST_REFUSED.into()) }
    }
}
