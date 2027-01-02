//! Titles, lengths and covers stored inside audio files.
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::Accessor;
use sha2::{Digest, Sha256};

use crate::language::english;
use crate::library::Song;

/// Saved as the artist of a file without one, whatever the language. Version 2 for Linux had its own name for it.
pub const NOBODY: &str = "Z komputera";

/// The artist in the language of the window.
pub fn artist(saved: &str) -> &str {
    if english() && matches!(saved, NOBODY | "Plik lokalny") { "On this computer" } else { saved }
}

pub fn hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02X}")).collect()
}

/// Read a file. The cover goes to `covers` once, however many songs share it.
pub fn read(path: &Path, covers: Option<&Path>) -> Song {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut song = Song { name: stem, artist: NOBODY.into(), file_path: full.to_string_lossy().into_owned(), ..Default::default() };
    let options = ParseOptions::new().read_cover_art(covers.is_some());
    // The kind is told by the content, because names lie.
    let Some(file) = Probe::open(path).ok().and_then(|p| p.options(options).guess_file_type().ok()).and_then(|p| p.read().ok()) else {
        return song;
    };
    song.duration_ms = file.properties().duration().as_millis() as i64;
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else { return song };
    let set = |to: &mut String, value: Option<std::borrow::Cow<str>>| {
        if let Some(value) = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
            *to = value;
        }
    };
    set(&mut song.name, tag.title());
    set(&mut song.artist, tag.artist());
    set(&mut song.genre, tag.genre());
    if let Some(folder) = covers {
        let picture = tag.pictures().iter().find(|p| p.pic_type() == PictureType::CoverFront).or(tag.pictures().first());
        if let Some(data) = picture.map(|p| p.data()).filter(|d| !d.is_empty() && d.len() < 12_000_000) {
            let cover = folder.join(hex(data) + ".art");
            if cover.exists() || std::fs::write(&cover, data).is_ok() {
                song.image = cover.to_string_lossy().into_owned();
            }
        }
    }
    song
}
