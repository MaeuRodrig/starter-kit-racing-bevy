//! Procedural 4-stroke, 4-cylinder engine synth: line-faithful Rust port of
//! `origin/kit-Racing-js/js/EngineWorklet.js` `EngineCore` (S1, S2, S6, S7).
//!
//! `EngineCore` is pure DSP: construct with a sample rate and call [`EngineCore::render`] with a
//! mono buffer plus the target RPM (real RPM, `Tuning::synth_rpm_idle..=synth_rpm_max`) and load
//! (`0..1`). Every firing pulse, noise filter, pop, comb, formant, muffler, lowpass and DC blocker
//! step matches the JS worklet sample for sample; the only deliberate differences are IEEE `f32`
//! rounding (JS computes in `f64` doubles before storing `Float32Array`s) and the `u32` wrapping
//! LCG (JS `( seed * 1664525 + 1013904223 ) | 0`), which has bit-identical output.
//!
//! [`EngineSynth`] is the Bevy `Asset`/`Decodable` streaming source wrapper: its decoder reads the
//! shared atomic [`EngineSynthParams`] (RPM/load) once per 128-sample block and renders the next
//! block with `EngineCore`. It is the synth source that replaces the sample engine (plan §5 M7).

use std::f32::consts::{PI, TAU};
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::{Asset, TypePath};

use crate::config::Tuning;

// ---------------------------------------------------------------------------
// EngineWorklet.js constants (ported 1:1 unless noted)
// ---------------------------------------------------------------------------

/// JS `const CYLINDERS = 4` (4-stroke, 4-cylinder engine).
const CYLINDERS: usize = 4;
/// JS `const TABLE_SIZE = 2048` (firing-pulse lookup table length).
const TABLE_SIZE: usize = 2048;
/// JS `CRANK_OFFSETS = [ 0, 0.21, 0.495, 0.72 ]`: fixed uneven firing offsets per cylinder.
const CRANK_OFFSETS: [f32; CYLINDERS] = [0.0, 0.21, 0.495, 0.72];
/// JS `CYL_GAINS = [ 1.08, 0.94, 1.03, 0.92 ]`: fixed per-cylinder gains.
const CYL_GAINS: [f32; CYLINDERS] = [1.08, 0.94, 1.03, 0.92];

// Constructor time constants and filter coefficients (EngineWorklet.js:29-103).
/// JS `rpmSmooth = 1 - exp(-1 / (0.04 * sampleRate))`: ~40 ms RPM smoothing.
const RPM_SMOOTH_TIME_CONSTANT: f32 = 0.04;
/// JS `loadSmooth = 1 - exp(-1 / (0.06 * sampleRate))`: ~60 ms load smoothing.
const LOAD_SMOOTH_TIME_CONSTANT: f32 = 0.06;
/// JS `wobbleCoeff`: 60 Hz crank-wobble lowpass.
const WOBBLE_LOWPASS_HZ: f32 = 60.0;
/// JS `amCoeff`: 1800 Hz combustion ring-mod noise lowpass.
const AM_NOISE_LOWPASS_HZ: f32 = 1800.0;
/// JS `mechLpCoeff`: 3000 Hz mechanical-hash lowpass.
const MECH_LOWPASS_HZ: f32 = 3000.0;
/// JS `tickDecay = exp(-1 / (0.0012 * sampleRate))`: valvetrain tick decay.
const TICK_DECAY_TIME_CONSTANT: f32 = 0.0012;
/// JS `popDecay = exp(-1 / (0.004 * sampleRate))`: overrun pop envelope decay.
const POP_DECAY_TIME_CONSTANT: f32 = 0.004;
/// JS `popRingDecay = exp(-1 / (0.1 * sampleRate))`: overrun pop pipe ring decay.
const POP_RING_DECAY_TIME_CONSTANT: f32 = 0.1;
/// JS `pipeBuffer = new Float32Array(1024)`.
const PIPE_BUFFER_LEN: usize = 1024;
/// JS `pipeDelay = min(1000, round(sampleRate / 140))`.
const PIPE_DELAY_DIVISOR: f32 = 140.0;
/// JS `pipeDelay = min(1000, round(sampleRate / 140))`.
const PIPE_DELAY_MAX: usize = 1000;
/// JS `pipeLp += (read - pipeLp) * 0.32`.
const PIPE_LOWPASS_COEFFICIENT: f32 = 0.32;
/// JS `muffBuffers`: 3 parallel 32-sample comb buffers.
const MUFFLER_BUFFERS: usize = 3;
/// JS muffler ring-buffer length.
const MUFFLER_BUFFER_LEN: usize = 32;
/// JS `muffMask = 31` (`MUFFLER_BUFFER_LEN - 1`).
const MUFFLER_MASK: usize = MUFFLER_BUFFER_LEN - 1;
/// JS muffler comb delays as seconds of sample rate: 0.00018, 0.00034, 0.00055.
const MUFFLER_DELAY_SECONDS: [f32; MUFFLER_BUFFERS] = [0.00018, 0.00034, 0.00055];
/// JS muffler delay floors: `max(2, ..)`, `max(3, ..)`, `max(4, ..)`.
const MUFFLER_MIN_DELAYS: [f32; MUFFLER_BUFFERS] = [2.0, 3.0, 4.0];
/// JS muffler comb feedback `0.35`.
const MUFFLER_FEEDBACK: f32 = 0.35;
/// JS muffler comb wet mix `0.1`.
const MUFFLER_WET_MIX: f32 = 0.1;
/// JS muffler dry mix `0.85`.
const MUFFLER_DRY_MIX: f32 = 0.85;
/// JS `formantF = [ 470, 780, 1024 ]`.
const FORMANT_FREQS: [f32; 3] = [470.0, 780.0, 1024.0];
/// JS `formantGain = [ 1.0, 0.75, 0.55 ]`.
const FORMANT_GAINS: [f32; 3] = [1.0, 0.75, 0.55];
/// JS fixed formant bank size.
const FORMANT_COUNT: usize = 3;
/// JS formant bandpass damping `0.17`.
const FORMANT_DAMPING: f32 = 0.17;
/// JS formant dry mix `0.6`.
const FORMANT_DRY_MIX: f32 = 0.6;
/// JS formant wet mix `0.5`.
const FORMANT_WET_MIX: f32 = 0.5;
/// JS DC blocker frequency `90` Hz.
const DC_BLOCKER_HZ: f32 = 90.0;
/// JS `noiseSeed = 22222` initial LCG seed (S6).
const NOISE_SEED: u32 = 22222;
/// JS LCG multiplier `1664525`.
const LCG_MULTIPLIER: u32 = 1664525;
/// JS LCG increment `1013904223`.
const LCG_INCREMENT: u32 = 1013904223;
/// JS `>>> 9` logical shift of the wrapped 32-bit seed.
const LCG_SHIFT: u32 = 9;
/// JS `/ 8388608` (`2^23`) sample normalisation of the LCG output.
const LCG_SCALE: f32 = 8388608.0;

// Firing-pulse table formulas (EngineWorklet.js constructor loop).
/// JS `thumpTable` attack ramp `u * 12`.
const THUMP_ATTACK_RATE: f32 = 12.0;
/// JS `thumpTable` first chirp frequency `u * 1.4`.
const THUMP_BODY_FREQ: f32 = 1.4;
/// JS `thumpTable` first chirp quadratic term `0.9 * u * u`.
const THUMP_BODY_CHIRP: f32 = 0.9;
/// JS `thumpTable` first component decay `exp(-3.2 * u)`.
const THUMP_BODY_DECAY: f32 = 3.2;
/// JS `thumpTable` first component gain `0.5`.
const THUMP_BODY_GAIN: f32 = 0.5;
/// JS `thumpTable` second frequency `u * 3.7`.
const THUMP_HIGH_FREQ: f32 = 3.7;
/// JS `thumpTable` second phase offset `0.8`.
const THUMP_HIGH_PHASE: f32 = 0.8;
/// JS `thumpTable` second decay `exp(-6.5 * u)`.
const THUMP_HIGH_DECAY: f32 = 6.5;
/// JS `thumpTable` second component gain `0.55`.
const THUMP_HIGH_GAIN: f32 = 0.55;
/// JS `thumpSoftTable` attack ramp `u * 6`.
const THUMP_SOFT_ATTACK_RATE: f32 = 6.0;
/// JS `thumpSoftTable` first chirp frequency `u * 1.3`.
const THUMP_SOFT_BODY_FREQ: f32 = 1.3;
/// JS `thumpSoftTable` first chirp quadratic term `0.4 * u * u`.
const THUMP_SOFT_BODY_CHIRP: f32 = 0.4;
/// JS `thumpSoftTable` first component decay `exp(-3 * u)`.
const THUMP_SOFT_BODY_DECAY: f32 = 3.0;
/// JS `thumpSoftTable` first component gain `0.85`.
const THUMP_SOFT_BODY_GAIN: f32 = 0.85;
/// JS `thumpSoftTable` second frequency `u * 2.9`.
const THUMP_SOFT_HIGH_FREQ: f32 = 2.9;
/// JS `thumpSoftTable` second phase offset `0.6`.
const THUMP_SOFT_HIGH_PHASE: f32 = 0.6;
/// JS `thumpSoftTable` second decay `exp(-5.5 * u)`.
const THUMP_SOFT_HIGH_DECAY: f32 = 5.5;
/// JS `thumpSoftTable` second component gain `0.3`.
const THUMP_SOFT_HIGH_GAIN: f32 = 0.3;
/// JS `gateTable = attack * exp(-6 * u)`.
const GATE_DECAY: f32 = 6.0;

// Block-rate coefficients (EngineWorklet.js `process()` preamble).
/// JS idle fuel base `0.02`.
const IDLE_FUEL_BASE: f32 = 0.02;
/// JS idle fuel range `0.23`.
const IDLE_FUEL_RANGE: f32 = 0.23;
/// JS idle-fuel rpm01 span `0.3`.
const IDLE_FUEL_RPM_SPAN: f32 = 0.3;
/// JS `levelScale = pow(combustion, 0.35)`.
const LEVEL_SCALE_EXPONENT: f32 = 0.35;
/// JS fuel-cut load threshold `load < 0.05`.
const FUEL_CUT_LOAD_MAX: f32 = 0.05;
/// JS fuel-cut rpm01 threshold `rpm01 > 0.18`.
const FUEL_CUT_RPM01_MIN: f32 = 0.18;
/// JS lift-off detection threshold `prevCombustion > 0.35`.
const LIFT_OFF_PREV_COMBUSTION_MIN: f32 = 0.35;
/// JS lift-off detection threshold `combustion < 0.1`.
const LIFT_OFF_COMBUSTION_MAX: f32 = 0.1;
/// JS lift-off cluster duration `0.25 * sr` samples.
const LIFT_OFF_SECONDS: f32 = 0.25;
/// JS `noiseFreq = 700 + rpm01 * 1000`.
const NOISE_FREQ_BASE_HZ: f32 = 700.0;
/// JS `noiseFreq = 700 + rpm01 * 1000`.
const NOISE_FREQ_RPM01_SPAN_HZ: f32 = 1000.0;
/// JS `svfF = 2 * sin(pi * min(0.24, noiseFreq / sr))`: Nyquist ratio cap.
const SVF_NYQUIST_RATIO_MAX: f32 = 0.24;
/// JS `svfQ = 1.8` (heavier damping = wider rasp band).
const SVF_Q: f32 = 1.8;
/// JS `cutoff = min(7000, 1400 * pow(2, load * 1.5 + rpm01 * 1.1))`.
const CUTOFF_BASE_HZ: f32 = 1400.0;
/// JS cutoff load exponent `1.5`.
const CUTOFF_LOAD_EXPONENT: f32 = 1.5;
/// JS cutoff rpm01 exponent `1.1`.
const CUTOFF_RPM01_EXPONENT: f32 = 1.1;
/// JS cutoff ceiling `7000` Hz.
const CUTOFF_MAX_HZ: f32 = 7000.0;
/// JS `drive = 2.2 + load * 2.2 + rpm01 * 0.8`.
const DRIVE_BASE: f32 = 2.2;
/// JS drive load gain `2.2`.
const DRIVE_LOAD_GAIN: f32 = 2.2;
/// JS drive rpm01 gain `0.8`.
const DRIVE_RPM01_GAIN: f32 = 0.8;
/// JS `post = 0.62 / tanh(drive * 0.9)`.
const POST_SCALE: f32 = 0.62;
/// JS post `tanh` argument scale `0.9`.
const POST_DRIVE_SCALE: f32 = 0.9;
/// JS `unevenness = 0.06 - 0.04 * min(1, load * 0.8 + rpm01 * 0.8)`.
const UNEVENNESS_BASE: f32 = 0.06;
/// JS unevenness range `0.04`.
const UNEVENNESS_RANGE: f32 = 0.04;
/// JS unevenness load weight `0.8`.
const UNEVENNESS_LOAD_WEIGHT: f32 = 0.8;
/// JS unevenness rpm01 weight `0.8`.
const UNEVENNESS_RPM01_WEIGHT: f32 = 0.8;
/// JS `gateFloor = (0.06 + load * 0.3) * combustion`.
const GATE_FLOOR_BASE: f32 = 0.06;
/// JS `gateFloor = (0.06 + load * 0.3) * combustion`.
const GATE_FLOOR_LOAD_GAIN: f32 = 0.3;
/// JS `raspGain = (2.6 + load * 0.9) * levelScale`.
const RASP_GAIN_BASE: f32 = 2.6;
/// JS `raspGain = (2.6 + load * 0.9) * levelScale`.
const RASP_GAIN_LOAD_GAIN: f32 = 0.9;
/// JS `thumpGain = 1.4 * levelScale`.
const THUMP_GAIN_BASE: f32 = 1.4;
/// JS `softMix = min(1, combustion * 2.2)`.
const SOFT_MIX_GAIN: f32 = 2.2;
/// JS `subGain = 0.085 * (1 - rpm01 * 0.4) * levelScale`.
const SUB_GAIN_BASE: f32 = 0.085;
/// JS `subGain = 0.085 * (1 - rpm01 * 0.4) * levelScale`.
const SUB_GAIN_RPM01_DROP: f32 = 0.4;
/// JS `whineGain = rpm01 * rpm01 * (0.25 + 0.75 * load) * 0.045`.
const WHINE_GAIN_SCALE: f32 = 0.045;
/// JS `whineGain` load base `0.25`.
const WHINE_LOAD_BASE: f32 = 0.25;
/// JS `whineGain` load gain `0.75`.
const WHINE_LOAD_GAIN: f32 = 0.75;
/// JS `amDepth = 0.22 + load * 0.3`.
const AM_DEPTH_BASE: f32 = 0.22;
/// JS `amDepth = 0.22 + load * 0.3`.
const AM_DEPTH_LOAD_GAIN: f32 = 0.3;
/// JS `mechGain = 0.02 + 0.045 * rpm01`.
const MECH_GAIN_BASE: f32 = 0.02;
/// JS `mechGain = 0.02 + 0.045 * rpm01`.
const MECH_GAIN_RPM01_GAIN: f32 = 0.045;
/// JS `tickGain = 0.5 + rpm01 * 0.5`.
const TICK_GAIN_BASE: f32 = 0.5;
/// JS `tickGain = 0.5 + rpm01 * 0.5`.
const TICK_GAIN_RPM01_GAIN: f32 = 0.5;
/// JS overrun pop probability during a lift-off cluster `0.22`.
const POP_PROB_LIFT_OFF: f32 = 0.22;
/// JS overrun pop probability outside a lift-off cluster `0.05`.
const POP_PROB_NORMAL: f32 = 0.05;
/// JS `wobbleAmt = 0.004 - 0.002 * rpm01`.
const WOBBLE_AMOUNT_BASE: f32 = 0.004;
/// JS `wobbleAmt = 0.004 - 0.002 * rpm01`.
const WOBBLE_AMOUNT_RPM01_DROP: f32 = 0.002;

// Per-sample constants (EngineWorklet.js `process()` loop).
/// JS `phase += rpm / 120 / sr`: rpm / 60 / 2 = cycle frequency.
const RPM_TO_CYCLE_DIVISOR: f32 = 120.0;
/// JS firing window `u = s * 4` (a quarter of the 720° cycle).
const FIRING_WINDOW_SCALE: f32 = 4.0;
/// JS `(this.random() * 3 | 0)` slot count base `3`.
const POP_CLUSTER_SLOTS_BASE: i32 = 3;
/// JS `(this.random() * 3 | 0)` slot count range `3`.
const POP_CLUSTER_SLOTS_RANGE: f32 = 3.0;
/// JS lift-off cluster pop probability multiplier `popP * 3`.
const POP_CLUSTER_PROB_MULTIPLIER: f32 = 3.0;
/// JS `amp = 0.5 * exp((random() + random() - 1) * 1.1)`.
const POP_AMP_BASE: f32 = 0.5;
/// JS log-normal-ish pop amplitude skew `1.1`.
const POP_AMP_SKEW: f32 = 1.1;
/// JS rare louder pop chance `random() < 0.06`.
const POP_LOUD_CHANCE: f32 = 0.06;
/// JS rare louder pop multiplier `2.5`.
const POP_LOUD_MULTIPLIER: f32 = 2.5;
/// JS `popEnv = min(1.6, amp)`.
const POP_ENV_MAX: f32 = 1.6;
/// JS `if (this.popEnv > 0.001)`.
const POP_ENV_ACTIVE_FLOOR: f32 = 0.001;
/// JS pop transient positive skew `(pw + 0.7 * |pw|)`.
const POP_TRANSIENT_SKEW: f32 = 0.7;
/// JS ring-mod depth `1 + amNoise * amDepth * 4`.
const AM_RING_MOD_GAIN: f32 = 4.0;
/// JS pipe comb feedback `min(0.85, 0.7 - 0.62 * valveOpen + 0.3 * popRing)`.
const PIPE_FEEDBACK_BASE: f32 = 0.7;
/// JS pipe comb feedback valve pumping `0.62`.
const PIPE_FEEDBACK_VALVE_GAIN: f32 = 0.62;
/// JS pipe comb feedback pop ring `0.3`.
const PIPE_FEEDBACK_POP_GAIN: f32 = 0.3;
/// JS pipe comb feedback ceiling `0.85`.
const PIPE_FEEDBACK_MAX: f32 = 0.85;
/// JS pipe output dry mix `x * 0.4`.
const PIPE_DRY_MIX: f32 = 0.4;
/// JS pipe output wet mix `pipe * 0.6`.
const PIPE_WET_MIX: f32 = 0.6;
/// JS tracking lowpass first pole mix `0.35`.
const TRACKING_LP1_MIX: f32 = 0.35;
/// JS tracking lowpass second pole mix `0.65`.
const TRACKING_LP2_MIX: f32 = 0.65;
/// JS mechanical hash `(0.5 + gate)` base.
const MECH_GATE_BASE: f32 = 0.5;
/// JS valvetrain tick mix into the mechanical layer `0.12`.
const MECH_TICK_MIX: f32 = 0.12;
/// JS output soft limit `tanh(dc * 0.9)`.
const OUTPUT_LIMIT_SCALE: f32 = 0.9;
/// JS whine crank multiple `2 * 12.6` (non-integer gear-mesh multiple).
const WHINE_CRANK_MULTIPLE: f32 = 12.6;

/// Sample rate of the streaming [`EngineSynth`] decoder (44.1 kHz, `EngineSynth.js` worklet default).
pub const ENGINE_SYNTH_SAMPLE_RATE: u32 = 44_100;

/// How many samples the decoder renders per parameter read (`AudioWorkletProcessor` 128-sample
/// render quantum equivalent).
const DECODER_BLOCK_SIZE: usize = 128;

/// Shared real-time control cell for the engine synth: RPM and load as atomic `f32` bits.
///
/// The audio system writes `set_rpm`/`set_load`; the streaming decoder reads `rpm`/`load` once per
/// 128-sample block. Lock-free so the audio callback never blocks on the gameplay thread.
#[derive(Debug)]
pub struct EngineSynthParams {
    rpm_bits: AtomicU32,
    load_bits: AtomicU32,
}

impl EngineSynthParams {
    /// Creates a parameter cell with the given RPM (real RPM) and load (`0..1`).
    pub fn new(rpm: f32, load: f32) -> Self {
        Self {
            rpm_bits: AtomicU32::new(rpm.to_bits()),
            load_bits: AtomicU32::new(load.to_bits()),
        }
    }

    /// Stores the target RPM (real RPM, e.g. `1000..=6700`).
    pub fn set_rpm(&self, rpm: f32) {
        self.rpm_bits.store(rpm.to_bits(), Ordering::Relaxed);
    }

    /// Stores the target load (`0..1`, throttle cut to 0 during shifts).
    pub fn set_load(&self, load: f32) {
        self.load_bits.store(load.to_bits(), Ordering::Relaxed);
    }

    /// Reads the current target RPM.
    #[must_use]
    pub fn rpm(&self) -> f32 {
        f32::from_bits(self.rpm_bits.load(Ordering::Relaxed))
    }

    /// Reads the current target load.
    #[must_use]
    pub fn load(&self) -> f32 {
        f32::from_bits(self.load_bits.load(Ordering::Relaxed))
    }
}

impl Default for EngineSynthParams {
    fn default() -> Self {
        // JS worklet parameter defaults: rpm = RPM_IDLE (Tuning::synth_rpm_idle), load = 0.
        let tuning = Tuning::default();
        Self::new(tuning.synth_rpm_idle, 0.0)
    }
}

/// Bevy audio asset for the procedural engine synth: the streaming source that replaces the sample
/// engine (plan §5 M7).
///
/// Holds the shared [`EngineSynthParams`] cell read by each decoder block. Register it with
/// `App::add_audio_source::<EngineSynth>()` and play it through an `AudioPlayer`/`AudioSink`.
#[derive(Asset, TypePath)]
pub struct EngineSynth {
    /// Shared RPM/load cell, written by gameplay systems and read by the decoder.
    pub params: Arc<EngineSynthParams>,
    /// Sample rate of the emitted mono stream (typically [`ENGINE_SYNTH_SAMPLE_RATE`]).
    pub sample_rate: u32,
}

impl EngineSynth {
    /// Creates a synth asset backed by `params` that renders at `sample_rate` (44 100 Hz default).
    #[must_use]
    pub fn new(params: Arc<EngineSynthParams>, sample_rate: u32) -> Self {
        Self {
            params,
            sample_rate,
        }
    }
}

impl Default for EngineSynth {
    fn default() -> Self {
        Self::new(
            Arc::new(EngineSynthParams::default()),
            ENGINE_SYNTH_SAMPLE_RATE,
        )
    }
}

impl Decodable for EngineSynth {
    type Decoder = EngineSynthDecoder;

    fn decoder(&self) -> Self::Decoder {
        EngineSynthDecoder::new(Arc::clone(&self.params), self.sample_rate)
    }
}

/// Infinite streaming decoder for [`EngineSynth`]: one mono `f32` sample per `next()`.
///
/// Reads the shared [`EngineSynthParams`] every [`DECODER_BLOCK_SIZE`] samples and renders the
/// next block through [`EngineCore::render`]. `Send` so Bevy's audio thread can own it.
pub struct EngineSynthDecoder {
    core: EngineCore,
    params: Arc<EngineSynthParams>,
    sample_rate: u32,
    block: [f32; DECODER_BLOCK_SIZE],
    block_pos: usize,
    block_len: usize,
}

impl EngineSynthDecoder {
    fn new(params: Arc<EngineSynthParams>, sample_rate: u32) -> Self {
        Self {
            core: EngineCore::new(sample_rate),
            params,
            sample_rate,
            block: [0.0; DECODER_BLOCK_SIZE],
            block_pos: 0,
            block_len: 0,
        }
    }
}

impl Iterator for EngineSynthDecoder {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.block_pos >= self.block_len {
            let rpm = self.params.rpm();
            let load = self.params.load();
            self.core.render(&mut self.block, rpm, load);
            self.block_len = self.block.len();
            self.block_pos = 0;
        }
        let sample = self.block[self.block_pos];
        self.block_pos += 1;
        Some(sample)
    }
}

impl Source for EngineSynthDecoder {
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
        None
    }
}

/// Line-faithful port of `EngineWorklet.js` `EngineCore`.
///
/// Construct with [`EngineCore::new`] and call [`EngineCore::render`] with a mono `f32` buffer.
/// All state (firing tables, LCG noise seed 22222, filters, pipe/muffler buffers) matches the JS
/// class field for field; RPM idle/max come from [`Tuning`] (`Tuning::synth_rpm_idle`,
/// `Tuning::synth_rpm_max`).
pub struct EngineCore {
    sample_rate: f32,
    /// Engine cycle phase `[0, 1)` (720° of crank).
    phase: f32,
    /// Smoothed RPM (real RPM, JS `this.rpm`).
    rpm: f32,
    /// Smoothed load (JS `this.load`).
    load: f32,
    /// Idle RPM from `Tuning::synth_rpm_idle` (JS `RPM_IDLE = 1000`).
    rpm_idle: f32,
    /// Redline RPM from `Tuning::synth_rpm_max` (JS `RPM_MAX = 6700`).
    rpm_max: f32,
    /// Per-sample RPM smoothing coefficient (~40 ms).
    rpm_smooth: f32,
    /// Per-sample load smoothing coefficient (~60 ms).
    load_smooth: f32,
    /// Per-cylinder cycle-to-cycle amplitude jitter (JS `jitter`, filled with 1).
    jitter: [f32; CYLINDERS],
    /// Per-cylinder previous firing-window position (JS `prevPos`).
    prev_pos: [f32; CYLINDERS],
    /// Sharp-attack damped-chirp firing pulse table.
    thump_table: [f32; TABLE_SIZE],
    /// Rounder low-load firing pulse table.
    thump_soft_table: [f32; TABLE_SIZE],
    /// Fast-decay combustion noise gate table.
    gate_table: [f32; TABLE_SIZE],
    /// SVF bandpass low state for combustion noise.
    svf_low: f32,
    /// SVF bandpass band state for combustion noise.
    svf_band: f32,
    /// Slow crank-wobble noise state.
    wobble: f32,
    /// 60 Hz crank-wobble lowpass coefficient.
    wobble_coeff: f32,
    /// Combustion ring-mod noise state.
    am_noise: f32,
    /// 1800 Hz ring-mod lowpass coefficient.
    am_coeff: f32,
    /// Mechanical hash lowpass state.
    mech_lp: f32,
    /// 3000 Hz mechanical hash lowpass coefficient.
    mech_lp_coeff: f32,
    /// Valvetrain tick envelope.
    tick_env: f32,
    /// Valvetrain tick decay coefficient.
    tick_decay: f32,
    /// Valvetrain tick amplitude.
    tick_amp: f32,
    /// Overrun pop transient envelope.
    pop_env: f32,
    /// Overrun pop envelope decay coefficient.
    pop_decay: f32,
    /// Overrun pop pipe ring level.
    pop_ring: f32,
    /// Overrun pop pipe ring decay coefficient.
    pop_ring_decay: f32,
    /// Remaining slots in an overrun pop cluster.
    pop_cluster_slots: i32,
    /// Remaining samples of the lift-off window that raises pop probability.
    lift_off_samples: i32,
    /// Previous block combustion value for lift-off detection.
    prev_combustion: f32,
    /// Exhaust pipe feedback comb ring buffer.
    pipe_buffer: [f32; PIPE_BUFFER_LEN],
    /// Exhaust pipe ring write index.
    pipe_index: usize,
    /// Exhaust pipe comb delay in samples.
    pipe_delay: usize,
    /// Exhaust pipe lowpass state.
    pipe_lp: f32,
    /// Three parallel short comb buffers for the muffler shimmer.
    muff_buffers: [[f32; MUFFLER_BUFFER_LEN]; MUFFLER_BUFFERS],
    /// Per-comb muffler delays in samples.
    muff_delays: [usize; MUFFLER_BUFFERS],
    /// Muffler ring write index shared by the three combs.
    muff_index: usize,
    /// Fixed formant bank SVF coefficients `2 * sin(pi * f / sr)`.
    formant_f: [f32; FORMANT_COUNT],
    /// Fixed formant bank gains.
    formant_gain: [f32; FORMANT_COUNT],
    /// Formant bank low-pass state.
    formant_low: [f32; FORMANT_COUNT],
    /// Formant bank band-pass state.
    formant_band: [f32; FORMANT_COUNT],
    /// Tracking lowpass first pole state.
    lp1: f32,
    /// Tracking lowpass second pole state.
    lp2: f32,
    /// DC blocker coefficient `1 - 2*pi*90/sr`.
    dc_r: f32,
    /// DC blocker state.
    dc_state: f32,
    /// DC blocker previous input.
    dc_prev: f32,
    /// Deterministic LCG seed (JS `noiseSeed`).
    noise_seed: u32,
}

impl EngineCore {
    /// Creates an `EngineCore` at `sample_rate` Hz, building the firing tables and coefficients
    /// exactly as the JS constructor does (`RPM_IDLE`/`RPM_MAX` from [`Tuning`]).
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        let tuning = Tuning::default();

        let rpm_smooth = 1.0 - (-1.0 / (RPM_SMOOTH_TIME_CONSTANT * sr)).exp();
        let load_smooth = 1.0 - (-1.0 / (LOAD_SMOOTH_TIME_CONSTANT * sr)).exp();

        let mut thump_table = [0.0_f32; TABLE_SIZE];
        let mut thump_soft_table = [0.0_f32; TABLE_SIZE];
        let mut gate_table = [0.0_f32; TABLE_SIZE];

        for i in 0..TABLE_SIZE {
            let u = i as f32 / TABLE_SIZE as f32;

            let attack = (PI * 0.5 * (u * THUMP_ATTACK_RATE).min(1.0)).sin();
            thump_table[i] = attack
                * ((TAU * (u * THUMP_BODY_FREQ + THUMP_BODY_CHIRP * u * u)).sin()
                    * (-THUMP_BODY_DECAY * u).exp()
                    * THUMP_BODY_GAIN
                    + (TAU * (u * THUMP_HIGH_FREQ + THUMP_HIGH_PHASE)).sin()
                        * (-THUMP_HIGH_DECAY * u).exp()
                        * THUMP_HIGH_GAIN);

            let soft_attack = (PI * 0.5 * (u * THUMP_SOFT_ATTACK_RATE).min(1.0)).sin();
            thump_soft_table[i] = soft_attack
                * ((TAU * (u * THUMP_SOFT_BODY_FREQ + THUMP_SOFT_BODY_CHIRP * u * u)).sin()
                    * (-THUMP_SOFT_BODY_DECAY * u).exp()
                    * THUMP_SOFT_BODY_GAIN
                    + (TAU * (u * THUMP_SOFT_HIGH_FREQ + THUMP_SOFT_HIGH_PHASE)).sin()
                        * (-THUMP_SOFT_HIGH_DECAY * u).exp()
                        * THUMP_SOFT_HIGH_GAIN);

            gate_table[i] = attack * (-GATE_DECAY * u).exp();
        }

        let pipe_delay = (sr / PIPE_DELAY_DIVISOR).round().min(PIPE_DELAY_MAX as f32) as usize;
        let muff_delays = [
            (MUFFLER_DELAY_SECONDS[0] * sr)
                .round()
                .max(MUFFLER_MIN_DELAYS[0]) as usize,
            (MUFFLER_DELAY_SECONDS[1] * sr)
                .round()
                .max(MUFFLER_MIN_DELAYS[1]) as usize,
            (MUFFLER_DELAY_SECONDS[2] * sr)
                .round()
                .max(MUFFLER_MIN_DELAYS[2]) as usize,
        ];
        let formant_f = FORMANT_FREQS.map(|f| 2.0 * (PI * f / sr).sin());

        Self {
            sample_rate: sr,
            phase: 0.0,
            rpm: tuning.synth_rpm_idle,
            load: 0.0,
            rpm_idle: tuning.synth_rpm_idle,
            rpm_max: tuning.synth_rpm_max,
            rpm_smooth,
            load_smooth,
            jitter: [1.0; CYLINDERS],
            prev_pos: [0.0; CYLINDERS],
            thump_table,
            thump_soft_table,
            gate_table,
            svf_low: 0.0,
            svf_band: 0.0,
            wobble: 0.0,
            wobble_coeff: 1.0 - (-2.0 * PI * WOBBLE_LOWPASS_HZ / sr).exp(),
            am_noise: 0.0,
            am_coeff: 1.0 - (-2.0 * PI * AM_NOISE_LOWPASS_HZ / sr).exp(),
            mech_lp: 0.0,
            mech_lp_coeff: 1.0 - (-2.0 * PI * MECH_LOWPASS_HZ / sr).exp(),
            tick_env: 0.0,
            tick_decay: (-1.0 / (TICK_DECAY_TIME_CONSTANT * sr)).exp(),
            tick_amp: 0.0,
            pop_env: 0.0,
            pop_decay: (-1.0 / (POP_DECAY_TIME_CONSTANT * sr)).exp(),
            pop_ring: 0.0,
            pop_ring_decay: (-1.0 / (POP_RING_DECAY_TIME_CONSTANT * sr)).exp(),
            pop_cluster_slots: 0,
            lift_off_samples: 0,
            prev_combustion: 0.0,
            pipe_buffer: [0.0; PIPE_BUFFER_LEN],
            pipe_index: 0,
            pipe_delay,
            pipe_lp: 0.0,
            muff_buffers: [[0.0; MUFFLER_BUFFER_LEN]; MUFFLER_BUFFERS],
            muff_delays,
            muff_index: 0,
            formant_f,
            formant_gain: FORMANT_GAINS,
            formant_low: [0.0; FORMANT_COUNT],
            formant_band: [0.0; FORMANT_COUNT],
            lp1: 0.0,
            lp2: 0.0,
            dc_r: 1.0 - 2.0 * PI * DC_BLOCKER_HZ / sr,
            dc_state: 0.0,
            dc_prev: 0.0,
            noise_seed: NOISE_SEED,
        }
    }

    /// Renders `output.len()` mono samples into `output` at `target_rpm` (real RPM) and
    /// `target_load` (`0..1`), matching JS `process(output, n, targetRpm, targetLoad)`.
    ///
    /// Block-rate coefficients are computed once at the start of the call from the current
    /// smoothed `rpm`/`load` state; the per-sample loop then smooths `rpm`/`load` toward the
    /// targets.
    pub fn render(&mut self, output: &mut [f32], target_rpm: f32, target_load: f32) {
        let sr = self.sample_rate;

        // Block-rate coefficients from current smoothed state (EngineWorklet.js:120-165).
        let rpm01 = ((self.rpm - self.rpm_idle) / (self.rpm_max - self.rpm_idle)).clamp(0.0, 1.0);
        let load = self.load;

        // Fuel model: idle keeps a little combustion going, but coasting at
        // revs cuts fuel entirely (DFCO) — combustion disappears, it does
        // not just get quieter.
        let idle_fuel = IDLE_FUEL_BASE
            + IDLE_FUEL_RANGE * ((IDLE_FUEL_RPM_SPAN - rpm01) / IDLE_FUEL_RPM_SPAN).clamp(0.0, 1.0);
        let combustion = load.max(idle_fuel);
        // JS also computes `combGain = pow(combustion, 0.7)` here; it is dead (never read), so it is
        // intentionally not ported.
        let fuel_cut = load < FUEL_CUT_LOAD_MAX && rpm01 > FUEL_CUT_RPM01_MIN;

        // Lift-off detection: residual fuel pops cluster right after the cut.
        if self.prev_combustion > LIFT_OFF_PREV_COMBUSTION_MIN
            && combustion < LIFT_OFF_COMBUSTION_MAX
        {
            self.lift_off_samples = (LIFT_OFF_SECONDS * sr).floor() as i32;
        }
        self.prev_combustion = combustion;

        // Combustion noise band tracks RPM upward.
        let noise_freq = NOISE_FREQ_BASE_HZ + rpm01 * NOISE_FREQ_RPM01_SPAN_HZ;
        let svf_f = 2.0 * (PI * (noise_freq / sr).min(SVF_NYQUIST_RATIO_MAX)).sin();
        let svf_q = SVF_Q;

        // Throttle opens the tone, revs brighten it.
        let cutoff = (CUTOFF_BASE_HZ
            * 2.0_f32.powf(load * CUTOFF_LOAD_EXPONENT + rpm01 * CUTOFF_RPM01_EXPONENT))
        .min(CUTOFF_MAX_HZ);
        let lp_a = 1.0 - (-2.0 * PI * cutoff / sr).exp();

        let drive = DRIVE_BASE + load * DRIVE_LOAD_GAIN + rpm01 * DRIVE_RPM01_GAIN;
        let post = POST_SCALE / (drive * POST_DRIVE_SCALE).tanh();

        // Small cycle-to-cycle variation; character lives in the fixed
        // per-cylinder asymmetry, not here.
        let unevenness = UNEVENNESS_BASE
            - UNEVENNESS_RANGE
                * (load * UNEVENNESS_LOAD_WEIGHT + rpm01 * UNEVENNESS_RPM01_WEIGHT).min(1.0);

        // Level follows fuel gently; timbre (pulse shape, gating) follows fully.
        let level_scale = combustion.powf(LEVEL_SCALE_EXPONENT);

        let gate_floor = (GATE_FLOOR_BASE + load * GATE_FLOOR_LOAD_GAIN) * combustion;
        let rasp_gain = (RASP_GAIN_BASE + load * RASP_GAIN_LOAD_GAIN) * level_scale;
        let thump_gain = THUMP_GAIN_BASE * level_scale;
        // Pulse sharpness tracks fuel: idle combustion still knocks, only a
        // true fuel-cut coast goes fully round.
        let soft_mix = (combustion * SOFT_MIX_GAIN).min(1.0);
        let sub_gain = SUB_GAIN_BASE * (1.0 - rpm01 * SUB_GAIN_RPM01_DROP) * level_scale;
        let whine_gain =
            rpm01 * rpm01 * (WHINE_LOAD_BASE + WHINE_LOAD_GAIN * load) * WHINE_GAIN_SCALE;
        let am_depth = AM_DEPTH_BASE + load * AM_DEPTH_LOAD_GAIN;

        // Mechanical hash: RPM-scaled, load-independent, bypasses the lowpass.
        let mech_gain = MECH_GAIN_BASE + MECH_GAIN_RPM01_GAIN * rpm01;
        let tick_gain = TICK_GAIN_BASE + TICK_GAIN_RPM01_GAIN * rpm01;

        // Overrun pop probability per firing slot.
        let pop_p = if self.lift_off_samples > 0 {
            POP_PROB_LIFT_OFF
        } else {
            POP_PROB_NORMAL
        };

        let wobble_amt = WOBBLE_AMOUNT_BASE - WOBBLE_AMOUNT_RPM01_DROP * rpm01;
        let pipe_mask = self.pipe_buffer.len() - 1;

        for out in output.iter_mut() {
            self.rpm += (target_rpm - self.rpm) * self.rpm_smooth;
            self.load += (target_load - self.load) * self.load_smooth;
            if self.lift_off_samples > 0 {
                self.lift_off_samples -= 1;
            }

            // 4-stroke: cycle frequency = rpm / 60 / 2.
            self.phase += self.rpm / RPM_TO_CYCLE_DIVISOR / sr;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }

            // Slow, shallow crank wobble.
            let wobble_noise = self.random();
            self.wobble += (wobble_noise * 2.0 - 1.0 - self.wobble) * self.wobble_coeff;
            let phase = self.phase + self.wobble * wobble_amt;

            // Sum firing pulses from all cylinders (windows may overlap).
            let mut thump = 0.0;
            let mut gate = gate_floor;
            let mut valve_open = 0.0_f32;

            for k in 0..CYLINDERS {
                let mut s = phase - CRANK_OFFSETS[k];
                s -= s.floor();

                // New firing: small amplitude variation, valvetrain tick,
                // and (under fuel cut) a chance of an overrun pop.
                if s < self.prev_pos[k] {
                    let jitter_noise = self.random();
                    self.jitter[k] = 1.0 + (jitter_noise * 2.0 - 1.0) * unevenness;

                    let tick_noise = self.random();
                    self.tick_env = 1.0;
                    self.tick_amp = (0.2 + tick_noise * 0.8) * tick_gain;

                    if fuel_cut {
                        let p = if self.pop_cluster_slots > 0 {
                            pop_p * POP_CLUSTER_PROB_MULTIPLIER
                        } else {
                            pop_p
                        };
                        if self.pop_cluster_slots > 0 {
                            self.pop_cluster_slots -= 1;
                        }

                        if self.random() < p {
                            // Log-normal-ish amplitude, rare louder bangs.
                            let skew_a = self.random();
                            let skew_b = self.random();
                            let mut amp =
                                POP_AMP_BASE * ((skew_a + skew_b - 1.0) * POP_AMP_SKEW).exp();
                            if self.random() < POP_LOUD_CHANCE {
                                amp *= POP_LOUD_MULTIPLIER;
                            }

                            self.pop_env = amp.min(POP_ENV_MAX);
                            self.pop_ring = 1.0;
                            let slots_noise = self.random();
                            self.pop_cluster_slots = POP_CLUSTER_SLOTS_BASE
                                + (slots_noise * POP_CLUSTER_SLOTS_RANGE) as i32;
                        }
                    }
                }

                self.prev_pos[k] = s;

                // Firing window spans a quarter of the cycle.
                let u = s * FIRING_WINDOW_SCALE;

                if u < 1.0 {
                    let ti = (u * TABLE_SIZE as f32) as usize;
                    let g = self.jitter[k] * CYL_GAINS[k];
                    thump += (self.thump_table[ti] * soft_mix
                        + self.thump_soft_table[ti] * (1.0 - soft_mix))
                        * g;
                    gate += self.gate_table[ti] * g;

                    // Exhaust valve opening pumps the pipe feedback.
                    let vo = (PI * u).sin();
                    if vo > valve_open {
                        valve_open = vo;
                    }
                }
            }

            // Combustion noise: white -> bandpass -> gated by firing envelope.
            let white = self.random() * 2.0 - 1.0;
            self.svf_low += svf_f * self.svf_band;
            let svf_high = white - self.svf_low - svf_q * self.svf_band;
            self.svf_band += svf_f * svf_high;
            let rasp = self.svf_band * gate * rasp_gain;

            // Sub at the mean firing rate fattens the bottom end;
            // whine locked to a high non-integer crank multiple (gear mesh).
            // `TAU` is bit-identical to the JS literal `6.2831853` at f32 precision.
            let sub = (TAU * self.phase * CYLINDERS as f32).sin() * sub_gain;
            let whine = (TAU * self.phase * 2.0 * WHINE_CRANK_MULTIPLE).sin() * whine_gain;

            let mut x = thump * thump_gain + rasp + sub + whine;

            // Overrun pop: positively skewed transient into the pipe.
            if self.pop_env > POP_ENV_ACTIVE_FLOOR {
                let pw = self.random() * 2.0 - 1.0;
                x += (pw + POP_TRANSIENT_SKEW * pw.abs()) * self.pop_env;
                self.pop_env *= self.pop_decay;
            }

            self.pop_ring *= self.pop_ring_decay;

            // Combustion texture: ring-modulate by lowpassed noise.
            self.am_noise += (white - self.am_noise) * self.am_coeff;
            x *= 1.0 + self.am_noise * am_depth * AM_RING_MOD_GAIN;

            // Exhaust pipe comb: feedback breathes with the exhaust valve
            // (closed valve reflects, open valve vents) and rings after pops.
            let fb = (PIPE_FEEDBACK_BASE - PIPE_FEEDBACK_VALVE_GAIN * valve_open
                + PIPE_FEEDBACK_POP_GAIN * self.pop_ring)
                .min(PIPE_FEEDBACK_MAX);
            let read = self.pipe_buffer[self.pipe_index.wrapping_sub(self.pipe_delay) & pipe_mask];
            self.pipe_lp += (read - self.pipe_lp) * PIPE_LOWPASS_COEFFICIENT;
            let pipe = x + self.pipe_lp * fb;
            self.pipe_buffer[self.pipe_index & pipe_mask] = pipe;
            self.pipe_index = self.pipe_index.wrapping_add(1);

            x = x * PIPE_DRY_MIX + pipe * PIPE_WET_MIX;

            // Overdrive.
            x = (x * drive).tanh() * post;

            // Fixed formants (Q ~ 6), mixed with the dry path.
            let mut formants = 0.0;
            for k in 0..FORMANT_COUNT {
                let f = self.formant_f[k];
                self.formant_low[k] += f * self.formant_band[k];
                let high = x - self.formant_low[k] - FORMANT_DAMPING * self.formant_band[k];
                self.formant_band[k] += f * high;
                formants += self.formant_band[k] * self.formant_gain[k];
            }

            x = x * FORMANT_DRY_MIX + formants * FORMANT_WET_MIX;

            // Muffler shimmer: tiny parallel combs on the pipe output.
            let mut muff = 0.0;
            for m in 0..MUFFLER_BUFFERS {
                let read_index = self.muff_index.wrapping_sub(self.muff_delays[m]) & MUFFLER_MASK;
                let d = self.muff_buffers[m][read_index];
                self.muff_buffers[m][self.muff_index & MUFFLER_MASK] = x + d * MUFFLER_FEEDBACK;
                muff += d;
            }
            self.muff_index = self.muff_index.wrapping_add(1);
            x = x * MUFFLER_DRY_MIX + muff * MUFFLER_WET_MIX;

            // Tracking lowpass, ~9 dB/oct (second pole only partly mixed in).
            self.lp1 += (x - self.lp1) * lp_a;
            self.lp2 += (self.lp1 - self.lp2) * lp_a;
            x = self.lp1 * TRACKING_LP1_MIX + self.lp2 * TRACKING_LP2_MIX;

            // Mechanical layer BYPASSES the lowpass: 3-9 kHz hash amplitude-
            // modulated at firing rate, plus per-firing valvetrain ticks.
            self.mech_lp += (white - self.mech_lp) * self.mech_lp_coeff;
            let hf = white - self.mech_lp;
            x += hf
                * (mech_gain * (MECH_GATE_BASE + gate)
                    + self.tick_env * self.tick_amp * MECH_TICK_MIX);
            self.tick_env *= self.tick_decay;

            // DC blocker / bass trim.
            let dc = x - self.dc_prev + self.dc_r * self.dc_state;
            self.dc_prev = x;
            self.dc_state = dc;

            // Output soft limit — formant ringing can peak past unity.
            *out = (dc * OUTPUT_LIMIT_SCALE).tanh();
        }
    }

    /// Deterministic LCG matching JS `random()`:
    /// `seed = ( seed * 1664525 + 1013904223 ) | 0; return ( seed >>> 9 ) / 8388608;`
    fn random(&mut self) -> f32 {
        self.noise_seed = self
            .noise_seed
            .wrapping_mul(LCG_MULTIPLIER)
            .wrapping_add(LCG_INCREMENT);
        (self.noise_seed >> LCG_SHIFT) as f32 / LCG_SCALE
    }
}
