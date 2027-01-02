use std::cell::Cell;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVEFORMATEX, eMultimedia, eRender,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::{GUID, HSTRING, Result as Win};

use crate::language::tr;

/// A shared WASAPI stream in the format of the track. Windows converts it when the device wants another one.
pub struct Card {
    devices: IMMDeviceEnumerator,
    id: String,
    client: IAudioClient,
    render: IAudioRenderClient,
    frames: u32,
    checked: Cell<Instant>,
    broken: Cell<bool>,
}

fn default_device(devices: &IMMDeviceEnumerator) -> Win<(windows::Win32::Media::Audio::IMMDevice, String)> {
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let name = device.GetId()?;
        let id = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok((device, id))
    }
}

impl Card {
    pub fn open(rate: u32) -> Result<Card, String> {
        Card::connect(rate).map_err(|_| tr("Nie można otworzyć urządzenia dźwiękowego. Sprawdź głośniki lub słuchawki.", "Could not open the sound device. Check your speakers or headphones.").into())
    }
    fn connect(rate: u32) -> Win<Card> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let (device, id) = default_device(&devices)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
            let render = client.GetService()?;
            let frames = client.GetBufferSize()?;
            Ok(Card { devices, id, client, render, frames, checked: Cell::new(Instant::now()), broken: Cell::new(false) })
        }
    }
    pub fn lost(&self) -> bool {
        if !self.broken.get() && self.checked.get().elapsed() > Duration::from_secs(2) {
            self.checked.set(Instant::now());
            // Follow the user to newly plugged headphones.
            self.broken.set(default_device(&self.devices).is_ok_and(|d| d.1 != self.id));
        }
        self.broken.get()
    }
    pub fn pending(&self) -> usize {
        match unsafe { self.client.GetCurrentPadding() } {
            Ok(frames) => frames as usize,
            Err(_) => {
                self.broken.set(true);
                0
            }
        }
    }
    pub fn write(&mut self, pcm: &[f32]) -> Result<(), String> {
        let mut rest = pcm;
        while !rest.is_empty() {
            let room = (self.frames as usize).saturating_sub(self.pending());
            if self.broken.get() {
                return Err(tr("Urządzenie dźwiękowe zostało odłączone.", "The sound device was disconnected.").into());
            }
            if room == 0 {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let (now, later) = rest.split_at(rest.len().min(room * 2));
            let frames = (now.len() / 2) as u32;
            unsafe {
                let put = self.render.GetBuffer(frames).and_then(|to| {
                    std::ptr::copy_nonoverlapping(now.as_ptr(), to.cast(), now.len());
                    self.render.ReleaseBuffer(frames, 0)
                });
                if put.is_err() {
                    self.broken.set(true);
                    return Err(tr("Urządzenie dźwiękowe zostało odłączone.", "The sound device was disconnected.").into());
                }
            }
            rest = later;
        }
        Ok(())
    }
    pub fn start(&mut self) -> Result<(), String> {
        unsafe { self.client.Start() }.map_err(|e| e.message())
    }
    pub fn pause(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
    pub fn flush(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = self.client.Reset();
        }
    }
}

/// Formats known to Windows but not to Symphonia, such as WMA.
pub struct SystemDecoder {
    reader: IMFSourceReader,
    channels: usize,
    pub rate: u32,
    pub duration_ms: i64,
    block: Vec<f32>,
}

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

impl SystemDecoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        let unknown = tr("Nieobsługiwany format pliku.", "Unsupported file format.");
        // Windows N has no Media Foundation. The library loads at the first call, so look for it before.
        let system = Path::new(&std::env::var_os("SystemRoot").ok_or(unknown)?).join("System32");
        if !["mfplat.dll", "mfreadwrite.dll"].iter().all(|name| system.join(name).exists()) {
            return Err(unknown.into());
        }
        SystemDecoder::connect(path).map_err(|_| unknown.into())
    }
    fn connect(path: &Path) -> Win<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            reader.SetCurrentMediaType(AUDIO, None, &wanted)?;
            let format = reader.GetCurrentMediaType(AUDIO)?;
            let (rate, channels) = (format.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, format.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?);
            let length = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
            let ticks = u64::try_from(&length).unwrap_or_default();
            Ok(SystemDecoder { reader, channels: channels as usize, rate, duration_ms: (ticks / 10_000) as i64, block: vec![] })
        }
    }
    pub fn seek(&mut self, ms: i64) {
        let _ = unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(ms * 10_000)) };
    }
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        let mut read = || -> Win<bool> {
            unsafe {
                let (mut flags, mut sample) = (0, None);
                self.reader.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer()?;
                    let (mut data, mut length) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut data, None, Some(&mut length))?;
                    self.block.clear();
                    self.block.resize(length as usize / 4, 0.);
                    std::ptr::copy_nonoverlapping(data, self.block.as_mut_ptr().cast(), self.block.len() * 4);
                    buffer.Unlock()?;
                    crate::decode::stereo(&self.block, self.channels, out);
                }
                Ok(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0)
            }
        };
        read().map_err(|_| tr("Nie udało się odczytać nagrania.", "Could not read the recording.").into())
    }
}
