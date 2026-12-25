//! Engine-free pure tests for M7 T5 `src/audio/impact.rs`, the faithful Rust port of
//! `origin/kit-Racing-js/js/ImpactSound.js` (S1, S2, S3, S6, S7): deterministic LCG fills,
//! buffer length, peak normalisation, hardness sets, set selection, the procedural
//! `ImpactSynth` decoder and the seeded variation bank.

use std::sync::Arc;

use bevy::audio::{Decodable, Source};
use bevy::prelude::*;

use starter_kit_racing::audio::impact::{
    IMPACT_SAMPLE_RATE, ImpactSoundMode, ImpactSynth, create_impact_buffer, fill_impact,
    impact_buffer_len, impact_set_index, spawn_impact_assets,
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
fn impact_synth_decoder_streams_stored_samples_and_terminates() {
    let tuning = Tuning::default();
    let samples: Arc<[f32]> = Arc::from(create_impact_buffer(
        IMPACT_SAMPLE_RATE,
        2,
        tuning.impact_hardness_soft,
        &tuning,
    ));
    let asset = ImpactSynth {
        samples: Arc::clone(&samples),
        sample_rate: IMPACT_SAMPLE_RATE,
    };

    let mut decoder = asset.decoder();
    assert!(
        decoder.current_span_len().is_none(),
        "finite source has no span"
    );
    assert_eq!(decoder.channels().get(), 1, "mono source");
    assert_eq!(
        decoder.sample_rate().get(),
        IMPACT_SAMPLE_RATE,
        "44 100 Hz source"
    );
    let total = decoder.total_duration().expect("finite total duration");
    let expected_secs = samples.len() as f64 / IMPACT_SAMPLE_RATE as f64;
    assert!(
        (total.as_secs_f64() - expected_secs).abs() < 1e-9,
        "total duration {total:?} matches {expected_secs} s"
    );

    let collected: Vec<f32> = decoder.by_ref().collect();
    assert_eq!(
        collected.len(),
        samples.len(),
        "decoder yields the whole buffer"
    );
    assert_eq!(
        collected,
        &samples[..],
        "decoder samples equal the stored buffer"
    );
    assert!(
        collected.iter().all(|sample| sample.is_finite()),
        "decoded samples are finite"
    );
    assert_eq!(decoder.next(), None, "iterator terminates after the buffer");
}

#[test]
fn impact_synth_bank_renders_seeded_variations_and_picks_deterministically() {
    let tuning = Tuning::default();
    assert_eq!(
        ImpactSoundMode::default(),
        ImpactSoundMode::Sample,
        "Godot `impact.ogg` sample mode is the default"
    );

    let mut app = App::new();
    app.insert_resource(Assets::<ImpactSynth>::default());
    let mut bank = spawn_impact_assets(app.world_mut(), &tuning);

    let variations = tuning.impact_variations;
    assert_eq!(variations, 3, "default Tuning has three variations per set");
    assert_eq!(
        bank.handles.len(),
        2 * variations,
        "two hardness sets times variations"
    );
    assert_eq!(bank.next_variation, 0, "bank starts at the first variation");

    let assets = app.world().resource::<Assets<ImpactSynth>>();
    for index in 0..variations {
        let soft_seed = (index + 1) as u32;
        let soft_asset = assets
            .get(&bank.handles[index])
            .expect("soft variation asset is registered");
        let expected_soft = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            soft_seed,
            tuning.impact_hardness_soft,
            &tuning,
        );
        assert_eq!(
            &soft_asset.samples[..],
            &expected_soft[..],
            "soft variation {index} uses seed {soft_seed} and soft hardness"
        );
        assert_eq!(soft_asset.sample_rate, IMPACT_SAMPLE_RATE);

        let hard_index = variations + index;
        let hard_seed = (variations + index + 1) as u32;
        let hard_asset = assets
            .get(&bank.handles[hard_index])
            .expect("hard variation asset is registered");
        let expected_hard = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            hard_seed,
            tuning.impact_hardness_hard,
            &tuning,
        );
        assert_eq!(
            &hard_asset.samples[..],
            &expected_hard[..],
            "hard variation {index} uses seed {hard_seed} and hard hardness"
        );
        assert_eq!(hard_asset.sample_rate, IMPACT_SAMPLE_RATE);
    }

    // Soft picks walk variations 0, 1, 2, then wrap to 0.
    let soft_picks: Vec<_> = (0..3).map(|_| bank.handle_for(1.0, &tuning)).collect();
    assert_eq!(
        soft_picks,
        vec![
            bank.handles[0].clone(),
            bank.handles[1].clone(),
            bank.handles[2].clone()
        ],
        "soft speeds cycle the soft variations in order"
    );
    assert_eq!(bank.next_variation, 3, "one increment per pick");

    // Hard picks continue the variation counter: indices 3, 4, 5, then wrap.
    let hard_picks: Vec<_> = (0..3).map(|_| bank.handle_for(2.5, &tuning)).collect();
    assert_eq!(
        hard_picks,
        vec![
            bank.handles[3].clone(),
            bank.handles[4].clone(),
            bank.handles[5].clone()
        ],
        "hard speeds cycle the hard variations in order"
    );
    assert_eq!(bank.next_variation, 6, "one increment per pick");
    assert_eq!(
        bank.handle_for(1.0, &tuning),
        bank.handles[0],
        "variation counter wraps modulo impact_variations"
    );
    assert_eq!(bank.next_variation, 7);
}
