//! Audio checks tied to the score: loudness of the mix per bar, and how clearly the melody
//! stands out from everything else in its own frequency band (from the rendered stems).

use crate::xml::Score;

pub fn read_mono(path: &str) -> Option<(u32, Vec<f32>)> {
    let mut r = hound::WavReader::open(path).ok()?;
    let spec = r.spec();
    let ch = spec.channels as usize;
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().filter_map(Result::ok).map(|s| s as f32 * scale).collect()
        }
    };
    let mono: Vec<f32> = data.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    Some((spec.sample_rate, mono))
}

fn read_channels(path: &str) -> Option<(u32, Vec<Vec<f32>>)> {
    let mut r = hound::WavReader::open(path).ok()?;
    let spec = r.spec();
    let ch = spec.channels as usize;
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().filter_map(Result::ok).map(|s| s as f32 * scale).collect()
        }
    };
    let mut out = vec![Vec::with_capacity(data.len() / ch); ch];
    for c in data.chunks(ch) {
        for (k, v) in c.iter().enumerate() {
            out[k].push(*v);
        }
    }
    Some((spec.sample_rate, out))
}

fn biquad(x: &[f32], b: [f64; 3], a: [f64; 3]) -> Vec<f32> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let v = v as f64;
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
            x2 = x1;
            x1 = v;
            y2 = y1;
            y1 = y;
            y as f32
        })
        .collect()
}

/// BS.1770 K-weighting (shelf + high-pass), coefficients derived for any sample rate
fn k_weight(x: &[f32], fs: f64) -> Vec<f32> {
    let pi = std::f64::consts::PI;
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (pi * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let b = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0];
    let a = [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    let y = biquad(x, b, a);
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (pi * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let a = [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    biquad(&y, [1.0, -2.0, 1.0], a)
}

/// loudness (LUFS, ungated) of the mix over each bar
pub fn bar_loudness(sc: &Score, wav: &str) -> Option<Vec<f64>> {
    let (sr, ch) = read_channels(wav)?;
    let kw: Vec<Vec<f32>> = ch.iter().map(|c| k_weight(c, sr as f64)).collect();
    Some(
        sc.measures
            .iter()
            .map(|m| {
                let (a, b) = ((m.t0 * sr as f64) as usize, ((m.t1 * sr as f64) as usize).min(kw[0].len()));
                if b <= a {
                    return -120.0;
                }
                let ms: f64 = kw.iter().map(|c| c[a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (b - a) as f64).sum();
                if ms > 0.0 {
                    -0.691 + 10.0 * ms.log10()
                } else {
                    -120.0
                }
            })
            .collect(),
    )
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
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
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (ar, ai) = (re[i + k], im[i + k]);
                let (br, bi) = (re[i + k + len / 2] * cr - im[i + k + len / 2] * ci, re[i + k + len / 2] * ci + im[i + k + len / 2] * cr);
                re[i + k] = ar + br;
                im[i + k] = ai + bi;
                re[i + k + len / 2] = ar - br;
                im[i + k + len / 2] = ai - bi;
                let t = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = t;
            }
        }
        len <<= 1;
    }
}

/// energy of a stem in a frequency band per bar: bands[bar] = (lo Hz, hi Hz), or None
/// `gain_db` is the mix gain per bar (a fader ridden through a section changes it).
pub fn band_energy(sc: &Score, wav: &str, bands: &[Option<(f64, f64)>], gain_db: &[f64]) -> Option<(Vec<f64>, Vec<f64>)> {
    let (sr, x) = read_mono(wav)?;
    let n = 4096;
    let hop = 2048;
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
    let mut band = vec![0.0f64; sc.measures.len()];
    let mut full = vec![0.0f64; sc.measures.len()];
    let mut bar = 0usize;
    let mut s = 0usize;
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    while s + n <= x.len() {
        let tc = (s + n / 2) as f64 / sr as f64;
        while bar + 1 < sc.measures.len() && tc >= sc.measures[bar].t1 {
            bar += 1;
        }
        if tc >= sc.measures[bar].t0 && tc < sc.measures[bar].t1 {
            for i in 0..n {
                re[i] = x[s + i] * win[i];
                im[i] = 0.0;
            }
            fft(&mut re, &mut im);
            let g = 10f64.powf(gain_db[bar] / 10.0);
            let (lo, hi) = bands[bar].map_or((0usize, 0usize), |(a, b)| (((a * n as f64) / sr as f64) as usize, (((b * n as f64) / sr as f64) as usize).min(n / 2)));
            for k in 1..n / 2 {
                let p = (re[k] as f64).powi(2) + (im[k] as f64).powi(2);
                full[bar] += p * g;
                if k >= lo && k <= hi {
                    band[bar] += p * g;
                }
            }
        }
        s += hop;
    }
    Some((band, full))
}

/// third-octave bands from 25 Hz to 25 kHz (centre 1 kHz is band 17)
pub const NBANDS: usize = 31;

fn band_of(f: f64) -> Option<usize> {
    let k = (3.0 * (f / 1000.0).log2() + 17.0).round();
    (k >= 0.0 && (k as usize) < NBANDS).then_some(k as usize)
}

/// a stem's energy per bar in third-octave bands, with the mix gain of each bar applied
pub fn bar_spectra(sc: &Score, wav: &str, gain_db: &[f64]) -> Option<Vec<[f64; NBANDS]>> {
    let (sr, x) = read_mono(wav)?;
    let n = 4096;
    let hop = 2048;
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
    let bin_band: Vec<Option<usize>> = (0..n / 2).map(|k| if k == 0 { None } else { band_of(k as f64 * sr as f64 / n as f64) }).collect();
    let mut out = vec![[0.0f64; NBANDS]; sc.measures.len()];
    let mut bar = 0usize;
    let mut s = 0usize;
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    while s + n <= x.len() {
        let tc = (s + n / 2) as f64 / sr as f64;
        while bar + 1 < sc.measures.len() && tc >= sc.measures[bar].t1 {
            bar += 1;
        }
        if tc >= sc.measures[bar].t0 && tc < sc.measures[bar].t1 {
            for i in 0..n {
                re[i] = x[s + i] * win[i];
                im[i] = 0.0;
            }
            fft(&mut re, &mut im);
            let g = 10f64.powf(gain_db[bar] / 10.0);
            for k in 1..n / 2 {
                if let Some(b) = bin_band[k] {
                    out[bar][b] += ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)) * g;
                }
            }
        }
        s += hop;
    }
    Some(out)
}

/// energy of a third-octave spectrum between two frequencies (bands weighted by their overlap)
pub fn band_sum(spec: &[f64; NBANDS], lo: f64, hi: f64) -> f64 {
    let (l, h) = (lo.max(1.0).log2(), hi.max(1.0).log2());
    (0..NBANDS)
        .map(|k| {
            let c = (1000.0f64).log2() + (k as f64 - 17.0) / 3.0;
            let (a, b) = (c - 1.0 / 6.0, c + 1.0 / 6.0);
            let ov = (b.min(h) - a.max(l)).max(0.0) / (b - a);
            spec[k] * ov
        })
        .sum()
}
