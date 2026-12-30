//! Equalizer, loudness and volume. Everything works in place on interleaved samples and never allocates.
use std::f64::consts::{PI, SQRT_2, TAU};

pub const CLASSIC_HZ: [f64; 6] = [60., 150., 400., 1000., 2400., 15000.];
/// Ten gains fitted to a measured correction curve ("Wzorzec C").
pub const REFERENCE: [f64; 10] = [14.9, 10.9, 15.5, -14.3, 1.5, 2.5, -5.5, -1.1, 3.2, 7.6];
const BANDS: usize = 10;
const CHANNELS: usize = 8;

fn center(band: usize) -> f64 {
    31.25 * (1 << band) as f64
}

/// Spread six or ten slider values over the ten filters.
pub fn bands(gains: &[f64], enabled: bool) -> [f64; BANDS] {
    let mut out = [0.; BANDS];
    if !enabled || !matches!(gains.len(), 6 | 10) {
        return out;
    }
    let studio = gains.len() == 10;
    let range = if studio { 20. } else { 12. };
    for (i, band) in out.iter_mut().enumerate() {
        let source = if studio { i } else { nearest(center(i)) };
        *band = if gains[source].is_finite() { gains[source].clamp(-range, range) } else { 0. };
    }
    out
}

fn nearest(hz: f64) -> usize {
    let distance = |i: usize| (hz / CLASSIC_HZ[i]).ln().abs();
    (0..CLASSIC_HZ.len()).min_by(|&a, &b| distance(a).total_cmp(&distance(b))).unwrap_or(0)
}

#[derive(Clone, Copy, Default)]
struct Resonator {
    gain: f64,
    feedback: f64,
    decay: f64,
}

fn resonator(band: usize, rate: f64) -> Resonator {
    // A band above the range of this sample rate stays silent.
    if center(band) >= rate * 0.5 {
        return Resonator::default();
    }
    let angle = TAU * center(band) / rate;
    let edge = angle / SQRT_2;
    let width = (edge.cos() - angle.cos()) / edge.sin();
    Resonator { gain: width / (1. + width), feedback: 2. * angle.cos() / (1. + width), decay: (1. - width) / (1. + width) }
}

/// How much of the dry sound and of every band goes to the output.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mix {
    dry: f64,
    wet: [f64; BANDS],
}

impl Default for Mix {
    fn default() -> Self {
        Mix { dry: 1., wet: [0.; BANDS] }
    }
}

impl Mix {
    fn flat(&self) -> bool {
        *self == Mix::default()
    }

    /// Adjacent bands overlap, so the loudest point of the whole curve sets the headroom.
    pub fn new(db: &[f64; BANDS]) -> Mix {
        if db.iter().all(|g| *g == 0.) {
            return Mix::default();
        }
        let mut wet = db.map(|g| 10f64.powf(g / 20.) - 1.);
        let mut peak = wet.iter().fold(1f64, |p, w| p.max((w + 1.) * (w + 1.)));
        for rate in [32000., 44100., 48000., 96000.] {
            let filters: [Resonator; BANDS] = std::array::from_fn(|i| resonator(i, rate));
            let mut hz = 16.;
            while hz < rate * 0.499 {
                peak = peak.max(response(&filters, 1., &wet, hz, rate));
                hz *= 2f64.powf(1. / 32.);
            }
        }
        let dry = 1. / peak.sqrt();
        wet.iter_mut().for_each(|w| *w *= dry);
        Mix { dry, wet }
    }
}

/// Power of the combined curve at one frequency.
fn response(filters: &[Resonator; BANDS], dry: f64, wet: &[f64; BANDS], hz: f64, rate: f64) -> f64 {
    let angle = -TAU * hz / rate;
    let (z, zz) = ((angle.cos(), angle.sin()), ((2. * angle).cos(), (2. * angle).sin()));
    let mut sum = (dry, 0.);
    for (r, w) in filters.iter().zip(wet) {
        let top = (1. - zz.0, -zz.1);
        let below = (1. - r.feedback * z.0 + r.decay * zz.0, -r.feedback * z.1 + r.decay * zz.1);
        let scale = w * r.gain / (below.0 * below.0 + below.1 * below.1);
        sum.0 += scale * (top.0 * below.0 + top.1 * below.1);
        sum.1 += scale * (top.1 * below.0 - top.0 * below.1);
    }
    sum.0 * sum.0 + sum.1 * sum.1
}

#[derive(Clone, Copy, Default)]
struct Memory {
    x1: f64,
    x2: f64,
    y1: [f64; BANDS],
    y2: [f64; BANDS],
}

/// Ten parallel octave filters. A new curve fades in over 60 ms.
pub struct Equalizer {
    filters: [Resonator; BANDS],
    memory: [Memory; CHANNELS],
    current: Mix,
    goal: Mix,
    fade: u32,
    remaining: u32,
}

impl Equalizer {
    fn new(rate: u32, mix: Mix) -> Self {
        Equalizer {
            filters: std::array::from_fn(|i| resonator(i, rate as f64)),
            memory: [Memory::default(); CHANNELS],
            current: mix,
            goal: mix,
            fade: rate * 6 / 100,
            remaining: 0,
        }
    }

    fn process(&mut self, goal: &Mix, pcm: &mut [f32], channels: usize) {
        if *goal != self.goal {
            if self.remaining == 0 && self.goal.flat() {
                self.memory = [Memory::default(); CHANNELS];
            }
            self.goal = *goal;
            self.remaining = self.fade;
        }
        if self.remaining == 0 && self.goal.flat() {
            return;
        }
        for frame in pcm.chunks_exact_mut(channels) {
            if self.remaining > 0 {
                let step = 1. / self.remaining as f64;
                self.current.dry += (self.goal.dry - self.current.dry) * step;
                for (now, goal) in self.current.wet.iter_mut().zip(&self.goal.wet) {
                    *now += (goal - *now) * step;
                }
                self.remaining -= 1;
                if self.remaining == 0 {
                    self.current = self.goal;
                }
            }
            for (sample, m) in frame.iter_mut().zip(&mut self.memory) {
                let x = *sample as f64;
                let mut out = self.current.dry * x;
                let rise = x - m.x2;
                for i in 0..BANDS {
                    let r = &self.filters[i];
                    let y = r.gain * rise + r.feedback * m.y1[i] - r.decay * m.y2[i];
                    m.y2[i] = m.y1[i];
                    m.y1[i] = if y.abs() < 1e-25 { 0. } else { y };
                    out += self.current.wet[i] * y;
                }
                m.x2 = m.x1;
                m.x1 = x;
                *sample = out as f32;
            }
        }
    }
}

const BINS: usize = 161;
const HISTORY: usize = 80;

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn run(&self, m: &mut [f64; 2], x: f64) -> f64 {
        let y = self.b[0] * x + m[0];
        m[0] = self.b[1] * x - self.a[0] * y + m[1];
        m[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Loudness control for one track, the same one the phone uses. It runs after the equalizer and before the volume.
struct Level {
    channels: usize,
    block: u32,
    attack: f64,
    rise: f64,
    recovery: f64,
    release: f64,
    short_decay: f64,
    fast_decay: f64,
    short_power: f64,
    fast_power: f64,
    ceiling: f64,
    guard: f64,
    guard_release: f64,
    shelf: Biquad,
    highpass: Biquad,
    memory: [[[f64; 2]; 2]; CHANNELS],
    energy: f64,
    gain: f64,
    target: f64,
    limiter: f64,
    history: [u8; HISTORY],
    cursor: usize,
    frames: u32,
    active: usize,
    histogram: [u8; BINS],
}

impl Level {
    fn new(rate: u32, channels: usize) -> Self {
        let rate_f = rate as f64;
        let smooth = |seconds: f64| 1. - (-1. / (rate_f * seconds)).exp();
        // K-weighting, calculated for this sample rate.
        let k = (PI * 1681.974450955533 / rate_f).tan();
        let u = k / 0.7071752369554196;
        let a = 10f64.powf(3.999843853973347 / 20.);
        let b = a.powf(0.4996667741545416);
        let den = 1. + u + k * k;
        let shelf = Biquad {
            b: [(a + b * u + k * k) / den, 2. * (k * k - a) / den, (a - b * u + k * k) / den],
            a: [2. * (k * k - 1.) / den, (1. - u + k * k) / den],
        };
        let k = (PI * 38.13547087602444 / rate_f).tan();
        let u = k / 0.5003270373238773;
        let den = 1. + u + k * k;
        let highpass = Biquad { b: [1., -2., 1.], a: [2. * (k * k - 1.) / den, (1. - u + k * k) / den] };
        Level {
            channels,
            block: rate / 5,
            attack: smooth(0.090),
            rise: smooth(0.17),
            // 0.65 dB per second
            recovery: (10f64.ln() * 0.65 / (20. * rate_f)).exp(),
            release: smooth(0.18),
            short_decay: smooth(0.018),
            fast_decay: smooth(0.003),
            short_power: 0.,
            fast_power: 0.,
            ceiling: 10f64.powf((-18. + 0.691) / 10.),
            guard: 1.,
            guard_release: smooth(0.080),
            shelf,
            highpass,
            memory: Default::default(),
            energy: 0.,
            gain: 1.,
            target: 1.,
            limiter: 1.,
            history: [0; HISTORY],
            cursor: 0,
            frames: 0,
            active: 0,
            histogram: [0; BINS],
        }
    }

    fn measure(&mut self) {
        let power = self.energy / self.frames as f64;
        self.energy = 0.;
        self.frames = 0;
        if power < 0.00004 {
            // Never wind up the gain in a gap or a fade.
            self.target = self.target.min(self.gain);
            return;
        }
        let loud = -0.691 + 10. * power.log10();
        let bin = ((loud + 60.) * 2.).round().clamp(0., (BINS - 1) as f64) as usize;
        // Recent active audio without its loudest third. One drum hit must not turn down the whole track.
        if self.active == HISTORY {
            self.histogram[self.history[self.cursor] as usize] -= 1;
        } else {
            self.active += 1;
        }
        self.history[self.cursor] = bin as u8;
        self.cursor = (self.cursor + 1) % HISTORY;
        self.histogram[bin] += 1;
        let mut rank = self.active / 3;
        let mut i = BINS - 1;
        while i > 0 && rank >= self.histogram[i] as usize {
            rank -= self.histogram[i] as usize;
            i -= 1;
        }
        // A long intro must not dominate a new louder part. Three of the last five blocks have to agree.
        if self.active >= 5 {
            let mut last: [u8; 5] = std::array::from_fn(|j| self.history[(self.cursor + HISTORY - 1 - j) % HISTORY]);
            last.sort_unstable();
            i = i.max(last[2] as usize);
        }
        let mut db = (-18. - (i as f64 * 0.5 - 60.)).clamp(-24., 6.);
        if self.active < 2 {
            db = db.min(0.);
        }
        self.target = 10f64.powf(db / 20.);
    }

    fn process(&mut self, pcm: &mut [f32]) {
        for frame in pcm.chunks_exact_mut(self.channels) {
            let (mut peak, mut energy) = (0f64, 0.);
            for (sample, m) in frame.iter().zip(&mut self.memory) {
                let x = *sample as f64;
                peak = peak.max(x.abs());
                let shelved = self.shelf.run(&mut m[0], x);
                let y = self.highpass.run(&mut m[1], shelved);
                energy += y * y;
            }
            self.energy += energy;
            self.frames += 1;
            if self.frames == self.block {
                self.measure();
            }
            if self.target < self.gain {
                self.gain += (self.target - self.gain) * self.attack;
            } else if self.active <= 6 {
                self.gain += (self.target - self.gain) * self.rise;
            } else {
                self.gain = self.target.min(self.gain * self.recovery);
            }
            // The estimate cannot see a drop coming. Guard the output from the first samples,
            // with 4.5 dB left for attacks and 1.5 dB for sustained changes.
            self.fast_power += (energy - self.fast_power) * self.fast_decay;
            self.short_power += (energy - self.short_power) * self.short_decay;
            let pressure = (self.fast_power * 0.35481339).max(self.short_power * 0.70794578);
            self.guard = self.gain.min(self.guard + (self.gain - self.guard) * self.guard_release);
            if pressure * self.guard * self.guard > self.ceiling {
                self.guard = (self.ceiling / pressure).sqrt();
            }
            // One gain for all channels keeps the left and right balance.
            self.limiter += (1. - self.limiter) * self.release;
            if peak * self.guard * self.limiter > 0.97 {
                self.limiter = 0.97 / (peak * self.guard);
            }
            let gain = (self.guard * self.limiter) as f32;
            frame.iter_mut().for_each(|s| *s *= gain);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Controls {
    pub mix: Mix,
    pub normalize: bool,
    /// 0 to 1, as shown on the slider.
    pub volume: f32,
}

/// The chain for one output format.
pub struct Chain {
    pub rate: u32,
    pub channels: usize,
    equalizer: Equalizer,
    level: Option<Box<Level>>,
    volume: f32,
    /// Smoothed loudness of what is playing, for the light in the full screen player.
    pub pulse: f32,
}

impl Chain {
    pub fn new(rate: u32, channels: usize, controls: &Controls) -> Self {
        Chain {
            rate,
            channels,
            equalizer: Equalizer::new(rate, controls.mix),
            level: None,
            volume: 0.,
            pulse: 0.,
        }
    }

    /// Forget the loudness of the previous track.
    pub fn next_track(&mut self) {
        self.level = None;
    }

    pub fn process(&mut self, pcm: &mut [f32], controls: &Controls) {
        self.equalizer.process(&controls.mix, pcm, self.channels);
        if controls.normalize {
            let (rate, channels) = (self.rate, self.channels);
            self.level.get_or_insert_with(|| Box::new(Level::new(rate, channels))).process(pcm);
        } else {
            self.level = None;
        }
        let bass = pcm.iter().step_by(self.channels * 4).map(|s| s * s).sum::<f32>() / (pcm.len() / (self.channels * 4)).max(1) as f32;
        self.pulse += (bass.sqrt() - self.pulse) * 0.45;
        // Hearing is not linear, so the slider is cubic. Changes glide over 15 ms and cannot click.
        let goal = controls.volume.powi(3);
        let glide = 1. / (self.rate as f32 * 0.015);
        for frame in pcm.chunks_exact_mut(self.channels) {
            self.volume += (goal - self.volume).clamp(-glide, glide);
            for sample in frame {
                *sample = (*sample * self.volume).clamp(-1., 1.);
            }
        }
    }

    /// The next samples start from silence, after a pause or a seek.
    pub fn fade_in(&mut self) {
        self.volume = 0.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(gains: &[f64], normalize: bool) -> Controls {
        Controls { mix: Mix::new(&bands(gains, true)), normalize, volume: 1. }
    }

    fn sine(hz: f64, rate: u32, seconds: f64, amplitude: f64) -> Vec<f32> {
        (0..(rate as f64 * seconds) as usize)
            .flat_map(|i| [(amplitude * (TAU * hz * i as f64 / rate as f64).sin()) as f32; 2])
            .collect()
    }

    fn rms(pcm: &[f32]) -> f64 {
        (pcm.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt()
    }

    /// Differences between two curves, measured from the sound of Lunora 2 for Windows.
    #[test]
    fn studio_matches_the_windows_measurement() {
        for line in include_str!("../tests/windows-response.txt").lines() {
            let mut parts = line.split_whitespace();
            let Some(rate) = parts.next().and_then(|r| r.parse::<u32>().ok()) else { continue };
            let filters: [Resonator; BANDS] = std::array::from_fn(|i| resonator(i, rate as f64));
            let reference = Mix::new(&REFERENCE);
            let other = Mix::new(&[12., 12., 10., -4., -4., 0., -6., -6., 12., 12.]);
            let level = |mix: &Mix, hz| 10. * response(&filters, mix.dry, &mix.wet, hz, rate as f64).log10();
            let mut worst = 0f64;
            for point in parts {
                let (hz, db) = point.split_once(':').unwrap();
                let (hz, db): (f64, f64) = (hz.parse().unwrap(), db.parse().unwrap());
                // The older player trimmed the second curve by 12 dB instead of its real peak.
                let ours = level(&reference, hz) - level(&other, hz) - (13.83585 - 12.);
                worst = worst.max((ours - db).abs());
            }
            assert!(worst < 0.05, "{rate} Hz differs by {worst:.2} dB");
        }
    }

    #[test]
    fn equalizer_keeps_headroom_and_flat_is_untouched() {
        let mut pcm = sine(1000., 44100, 0.5, 0.5);
        let original = pcm.clone();
        Chain::new(44100, 2, &controls(&[0.; 6], false)).process(&mut pcm, &controls(&[0.; 6], false));
        assert_eq!(pcm[4410..], original[4410..]);
        for gains in [vec![12.; 6], vec![20.; 10], REFERENCE.to_vec()] {
            let c = controls(&gains, false);
            for hz in [31.25, 62.5, 125., 400., 1000., 5000., 15000.] {
                let mut pcm = sine(hz, 48000, 0.6, 1.);
                let mut equalizer = Equalizer::new(48000, c.mix);
                equalizer.process(&c.mix, &mut pcm, 2);
                let peak = pcm[pcm.len() / 2..].iter().fold(0f32, |p, s| p.max(s.abs()));
                assert!(peak <= 1.01, "{hz} Hz reaches {peak}");
            }
        }
    }

    #[test]
    fn loud_and_quiet_tracks_meet() {
        let c = controls(&[0.; 6], true);
        let level = |amplitude| {
            let mut chain = Chain::new(44100, 2, &c);
            let mut pcm = sine(440., 44100, 12., amplitude);
            pcm.chunks_mut(8820).for_each(|block| chain.process(block, &c));
            20. * rms(&pcm[pcm.len() * 3 / 4..]).log10()
        };
        let (loud, quiet) = (level(0.9), level(0.12));
        assert!((loud - quiet).abs() < 1.5, "{loud:.1} and {quiet:.1} dB");
        assert!((-23.0..-17.).contains(&loud), "{loud:.1} dB");
    }

    #[test]
    fn a_sudden_drop_stays_below_full_scale() {
        let c = controls(&[0.; 6], true);
        let mut chain = Chain::new(48000, 2, &c);
        let mut pcm = sine(300., 48000, 6., 0.05);
        pcm.extend(sine(300., 48000, 2., 1.));
        pcm.chunks_mut(4096).for_each(|block| chain.process(block, &c));
        let after = &pcm[48000 * 12..];
        assert!(after.iter().all(|s| s.abs() <= 0.98));
        // The first 100 ms of the loud part may exceed its final level by a few decibels only.
        let gap = 20. * (rms(&after[..9600]) / rms(&after[after.len() / 2..])).log10();
        assert!(gap < 5., "{gap:.1} dB");
    }

    #[test]
    fn one_loud_hit_does_not_turn_the_track_down() {
        let c = controls(&[0.; 6], true);
        let mut chain = Chain::new(48000, 2, &c);
        let mut tone = |amplitude, seconds| {
            let mut pcm = sine(1000., 48000, seconds, amplitude);
            chain.process(&mut pcm, &c);
            20. * rms(&pcm).log10()
        };
        tone(0.1, 6.);
        let before = tone(0.1, 1.);
        tone(0.85, 0.1);
        tone(0.1, 0.5);
        let after = tone(0.1, 1.);
        assert!((after - before).abs() < 0.5, "{before:.2} and {after:.2} dB");
        assert!(tone(0., 0.5) < -180.);
    }

    #[test]
    fn curve_changes_fade() {
        let (a, b) = (controls(&[0.; 6], false), controls(&[12., 12., 0., -12., 0., 6.], false));
        let mut chain = Chain::new(44100, 2, &a);
        let mut pcm = sine(100., 44100, 1., 0.4);
        let half = pcm.len() / 2;
        chain.process(&mut pcm[..half], &a);
        chain.process(&mut pcm[half..], &b);
        let step = pcm.chunks_exact(2).collect::<Vec<_>>().windows(2).skip(2000).map(|w| (w[1][0] - w[0][0]).abs()).fold(0., f32::max);
        assert!(step < 0.02, "jump of {step}");
    }
}
