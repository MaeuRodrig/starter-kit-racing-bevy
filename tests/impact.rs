//! Headless pure DSP tests for the impact synth (plan §3.6, §4 R7): deterministic LCG fills,
//! buffer length, peak normalisation, hardness sets, set selection and the seeded variation bank.
//! The mixer-voice one-shot assertions live in `tests/audio.rs`; this file stays device- and
//! framework-free.

use std::sync::Arc;

use starter_kit_racing::audio::impact::{
    IMPACT_SAMPLE_RATE, ImpactSoundMode, ImpactSynth, ImpactSynthBank, create_impact_buffer,
    fill_impact, impact_buffer_len, impact_set_index,
};
use starter_kit_racing::config::Tuning;

const REL_TOL: f32 = 1e-4;

#[test]
fn same_seed_and_hardness_produce_identical_buffers() {
    let tuning = Tuning::default();
    let a = create_impact_buffer(IMPACT_SAMPLE_RATE, 5, tuning.impact_hardness_soft, &tuning);
    let b = create_impact_buffer(IMPACT_SAMPLE_RATE, 5, tuning.impact_hardness_soft, &tuning);
    assert_eq!(a.len(), b.len(), "same parameters give the same length");
    assert!(
        a.iter()
            .zip(&b)
            .all(|(left, right)| left.to_bits() == right.to_bits()),
        "same seed and hardness render bit-identical buffers"
    );

    // `fill_impact` is the same fill on caller-owned data and clears stale samples first.
    let mut prefilled = vec![1.25_f32; a.len()];
    fill_impact(
        &mut prefilled,
        IMPACT_SAMPLE_RATE,
        5,
        tuning.impact_hardness_soft,
        &tuning,
    );
    assert_eq!(
        prefilled, a,
        "fill_impact overwrites the buffer and matches create_impact_buffer"
    );

    let c = create_impact_buffer(IMPACT_SAMPLE_RATE, 6, tuning.impact_hardness_soft, &tuning);
    assert_ne!(a, c, "different seeds differ");
}

#[test]
fn buffer_length_matches_duration_and_all_samples_are_finite() {
    let tuning = Tuning::default();
    assert_eq!(
        impact_buffer_len(IMPACT_SAMPLE_RATE, &tuning),
        26_460,
        "0.6 s at 44 100 Hz floors to 26 460 samples"
    );
    let soft = create_impact_buffer(IMPACT_SAMPLE_RATE, 1, tuning.impact_hardness_soft, &tuning);
    assert_eq!(soft.len(), impact_buffer_len(IMPACT_SAMPLE_RATE, &tuning));
    assert!(
        soft.iter().all(|sample| sample.is_finite()),
        "soft impact is finite"
    );

    let hard = create_impact_buffer(IMPACT_SAMPLE_RATE, 4, tuning.impact_hardness_hard, &tuning);
    assert_eq!(
        hard.len(),
        soft.len(),
        "both hardness sets share the duration"
    );
    assert!(
        hard.iter().all(|sample| sample.is_finite()),
        "hard impact is finite"
    );
}

#[test]
fn rendered_buffers_normalize_to_the_tuning_peak() {
    let tuning = Tuning::default();
    for (seed, hardness, label) in [
        (1_u32, tuning.impact_hardness_soft, "soft"),
        (4_u32, tuning.impact_hardness_hard, "hard"),
    ] {
        let buffer = create_impact_buffer(IMPACT_SAMPLE_RATE, seed, hardness, &tuning);
        let peak = buffer
            .iter()
            .fold(0.0_f32, |max, sample| max.max(sample.abs()));
        let tolerance = tuning.impact_normalize_peak * REL_TOL;
        assert!(
            (peak - tuning.impact_normalize_peak).abs() <= tolerance,
            "{label} peak expected {} within {tolerance}, got {peak}",
            tuning.impact_normalize_peak
        );
    }
}

#[test]
fn hard_hardness_set_differs_from_soft_and_carries_more_energy() {
    let tuning = Tuning::default();
    let seed = 1;
    let soft = create_impact_buffer(
        IMPACT_SAMPLE_RATE,
        seed,
        tuning.impact_hardness_soft,
        &tuning,
    );
    let hard = create_impact_buffer(
        IMPACT_SAMPLE_RATE,
        seed,
        tuning.impact_hardness_hard,
        &tuning,
    );
    assert_ne!(
        soft, hard,
        "soft and hard sets are not identical for the same seed"
    );

    let energy = |buffer: &[f32]| buffer.iter().map(|s| s * s).sum::<f32>();
    let soft_energy = energy(&soft);
    let hard_energy = energy(&hard);
    assert!(
        hard_energy > soft_energy,
        "hard set has more energy: soft {soft_energy}, hard {hard_energy}"
    );

    let rms = |buffer: &[f32]| (energy(buffer) / buffer.len() as f32).sqrt();
    assert!(
        rms(&hard) > rms(&soft),
        "hard set has higher RMS: soft {}, hard {}",
        rms(&soft),
        rms(&hard)
    );
}

#[test]
fn impact_set_index_switches_at_hard_velocity_with_strict_boundary() {
    let tuning = Tuning::default();
    assert_eq!(
        impact_set_index(0.0, &tuning),
        0,
        "zero speed selects the soft set"
    );
    assert_eq!(
        impact_set_index(tuning.impact_hard_velocity - 0.01, &tuning),
        0,
        "below hard velocity selects the soft set"
    );
    assert_eq!(
        impact_set_index(tuning.impact_hard_velocity, &tuning),
        tuning.impact_variations,
        "exactly hard velocity selects the hard set (JS strict `<`)"
    );
    assert_eq!(
        impact_set_index(6.0, &tuning),
        tuning.impact_variations,
        "high speed selects the hard set"
    );
}

#[test]
fn impact_synth_holds_the_rendered_buffer_as_a_finite_mono_source() {
    let tuning = Tuning::default();
    let rendered =
        create_impact_buffer(IMPACT_SAMPLE_RATE, 2, tuning.impact_hardness_soft, &tuning);
    let synth = ImpactSynth::new(rendered.clone(), IMPACT_SAMPLE_RATE);

    assert_eq!(synth.sample_rate, IMPACT_SAMPLE_RATE, "44 100 Hz source");
    assert_eq!(
        synth.samples.len(),
        rendered.len(),
        "synth carries the whole rendered buffer"
    );
    assert_eq!(
        &synth.samples[..],
        &rendered[..],
        "synth samples equal the rendered buffer"
    );
    assert!(
        synth.samples.iter().all(|sample| sample.is_finite()),
        "stored samples are finite"
    );
    let cloned = synth.clone();
    assert!(
        Arc::ptr_eq(&cloned.samples, &synth.samples),
        "clone shares the sample storage without copying"
    );
    let expected_secs = rendered.len() as f32 / IMPACT_SAMPLE_RATE as f32;
    assert!(
        (synth.duration_seconds() - expected_secs).abs() < 1e-5,
        "duration matches the stored sample count"
    );
}

#[test]
fn impact_synth_bank_renders_seeded_variations_and_picks_deterministically() {
    let tuning = Tuning::default();
    assert_eq!(
        ImpactSoundMode::default(),
        ImpactSoundMode::Sample,
        "Godot `impact.ogg` sample mode is the default"
    );

    let mut bank = ImpactSynthBank::new(&tuning);

    let variations = tuning.impact_variations;
    assert_eq!(variations, 3, "default Tuning has three variations per set");
    assert_eq!(
        bank.buffers.len(),
        2 * variations,
        "two hardness sets times variations"
    );
    assert_eq!(bank.next_variation, 0, "bank starts at the first variation");

    for index in 0..variations {
        let soft_seed = (index + 1) as u32;
        let expected_soft = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            soft_seed,
            tuning.impact_hardness_soft,
            &tuning,
        );
        assert_eq!(
            &bank.buffers[index].samples[..],
            &expected_soft[..],
            "soft variation {index} uses seed {soft_seed} and soft hardness"
        );
        assert_eq!(bank.buffers[index].sample_rate, IMPACT_SAMPLE_RATE);

        let hard_index = variations + index;
        let hard_seed = (variations + index + 1) as u32;
        let expected_hard = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            hard_seed,
            tuning.impact_hardness_hard,
            &tuning,
        );
        assert_eq!(
            &bank.buffers[hard_index].samples[..],
            &expected_hard[..],
            "hard variation {index} uses seed {hard_seed} and hard hardness"
        );
        assert_eq!(bank.buffers[hard_index].sample_rate, IMPACT_SAMPLE_RATE);
    }

    // Soft picks walk variations 0, 1, 2, then wrap to 0.
    let soft_picks: Vec<usize> = (0..3)
        .map(|_| {
            let picked = bank.pick(1.0, &tuning).expect("soft variation exists");
            bank.buffers
                .iter()
                .position(|buffer| Arc::ptr_eq(&buffer.samples, &picked.samples))
                .expect("picked buffer comes from the bank")
        })
        .collect();
    assert_eq!(
        soft_picks,
        vec![0, 1, 2],
        "soft speeds cycle the soft variations in order"
    );
    assert_eq!(bank.next_variation, 3, "one increment per pick");

    // Hard picks continue the variation counter: indices 3, 4, 5, then wrap.
    let hard_picks: Vec<usize> = (0..3)
        .map(|_| {
            let picked = bank.pick(2.5, &tuning).expect("hard variation exists");
            bank.buffers
                .iter()
                .position(|buffer| Arc::ptr_eq(&buffer.samples, &picked.samples))
                .expect("picked buffer comes from the bank")
        })
        .collect();
    assert_eq!(
        hard_picks,
        vec![3, 4, 5],
        "hard speeds cycle the hard variations in order"
    );
    assert_eq!(bank.next_variation, 6, "one increment per pick");

    let wrapped = bank.pick(1.0, &tuning).expect("wrapped soft variation");
    assert!(
        Arc::ptr_eq(&wrapped.samples, &bank.buffers[0].samples),
        "variation counter wraps modulo impact_variations"
    );
    assert_eq!(bank.next_variation, 7);
}
