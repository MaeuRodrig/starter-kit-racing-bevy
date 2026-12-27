//! Presentation effects driven by `VehicleState` (plan §3.2, §4 R6): pooled smoke quads and the
//! drift-marks ribbon. Reads state, never physics.

pub mod drift_marks;
pub mod smoke;

use crate::config::Tuning;
use crate::math::Transform;

/// Deterministic linear congruential generator for visual jitter (no unseeded RNG, so the same
/// seed produces the same effect sequence under the L1 repeatability rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxRng {
    state: u32,
}

impl FxRng {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Next value in `0.0..1.0`.
    pub fn next_unit(&mut self) -> f32 {
        self.state = self
            .state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let bits = (self.state >> 8) as f32;
        bits / 16_777_216.0
    }

    /// Next value centered on zero with half-width `spread / 2`: JS `(random - 0.5) * spread`.
    pub fn next_range(&mut self, spread: f32) -> f32 {
        (self.next_unit() - 0.5) * spread
    }
}

/// Owned effects store: pooled smoke state and the drift-marks ribbon ring buffer.
#[derive(Debug)]
pub struct FxStore {
    pub smoke: smoke::SmokePool,
    pub drift_marks: drift_marks::DriftMarks,
}

impl FxStore {
    pub fn new(tuning: &Tuning) -> Self {
        Self {
            smoke: smoke::spawn_smoke_pool(tuning),
            drift_marks: drift_marks::spawn_drift_marks(tuning),
        }
    }
}

/// Frame presentation update against the owned [`crate::game::Game`] state: reads the vehicle
/// model pose and body lean, then advances the smoke pool and drift-marks ribbon with the frame
/// delta. Rear wheel contact positions come from the resolved vehicle visual (the motorcycle
/// variant yields its single rear trail from the same helper).
pub fn update(game: &mut crate::game::Game, render: &Transform, delta: f32) {
    let lean = game.visual.body_lean();
    let rear = game.visual.rear_wheel_positions(render);
    let rear_positions: Vec<crate::math::Vec3> =
        rear.iter().map(|(_, position)| *position).collect();
    smoke::update(
        &mut game.effects.smoke,
        &game.vehicle_state,
        lean,
        &rear_positions,
        delta,
        &game.tuning,
    );
    drift_marks::update(
        &mut game.effects.drift_marks,
        &game.vehicle_state,
        lean,
        &rear,
        &game.tuning,
    );
}
