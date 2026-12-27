//! Presentation only: vehicle model pose, body-child tilt and wheel spin/yaw derived from the
//! body pose, `VehicleState` and `VehicleInput` (plan §3.2, §4 R6).
//!
//! The formulas are engine-free and match the Godot scripts: body lean/pitch/rest offsets, wheel
//! spin and front steering yaw, motorcycle lean and fork yaw. The runtime state is a plain owned
//! [`VehicleVisual`] whose node markers are resolved once from the retained GLB node names
//! (`body`, `wheel-front-left`, `fork`, …); no scene graph is used.

use crate::config::Tuning;
use crate::gfx::assets::{ModelAsset, VEHICLE_ROOT_SCALE};
use crate::gfx::nodes::NodeOverride;
use crate::math::{Quat, Transform, Vec3};
use crate::vehicle::variant::{Fork, MotorcycleLean, VehicleVariant};
use crate::vehicle::{BodyTilt, VehicleInput, VehicleState, Wheel, WheelSpin};

/// Linear interpolation with a clamped `t` (`lerp(a, b, rate * delta)`).
fn lerp_rate(from: f32, to: f32, rate: f32, delta: f32) -> f32 {
    let t = (rate * delta).clamp(0.0, 1.0);
    from + (to - from) * t
}

/// Godot `drift_intensity = abs(linear_speed - acceleration) + abs(calculated_lean) * 2.0`.
pub fn drift_intensity(state: &VehicleState, lean: f32, tuning: &Tuning) -> f32 {
    (state.speed - state.acceleration).abs() + lean.abs() * tuning.drift_lean_weight
}

/// Godot `should_emit = drift_intensity > 0.25` (strict threshold).
pub fn should_emit_smoke(intensity: f32, tuning: &Tuning) -> bool {
    intensity > tuning.drift_threshold
}

/// Godot body lean target: `-steer_input * gain * speed`.
pub fn body_lean_target(steer_input: f32, speed: f32, tuning: &Tuning) -> f32 {
    -steer_input * tuning.body_lean_gain * speed
}

/// Godot body lean step: `lerp_angle(lean, target, delta * 5)`.
pub fn body_lean_step(lean: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(lean, target, tuning.body_lean_rate, delta)
}

/// Godot body pitch target: `-(linear_speed - acceleration) / 6`.
pub fn body_pitch_target(speed: f32, acceleration: f32, tuning: &Tuning) -> f32 {
    -(speed - acceleration) / tuning.body_pitch_divisor
}

/// Godot body pitch step: `lerp_angle(pitch, target, delta * 10)`.
pub fn body_pitch_step(pitch: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(pitch, target, tuning.body_pitch_rate, delta)
}

/// Godot body child rest offset: `position.lerp(Vector3(0, 0.2, 0), delta * 5)`.
pub fn body_rest_step(offset: Vec3, delta: f32, tuning: &Tuning) -> Vec3 {
    offset.lerp(
        tuning.body_rest_offset,
        (tuning.body_rest_rate * delta).clamp(0.0, 1.0),
    )
}

/// Godot front wheel yaw target: `-input.x / 1.5`.
pub fn wheel_yaw_target(steer_input: f32, tuning: &Tuning) -> f32 {
    -steer_input / tuning.wheel_yaw_divisor
}

/// Godot front wheel yaw step: `lerp_angle(yaw, target, delta * 10)`.
pub fn wheel_yaw_step(yaw: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(yaw, target, tuning.wheel_yaw_rate, delta)
}

/// Godot wheel spin: `rotation.x += acceleration` (a readout, no delta scaling).
pub fn wheel_spin_step(angle: f32, acceleration: f32, tuning: &Tuning) -> f32 {
    angle + acceleration * tuning.wheel_spin_scale
}

fn mirror_x(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

/// Maps a vehicle GLB wheel node name (`wheel-front-left`, `wheel-front-right`,
/// `wheel-back-left`, `wheel-back-right`, and the motorcycle's `wheel-front`/`wheel-back`) to
/// its [`Wheel`]; unknown names return `None`. Left mounts are the measured
/// `wheel_mount_front`/`wheel_mount_back`; right mounts mirror x.
pub fn wheel_from_name(name: &str, tuning: &Tuning) -> Option<Wheel> {
    let (front, left, mount) = match name {
        "wheel-front-left" | "wheel-front" => (true, true, tuning.wheel_mount_front),
        "wheel-front-right" => (true, false, mirror_x(tuning.wheel_mount_front)),
        "wheel-back-left" | "wheel-back" => (false, true, tuning.wheel_mount_back),
        "wheel-back-right" => (false, false, mirror_x(tuning.wheel_mount_back)),
        _ => return None,
    };
    Some(Wheel {
        front,
        left,
        radius: tuning.wheel_radius,
        mount,
    })
}

/// Godot `vehicle-motorcycle.gd` lean target: `input.x * linear_speed`.
pub fn motorcycle_lean_target(steer_input: f32, speed: f32, tuning: &Tuning) -> f32 {
    steer_input * tuning.motorcycle_lean_gain * speed
}

/// Godot `vehicle-motorcycle.gd` lean step: `lerp_angle(lean, target, delta * 3)`.
pub fn motorcycle_lean_step(lean: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(lean, target, tuning.motorcycle_lean_rate, delta)
}

/// Godot `vehicle-motorcycle.gd` fork yaw target: `-input.x / 1.5`.
pub fn fork_yaw_target(steer_input: f32, tuning: &Tuning) -> f32 {
    -steer_input / tuning.motorcycle_fork_yaw_divisor
}

/// Godot `vehicle-motorcycle.gd` fork yaw step: `lerp_angle(yaw, target, delta * 5)`.
pub fn fork_yaw_step(yaw: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(yaw, target, tuning.motorcycle_fork_yaw_rate, delta)
}

/// Resolved `body` GLB child marker and its tilt state.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyVisual {
    pub node: String,
    pub tilt: BodyTilt,
    /// True under a motorcycle root (pitch-only rotation instead of the truck roll).
    pub motorcycle: bool,
    /// Local transform written by [`update_visual`] (body rest offset + tilt rotation).
    pub transform: Transform,
}

/// Resolved motorcycle `fork` child marker and its yaw state.
#[derive(Debug, Clone, PartialEq)]
pub struct ForkVisual {
    pub node: String,
    pub fork: Fork,
    /// Local transform written by [`update_visual`] (`Ry(yaw)`).
    pub transform: Transform,
}

/// Resolved GLB wheel child marker, its mount metadata and retained visual state.
#[derive(Debug, Clone, PartialEq)]
pub struct WheelVisual {
    pub node: String,
    pub wheel: Wheel,
    pub spin: WheelSpin,
    /// Local rotation written by [`update_visual`] (`Ry(yaw) * Rx(angle)`).
    pub transform: Transform,
}

/// Plain owned vehicle presentation state: variant markers plus the resolved GLB node markers.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleVisual {
    pub variant: VehicleVariant,
    /// Motorcycle single-trail marker (`SingleTrail` in the Godot split).
    pub single_trail: bool,
    /// Motorcycle model lean state, present only under a single-trail root.
    pub motorcycle_lean: Option<MotorcycleLean>,
    pub body: Option<BodyVisual>,
    pub fork: Option<ForkVisual>,
    pub wheels: Vec<WheelVisual>,
}

impl VehicleVisual {
    /// Creates the variant root markers without any GLB child nodes attached yet: the truck has
    /// no single-trail marker or lean, the motorcycle gets both with a zero lean.
    pub fn new(variant: VehicleVariant) -> Self {
        let motorcycle = variant == VehicleVariant::Motorcycle;
        Self {
            variant,
            single_trail: motorcycle,
            motorcycle_lean: motorcycle.then(MotorcycleLean::default),
            body: None,
            fork: None,
            wheels: Vec::new(),
        }
    }

    /// Attaches the GLB child markers resolved by retained node name: `body` gets a tilt state
    /// (plus the motorcycle body gate under a single-trail root), `fork` gets a yaw state, and
    /// every wheel node name maps through [`wheel_from_name`]. Idempotent: existing markers and
    /// their stored animation state are left untouched.
    pub fn attach_markers(&mut self, node_names: &[&str], tuning: &Tuning) {
        if self.single_trail && self.motorcycle_lean.is_none() {
            self.motorcycle_lean = Some(MotorcycleLean::default());
        }
        for name in node_names {
            if *name == "body" {
                match self.body.as_mut() {
                    Some(body) => {
                        if self.single_trail {
                            body.motorcycle = true;
                        }
                    }
                    None => {
                        self.body = Some(BodyVisual {
                            node: (*name).to_owned(),
                            tilt: BodyTilt::default(),
                            motorcycle: self.single_trail,
                            transform: Transform::IDENTITY,
                        });
                    }
                }
            } else if *name == "fork" {
                if self.fork.is_none() {
                    self.fork = Some(ForkVisual {
                        node: (*name).to_owned(),
                        fork: Fork::default(),
                        transform: Transform::IDENTITY,
                    });
                }
            } else if !self.wheels.iter().any(|wheel| wheel.node == *name)
                && let Some(wheel) = wheel_from_name(name, tuning)
            {
                self.wheels.push(WheelVisual {
                    node: (*name).to_owned(),
                    wheel,
                    spin: WheelSpin::default(),
                    transform: Transform::IDENTITY,
                });
            }
        }
    }

    /// Lean angle stored on the motorcycle root, or `0.0` for the truck.
    pub fn motorcycle_lean_angle(&self) -> f32 {
        self.motorcycle_lean.map(|lean| lean.angle).unwrap_or(0.0)
    }

    /// Lean angle of the resolved `body` node, or `0.0` when no body node is attached.
    pub fn body_lean(&self) -> f32 {
        self.body.as_ref().map(|body| body.tilt.lean).unwrap_or(0.0)
    }

    /// Model root rotation: the base model basis with the motorcycle lean applied as a local
    /// roll (`base * Rz(lean)`); the truck keeps the base basis.
    pub fn model_rotation(&self, base: Quat) -> Quat {
        if self.single_trail {
            base * Quat::from_rotation_z(self.motorcycle_lean_angle())
        } else {
            base
        }
    }

    /// Root transform handed to the renderer: copies the model pose translation and rotation
    /// (with the motorcycle lean applied) and preserves the 0.5 vehicle root scale.
    pub fn root_transform(&self, render: Transform) -> Transform {
        Transform {
            translation: render.translation,
            rotation: self.model_rotation(render.rotation),
            scale: Vec3::splat(VEHICLE_ROOT_SCALE),
        }
    }

    /// Rear wheel contact positions in world space for smoke emission and drift marks, ordered
    /// deterministically by node name. Wheel mounts are already in scaled model space, so the
    /// model pose rotation is applied directly.
    pub fn rear_wheel_positions(&self, render: &Transform) -> Vec<(String, Vec3)> {
        let rotation = self.model_rotation(render.rotation);
        let mut positions: Vec<(String, Vec3)> = self
            .wheels
            .iter()
            .filter(|wheel| !wheel.wheel.front)
            .map(|wheel| {
                (
                    wheel.node.clone(),
                    render.translation + rotation * wheel.wheel.mount,
                )
            })
            .collect();
        positions.sort_by(|a, b| a.0.cmp(&b.0));
        positions
    }

    /// Local node overrides applied by the renderer on top of the retained GLB node transforms:
    /// the body overrides translation (rest offset) and rotation (tilt), wheels and fork override
    /// rotation only so their glTF translations stay intact.
    pub fn node_overrides(&self) -> Vec<(String, NodeOverride)> {
        let mut overrides = Vec::new();
        if let Some(body) = &self.body {
            overrides.push((
                body.node.clone(),
                NodeOverride {
                    translation: Some(body.transform.translation),
                    rotation: Some(body.transform.rotation),
                },
            ));
        }
        if let Some(fork) = &self.fork {
            overrides.push((
                fork.node.clone(),
                NodeOverride {
                    translation: None,
                    rotation: Some(fork.transform.rotation),
                },
            ));
        }
        for wheel in &self.wheels {
            overrides.push((
                wheel.node.clone(),
                NodeOverride {
                    translation: None,
                    rotation: Some(wheel.transform.rotation),
                },
            ));
        }
        overrides
    }
}

/// Resolves the GLB node markers of a model into a [`VehicleVisual`].
pub fn attach_model_nodes(visual: &mut VehicleVisual, model: &ModelAsset, tuning: &Tuning) {
    let names: Vec<&str> = model
        .gltf
        .nodes
        .iter()
        .filter_map(|node| node.name.as_deref())
        .collect();
    visual.attach_markers(&names, tuning);
}

/// Runs one presentation update in the legacy system order for the vehicle: motorcycle lean,
/// body tilt and rest offset (mutating `state.body_offset`), fork yaw and wheel spin/yaw.
pub fn update_visual(
    visual: &mut VehicleVisual,
    state: &mut VehicleState,
    input: &VehicleInput,
    delta: f32,
    tuning: &Tuning,
) {
    if visual.single_trail {
        let target = motorcycle_lean_target(input.steer, state.speed, tuning);
        if let Some(lean) = visual.motorcycle_lean.as_mut() {
            lean.angle = motorcycle_lean_step(lean.angle, target, delta, tuning);
        }
    }

    state.body_offset = body_rest_step(state.body_offset, delta, tuning);
    let body_offset = state.body_offset;
    let lean_target = body_lean_target(input.steer, state.speed, tuning);
    let pitch_target = body_pitch_target(state.speed, state.acceleration, tuning);
    if let Some(body) = visual.body.as_mut() {
        let lean = body_lean_step(body.tilt.lean, lean_target, delta, tuning);
        let pitch = body_pitch_step(body.tilt.pitch, pitch_target, delta, tuning);
        body.tilt = BodyTilt { lean, pitch };
        body.transform.rotation = if body.motorcycle {
            Quat::from_rotation_x(pitch)
        } else {
            Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean)
        };
        body.transform.translation = body_offset;
    }

    if let Some(fork) = visual.fork.as_mut() {
        let target = fork_yaw_target(input.steer, tuning);
        fork.fork.yaw = fork_yaw_step(fork.fork.yaw, target, delta, tuning);
        fork.transform.rotation = Quat::from_rotation_y(fork.fork.yaw);
    }

    let yaw_target = wheel_yaw_target(input.steer, tuning);
    for wheel in &mut visual.wheels {
        let angle = wheel_spin_step(wheel.spin.angle, state.acceleration, tuning);
        let yaw = if wheel.wheel.front {
            wheel_yaw_step(wheel.spin.yaw, yaw_target, delta, tuning)
        } else {
            wheel.spin.yaw
        };
        wheel.spin.angle = angle;
        wheel.spin.yaw = yaw;
        wheel.transform.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(angle);
    }
}

/// Presentation update against the owned [`crate::game::Game`] state.
pub fn update(game: &mut crate::game::Game, delta: f32) {
    update_visual(
        &mut game.visual,
        &mut game.vehicle_state,
        &game.input,
        delta,
        &game.tuning,
    );
}
