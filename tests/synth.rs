//! Headless tests for the M7 procedural engine synth (S1, S2, S6, S7): determinism, finite/bounded
//! output, response to rpm/load, and the `Decodable` streaming source.
//!
//! Pure DSP plus a plain iterator: no window, no audio device and no Bevy app required.

use std::sync::Arc;

use bevy::audio::{Decodable, Sample, Source};

use starter_kit_racing::audio::engine_synth::{
    ENGINE_SYNTH_SAMPLE_RATE, EngineCore, EngineSynth, EngineSynthParams,
};

const SAMPLE_RATE: u32 = 44_100;
const BLOCK: usize = 512;

/// True when the two buffers are not bit-identical (any differing `f32` bit pattern or length).
fn buffers_differ(a: &[f32], b: &[f32]) -> bool {
    a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.to_bits() != y.to_bits())
}

/// RMS over a buffer, computed in `f64` to avoid overflow on long buffers.
fn rms(buffer: &[f32]) -> f64 {
    let sum_sq: f64 = buffer.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / buffer.len() as f64).sqrt()
}

/// Render `blocks` blocks of `BLOCK` samples, cycling through `schedule` (one `(rpm, load)` pair
/// per block).
fn render_blocks(core: &mut EngineCore, blocks: usize, schedule: &[(f32, f32)]) -> Vec<f32> {
    let mut buffer = vec![0.0_f32; blocks * BLOCK];
    for (index, chunk) in buffer.chunks_mut(BLOCK).enumerate() {
        let (rpm, load) = schedule[index % schedule.len()];
        core.render(chunk, rpm, load);
    }
    buffer
}

/// Render `blocks` blocks at a constant `(rpm, load)` point.
fn render_at(core: &mut EngineCore, blocks: usize, rpm: f32, load: f32) -> Vec<f32> {
    render_blocks(core, blocks, &[(rpm, load)])
}

#[test]
fn identical_cores_render_bit_identical_buffers() {
    const SCHEDULE: [(f32, f32); 4] = [(1000.0, 0.0), (2500.0, 0.35), (4500.0, 0.8), (6700.0, 1.0)];

    let mut a = EngineCore::new(SAMPLE_RATE);
    let mut b = EngineCore::new(SAMPLE_RATE);

    let first = render_blocks(&mut a, 20, &SCHEDULE);
    let second = render_blocks(&mut b, 20, &SCHEDULE);

    assert_eq!(first.len(), 20 * BLOCK, "block schedule length");
    assert_eq!(second.len(), first.len(), "same block schedule");
    for (index, (x, y)) in first.iter().zip(&second).enumerate() {
        assert_eq!(
            x.to_bits(),
            y.to_bits(),
            "sample {index}: {x} vs {y} (LCG and tables must be deterministic)"
        );
    }
    assert!(
        rms(&first) > 0.001,
        "deterministic render must not be silent"
    );
}

#[test]
fn render_is_finite_bounded_and_audible_at_operating_points() {
    // Idle 1000 rpm / 0 load, mid 3500 rpm / 0.5 load, redline 6700 rpm / 1.0 load.
    const POINTS: [(f32, f32, &str); 3] = [
        (1000.0, 0.0, "idle"),
        (3500.0, 0.5, "mid"),
        (6700.0, 1.0, "redline"),
    ];

    for (rpm, load, label) in POINTS {
        let mut core = EngineCore::new(SAMPLE_RATE);
        // ~1.16 s so rpm/load smoothing and the pipe/muffler state settle.
        let buffer = render_at(&mut core, 100, rpm, load);

        for (index, &sample) in buffer.iter().enumerate() {
            assert!(
                sample.is_finite(),
                "{label}: sample {index} is not finite: {sample}"
            );
            assert!(
                sample.abs() <= 1.001,
                "{label}: sample {index} out of bounds: {sample}"
            );
        }

        let level = rms(&buffer);
        assert!(
            level > 0.001,
            "{label}: RMS {level} is not audible at {rpm} rpm / load {load}"
        );
    }
}

#[test]
fn output_responds_to_rpm_and_load() {
    let mut idle = EngineCore::new(SAMPLE_RATE);
    let mut mid = EngineCore::new(SAMPLE_RATE);
    let mut mid_no_load = EngineCore::new(SAMPLE_RATE);

    let idle_buffer = render_at(&mut idle, 20, 1000.0, 0.0);
    let mid_buffer = render_at(&mut mid, 20, 3500.0, 0.5);
    let mid_no_load_buffer = render_at(&mut mid_no_load, 20, 3500.0, 0.0);

    assert!(
        buffers_differ(&idle_buffer, &mid_buffer),
        "same load, different rpm must render differently"
    );
    assert!(
        buffers_differ(&mid_buffer, &mid_no_load_buffer),
        "same rpm, different load must render differently"
    );
}

#[test]
fn later_settled_block_differs_from_the_first_block() {
    let mut core = EngineCore::new(SAMPLE_RATE);
    let target_rpm = 5000.0;
    let target_load = 0.8;

    let mut first = vec![0.0_f32; BLOCK];
    core.render(&mut first, target_rpm, target_load);

    let mut settled = vec![0.0_f32; BLOCK];
    for _ in 0..40 {
        core.render(&mut settled, target_rpm, target_load);
    }

    assert!(
        buffers_differ(&first, &settled),
        "rpm/load smoothing and filter state must change the rendered block"
    );
}

#[test]
fn decoder_is_an_infinite_mono_stream_at_44100_hz() {
    let params = Arc::new(EngineSynthParams::default());
    let synth = EngineSynth::new(Arc::clone(&params), ENGINE_SYNTH_SAMPLE_RATE);
    let mut decoder = synth.decoder();

    assert_eq!(decoder.channels().get(), 1, "decoder must be mono");
    assert_eq!(
        decoder.sample_rate().get(),
        44_100,
        "decoder must report 44.1 kHz"
    );
    assert_eq!(decoder.current_span_len(), None, "stream is infinite");
    assert_eq!(decoder.total_duration(), None, "duration is unknown");

    let samples: Vec<Sample> = decoder.by_ref().take(4096).collect();
    assert_eq!(
        samples.len(),
        4096,
        "infinite stream keeps yielding samples"
    );
    for (index, &sample) in samples.iter().enumerate() {
        assert!(
            sample.is_finite(),
            "decoder sample {index} is not finite: {sample}"
        );
        assert!(
            sample.abs() <= 1.001,
            "decoder sample {index} out of bounds: {sample}"
        );
    }
    assert!(
        rms(&samples) > 0.001,
        "default idle decoder stream must be audible"
    );
}

#[test]
fn shared_params_round_trip_bits_and_drive_the_stream() {
    let params = EngineSynthParams::default();
    params.set_rpm(3500.5);
    params.set_load(0.75);
    assert_eq!(
        params.rpm().to_bits(),
        3500.5_f32.to_bits(),
        "rpm getter/setter round-trips f32 bits"
    );
    assert_eq!(
        params.load().to_bits(),
        0.75_f32.to_bits(),
        "load getter/setter round-trips f32 bits"
    );

    let params = Arc::new(params);
    let synth = EngineSynth::new(Arc::clone(&params), ENGINE_SYNTH_SAMPLE_RATE);

    let mut low = synth.decoder();
    let low_samples: Vec<Sample> = low.by_ref().take(2048).collect();

    // Change the shared params; a fresh decoder starts from the same LCG seed and core state,
    // so any difference between the streams comes from the shared params.
    params.set_rpm(6700.0);
    params.set_load(1.0);
    assert_eq!(
        params.rpm(),
        6700.0,
        "rpm update visible through shared cell"
    );
    assert_eq!(
        params.load(),
        1.0,
        "load update visible through shared cell"
    );

    let mut high = synth.decoder();
    let high_samples: Vec<Sample> = high.by_ref().take(2048).collect();

    assert!(
        buffers_differ(&low_samples, &high_samples),
        "shared params must affect the rendered stream"
    );
}
