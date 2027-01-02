use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, PCWSTR, w};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::{Command, Commands, Playing, font_file};
use crate::language::tr;
use crate::work;

pub fn data_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Lunora")
}

/// Local time as 20261230-184500.
pub fn stamp() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The language Windows itself uses, as `pl-PL`.
pub fn language() -> String {
    // The lower ten bits of the number name the language. 0x15 is Polish.
    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x15 { "pl".into() } else { "en".into() }
}

pub(crate) fn handle(window: &Window) -> HWND {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as _),
        _ => HWND::default(),
    }
}

/// Dark title bar. Windows 11 also takes the colour of the backdrop below it.
pub fn caption(window: &Window, [r, g, b]: [u8; 3]) {
    let (window, dark, colour) = (handle(window), 1i32, u32::from_le_bytes([r, g, b, 0]));
    unsafe {
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        let _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, (&raw const colour).cast(), 4);
    }
}

/// Give memory freed after a large job back to the system.
pub fn trim() {
    unsafe {
        if let Ok(heap) = windows::Win32::System::Memory::GetProcessHeap() {
            windows::Win32::System::Memory::HeapCompact(heap, Default::default());
        }
    }
}

fn fonts() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("Fonts")
}

pub fn main_font() -> &'static [u8] {
    // Windows 10 has no variable Segoe.
    ["SegUIVar.ttf", "segoeui.ttf", "arial.ttf"].iter().find_map(|name| font_file(&fonts().join(name))).unwrap_or_default()
}

/// A system font for characters the main one lacks.
pub fn extra_font(c: char) -> Option<(&'static [u8], u32, String)> {
    let name = match c as u32 {
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => "malgun.ttf",
        0x3040..=0x30ff | 0x31f0..=0x31ff => "YuGothR.ttc",
        0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef => "msyh.ttc",
        0x0900..=0x0dff => "Nirmala.ttc",
        0x0e00..=0x0eff => "LeelawUI.ttf",
        0x0530..=0x05ff | 0x0600..=0x06ff | 0xfb00..=0xfeff => "segoeui.ttf",
        0x1f000.. => "seguiemj.ttf",
        _ => "seguisym.ttf",
    };
    let data = font_file(&fonts().join(name)).or_else(|| font_file(&fonts().join(name.replace(".ttc", ".ttf"))))?;
    Some((data, 0, name.to_owned()))
}

pub fn pick_files(window: &Window, done: impl FnOnce(Result<Vec<PathBuf>, String>) + Send + 'static) {
    let owner = handle(window).0 as isize;
    work::thread("files", move || {
        let ask = || -> windows::core::Result<Vec<PathBuf>> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
                let kinds: Vec<String> = crate::decode::EXTENSIONS.iter().map(|e| format!("*.{e}")).collect();
                let kinds = HSTRING::from(kinds.join(";"));
                let (audio, all) = (HSTRING::from(tr("Pliki audio", "Audio files")), HSTRING::from(tr("Wszystkie pliki", "All files")));
                let filters = [
                    COMDLG_FILTERSPEC { pszName: PCWSTR(audio.as_ptr()), pszSpec: PCWSTR(kinds.as_ptr()) },
                    COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: w!("*.*") },
                ];
                dialog.SetFileTypes(&filters)?;
                dialog.SetOptions(dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
                // Closing the dialog also comes back as an error.
                if dialog.Show(Some(HWND(owner as _))).is_err() {
                    return Ok(vec![]);
                }
                let items = dialog.GetResults()?;
                let mut files = vec![];
                for i in 0..items.GetCount()? {
                    let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                    files.push(PathBuf::from(name.to_string()?));
                    CoTaskMemFree(Some(name.as_ptr().cast()));
                }
                Ok(files)
            }
        };
        done(ask().map_err(|_| tr("Nie można otworzyć okna wyboru plików.", "Could not open the file picker.").into()));
    });
}

/// The media panel of Windows and media keys.
pub struct Media {
    controls: Option<SystemMediaTransportControls>,
    shown: Option<Playing>,
    /// The song a cover is being loaded for. A slow one must not replace a newer one.
    wanted: Arc<Mutex<String>>,
}

impl Media {
    pub fn new(window: &Window, commands: Commands) -> Media {
        let connect = || -> windows::core::Result<SystemMediaTransportControls> {
            let source = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            let controls: SystemMediaTransportControls = unsafe { source.GetForWindow(handle(window))? };
            controls.SetIsEnabled(true)?;
            let own = commands.clone();
            controls.ButtonPressed(&TypedEventHandler::new(move |_, e: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let command = match e.ok()?.Button()? {
                    Button::Play => Command::Play,
                    Button::Pause => Command::Pause,
                    Button::Next => Command::Next,
                    Button::Previous => Command::Previous,
                    _ => return Ok(()),
                };
                own(command);
                Ok(())
            }))?;
            controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_, e: windows::core::Ref<PlaybackPositionChangeRequestedEventArgs>| {
                commands(Command::Seek(e.ok()?.RequestedPlaybackPosition()?.Duration / 10_000));
                Ok(())
            }))?;
            Ok(controls)
        };
        // Windows without the media features has no such panel. The player works without it.
        Media { controls: connect().ok(), shown: None, wanted: Default::default() }
    }

    pub fn update(&mut self, playing: &Playing) {
        if self.shown.as_ref().is_some_and(|s| s.same(playing)) || self.controls.is_none() {
            return;
        }
        let _ = self.show(playing);
        self.shown = Some(playing.clone());
    }

    fn show(&self, now: &Playing) -> windows::core::Result<()> {
        let Some(controls) = &self.controls else { return Ok(()) };
        let any = !now.key.is_empty();
        controls.SetIsPlayEnabled(any)?;
        controls.SetIsPauseEnabled(any)?;
        controls.SetIsNextEnabled(now.can_next)?;
        controls.SetIsPreviousEnabled(now.can_prev)?;
        controls.SetPlaybackStatus(match (any, now.wanted, now.playing) {
            (false, ..) => MediaPlaybackStatus::Stopped,
            (_, false, _) => MediaPlaybackStatus::Paused,
            (_, _, true) => MediaPlaybackStatus::Playing,
            _ => MediaPlaybackStatus::Changing,
        })?;
        let span = |ms: i64| TimeSpan { Duration: ms * 10_000 };
        let line = SystemMediaTransportControlsTimelineProperties::new()?;
        line.SetEndTime(span(now.duration_ms))?;
        line.SetMaxSeekTime(span(now.duration_ms))?;
        line.SetPosition(span(now.now_ms().min(now.duration_ms.max(0))))?;
        controls.UpdateTimelineProperties(&line)?;
        let old = self.shown.as_ref();
        if !any || old.is_some_and(|o| (&o.key, &o.cover, &o.title) == (&now.key, &now.cover, &now.title)) {
            return Ok(());
        }
        let display = controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(&now.title))?;
        music.SetArtist(&HSTRING::from(&now.artist))?;
        display.SetThumbnail(None)?;
        display.Update()?;
        *self.wanted.lock().unwrap() = now.key.clone();
        if let Some(cover) = now.cover.clone() {
            let (key, wanted) = (now.key.clone(), self.wanted.clone());
            // Opening a file through WinRT waits, so not in the thread of the window.
            work::thread("thumbnail", move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let load = |path: &Path| -> windows::core::Result<()> {
                    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
                    let picture = RandomAccessStreamReference::CreateFromFile(&file)?;
                    if *wanted.lock().unwrap() == key {
                        display.SetThumbnail(&picture)?;
                        display.Update()?;
                    }
                    Ok(())
                };
                let _ = load(&cover);
            });
        }
        Ok(())
    }
}

/// For the time when there is no window to say it in.
pub fn alert(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    unsafe { MessageBoxW(None, &HSTRING::from(text), windows::core::w!("Lunora"), MB_ICONERROR) };
}

/// Versions before 3.0 hold this mutex. They and this one share the library.
pub fn alone() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    unsafe {
        let mutex = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\Lunora.Desktop"));
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        std::mem::forget(mutex);
        !taken
    }
}

pub fn raise_other() {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow};
    unsafe {
        let Ok(window) = FindWindowW(None, w!("Lunora")) else { return };
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}
