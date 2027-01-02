use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, Mutex, mpsc};

use winit::window::Window;
use zbus::blocking::{Connection, Proxy, connection::Builder};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Command, Commands, Playing, font_file};
use crate::language::tr;
use crate::work;

pub fn data_folder() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    base.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("lunora")
}

/// Local time as 20261230-184500.
pub fn stamp() -> String {
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        libc::localtime_r(&now, &mut t);
    }
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

pub fn caption(_: &Window, _: [u8; 3]) {}

/// Give memory freed after a large job back to the system.
pub fn trim() {
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Inter comes with the program, because Linux has no common interface font.
pub fn main_font() -> &'static [u8] {
    include_bytes!("../../assets/Inter.ttf")
}

/// A system font that knows this character.
pub fn extra_font(c: char) -> Option<(&'static [u8], u32, String)> {
    let found = Process::new("fc-match").args(["-f", "%{file}\n%{index}\n%{charset}", &format!("sans:charset={:x}", c as u32)]).output().ok()?;
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    let mut lines = text.lines();
    let (path, index) = (lines.next()?, lines.next()?.parse::<u32>().unwrap_or(0));
    // Always answers with something. Only a font that really has the character helps.
    let has = lines.next()?.split(' ').any(|part| {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        matches!((u32::from_str_radix(from, 16), u32::from_str_radix(to, 16)), (Ok(a), Ok(b)) if (a..=b).contains(&(c as u32)))
    });
    // The upper half of the number chooses a named style.
    has.then(|| Some((font_file(Path::new(path))?, index & 0xffff, format!("{path}{index}"))))?
}

/// The language of the session, as `pl_PL.UTF-8`.
pub fn language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| std::env::var(name).ok()).find(|value| !value.is_empty()).unwrap_or_default()
}

/// The file dialog of the desktop. It also works inside Flatpak.
pub fn pick_files(_: &Window, done: impl FnOnce(Result<Vec<PathBuf>, String>) + Send + 'static) {
    work::thread("files", move || done(ask_for_files().map_err(|_| tr("Nie można otworzyć okna wyboru plików.", "Could not open the file picker.").to_owned())));
}

fn ask_for_files() -> zbus::Result<Vec<PathBuf>> {
    let bus = Connection::session()?;
    let token = format!("lunora{}", std::process::id());
    let sender = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    // Listen before asking, or a quick answer could be missed.
    let request = Proxy::new(&bus, "org.freedesktop.portal.Desktop", format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"), "org.freedesktop.portal.Request")?;
    let mut answers = request.receive_signal("Response")?;
    let chooser = Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.FileChooser")?;
    let patterns: Vec<(u32, String)> = crate::decode::EXTENSIONS.iter().map(|e| (0, format!("*.{}", e.chars().map(|c| format!("[{c}{}]", c.to_ascii_uppercase())).collect::<String>()))).collect();
    let filters = vec![(tr("Pliki audio", "Audio files"), patterns), (tr("Wszystkie pliki", "All files"), vec![(0, "*".to_owned())])];
    let options: HashMap<&str, Value> = [("handle_token", Value::from(token)), ("multiple", Value::from(true)), ("filters", Value::from(filters))].into();
    chooser.call_method("OpenFile", &("", tr("Pliki audio", "Audio files"), options))?;
    let Some(answer) = answers.next() else { return Ok(vec![]) };
    let (code, mut results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
    let uris: Vec<String> = results.remove("uris").and_then(|v| v.try_into().ok()).unwrap_or_default();
    Ok(if code == 0 { uris.iter().filter_map(|u| path_of(u)).collect() } else { vec![] })
}

fn path_of(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = uri.strip_prefix("file://")?.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| uri.get(7 + i + 1..7 + i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    Some(std::ffi::OsString::from_vec(out).into())
}

fn uri_of(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let part = |b: &u8| if b.is_ascii_alphanumeric() || b"/._-~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") };
    format!("file://{}", path.as_os_str().as_bytes().iter().map(part).collect::<String>())
}

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
type Shown = Arc<Mutex<Option<Playing>>>;
type Properties = HashMap<&'static str, Value<'static>>;

/// The desktop panel and media keys, through MPRIS.
pub struct Media {
    shown: Shown,
    news: mpsc::Sender<Option<Playing>>,
}

struct Root(Commands);

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        (self.0)(Command::Raise)
    }
    fn quit(&self) {
        (self.0)(Command::Quit)
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "Lunora"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "io.github.foidslayer1337.Lunora"
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

struct Player {
    commands: Commands,
    shown: Shown,
}

fn track_path(song: &Playing) -> ObjectPath<'static> {
    ObjectPath::try_from(format!("/lunora/t{}", crate::local::hex(song.key.as_bytes()))).unwrap_or_default()
}

fn metadata(shown: &Option<Playing>) -> HashMap<String, Value<'static>> {
    let mut meta = HashMap::new();
    if let Some(song) = shown {
        let mut set = |key: &str, value: Value<'static>| drop(meta.insert(key.to_owned(), value));
        set("mpris:trackid", Value::from(track_path(song)));
        set("mpris:length", Value::from(song.duration_ms * 1000));
        set("xesam:title", Value::from(song.title.clone()));
        set("xesam:artist", Value::from(vec![song.artist.clone()]));
        if let Some(cover) = &song.cover {
            set("mpris:artUrl", Value::from(uri_of(cover)));
        }
    }
    meta
}

fn status(shown: &Option<Playing>) -> &'static str {
    match shown {
        Some(s) if s.wanted => "Playing",
        Some(_) => "Paused",
        None => "Stopped",
    }
}

impl Player {
    fn read<T>(&self, get: impl Fn(&Playing) -> T, none: T) -> T {
        self.shown.lock().unwrap().as_ref().map_or(none, get)
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        (self.commands)(Command::Next)
    }
    fn previous(&self) {
        (self.commands)(Command::Previous)
    }
    fn play_pause(&self) {
        (self.commands)(Command::Toggle)
    }
    fn play(&self) {
        (self.commands)(Command::Play)
    }
    fn pause(&self) {
        (self.commands)(Command::Pause)
    }
    fn stop(&self) {
        (self.commands)(Command::Stop)
    }
    fn seek(&self, offset: i64) {
        let to = self.read(|s| s.now_ms() + offset / 1000, 0);
        (self.commands)(Command::Seek(to.max(0)))
    }
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        // A late request may still mean the previous song.
        if self.read(|s| track_path(s).as_str() == track.as_str(), false) {
            (self.commands)(Command::Seek(position / 1000))
        }
    }
    #[zbus(signal)]
    async fn seeked(emitter: &zbus::object_server::SignalEmitter<'_>, position: i64) -> zbus::Result<()>;
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        status(&self.shown.lock().unwrap())
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'_>> {
        metadata(&self.shown.lock().unwrap())
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.read(|s| s.volume, 1.)
    }
    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        (self.commands)(Command::Volume(volume))
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        self.read(|s| s.now_ms() * 1000, 0)
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.read(|s| s.can_next, false)
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.read(|s| s.can_prev, false)
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.read(|_| true, false)
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.read(|_| true, false)
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.read(|s| s.duration_ms > 0, false)
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.
    }
}

fn properties(shown: &Option<Playing>) -> Properties {
    let read = |get: fn(&Playing) -> bool| Value::from(shown.as_ref().is_some_and(get));
    [
        ("PlaybackStatus", Value::from(status(shown))),
        ("Metadata", Value::from(metadata(shown))),
        ("Volume", Value::from(shown.as_ref().map_or(1., |s| s.volume))),
        ("CanGoNext", read(|s| s.can_next)),
        ("CanGoPrevious", read(|s| s.can_prev)),
        ("CanPlay", read(|_| true)),
        ("CanPause", read(|_| true)),
        ("CanSeek", read(|s| s.duration_ms > 0)),
    ]
    .into()
}

impl Media {
    pub fn new(_: &Window, commands: Commands) -> Media {
        let (news, read) = mpsc::channel::<Option<Playing>>();
        let shown = Shown::default();
        let own = shown.clone();
        work::thread("mpris", move || {
            let built = Builder::session()
                .and_then(|b| b.serve_at(PATH, Root(commands.clone())))
                .and_then(|b| b.serve_at(PATH, Player { commands, shown: own.clone() }))
                .and_then(|b| b.name("org.mpris.MediaPlayer2.Lunora"))
                .and_then(|b| b.build());
            // Without a session bus the player simply has no panel.
            let Ok(bus) = built else { return };
            let mut before = properties(&None);
            for next in read {
                let jumped = matches!((&*own.lock().unwrap(), &next), (Some(a), Some(b)) if a.key == b.key && (a.now_ms() - b.now_ms()).abs() >= 1500);
                let after = properties(&next);
                let position = next.as_ref().map_or(0, |n| n.now_ms() * 1000);
                *own.lock().unwrap() = next;
                let changed: HashMap<&str, &Value> = after.iter().filter(|(k, v)| before.get(*k) != Some(v)).map(|(k, v)| (*k, v)).collect();
                if !changed.is_empty() {
                    let _ = bus.emit_signal(None::<&str>, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(PLAYER, changed, Vec::<&str>::new()));
                }
                if jumped {
                    let _ = bus.emit_signal(None::<&str>, PATH, PLAYER, "Seeked", &(position,));
                }
                before = after;
            }
        });
        Media { shown, news }
    }

    pub fn update(&mut self, playing: &Playing) {
        let next = (!playing.key.is_empty()).then(|| playing.clone());
        let same = match (&*self.shown.lock().unwrap(), &next) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let _ = self.news.send(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_files() {
        assert_eq!(path_of("file:///a%20b/%C5%BC.mp3").unwrap(), Path::new("/a b/ż.mp3"));
        assert_eq!(uri_of(Path::new("/a b/ż.mp3")), "file:///a%20b/%C5%BC.mp3");
        assert!(path_of("https://x").is_none());
        assert_eq!(stamp().len(), 15);
    }
}

/// For the time when there is no window to say it in.
pub fn alert(text: &str) {
    eprintln!("Lunora: {text}");
}

pub fn alone() -> bool {
    true
}

pub fn raise_other() {
    let Ok(bus) = Connection::session() else { return };
    let _ = bus.call_method(Some("org.mpris.MediaPlayer2.Lunora"), PATH, Some("org.mpris.MediaPlayer2"), "Raise", &());
}
