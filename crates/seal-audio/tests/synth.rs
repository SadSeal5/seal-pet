use std::time::Instant;

use seal_audio::{
    cue_duration_secs, render_samples, render_wav_bytes, AudioPlayer, SoundCue, DEFAULT_SAMPLE_RATE,
};

const SR: u32 = DEFAULT_SAMPLE_RATE;

fn zero_crossing_freq_hz(samples: &[f32], sample_rate: u32) -> f64 {
    let mut crossings = 0usize;
    let mut prev_sign = 0i8;
    for &s in samples {
        let sign = if s > 1e-6 {
            1
        } else if s < -1e-6 {
            -1
        } else {
            0
        };
        if sign != 0 {
            if prev_sign != 0 && sign != prev_sign {
                crossings += 1;
            }
            prev_sign = sign;
        }
    }
    let dur_secs = samples.len() as f64 / f64::from(sample_rate);
    (crossings as f64 / 2.0) / dur_secs
}

fn slice_ms(samples: &[f32], start_ms: usize, end_ms: usize, sample_rate: u32) -> &[f32] {
    let start = start_ms * sample_rate as usize / 1000;
    let end = (end_ms * sample_rate as usize / 1000).min(samples.len());
    &samples[start..end]
}

#[test]
fn presets_have_valid_amplitude_no_nan_and_exact_durations() {
    let expected_durations = [
        (SoundCue::Blip, 0.06),
        (SoundCue::Happy, 0.22),
        (SoundCue::Thud, 0.13),
        (SoundCue::Eat, 0.18),
        (SoundCue::Pop, 0.05),
        (SoundCue::Sad, 0.20),
    ];

    for (cue, dur) in expected_durations {
        assert!((cue_duration_secs(cue) - dur).abs() < 1e-9);
        let samples = render_samples(cue, SR);
        let expected_len = (dur * f64::from(SR)).round() as usize;
        assert_eq!(samples.len(), expected_len, "cue {cue:?} sample length");
        assert!(samples.iter().all(|s| !s.is_nan()), "cue {cue:?} had NaN");
        let peak = samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.0 && peak <= 1.0, "cue {cue:?} peak {peak}");
    }

    assert!(render_samples(SoundCue::Blip, 0).is_empty());
}

#[test]
fn all_six_presets_match_expected_dominant_frequencies() {
    let blip = render_samples(SoundCue::Blip, SR);
    let f_blip = zero_crossing_freq_hz(&blip, SR);
    assert!((f_blip - 760.0).abs() < 25.0, "blip freq: {f_blip}");

    let happy = render_samples(SoundCue::Happy, SR);
    let f_h1 = zero_crossing_freq_hz(slice_ms(&happy, 0, 60, SR), SR);
    let f_h2 = zero_crossing_freq_hz(slice_ms(&happy, 92, 128, SR), SR);
    let f_h3 = zero_crossing_freq_hz(slice_ms(&happy, 158, 215, SR), SR);
    assert!((f_h1 - 523.0).abs() < 25.0, "happy note 1: {f_h1}");
    assert!((f_h2 - 659.0).abs() < 25.0, "happy note 2: {f_h2}");
    assert!((f_h3 - 784.0).abs() < 25.0, "happy note 3: {f_h3}");

    let thud = render_samples(SoundCue::Thud, SR);
    let f_thud = zero_crossing_freq_hz(&thud, SR);
    assert!((55.0..=150.0).contains(&f_thud), "thud freq: {f_thud}");

    let eat = render_samples(SoundCue::Eat, SR);
    let f_e1 = zero_crossing_freq_hz(slice_ms(&eat, 0, 68, SR), SR);
    let gap = slice_ms(&eat, 71, 79, SR);
    assert!(gap.iter().all(|&s| s == 0.0), "expected silence gap in Eat");
    let f_e2 = zero_crossing_freq_hz(slice_ms(&eat, 82, 178, SR), SR);
    assert!((f_e1 - 320.0).abs() < 25.0, "eat note 1: {f_e1}");
    assert!((f_e2 - 220.0).abs() < 25.0, "eat note 2: {f_e2}");

    let pop = render_samples(SoundCue::Pop, SR);
    let f_pop = zero_crossing_freq_hz(&pop, SR);
    assert!((900.0..=1400.0).contains(&f_pop), "pop freq: {f_pop}");

    let sad = render_samples(SoundCue::Sad, SR);
    let f_sad = zero_crossing_freq_hz(&sad, SR);
    assert!((180.0..=300.0).contains(&f_sad), "sad freq: {f_sad}");
}

#[test]
fn muted_player_is_noop_without_device_init() {
    let mut player = AudioPlayer::new(true);
    assert!(player.is_muted());
    assert!(!player.play(SoundCue::Blip));
    assert_eq!(
        player.play_all(&[SoundCue::Happy, SoundCue::Eat, SoundCue::Sad]),
        0
    );
    assert!(!player.device_init_attempted());
}

#[test]
fn wav_bytes_and_unmuted_play_do_not_crash() {
    let wav = render_wav_bytes(SoundCue::Blip, SR);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[36..40], b"data");
    let expected_samples = (0.06 * f64::from(SR)).round() as usize;
    assert_eq!(wav.len(), 44 + expected_samples * 2);

    let mut player = AudioPlayer::new(false);
    let _ = player.play(SoundCue::Blip);
    assert!(player.device_init_attempted());
    assert!(player.has_device());
}

#[test]
#[ignore]
fn bench_synth() {
    let cues = [
        SoundCue::Blip,
        SoundCue::Happy,
        SoundCue::Thud,
        SoundCue::Eat,
        SoundCue::Pop,
        SoundCue::Sad,
    ];
    let start = Instant::now();
    let mut total_samples = 0usize;
    for _ in 0..1_000 {
        for &cue in &cues {
            let s = render_samples(cue, SR);
            total_samples += s.len();
        }
    }
    let elapsed = start.elapsed();
    println!(
        "[bench] synth 6k cues ({total_samples} samples): {:.3} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}
