use std::f64::consts::TAU;

pub use seal_core::SoundCue;

pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;
const END_GAIN: f64 = 0.0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Waveform {
    Square,
    Sine,
    Triangle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneSpec {
    pub start_secs: f64,
    pub dur_secs: f64,
    pub freq_hz: f64,
    pub slide_to_hz: Option<f64>,
    pub waveform: Waveform,
    pub volume: f32,
}

const BLIP_TONES: [ToneSpec; 1] = [ToneSpec {
    start_secs: 0.0,
    dur_secs: 0.06,
    freq_hz: 760.0,
    slide_to_hz: None,
    waveform: Waveform::Square,
    volume: 0.025,
}];

const HAPPY_TONES: [ToneSpec; 3] = [
    ToneSpec {
        start_secs: 0.0,
        dur_secs: 0.09,
        freq_hz: 523.0,
        slide_to_hz: None,
        waveform: Waveform::Square,
        volume: 0.028,
    },
    ToneSpec {
        start_secs: 0.065,
        dur_secs: 0.09,
        freq_hz: 659.0,
        slide_to_hz: None,
        waveform: Waveform::Square,
        volume: 0.028,
    },
    ToneSpec {
        start_secs: 0.130,
        dur_secs: 0.09,
        freq_hz: 784.0,
        slide_to_hz: None,
        waveform: Waveform::Square,
        volume: 0.028,
    },
];

const THUD_TONES: [ToneSpec; 1] = [ToneSpec {
    start_secs: 0.0,
    dur_secs: 0.13,
    freq_hz: 150.0,
    slide_to_hz: Some(55.0),
    waveform: Waveform::Sine,
    volume: 0.06,
}];

const EAT_TONES: [ToneSpec; 2] = [
    ToneSpec {
        start_secs: 0.0,
        dur_secs: 0.07,
        freq_hz: 320.0,
        slide_to_hz: None,
        waveform: Waveform::Triangle,
        volume: 0.04,
    },
    ToneSpec {
        start_secs: 0.08,
        dur_secs: 0.10,
        freq_hz: 220.0,
        slide_to_hz: None,
        waveform: Waveform::Triangle,
        volume: 0.04,
    },
];

const POP_TONES: [ToneSpec; 1] = [ToneSpec {
    start_secs: 0.0,
    dur_secs: 0.05,
    freq_hz: 900.0,
    slide_to_hz: Some(1400.0),
    waveform: Waveform::Sine,
    volume: 0.03,
}];

const SAD_TONES: [ToneSpec; 1] = [ToneSpec {
    start_secs: 0.0,
    dur_secs: 0.20,
    freq_hz: 300.0,
    slide_to_hz: Some(180.0),
    waveform: Waveform::Triangle,
    volume: 0.03,
}];

pub const fn preset_tones(cue: SoundCue) -> &'static [ToneSpec] {
    match cue {
        SoundCue::Blip => &BLIP_TONES,
        SoundCue::Happy => &HAPPY_TONES,
        SoundCue::Thud => &THUD_TONES,
        SoundCue::Eat => &EAT_TONES,
        SoundCue::Pop => &POP_TONES,
        SoundCue::Sad => &SAD_TONES,
    }
}

pub fn cue_duration_secs(cue: SoundCue) -> f64 {
    preset_tones(cue)
        .iter()
        .map(|tone| tone.start_secs + tone.dur_secs)
        .fold(0.0, f64::max)
}

fn sample_waveform(waveform: Waveform, phase: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    match waveform {
        Waveform::Sine => (p * TAU).sin(),
        Waveform::Square => {
            if p < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        Waveform::Triangle => 1.0 - 4.0 * ((p + 0.25).fract() - 0.5).abs(),
    }
}

fn render_tone_into(out: &mut [f32], spec: &ToneSpec, sample_rate: u32) {
    let sr = f64::from(sample_rate);
    let start_idx = (spec.start_secs * sr).round() as usize;
    let len = (spec.dur_secs * sr).round() as usize;
    if len == 0 || start_idx >= out.len() {
        return;
    }
    let end_idx = (start_idx + len).min(out.len());
    let vol = f64::from(spec.volume.max(0.0));
    if vol <= 0.0 || spec.freq_hz <= 0.0 {
        return;
    }

    let decay_ratio = (END_GAIN / vol).clamp(1e-6, 1.0);
    let glide_ratio = spec
        .slide_to_hz
        .filter(|&f| f > 0.0 && f.is_finite())
        .map(|f1| f1 / spec.freq_hz);

    let mut phase = 0.0_f64;
    for (offset, slot) in out[start_idx..end_idx].iter_mut().enumerate() {
        let u = offset as f64 / len as f64;
        let freq = match glide_ratio {
            Some(ratio) => spec.freq_hz * ratio.powf(u),
            None => spec.freq_hz,
        };
        let env = vol * decay_ratio.powf(u);
        let sample = sample_waveform(spec.waveform, phase) * env;
        *slot += sample as f32;
        phase = (phase + freq / sr).fract();
    }
}

pub fn render_samples(cue: SoundCue, sample_rate: u32) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let total_samples = (cue_duration_secs(cue) * f64::from(sample_rate)).round() as usize;
    let mut out = vec![0.0_f32; total_samples];
    for spec in preset_tones(cue) {
        render_tone_into(&mut out, spec, sample_rate);
    }
    for s in &mut out {
        *s = if s.is_finite() {
            s.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }
    out
}

pub fn render_wav_bytes(cue: SoundCue, sample_rate: u32) -> Vec<u8> {
    let samples = render_samples(cue, sample_rate);
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        let pcm = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

struct WavCache {
    cues: [Vec<u8>; 6],
}

impl WavCache {
    fn new(sample_rate: u32) -> Self {
        Self {
            cues: [
                render_wav_bytes(SoundCue::Blip, sample_rate),
                render_wav_bytes(SoundCue::Happy, sample_rate),
                render_wav_bytes(SoundCue::Thud, sample_rate),
                render_wav_bytes(SoundCue::Eat, sample_rate),
                render_wav_bytes(SoundCue::Pop, sample_rate),
                render_wav_bytes(SoundCue::Sad, sample_rate),
            ],
        }
    }

    fn get(&self, cue: SoundCue) -> &[u8] {
        let idx = match cue {
            SoundCue::Blip => 0,
            SoundCue::Happy => 1,
            SoundCue::Thud => 2,
            SoundCue::Eat => 3,
            SoundCue::Pop => 4,
            SoundCue::Sad => 5,
        };
        &self.cues[idx]
    }
}

pub struct AudioPlayer {
    muted: bool,
    sample_rate: u32,
    cache: Option<WavCache>,
    device_init_attempted: bool,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new(false)
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        if self.cache.is_some() {
            unsafe {
                let _ = windows::Win32::Media::Audio::PlaySoundW(
                    windows::core::PCWSTR::null(),
                    None,
                    windows::Win32::Media::Audio::SND_PURGE,
                );
            }
        }
    }
}

impl AudioPlayer {
    pub fn new(muted: bool) -> Self {
        Self::with_sample_rate(muted, DEFAULT_SAMPLE_RATE)
    }

    pub fn with_sample_rate(muted: bool, sample_rate: u32) -> Self {
        Self {
            muted,
            sample_rate: sample_rate.max(1),
            cache: None,
            device_init_attempted: false,
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            if self.cache.is_some() {
                unsafe {
                    let _ = windows::Win32::Media::Audio::PlaySoundW(
                        windows::core::PCWSTR::null(),
                        None,
                        windows::Win32::Media::Audio::SND_PURGE,
                    );
                }
            }
            self.cache = None;
            self.device_init_attempted = false;
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn has_device(&self) -> bool {
        self.cache.is_some()
    }

    pub fn device_init_attempted(&self) -> bool {
        self.device_init_attempted
    }

    pub fn play(&mut self, cue: SoundCue) -> bool {
        if self.muted {
            return false;
        }
        let sample_rate = self.sample_rate;
        self.device_init_attempted = true;
        let cache = self.cache.get_or_insert_with(|| WavCache::new(sample_rate));
        let bytes = cache.get(cue);
        unsafe {
            windows::Win32::Media::Audio::PlaySoundW(
                windows::core::PCWSTR(bytes.as_ptr().cast()),
                None,
                windows::Win32::Media::Audio::SND_MEMORY
                    | windows::Win32::Media::Audio::SND_ASYNC
                    | windows::Win32::Media::Audio::SND_NODEFAULT,
            )
            .as_bool()
        }
    }

    pub fn play_all(&mut self, cues: &[SoundCue]) -> usize {
        if self.muted {
            return 0;
        }
        cues.iter().filter(|&&cue| self.play(cue)).count()
    }
}
