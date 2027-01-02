//! What differs between Windows and Linux.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
pub(crate) use system::handle;
pub use system::{Media, alert, caption, extra_font, language, main_font, pick_files, stamp, trim};

/// The Python version on Linux used another format, so its file stays as it was.
pub const LIBRARY_FILE: &str = if cfg!(windows) { "library.json" } else { "playlists.json" };

pub fn data_folder() -> PathBuf {
    std::env::var_os("LUNORA_DATA").map_or_else(system::data_folder, PathBuf::from)
}

/// Two copies of the program would write over each other's playlists. A later one hands its files to the first and leaves.
pub fn first(folder: &Path, files: &[PathBuf]) -> bool {
    let _ = std::fs::create_dir_all(folder);
    let lock = std::fs::File::create(folder.join("lunora.lock"));
    let free = lock.is_ok_and(|lock| {
        let free = !matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock));
        // Held until the program ends.
        std::mem::forget(lock);
        free
    });
    if free && (std::env::var_os("LUNORA_DATA").is_some() || system::alone()) {
        return true;
    }
    if !files.is_empty() {
        let list: Vec<_> = files.iter().map(|f| f.to_string_lossy()).collect();
        let _ = std::fs::write(folder.join("open.json"), serde_json::to_vec(&list).unwrap_or_default());
    }
    system::raise_other();
    false
}

/// Files another copy left for this one.
pub fn handed_over(folder: &Path) -> Vec<PathBuf> {
    let path = folder.join("open.json");
    let Ok(data) = std::fs::read(&path) else { return vec![] };
    let _ = std::fs::remove_file(path);
    serde_json::from_slice(&data).unwrap_or_default()
}

/// Keys on the keyboard, on headphones and in the system panel.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    Seek(i64),
    Volume(f64),
    Raise,
    Quit,
}

pub type Commands = Arc<dyn Fn(Command) + Send + Sync>;

/// What the system shows about the player.
#[derive(Clone, Debug)]
pub struct Playing {
    /// Empty when nothing was chosen yet.
    pub key: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<PathBuf>,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub at: Instant,
    pub playing: bool,
    pub wanted: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub volume: f64,
}

impl Playing {
    pub fn now_ms(&self) -> i64 {
        self.position_ms + if self.playing { self.at.elapsed().as_millis() as i64 } else { 0 }
    }
    /// Worth telling the system about. Plain progress is not.
    fn same(&self, other: &Playing) -> bool {
        (&self.key, &self.title, &self.artist, &self.cover) == (&other.key, &other.title, &other.artist, &other.cover)
            && (self.playing, self.wanted, self.can_next, self.can_prev) == (other.playing, other.wanted, other.can_next, other.can_prev)
            && (self.duration_ms, self.volume) == (other.duration_ms, other.volume)
            && (self.now_ms() - other.now_ms()).abs() < 1500
    }
}

/// Map a font into memory. The system shares its pages between programs.
fn font_file(path: &Path) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    let map = unsafe { memmap2::Mmap::map(&file).ok()? };
    // Fonts stay for the whole life of the program.
    Some(Box::leak(Box::new(map)))
}
