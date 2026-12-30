//! The sound card: WASAPI on Windows, PulseAudio (also served by PipeWire) on Linux.
use std::time::Instant;

#[cfg(windows)]
#[path = "output_windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "output_linux.rs"]
mod system;
#[cfg(windows)]
pub use system::SystemDecoder;

/// Keeps time without a sound card. Used by the tests.
struct Clock {
    played: f64,
    written: usize,
    since: Option<Instant>,
}

enum Kind {
    Card(system::Card),
    Clock(Clock),
}

pub struct Output {
    rate: u32,
    kind: Kind,
}

impl Clock {
    fn frames(&self, rate: u32) -> usize {
        ((self.played + self.since.map_or(0., |s| s.elapsed().as_secs_f64())) * rate as f64) as usize
    }
}

impl Output {
    pub fn open(rate: u32) -> Result<Output, String> {
        let kind = if std::env::var_os("LUNORA_SILENT").is_some() {
            Kind::Clock(Clock { played: 0., written: 0, since: None })
        } else {
            Kind::Card(system::Card::open(rate)?)
        };
        Ok(Output { rate, kind })
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// The device was unplugged or another one became the default.
    pub fn lost(&self) -> bool {
        matches!(&self.kind, Kind::Card(card) if card.lost())
    }
    /// Frames written and not yet played.
    pub fn pending(&self) -> usize {
        match &self.kind {
            Kind::Card(card) => card.pending(),
            Kind::Clock(clock) => clock.written.saturating_sub(clock.frames(self.rate)),
        }
    }
    pub fn write(&mut self, pcm: &[f32]) -> Result<(), String> {
        match &mut self.kind {
            Kind::Card(card) => card.write(pcm),
            Kind::Clock(clock) => {
                clock.written = clock.written.max(clock.frames(self.rate)) + pcm.len() / 2;
                Ok(())
            }
        }
    }
    pub fn start(&mut self) -> Result<(), String> {
        match &mut self.kind {
            Kind::Card(card) => card.start(),
            Kind::Clock(clock) => {
                clock.since = Some(Instant::now());
                Ok(())
            }
        }
    }
    pub fn pause(&mut self) {
        match &mut self.kind {
            Kind::Card(card) => card.pause(),
            Kind::Clock(clock) => clock.played += clock.since.take().map_or(0., |s| s.elapsed().as_secs_f64()),
        }
    }
    /// Stop now and forget what was written.
    pub fn flush(&mut self) {
        match &mut self.kind {
            Kind::Card(card) => card.flush(),
            Kind::Clock(clock) => *clock = Clock { played: 0., written: 0, since: None },
        }
    }
}
