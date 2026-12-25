//! Presentation effects driven by `VehicleState`: pooled smoke sprites and the drift-marks
//! ribbon. Reads state, never physics (plan §3.1).

pub mod drift_marks;
pub mod smoke;

/// Deterministic linear congruential generator for visual jitter (plan §7: no unseeded RNG, so
/// the same seed produces the same effect sequence under the L1 repeatability rule).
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
