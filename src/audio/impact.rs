//! Procedural impact sound: line-faithful Rust port of
//! `origin/kit-Racing-js/js/ImpactSound.js` (S1, S2, S3, S6, S7).
//!
//! Five layers render a dry percussive smash with grit: crash full-band noise burst, crunch body
//! through six broad damped resonators, rubble crackle (dense gravelly bursts), a low knock and
//! bouncing debris. `hardness` (`0..1`) scales the smash; `seed` re-rolls detune, gating and
//! timing from a deterministic wrapping-u32 LCG. Finally the buffer is peak-normalised to
//! `Tuning::impact_normalize_peak`.
//!
//! [`ImpactSynth`] is the Bevy `Asset`/`Decodable` finite mono source wrapper used by the
//! [`ImpactSoundMode::Synth`] one-shot path; [`spawn_impact_assets`] renders the two hardness
//! sets × `Tuning::impact_variations` seeded variations into `Assets<ImpactSynth>` (the JS
//! `createImpactBuffer(ctx, i + 1, 0.4)` / `(ctx, i + 4, 1.0)` inventory at three variations).

use std::f32::consts::{PI, TAU};
use std::num::NonZero;
use std::sync::Arc;
use std::time::Duration;

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::{Asset, Assets, Handle, Resource, TypePath, World};

use crate::config::Tuning;

// ---------------------------------------------------------------------------
// ImpactSound.js constants (ported 1:1 unless noted)
// ---------------------------------------------------------------------------

/// Sample rate of rendered impact buffers (44.1 kHz).
pub const IMPACT_SAMPLE_RATE: u32 = 44_100;

/// JS `RES_FREQS = [ 380, 620, 1050, 1480, 2100, 2950 ]`: crunch-body resonances in Hz.
const RES_FREQS: [f32; 6] = [380.0, 620.0, 1050.0, 1480.0, 2100.0, 2950.0];
/// JS `RES_DAMP = [ 0.20, 0.18, 0.20, 0.26, 0.34, 0.42 ]`: broad, heavily damped resonances.
const RES_DAMP: [f32; 6] = [0.20, 0.18, 0.20, 0.26, 0.34, 0.42];
/// Number of crunch-body resonators (JS `RES_FREQS.length`).
const RES_COUNT: usize = RES_FREQS.len();
/// JS `Math.min( 0.28, fc / sampleRate )`: SVF Nyquist ratio cap in `addNoiseBurst`.
const SVF_NYQUIST_RATIO_MAX: f32 = 0.28;
/// JS `decay * 7 * sampleRate`: noise-burst envelope tail length.
const NOISE_BURST_TAIL_FACTOR: f32 = 7.0;

// Crash layer (ImpactSound.js crash body).
/// JS `crashDecay = 0.04 + 0.04 * hardness`.
const CRASH_DECAY_BASE: f32 = 0.04;
const CRASH_DECAY_HARDNESS_GAIN: f32 = 0.04;
/// JS `crashGain = 1.0 + hardness * 0.7`.
const CRASH_GAIN_BASE: f32 = 1.0;
const CRASH_GAIN_HARDNESS_GAIN: f32 = 0.7;
/// JS `crashHp += ( white - crashHp ) * 0.05`: gentle highpass coefficient.
const CRASH_HIGHPASS_COEFFICIENT: f32 = 0.05;
/// JS `attack = 1 - Math.exp( - t / 0.001 )`.
const CRASH_ATTACK_SECONDS: f32 = 0.001;
/// JS `Math.floor( crashDecay * 6 * sampleRate )`.
const CRASH_TAIL_FACTOR: f32 = 6.0;

// Tear/crunch body layer.
/// JS `f = RES_FREQS[ r ] * ( 1 + ( random() * 2 - 1 ) * 0.08 )`: detune depth.
const RES_DETUNE: f32 = 0.08;
/// JS `tearDecay = 0.10 + 0.06 * hardness`.
const TEAR_DECAY_BASE: f32 = 0.10;
const TEAR_DECAY_HARDNESS_GAIN: f32 = 0.06;
/// JS `tearGain = ( 0.35 + 0.35 * hardness ) * 0.4`.
const TEAR_GAIN_BASE: f32 = 0.35;
const TEAR_GAIN_HARDNESS_GAIN: f32 = 0.35;
const TEAR_GAIN_SCALE: f32 = 0.4;
/// JS `roughCoeff = 1 - Math.exp( - 2 * Math.PI * 55 / sampleRate )`: 55 Hz rough envelope.
const TEAR_ROUGH_HZ: f32 = 55.0;
/// JS `gate = 0.15 + 3.5 * rough * rough`.
const TEAR_GATE_BASE: f32 = 0.15;
const TEAR_GATE_ROUGH_GAIN: f32 = 3.5;
/// JS `Math.floor( tearDecay * 6 * sampleRate )`.
const TEAR_TAIL_FACTOR: f32 = 6.0;

// Rubble crackle layer.
/// JS `numClicks = Math.round( ( 45 + hardness * 75 ) * ( 0.8 + random() * 0.4 ) )`.
const RUBBLE_CLICK_BASE: f32 = 45.0;
const RUBBLE_CLICK_HARDNESS_GAIN: f32 = 75.0;
const RUBBLE_CLICK_DENSITY_BASE: f32 = 0.8;
const RUBBLE_CLICK_DENSITY_SPAN: f32 = 0.4;
/// JS `crackleGain = 0.35 + hardness * 0.65`.
const RUBBLE_GAIN_BASE: f32 = 0.35;
const RUBBLE_GAIN_HARDNESS_GAIN: f32 = 0.65;
/// JS `refractory *= 0.992`.
const RUBBLE_REFRACTORY: f32 = 0.992;
/// JS `t0 = - 0.05 * Math.log( 1 - random() * 0.9995 )`.
const RUBBLE_T0_SCALE: f32 = 0.05;
const RUBBLE_T0_RANDOM_SCALE: f32 = 0.9995;
/// JS Pareto energies: `Math.min( 1000, Math.pow( 1 - random(), - 1 / 1.3 ) )`.
const RUBBLE_ENERGY_MAX: f32 = 1000.0;
const RUBBLE_PARETO_ALPHA: f32 = 1.3;
/// JS `amp = Math.sqrt( energy * 0.01 ) * crackleGain * refractory`.
const RUBBLE_AMP_SCALE: f32 = 0.01;
/// JS `fc = 700 + random() * ( 2000 + hardness * 2000 )`.
const RUBBLE_FC_BASE_HZ: f32 = 700.0;
const RUBBLE_FC_SPAN_HZ: f32 = 2000.0;
const RUBBLE_FC_HARDNESS_SPAN_HZ: f32 = 2000.0;
/// JS `qDamp = 0.3 + random() * 0.4`.
const RUBBLE_QDAMP_BASE: f32 = 0.3;
const RUBBLE_QDAMP_SPAN: f32 = 0.4;
/// JS `decay = 0.0015 + random() * 0.006`.
const RUBBLE_DECAY_BASE: f32 = 0.0015;
const RUBBLE_DECAY_SPAN: f32 = 0.006;

// Low knock layer.
/// JS `thudFreq = 70 + random() * 30`.
const KNOCK_FREQ_BASE_HZ: f32 = 70.0;
const KNOCK_FREQ_SPAN_HZ: f32 = 30.0;
/// JS `thudDur = 0.02 + 0.012 * hardness`.
const KNOCK_DURATION_BASE: f32 = 0.02;
const KNOCK_DURATION_HARDNESS_GAIN: f32 = 0.012;
/// JS `thudGain = 0.3 + hardness * 0.28`.
const KNOCK_GAIN_BASE: f32 = 0.3;
const KNOCK_GAIN_HARDNESS_GAIN: f32 = 0.28;

// Debris layer.
/// JS `numPieces = hardness > 0.6 ? 2 : 1`.
const DEBRIS_HARDNESS_THRESHOLD: f32 = 0.6;
/// JS `fc = 1200 + random() * 1300`.
const DEBRIS_FC_BASE_HZ: f32 = 1200.0;
const DEBRIS_FC_SPAN_HZ: f32 = 1300.0;
/// JS `restitution = 0.55 + random() * 0.15`.
const DEBRIS_RESTITUTION_BASE: f32 = 0.55;
const DEBRIS_RESTITUTION_SPAN: f32 = 0.15;
/// JS `bounceT = 0.09 + random() * 0.15`.
const DEBRIS_BOUNCE_T_BASE: f32 = 0.09;
const DEBRIS_BOUNCE_T_SPAN: f32 = 0.15;
/// JS `interval = 0.05 + random() * 0.06`.
const DEBRIS_INTERVAL_BASE: f32 = 0.05;
const DEBRIS_INTERVAL_SPAN: f32 = 0.06;
/// JS `bounceAmp = ( 0.04 + random() * 0.06 ) * hardness`.
const DEBRIS_AMP_BASE: f32 = 0.04;
const DEBRIS_AMP_SPAN: f32 = 0.06;
/// JS `while ( bounceT < 0.5 && bounceAmp > 0.004 )`.
const DEBRIS_BOUNCE_T_MAX: f32 = 0.5;
const DEBRIS_AMP_FLOOR: f32 = 0.004;
/// JS debris `addNoiseBurst` arguments `qDamp = 0.32`, `decay = 0.004 + random() * 0.01`.
const DEBRIS_QDAMP: f32 = 0.32;
const DEBRIS_DECAY_BASE: f32 = 0.004;
const DEBRIS_DECAY_SPAN: f32 = 0.01;

// Deterministic LCG (ImpactSound.js `fillImpact`).
/// JS `let noiseSeed = seed * 48271 + 11`.
const INITIAL_SEED_MULTIPLIER: u32 = 48271;
const INITIAL_SEED_INCREMENT: u32 = 11;
/// JS `noiseSeed = ( noiseSeed * 1664525 + 1013904223 ) | 0`.
const LCG_MULTIPLIER: u32 = 1664525;
const LCG_INCREMENT: u32 = 1013904223;
/// JS `( noiseSeed >>> 9 ) / 8388608`.
const LCG_SHIFT: u32 = 9;
const LCG_SCALE: f32 = 8388608.0;

/// JS `fillImpact( data, sampleRate, seed, hardness )`: fills `data` with the five impact layers
/// in exact JS order (crash, tear body, rubble crackle, low knock, debris) and peak-normalises
/// to `Tuning::impact_normalize_peak`.
///
/// All random draws follow the JS LCG in the exact argument-evaluation order; `data` is cleared
/// first (`data.fill(0)`) and the sample count is `data.len()` (JS `data.length`).
pub fn fill_impact(data: &mut [f32], sample_rate: u32, seed: u32, hardness: f32, tuning: &Tuning) {
    let sr = sample_rate as f32;
    let mut noise_seed = seed
        .wrapping_mul(INITIAL_SEED_MULTIPLIER)
        .wrapping_add(INITIAL_SEED_INCREMENT);
    let mut random = || {
        noise_seed = noise_seed
            .wrapping_mul(LCG_MULTIPLIER)
            .wrapping_add(LCG_INCREMENT);
        (noise_seed >> LCG_SHIFT) as f32 / LCG_SCALE
    };

    let n = data.len();
    data.fill(0.0);

    // --- Crash: big full-band noise burst, fast attack --------------------
    let crash_decay = CRASH_DECAY_BASE + CRASH_DECAY_HARDNESS_GAIN * hardness;
    let crash_gain = CRASH_GAIN_BASE + hardness * CRASH_GAIN_HARDNESS_GAIN;
    let mut crash_hp = 0.0_f32;
    let crash_end = n.min((crash_decay * CRASH_TAIL_FACTOR * sr).floor() as usize);

    for (i, sample) in data.iter_mut().enumerate().take(crash_end) {
        let t = i as f32 / sr;
        let white = random() * 2.0 - 1.0;
        crash_hp += (white - crash_hp) * CRASH_HIGHPASS_COEFFICIENT;
        let attack = 1.0 - (-t / CRASH_ATTACK_SECONDS).exp();
        *sample += (white - crash_hp) * attack * (-t / crash_decay).exp() * crash_gain;
    }

    // --- Tear body: noise through metallic resonators, rough envelope -----
    let mut res_f = [0.0_f32; RES_COUNT];
    let mut res_low = [0.0_f32; RES_COUNT];
    let mut res_band = [0.0_f32; RES_COUNT];

    for r in 0..RES_COUNT {
        let f = RES_FREQS[r] * (1.0 + (random() * 2.0 - 1.0) * RES_DETUNE);
        res_f[r] = 2.0 * (PI * (f / sr).min(SVF_NYQUIST_RATIO_MAX)).sin();
    }

    let tear_decay = TEAR_DECAY_BASE + TEAR_DECAY_HARDNESS_GAIN * hardness;
    let tear_gain = (TEAR_GAIN_BASE + TEAR_GAIN_HARDNESS_GAIN * hardness) * TEAR_GAIN_SCALE;
    let rough_coeff = 1.0 - (-TAU * TEAR_ROUGH_HZ / sr).exp();
    let mut rough = 0.0_f32;
    let tear_end = n.min((tear_decay * TEAR_TAIL_FACTOR * sr).floor() as usize);

    for (i, sample) in data.iter_mut().enumerate().take(tear_end) {
        let t = i as f32 / sr;
        let white = random() * 2.0 - 1.0;

        rough += (white - rough) * rough_coeff;
        let gate = TEAR_GATE_BASE + TEAR_GATE_ROUGH_GAIN * rough * rough;

        let drive = white * gate * (-t / tear_decay).exp();

        let mut out = 0.0_f32;
        for r in 0..RES_COUNT {
            let f = res_f[r];
            res_low[r] += f * res_band[r];
            let high = drive - res_low[r] - RES_DAMP[r] * res_band[r];
            res_band[r] += f * high;
            out += res_band[r];
        }

        *sample += out * tear_gain;
    }

    // --- Rubble crackle: dense gravelly noise bursts ----------------------
    let num_clicks = ((RUBBLE_CLICK_BASE + hardness * RUBBLE_CLICK_HARDNESS_GAIN)
        * (RUBBLE_CLICK_DENSITY_BASE + random() * RUBBLE_CLICK_DENSITY_SPAN))
        .round() as usize;
    let crackle_gain = RUBBLE_GAIN_BASE + hardness * RUBBLE_GAIN_HARDNESS_GAIN;
    let mut refractory = 1.0_f32;

    for _ in 0..num_clicks {
        // Density decays over the crush (~50 ms), sparse stragglers after.
        let t0 = -RUBBLE_T0_SCALE * (1.0 - random() * RUBBLE_T0_RANDOM_SCALE).ln();

        // Pareto energies, alpha 1.3, clamped; amp ~ sqrt(E), slow refractory.
        let energy = (1.0 - random())
            .powf(-1.0 / RUBBLE_PARETO_ALPHA)
            .min(RUBBLE_ENERGY_MAX);
        let amp = (energy * RUBBLE_AMP_SCALE).sqrt() * crackle_gain * refractory;
        refractory *= RUBBLE_REFRACTORY;

        // Broad, gritty burst — grit crushed against stone, not a bright ping.
        let fc = RUBBLE_FC_BASE_HZ
            + random() * (RUBBLE_FC_SPAN_HZ + hardness * RUBBLE_FC_HARDNESS_SPAN_HZ);
        // JS argument evaluation order: qDamp random, then decay random.
        let q_damp = RUBBLE_QDAMP_BASE + random() * RUBBLE_QDAMP_SPAN;
        let decay = RUBBLE_DECAY_BASE + random() * RUBBLE_DECAY_SPAN;
        add_noise_burst(data, sample_rate, &mut random, t0, fc, q_damp, decay, amp);
    }

    // --- Low knock: short dry punch, mass meeting a solid wall -------------
    let thud_freq = KNOCK_FREQ_BASE_HZ + random() * KNOCK_FREQ_SPAN_HZ;
    let thud_dur = KNOCK_DURATION_BASE + KNOCK_DURATION_HARDNESS_GAIN * hardness;
    let thud_gain = KNOCK_GAIN_BASE + hardness * KNOCK_GAIN_HARDNESS_GAIN;
    let thud_end = n.min((thud_dur * sr).floor() as usize);

    for (i, sample) in data.iter_mut().enumerate().take(thud_end) {
        let t = i as f32 / sr;
        let w = (PI * t / thud_dur).sin();
        *sample += (TAU * thud_freq * t).sin() * w * thud_gain;
    }

    // --- Debris: a couple of dull chips bouncing out ----------------------
    let num_pieces = if hardness > DEBRIS_HARDNESS_THRESHOLD {
        2
    } else {
        1
    };

    for _ in 0..num_pieces {
        let fc = DEBRIS_FC_BASE_HZ + random() * DEBRIS_FC_SPAN_HZ;
        let restitution = DEBRIS_RESTITUTION_BASE + random() * DEBRIS_RESTITUTION_SPAN;
        let mut bounce_t = DEBRIS_BOUNCE_T_BASE + random() * DEBRIS_BOUNCE_T_SPAN;
        let mut interval = DEBRIS_INTERVAL_BASE + random() * DEBRIS_INTERVAL_SPAN;
        let mut bounce_amp = (DEBRIS_AMP_BASE + random() * DEBRIS_AMP_SPAN) * hardness;

        while bounce_t < DEBRIS_BOUNCE_T_MAX && bounce_amp > DEBRIS_AMP_FLOOR {
            // JS argument evaluation order: decay random before the burst samples.
            let decay = DEBRIS_DECAY_BASE + random() * DEBRIS_DECAY_SPAN;
            add_noise_burst(
                data,
                sample_rate,
                &mut random,
                bounce_t,
                fc,
                DEBRIS_QDAMP,
                decay,
                bounce_amp,
            );

            bounce_t += interval;
            interval *= restitution;
            bounce_amp *= restitution * restitution;
        }
    }

    // Normalize
    let mut peak = 0.0_f32;
    for sample in data.iter() {
        peak = peak.max(sample.abs());
    }
    if peak > 0.0 {
        let norm = tuning.impact_normalize_peak / peak;
        for sample in data.iter_mut() {
            *sample *= norm;
        }
    }
}

/// JS `addNoiseBurst( data, sampleRate, random, startTime, fc, qDamp, decay, amp )`:
/// a state-variable bandpass white-noise burst decaying exponentially into `data`.
#[allow(clippy::too_many_arguments)]
fn add_noise_burst(
    data: &mut [f32],
    sample_rate: u32,
    random: &mut impl FnMut() -> f32,
    start_time: f32,
    fc: f32,
    q_damp: f32,
    decay: f32,
    amp: f32,
) {
    let sr = sample_rate as f32;
    let svf_f = 2.0 * (PI * (fc / sr).min(SVF_NYQUIST_RATIO_MAX)).sin();
    let mut low = 0.0_f32;
    let mut band = 0.0_f32;

    let start = (start_time * sr).floor() as usize;
    let end = data
        .len()
        .min(start.saturating_add((decay * NOISE_BURST_TAIL_FACTOR * sr).floor() as usize));

    for (i, sample) in data.iter_mut().enumerate().take(end).skip(start) {
        let dt = (i - start) as f32 / sr;
        let white = random() * 2.0 - 1.0;
        low += svf_f * band;
        let high = white - low - q_damp * band;
        band += svf_f * high;
        *sample += band * amp * (-dt / decay).exp();
    }
}

/// Impact buffer length in samples: JS `Math.floor( DURATION * context.sampleRate )`, with
/// `DURATION` from `Tuning::impact_duration`.
#[must_use]
pub fn impact_buffer_len(sample_rate: u32, tuning: &Tuning) -> usize {
    (tuning.impact_duration * sample_rate as f32).floor() as usize
}

/// JS `createImpactBuffer( context, seed, hardness )`: allocates a mono buffer of
/// [`impact_buffer_len`] samples at `sample_rate` and fills it with [`fill_impact`].
#[must_use]
pub fn create_impact_buffer(
    sample_rate: u32,
    seed: u32,
    hardness: f32,
    tuning: &Tuning,
) -> Vec<f32> {
    let mut data = vec![0.0_f32; impact_buffer_len(sample_rate, tuning)];
    fill_impact(&mut data, sample_rate, seed, hardness, tuning);
    data
}

/// JS `Audio.js:414` impact hardness-set selection:
/// `impactVelocity < IMPACT_HARD_VELOCITY ? 0 : 3`.
/// Strict `<` means exactly `Tuning::impact_hard_velocity` selects the hard set
/// (`Tuning::impact_variations`).
#[must_use]
pub fn impact_set_index(relative_speed: f32, tuning: &Tuning) -> usize {
    if relative_speed < tuning.impact_hard_velocity {
        0
    } else {
        tuning.impact_variations
    }
}

/// Bevy audio asset for one procedural impact buffer: a finite mono source replacing the
/// `impact.ogg` sample in [`ImpactSoundMode::Synth`].
#[derive(Asset, TypePath, Clone)]
pub struct ImpactSynth {
    /// Rendered mono `f32` samples (`create_impact_buffer` output).
    pub samples: Arc<[f32]>,
    /// Sample rate of the stored buffer (typically [`IMPACT_SAMPLE_RATE`]).
    pub sample_rate: u32,
}

impl Decodable for ImpactSynth {
    type Decoder = ImpactSynthDecoder;

    fn decoder(&self) -> Self::Decoder {
        ImpactSynthDecoder {
            samples: Arc::clone(&self.samples),
            index: 0,
            sample_rate: self.sample_rate,
        }
    }
}

/// Finite mono decoder for [`ImpactSynth`]: yields the stored samples then `None`.
pub struct ImpactSynthDecoder {
    samples: Arc<[f32]>,
    index: usize,
    sample_rate: u32,
}

impl Iterator for ImpactSynthDecoder {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = *self.samples.get(self.index)?;
        self.index += 1;
        Some(sample)
    }
}

impl Source for ImpactSynthDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.sample_rate.max(1)).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        let samples = self.samples.len();
        let sample_rate = self.sample_rate.max(1);
        Some(Duration::from_secs_f64(samples as f64 / sample_rate as f64))
    }
}

/// Which impact source is audible: the Godot `impact.ogg` sample is the default; `Synth` spawns
/// the procedural [`ImpactSynth`] buffers from an [`ImpactSynthBank`].
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImpactSoundMode {
    /// Godot `ImpactSound` sample playback (`impact.ogg`), the default.
    #[default]
    Sample,
    /// Procedural `ImpactSound.js` buffers replace the sample impact.
    Synth,
}

/// Rendered procedural impact assets: two hardness sets × `Tuning::impact_variations` seeded
/// variations plus the deterministic variation cursor.
#[derive(Resource, Clone)]
pub struct ImpactSynthBank {
    /// Handles ordered soft variations `0..variations`, then hard variations
    /// `variations..2 * variations`.
    pub handles: Vec<Handle<ImpactSynth>>,
    /// Next variation counter; incremented once per pick and wrapped modulo
    /// `Tuning::impact_variations`.
    pub next_variation: usize,
}

impl ImpactSynthBank {
    /// Picks the next deterministic impact handle: set index from
    /// [`impact_set_index`] (`0` soft, `impact_variations` hard), variation
    /// `next_variation % impact_variations`, then increments `next_variation`.
    pub fn handle_for(&mut self, relative_speed: f32, tuning: &Tuning) -> Handle<ImpactSynth> {
        let variations = tuning.impact_variations.max(1);
        let variation = self.next_variation % variations;
        self.next_variation = self.next_variation.wrapping_add(1);
        let index = impact_set_index(relative_speed, tuning) + variation;
        self.handles.get(index).cloned().unwrap_or_default()
    }
}

/// Renders the two hardness sets × `Tuning::impact_variations` seeded variations into
/// `Assets<ImpactSynth>` at [`IMPACT_SAMPLE_RATE`] and returns the [`ImpactSynthBank`].
///
/// Soft seeds are `1..=variations` with `Tuning::impact_hardness_soft`; hard seeds are
/// `variations + 1..=2 * variations` with `Tuning::impact_hardness_hard` (JS
/// `createImpactBuffer(ctx, i + 1, 0.4)` and `(ctx, i + 4, 1.0)` at three variations).
///
/// Requires `Assets<ImpactSynth>` initialized (`App::add_audio_source::<ImpactSynth>()`).
pub fn spawn_impact_assets(world: &mut World, tuning: &Tuning) -> ImpactSynthBank {
    let variations = tuning.impact_variations;
    let mut handles = Vec::with_capacity(variations * 2);
    for i in 0..variations {
        let samples = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            (i + 1) as u32,
            tuning.impact_hardness_soft,
            tuning,
        );
        let handle = world
            .resource_mut::<Assets<ImpactSynth>>()
            .add(ImpactSynth {
                samples: Arc::from(samples),
                sample_rate: IMPACT_SAMPLE_RATE,
            });
        handles.push(handle);
    }
    for i in 0..variations {
        let samples = create_impact_buffer(
            IMPACT_SAMPLE_RATE,
            (variations + i + 1) as u32,
            tuning.impact_hardness_hard,
            tuning,
        );
        let handle = world
            .resource_mut::<Assets<ImpactSynth>>()
            .add(ImpactSynth {
                samples: Arc::from(samples),
                sample_rate: IMPACT_SAMPLE_RATE,
            });
        handles.push(handle);
    }
    ImpactSynthBank {
        handles,
        next_variation: 0,
    }
}
