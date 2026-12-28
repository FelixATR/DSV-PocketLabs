use std::f64::consts::PI;

use crate::model::ScopeFftSpectrum;

/// Computes a Hann-windowed radix-2 FFT spectrum across the entire captured scope window.
///
/// Resamples/boxcar-averages `samples_mv` across the full capture duration into a
/// power-of-2 buffer (up to `1024` points -> `512` exact linear frequency bins), so the
/// frequency resolution `df = 1 / capture_duration_s` automatically matches the active
/// timebase from nanoseconds to tens of milliseconds.
pub fn compute_scope_fft(
    samples_mv: &[f32],
    sample_rate_hz: u64,
    capture_duration_s: f64,
) -> Option<ScopeFftSpectrum> {
    if samples_mv.len() < 32 || capture_duration_s <= 0.0 || sample_rate_hz == 0 {
        return None;
    }

    // Choose power-of-2 FFT size up to 1024 that does not exceed available samples
    let mut n = 1024usize;
    while n > samples_mv.len() && n > 64 {
        n >>= 1;
    }
    if samples_mv.len() < n {
        return None;
    }

    // Boxcar-average full window into `n` evenly spaced samples (natural anti-aliasing)
    let mut windowed = vec![0.0f64; n];
    let mut mean = 0.0f64;
    let total = samples_mv.len();
    for i in 0..n {
        let s0 = (i * total) / n;
        let s1 = (((i + 1) * total) / n).max(s0 + 1).min(total);
        let mut acc = 0.0f64;
        for &v in &samples_mv[s0..s1] {
            acc += v as f64;
        }
        let avg = acc / ((s1 - s0) as f64);
        windowed[i] = avg;
        mean += avg;
    }
    mean /= n as f64;

    // Remove DC mean and apply Hann window
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    let denom = (n - 1) as f64;
    for i in 0..n {
        let w = 0.5 * (1.0 - (2.0 * PI * (i as f64) / denom).cos());
        re[i] = (windowed[i] - mean) * w;
    }

    fft_radix2_in_place(&mut re, &mut im);

    let eff_sample_rate_hz = (n as f64) / capture_duration_s;
    let bin_hz = eff_sample_rate_hz / (n as f64);
    let half = n / 2;

    // Hann window coherent gain is 0.5; single-sided RMS voltage = (2 / (0.5 * N * sqrt(2))) * |X[k]| / 1000
    let scale_v_rms = (2.0 / (0.5 * (n as f64) * std::f64::consts::SQRT_2)) * 1e-3;

    let mut bins_dbv = Vec::with_capacity(half);
    let mut peak_freq_hz = 0.0f32;
    let mut peak_dbv = -100.0f32;

    for k in 0..half {
        let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
        let v_rms = mag * scale_v_rms;
        let dbv = if v_rms > 1e-5 {
            (20.0 * v_rms.log10()).clamp(-100.0, 40.0) as f32
        } else {
            -100.0f32
        };
        let rounded = (dbv * 10.0).round() / 10.0;
        bins_dbv.push(rounded);

        // Skip DC bin (k = 0) when finding AC spectral peak
        if k >= 1 && rounded > peak_dbv {
            peak_dbv = rounded;
            peak_freq_hz = (k as f64 * bin_hz) as f32;
        }
    }

    Some(ScopeFftSpectrum {
        bin_hz: bin_hz as f32,
        nyquist_hz: (eff_sample_rate_hz * 0.5) as f32,
        peak_freq_hz,
        peak_dbv,
        bins_dbv,
    })
}

fn fft_radix2_in_place(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && n == im.len());

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Iterative Cooley-Tukey butterflies
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / (len as f64);
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let half = len / 2;

        let mut i = 0usize;
        while i < n {
            let mut w_re = 1.0f64;
            let mut w_im = 0.0f64;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;

                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;

                let next_w_re = w_re * wlen_re - w_im * wlen_im;
                let next_w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
                w_im = next_w_im;
            }
            i += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn fft_detects_exact_sine_peak_and_amplitude() {
        // 1.0 Vrms (1.414 V peak) 5 kHz sine across 5 ms window (25 cycles)
        let fs = 2_000_000u64;
        let duration_s = 0.005;
        let n_raw = (fs as f64 * duration_s) as usize;
        let amp_mv = 1000.0 * std::f64::consts::SQRT_2;
        let samples: Vec<f32> = (0..n_raw)
            .map(|i| {
                let t = (i as f64) / (fs as f64);
                (amp_mv * (TAU * 5_000.0 * t).sin() + 1500.0) as f32 // with +1.5V DC offset
            })
            .collect();

        let spec = compute_scope_fft(&samples, fs, duration_s).expect("fft");
        assert_eq!(spec.bins_dbv.len(), 512);
        // Peak should be within 1 bin (200 Hz) of 5000 Hz and ~0 dBV (1.0 Vrms)
        assert!(
            (spec.peak_freq_hz - 5_000.0).abs() <= spec.bin_hz * 1.1,
            "peak_freq_hz={} bin_hz={}",
            spec.peak_freq_hz,
            spec.bin_hz
        );
        assert!(
            spec.peak_dbv.abs() < 1.2,
            "expected ~0 dBV for 1 Vrms sine, got {} dBV",
            spec.peak_dbv
        );
    }

    #[test]
    fn fft_reveals_square_wave_odd_harmonics() {
        // 1 kHz 0..3V square wave across 5 ms window (matches user's FNIRSI test signal!)
        let fs = 1_000_000u64;
        let duration_s = 0.005;
        let n_raw = (fs as f64 * duration_s) as usize;
        let samples: Vec<f32> = (0..n_raw)
            .map(|i| {
                let t = (i as f64) / (fs as f64);
                if (TAU * 1_000.0 * t).sin() >= 0.0 {
                    3000.0
                } else {
                    0.0
                }
            })
            .collect();

        let spec = compute_scope_fft(&samples, fs, duration_s).expect("fft");
        let bin = |hz: f32| -> usize { (hz / spec.bin_hz).round() as usize };
        let b1 = spec.bins_dbv[bin(1_000.0)];
        let b2 = spec.bins_dbv[bin(2_000.0)];
        let b3 = spec.bins_dbv[bin(3_000.0)];
        let b5 = spec.bins_dbv[bin(5_000.0)];

        // Fundamental (1 kHz) > 3rd harmonic (~-9.5 dB) > 5th harmonic (~-14 dB), even 2nd strongly suppressed
        assert!((spec.peak_freq_hz - 1_000.0).abs() <= spec.bin_hz);
        assert!(b1 - b3 > 8.0 && b1 - b3 < 11.5, "b1={b1} b3={b3}");
        assert!(b1 - b5 > 12.5 && b1 - b5 < 16.5, "b1={b1} b5={b5}");
        assert!(b3 - b2 > 15.0, "even harmonic should be suppressed: b2={b2} b3={b3}");
    }
}
