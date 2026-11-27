//! Sound analysis of the audio visualizer (F-LGT-10): a radix-2 FFT of
//! the last [`FFT_SIZE`] samples every [`HOP`] samples, the spectrum
//! gathered in [`BANDS`] bands spaced on a log scale over G HUB's range
//! (16 Hz – 10 kHz), in decibels of full scale. Every buffer is made once;
//! analysing allocates nothing.
//!
//! HYPOTHESIS: G HUB's analysis (window, band layout, amplitude mapping)
//! is not observed; a Hann window and the levels of [`level`] here.

/// Samples per analysis (about 43 ms at 48 kHz, 23 Hz per bin).
pub const FFT_SIZE: usize = 2048;
/// New samples between two analyses.
pub const HOP: usize = FFT_SIZE / 2;
/// Bands of the spectrum.
pub const BANDS: usize = 24;
/// Range of the bands, Hz (G HUB's `LOW_16HZ` – `HIGH_10000HZ`).
pub const RANGE_HZ: (f32, f32) = (16.0, 10_000.0);
/// Quietest level shown, dB below the reference.
pub const RANGE_DB: f32 = 45.0;
/// Level of silence, dBFS.
pub const SILENCE_DB: f32 = -120.0;

/// An in-place radix-2 FFT of a fixed size.
pub struct Fft {
    cos: Box<[f32]>,
    sin: Box<[f32]>,
    rev: Box<[u32]>,
}

impl Fft {
    /// An FFT of `n` points (a power of two).
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2, "FFT size {n}");
        let bits = n.trailing_zeros();
        let half = n / 2;
        let angle = |k: usize| -std::f64::consts::TAU * k as f64 / n as f64;
        Self {
            cos: (0..half).map(|k| angle(k).cos() as f32).collect(),
            sin: (0..half).map(|k| angle(k).sin() as f32).collect(),
            rev: (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
        }
    }

    /// Points.
    pub fn size(&self) -> usize {
        self.rev.len()
    }

    /// Transforms `re + i·im` in place.
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.size();
        debug_assert!(re.len() == n && im.len() == n);
        for i in 0..n {
            let j = self.rev[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let stride = n / size;
            for start in (0..n).step_by(size) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * stride], self.sin[k * stride]);
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            size *= 2;
        }
    }
}

/// Edges of band `i`, Hz.
pub fn band_edges(i: usize) -> (f32, f32) {
    let (lo, hi) = (RANGE_HZ.0.ln(), RANGE_HZ.1.ln());
    let at = |k: usize| (lo + (hi - lo) * k as f32 / BANDS as f32).exp();
    (at(i), at(i + 1))
}

/// The spectrum of the system sound, band by band.
pub struct Analyzer {
    fft: Fft,
    window: Box<[f32]>,
    ring: Box<[f32]>,
    pos: usize,
    fresh: usize,
    re: Box<[f32]>,
    im: Box<[f32]>,
    /// FFT bins `[a, b)` of each band.
    bins: [(usize, usize); BANDS],
}

impl Analyzer {
    /// An analyser of sound sampled at `rate` Hz.
    pub fn new(rate: u32) -> Self {
        let n = FFT_SIZE;
        let hz_per_bin = rate.max(1) as f32 / n as f32;
        let mut bins = [(0, 0); BANDS];
        for (i, b) in bins.iter_mut().enumerate() {
            let (lo, hi) = band_edges(i);
            let a = ((lo / hz_per_bin).floor() as usize).clamp(1, n / 2 - 1);
            *b = (a, ((hi / hz_per_bin).floor() as usize).clamp(a + 1, n / 2));
        }
        Self {
            fft: Fft::new(n),
            // Hann.
            window: (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32).collect(),
            ring: vec![0.0; n].into_boxed_slice(),
            pos: 0,
            fresh: 0,
            re: vec![0.0; n].into_boxed_slice(),
            im: vec![0.0; n].into_boxed_slice(),
            bins,
        }
    }

    /// Adds `samples`; each time [`HOP`] new samples are in, the bands'
    /// levels (dBFS) are written to `out` and `on_bands` is called.
    pub fn push(&mut self, samples: &[f32], out: &mut [f32; BANDS], mut on_bands: impl FnMut(&[f32; BANDS])) {
        let n = FFT_SIZE;
        for &s in samples {
            self.ring[self.pos] = if s.is_finite() { s } else { 0.0 };
            self.pos = (self.pos + 1) % n;
            self.fresh += 1;
            if self.fresh >= HOP {
                self.fresh = 0;
                self.analyse(out);
                on_bands(out);
            }
        }
    }

    fn analyse(&mut self, out: &mut [f32; BANDS]) {
        let n = FFT_SIZE;
        for i in 0..n {
            self.re[i] = self.ring[(self.pos + i) % n] * self.window[i];
            self.im[i] = 0.0;
        }
        self.fft.run(&mut self.re, &mut self.im);
        // A full-scale sine peaks at N/4 with a Hann window.
        let scale = 4.0 / n as f32;
        for (o, &(a, b)) in out.iter_mut().zip(&self.bins) {
            let peak = (a..b).map(|k| self.re[k].hypot(self.im[k])).fold(0.0f32, f32::max) * scale;
            *o = if peak > 1e-6 { 20.0 * peak.log10() } else { SILENCE_DB };
        }
    }
}

/// Level (dBFS) of the bands within `lo..hi` Hz: the loudest band
/// overlapping it (the band holding its middle when none does).
pub fn range_db(bands: &[f32; BANDS], lo: f32, hi: f32) -> f32 {
    let mut db = SILENCE_DB;
    let mut any = false;
    for (i, b) in bands.iter().enumerate() {
        let (a, z) = band_edges(i);
        if a < hi && z > lo {
            db = db.max(*b);
            any = true;
        }
    }
    if !any {
        let mid = (lo * hi).sqrt();
        let i = (0..BANDS).find(|&i| band_edges(i).1 > mid).unwrap_or(BANDS - 1);
        db = bands[i];
    }
    db
}

/// Level 0..1 of a sound at `db` (dBFS): [`RANGE_DB`] below the reference
/// is 0, the reference 1. The reference is `max_amplitude` (0–1 of full
/// scale) or, adaptive, the recent `peak_db`; `boost` (0–1) raises the
/// level by up to twice.
pub fn level(db: f32, peak_db: f32, max_amplitude: Option<f32>, boost: f32) -> f32 {
    let top = match max_amplitude {
        Some(a) => 20.0 * a.clamp(0.001, 1.0).log10(),
        // Quiet sounds are not blown up to full brightness.
        None => peak_db.max(-50.0),
    };
    let l = ((db - (top - RANGE_DB)) / RANGE_DB).clamp(0.0, 1.0);
    (l * (1.0 + boost.clamp(0.0, 1.0))).min(1.0)
}

/// The adaptive reference after `dt_s` seconds with loudest band
/// `loudest_db`: follows a louder sound at once, decays 6 dB per second.
pub fn next_peak(peak_db: f32, loudest_db: f32, dt_s: f32) -> f32 {
    loudest_db.max(peak_db - 6.0 * dt_s).max(SILENCE_DB)
}

#[cfg(test)]
mod tests {
    use super::{band_edges, level, next_peak, range_db, Analyzer, Fft, BANDS, FFT_SIZE, HOP, SILENCE_DB};

    #[test]
    fn fft_of_a_sine_peaks_at_its_bin() {
        let n = 64;
        let fft = Fft::new(n);
        let mut re: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 5.0 * i as f32 / n as f32).cos()).collect();
        let mut im = vec![0.0; n];
        fft.run(&mut re, &mut im);
        let mag: Vec<f32> = (0..n).map(|k| re[k].hypot(im[k])).collect();
        assert!((mag[5] - n as f32 / 2.0).abs() < 1e-3 && (mag[n - 5] - n as f32 / 2.0).abs() < 1e-3);
        assert!(mag.iter().enumerate().all(|(k, m)| k == 5 || k == n - 5 || *m < 1e-3));
        // DC.
        let mut re = vec![1.0; n];
        let mut im = vec![0.0; n];
        fft.run(&mut re, &mut im);
        assert!((re[0] - n as f32).abs() < 1e-3 && re[1].abs() < 1e-3);
    }

    fn bands_of(freq: f32, amp: f32) -> [f32; BANDS] {
        let rate = 48_000;
        let mut a = Analyzer::new(rate);
        let samples: Vec<f32> =
            (0..FFT_SIZE * 2).map(|i| amp * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin()).collect();
        let mut out = [SILENCE_DB; BANDS];
        let mut calls = 0;
        a.push(&samples, &mut out, |_| calls += 1);
        assert_eq!(calls, FFT_SIZE * 2 / HOP);
        out
    }

    #[test]
    fn a_tone_lights_its_band() {
        let out = bands_of(1000.0, 0.5);
        let loudest = (0..BANDS).max_by(|a, b| out[*a].total_cmp(&out[*b])).unwrap();
        let (lo, hi) = band_edges(loudest);
        assert!(lo <= 1000.0 && 1000.0 < hi, "1 kHz in band {loudest} ({lo}–{hi})");
        assert!((out[loudest] + 6.0).abs() < 1.5, "half scale is about -6 dBFS: {}", out[loudest]);
        assert!(out[0] < out[loudest] - 40.0, "far bands stay quiet: {out:?}");
        let bass = bands_of(60.0, 0.5);
        assert!(range_db(&bass, 16.0, 310.0) > range_db(&bass, 1000.0, 10_000.0) + 30.0);
        let silent = bands_of(1000.0, 0.0);
        assert!(silent.iter().all(|b| *b == SILENCE_DB));
    }

    #[test]
    fn levels() {
        assert_eq!(level(0.0, 0.0, None, 0.0), 1.0);
        assert_eq!(level(-45.0, 0.0, None, 0.0), 0.0);
        assert!((level(-22.5, 0.0, None, 0.0) - 0.5).abs() < 1e-6);
        assert_eq!(level(-22.5, 0.0, None, 1.0), 1.0, "boost doubles");
        // Custom maximum: 10 % of full scale is -20 dBFS.
        assert!(level(-20.0, 0.0, Some(0.1), 0.0) > 0.999);
        // Adaptive: a quiet room is not shown at full brightness.
        assert_eq!(level(-95.0, -95.0, None, 0.0), 0.0);
        assert_eq!(next_peak(-10.0, -3.0, 0.1), -3.0);
        assert!((next_peak(-10.0, -40.0, 0.5) + 13.0).abs() < 1e-6);
    }
}
