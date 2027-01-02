//! Any supported file or stream becomes 32-bit stereo.
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_OPUS};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::units::{Time, TimeBase};

use crate::language::tr;
use crate::stream::Hls;

#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    Stream(Arc<Hls>),
}

enum Voice {
    Common(Box<dyn AudioDecoder>),
    Opus(Opus),
}

pub struct Decoder {
    reader: Reader,
    pub rate: u32,
    pub duration_ms: i64,
    /// Frames still to drop before the requested moment.
    skip: usize,
}

enum Reader {
    Common { format: Box<dyn FormatReader>, voice: Voice, track: u32, base: Option<TimeBase>, target_ms: Option<i64>, block: Vec<f32> },
    #[cfg(windows)]
    System(crate::output::SystemDecoder),
}

fn broken() -> &'static str {
    tr("Nie udało się odczytać nagrania.", "Could not read the recording.")
}

impl Decoder {
    pub fn open(source: &Source, at_ms: i64, cancel: &Arc<AtomicBool>) -> Result<Decoder, String> {
        let at_ms = at_ms.max(0);
        match source {
            Source::File(path) => {
                let file = File::open(path).map_err(|_| tr("Plik został przeniesiony lub usunięty.", "The file was moved or deleted."))?;
                let found = Decoder::common(Box::new(file), path.extension().and_then(|e| e.to_str()), at_ms);
                #[cfg(windows)]
                if found.is_err() {
                    // Windows itself knows a few more formats, such as WMA.
                    let mut reader = crate::output::SystemDecoder::open(path)?;
                    if at_ms > 0 {
                        reader.seek(at_ms);
                    }
                    return Ok(Decoder { rate: reader.rate, duration_ms: reader.duration_ms, reader: Reader::System(reader), skip: 0 });
                }
                found
            }
            Source::Stream(hls) => {
                let (pieces, start) = hls.read_from(at_ms, cancel.clone());
                let kind = if hls.codec == "AAC" { "mp4" } else { "mp3" };
                let mut decoder = Decoder::common(Box::new(pieces), Some(kind), 0).map_err(|e| {
                    if cancel.load(Ordering::Relaxed) { String::new() } else { e }
                })?;
                decoder.skip = ((at_ms - start).max(0) * decoder.rate as i64 / 1000) as usize;
                decoder.duration_ms = hls.duration_ms();
                Ok(decoder)
            }
        }
    }

    fn common(source: Box<dyn MediaSource>, extension: Option<&str>, at_ms: i64) -> Result<Decoder, String> {
        let mut hint = Hint::new();
        if let Some(extension) = extension {
            hint.with_extension(extension);
        }
        let stream = MediaSourceStream::new(source, Default::default());
        let mut format = symphonia::default::get_probe().probe(&hint, stream, Default::default(), Default::default()).map_err(|e| match e {
            Error::IoError(e) if e.kind() == std::io::ErrorKind::Other => e.to_string(),
            _ => broken().to_owned(),
        })?;
        let (track, voice, rate) = select(&*format)?;
        let info = format.tracks().iter().find(|t| t.id == track).ok_or(broken())?;
        let base = info.time_base;
        let duration = info.duration.and_then(|d| base?.calc_duration(d)).map(|t| t.as_millis() as i64);
        let duration_ms = duration.or_else(|| info.num_frames.map(|n| (n * 1000 / rate as u64) as i64)).unwrap_or(0);
        let mut target_ms = None;
        if at_ms > 0 {
            let time = Time::try_from_secs_f64(at_ms as f64 / 1000.).ok_or(broken())?;
            format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(track) }).map_err(|_| tr("Nie można przewinąć tego nagrania.", "This recording cannot be seeked."))?;
            target_ms = Some(at_ms);
        }
        Ok(Decoder { reader: Reader::Common { format, voice, track, base, target_ms, block: vec![] }, rate, duration_ms, skip: 0 })
    }

    /// Add the next stereo samples to `out`. Returns false at the end.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        let before = out.len();
        let more = match &mut self.reader {
            #[cfg(windows)]
            Reader::System(reader) => reader.next(out)?,
            Reader::Common { format, voice, track, base, target_ms, block } => {
                let mut errors = 0;
                loop {
                    let packet = match format.next_packet() {
                        Ok(Some(packet)) => packet,
                        Ok(None) => break false,
                        Err(Error::ResetRequired) => {
                            (*track, *voice, self.rate) = select(&**format)?;
                            continue;
                        }
                        Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break false,
                        Err(Error::IoError(e)) => return Err(e.to_string()),
                        Err(_) if errors < 40 => {
                            errors += 1;
                            continue;
                        }
                        Err(_) => return Err(broken().into()),
                    };
                    if packet.track_id != *track {
                        continue;
                    }
                    if let Some(target) = target_ms.take() {
                        let target = target as f64 / 1000.;
                        let at = base.and_then(|b| b.calc_time(packet.pts)).map_or(target, |t| t.as_secs_f64());
                        self.skip = ((target - at).max(0.) * self.rate as f64).round() as usize;
                    }
                    let channels = match voice {
                        Voice::Common(decoder) => match decoder.decode(&packet) {
                            Ok(audio) => {
                                audio.copy_to_vec_interleaved::<f32>(block);
                                audio.spec().channels().count()
                            }
                            Err(Error::DecodeError(_) | Error::IoError(_)) if errors < 40 => {
                                errors += 1;
                                continue;
                            }
                            Err(_) => return Err(broken().into()),
                        },
                        Voice::Opus(opus) => {
                            opus.decode(&packet.data, block);
                            let (start, end) = (packet.trim_start.get() as usize * 2, packet.trim_end.get() as usize * 2);
                            block.truncate(block.len().saturating_sub(end));
                            block.drain(..start.min(block.len()));
                            2
                        }
                    };
                    if block.is_empty() {
                        continue;
                    }
                    stereo(block, channels, out);
                    break true;
                }
            }
        };
        if self.skip > 0 {
            let drop = (self.skip * 2).min(out.len() - before);
            out.drain(before..before + drop);
            self.skip -= drop / 2;
        }
        Ok(more)
    }
}

fn select(format: &dyn FormatReader) -> Result<(u32, Voice, u32), String> {
    let unknown = tr("Nieobsługiwany format pliku.", "Unsupported file format.");
    let track = format.first_track_known_codec(TrackType::Audio).or_else(|| format.default_track(TrackType::Audio)).ok_or(tr("Brak ścieżki audio.", "No audio track."))?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or(unknown)?;
    if params.codec == CODEC_ID_OPUS {
        return Ok((track.id, Voice::Opus(Opus::new().ok_or(unknown)?), 48000));
    }
    let voice = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|_| unknown)?;
    let rate = params.sample_rate.or(voice.codec_params().sample_rate).filter(|r| (4000..=384000).contains(r)).ok_or(unknown)?;
    Ok((track.id, Voice::Common(voice), rate))
}

/// Mix any number of channels down to two.
pub(crate) fn stereo(block: &[f32], channels: usize, out: &mut Vec<f32>) {
    match channels {
        0 => {}
        1 => out.extend(block.iter().flat_map(|s| [*s, *s])),
        2 => out.extend_from_slice(block),
        // Front left and right, centre, low tones, then pairs of surround channels.
        n => out.extend(block.chunks_exact(n).flat_map(|f| {
            let centre = f[2] * 0.7;
            let (mut left, mut right) = (f[0] + centre, f[1] + centre);
            for pair in f.get(4..).unwrap_or_default().chunks_exact(2) {
                left += pair[0] * 0.5;
                right += pair[1] * 0.5;
            }
            [left * 0.5, right * 0.5]
        })),
    }
}

struct Opus(*mut unsafe_libopus::OpusDecoder);
unsafe impl Send for Opus {}
unsafe impl Sync for Opus {}

impl Opus {
    fn new() -> Option<Self> {
        let mut error = 0;
        let decoder = unsafe { unsafe_libopus::opus_decoder_create(48000, 2, &mut error) };
        (error == 0 && !decoder.is_null()).then_some(Opus(decoder))
    }
    fn decode(&mut self, data: &[u8], out: &mut Vec<f32>) {
        // The longest packet is 120 ms.
        out.resize(5760 * 2, 0.);
        let frames = unsafe { unsafe_libopus::opus_decode_float(&mut *self.0, data.as_ptr(), data.len() as i32, out.as_mut_ptr(), 5760, 0) };
        out.truncate(frames.max(0) as usize * 2);
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        unsafe { unsafe_libopus::opus_decoder_destroy(self.0) }
    }
}

pub const EXTENSIONS: [&str; 16] =
    ["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "mp4", "alac", "aiff", "aif", "caf", "mka", "webm", "wma"];

pub fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}
