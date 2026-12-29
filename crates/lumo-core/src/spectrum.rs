//! Pure-Rust 4-band amplifier-style audio spectrum analyzer.
//!
//! Computes a 512-point Hann-windowed radix-2 FFT on mono float samples,
//! groups bins into four musical frequency bands with pink-noise tilt
//! compensation, applies adaptive peak tracking with a silence floor, and
//! shapes each bar with fast-attack / smooth-gravity-decay ballistics.

use std::f32::consts::TAU;

pub const BANDS: usize = 4;
const FFT_N: usize = 512;
const FLOOR_DB: f32 = -54.0;
const DYNAMIC_RANGE_DB: f32 = 34.0;
const MIN_PEAK_DB: f32 = -18.0;
const SNAP_ZERO: f32 = 0.004;

/// Musical frequency bands: (low_hz, high_hz, pink-noise tilt multiplier).
const BAND_RANGES: [(f32, f32, f32); BANDS] = [
    (40.0, 250.0, 1.00),     // Bass
    (250.0, 1000.0, 1.45),   // Low-mid
    (1000.0, 3500.0, 2.20),  // Upper-mid
    (3500.0, 12000.0, 3.20), // Treble
];

pub struct SpectrumAnalyzer {
    sample_rate: u32,
    ring: [f32; FFT_N],
    write_pos: usize,
    window: [f32; FFT_N],
    bands: [f32; BANDS],
    peak_env: f32,
}

impl SpectrumAnalyzer {
    pub fn new(sample_rate: u32) -> Self {
        let mut window = [0.0f32; FFT_N];
        let denom = (FFT_N - 1) as f32;
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (TAU * i as f32 / denom).cos());
        }
        Self {
            sample_rate: sample_rate.max(8_000),
            ring: [0.0; FFT_N],
            write_pos: 0,
            window,
            bands: [0.0; BANDS],
            peak_env: MIN_PEAK_DB,
        }
    }

    pub fn push_mono(&mut self, samples: &[f32]) {
        for &s in samples {
            let v = if s.is_finite() { s } else { 0.0 };
            self.ring[self.write_pos] = v;
            self.write_pos = (self.write_pos + 1) & (FFT_N - 1);
        }
    }

    pub fn compute(&mut self, dt_s: f32) -> [f32; BANDS] {
        let dt = dt_s.clamp(0.001, 0.25);
        let mut re = [0.0f32; FFT_N];
        let mut im = [0.0f32; FFT_N];

        // Read circular buffer chronologically with Hann window applied.
        for i in 0..FFT_N {
            let idx = (self.write_pos + i) & (FFT_N - 1);
            re[i] = self.ring[idx] * self.window[i];
        }

        fft_in_place(&mut re, &mut im);

        let bin_hz = self.sample_rate as f32 / FFT_N as f32;
        let half = FFT_N / 2;
        // Compensate for Hann coherent gain (0.5) and FFT size (FFT_N / 2).
        let norm = 4.0 / FFT_N as f32;

        let mut band_db = [FLOOR_DB; BANDS];
        let mut max_db = FLOOR_DB;

        for (b, &(lo, hi, tilt)) in BAND_RANGES.iter().enumerate() {
            let start = ((lo / bin_hz).floor() as usize).clamp(1, half - 1);
            let end = ((hi / bin_hz).ceil() as usize).clamp(start + 1, half);
            let mut sum_sq = 0.0f32;
            let count = (end - start) as f32;
            for k in start..end {
                let mag = (re[k] * re[k] + im[k] * im[k]).sqrt() * norm;
                sum_sq += mag * mag;
            }
            let rms = (sum_sq / count).sqrt() * tilt;
            let db = 20.0 * (rms + 1e-6).log10();
            band_db[b] = db;
            if db > max_db {
                max_db = db;
            }
        }

        // Adaptive peak envelope: tracks loud passages quickly and relaxes gently.
        let target_peak = max_db.max(MIN_PEAK_DB);
        if target_peak > self.peak_env {
            self.peak_env += (target_peak - self.peak_env) * 0.35;
        } else {
            self.peak_env = (self.peak_env - 6.0 * dt).max(MIN_PEAK_DB);
        }

        let range_lo = (self.peak_env - DYNAMIC_RANGE_DB).max(FLOOR_DB);
        let range_hi = self.peak_env.max(range_lo + 1.0);
        let attack = 1.0 - (-dt / 0.020).exp();
        let decay = 1.0 - (-dt / 0.095).exp();

        for b in 0..BANDS {
            let target = if band_db[b] <= FLOOR_DB {
                0.0
            } else {
                ((band_db[b] - range_lo) / (range_hi - range_lo)).clamp(0.0, 1.0)
            };
            let cur = self.bands[b];
            let coeff = if target > cur { attack } else { decay };
            let next = cur + (target - cur) * coeff;
            self.bands[b] = if next < SNAP_ZERO { 0.0 } else { next.clamp(0.0, 1.0) };
        }
        self.bands
    }

    pub fn decay_silence(&mut self, dt_s: f32) -> [f32; BANDS] {
        let dt = dt_s.clamp(0.001, 0.25);
        let decay = 1.0 - (-dt / 0.095).exp();
        self.peak_env = (self.peak_env - 6.0 * dt).max(MIN_PEAK_DB);
        for v in &mut self.bands {
            *v *= 1.0 - decay;
            if *v < SNAP_ZERO {
                *v = 0.0;
            }
        }
        self.bands
    }
}

/// In-place iterative radix-2 Cooley-Tukey FFT (`re.len() == FFT_N`).
fn fft_in_place(re: &mut [f32; FFT_N], im: &mut [f32; FFT_N]) {
    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..FFT_N {
        let mut bit = FFT_N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2;
    while len <= FFT_N {
        let half = len / 2;
        let angle = -TAU / len as f32;
        let (w_step_r, w_step_i) = (angle.cos(), angle.sin());
        let mut start = 0;
        while start < FFT_N {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for k in 0..half {
                let even = start + k;
                let odd = even + half;
                let tr = wr * re[odd] - wi * im[odd];
                let ti = wr * im[odd] + wi * re[odd];
                re[odd] = re[even] - tr;
                im[odd] = im[even] - ti;
                re[even] += tr;
                im[even] += ti;
                let next_wr = wr * w_step_r - wi * w_step_i;
                wi = wr * w_step_i + wi * w_step_r;
                wr = next_wr;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_wave(freq_hz: f32, sample_rate: u32, len: usize, amp: f32) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (TAU * freq_hz * i as f32 / sample_rate as f32).sin())
            .collect()
    }

    #[test]
    fn pure_tones_excite_their_matching_musical_band() {
        let sr = 48_000;
        for (freq, expected_band) in [(100.0, 0), (500.0, 1), (2000.0, 2), (6000.0, 3)] {
            let mut analyzer = SpectrumAnalyzer::new(sr);
            let samples = sine_wave(freq, sr, FFT_N * 2, 0.8);
            analyzer.push_mono(&samples);
            let mut bands = [0.0; BANDS];
            for _ in 0..6 {
                bands = analyzer.compute(0.016);
            }
            let (peak_idx, &peak_val) = bands
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap();
            assert_eq!(peak_idx, expected_band, "{freq} Hz -> {bands:?}");
            assert!(peak_val > 0.5, "{freq} Hz peak too low: {bands:?}");
        }
    }

    #[test]
    fn silence_produces_zero_and_decays_cleanly() {
        let mut analyzer = SpectrumAnalyzer::new(48_000);
        let silence = [0.0f32; FFT_N];
        analyzer.push_mono(&silence);
        assert_eq!(analyzer.compute(0.016), [0.0; BANDS]);

        // Excite band 0, then verify smooth decay down to exact zero.
        analyzer.push_mono(&sine_wave(120.0, 48_000, FFT_N, 0.9));
        let excited = analyzer.compute(0.016);
        assert!(excited[0] > 0.3, "expected excitation: {excited:?}");

        let after_one = analyzer.decay_silence(0.016);
        assert!(after_one[0] < excited[0] && after_one[0] > 0.0, "expected smooth decay: {after_one:?} vs {excited:?}");

        let mut cur = after_one;
        for _ in 0..100 {
            cur = analyzer.decay_silence(0.016);
        }
        assert_eq!(cur, [0.0; BANDS], "expected exact zero after silence");
    }

    #[test]
    fn attack_is_faster_than_decay() {
        let mut analyzer = SpectrumAnalyzer::new(48_000);
        analyzer.push_mono(&sine_wave(120.0, 48_000, FFT_N, 0.9));
        let rise = analyzer.compute(0.016)[0];
        let after_decay = analyzer.decay_silence(0.016)[0];
        let drop = rise - after_decay;
        assert!(rise > 0.45, "attack should climb quickly: {rise}");
        assert!(drop < rise * 0.35, "decay should fall more gently than attack: rise={rise} drop={drop}");
    }
}
