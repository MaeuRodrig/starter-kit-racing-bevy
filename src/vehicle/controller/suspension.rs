//! Realistic suspension controller: our own raycast suspension model (plan §4.2, §5 M5).
//!
//! The pure functions below hold every formula so they are testable without an engine
//! (`tests/math.rs`). The fixed-step system that drives the chassis lives further down and calls
//! the game-owned `physics::*` services only (plan §3.0 DIP).

use bevy::prelude::*;

use crate::config::Tuning;
use crate::physics;
use crate::vehicle::{GroundRay, VehicleBody, VehicleInput, VehicleState, model_basis};

use super::align_up_step;

/// One wheel's suspension ray geometry, relative to the chassis centre.
///
/// Geometry comes from the M1 truck measurements in [`Tuning`]: the measured wheel mount is the
/// wheel centre at full droop (zero compression), the chassis centre sits `chassis_center_y`
/// above the vehicle root.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelRay {
    /// Wheel centre relative to the chassis centre at full droop: `mount - (0, chassis_center_y, 0)`.
    pub anchor: Vec3,
    /// Ray origin relative to the chassis centre: `anchor + (0, wheel_radius, 0)`.
    pub origin: Vec3,
    /// Ray length: `suspension_travel + wheel_radius`.
    pub length: f32,
    /// Front wheels steer (`wheel_mount_front`).
    pub front: bool,
    /// Left side keeps the measured positive-x mount.
    pub left: bool,
}

/// The four suspension wheel rays: front-left, front-right, back-left, back-right.
///
/// Left/right differ only by the mirrored `x` component of the measured left-side mounts.
pub fn wheel_rays(tuning: &Tuning) -> [WheelRay; 4] {
    let mount_offset = Vec3::new(0.0, tuning.chassis_center_y, 0.0);
    let ray_origin_lift = Vec3::new(0.0, tuning.wheel_radius, 0.0);
    let length = ray_length(tuning);

    let side = |mount: Vec3, front: bool| {
        [true, false].map(move |left| {
            let point = if left {
                mount
            } else {
                Vec3::new(-mount.x, mount.y, mount.z)
            };
            let anchor = point - mount_offset;
            WheelRay {
                anchor,
                origin: anchor + ray_origin_lift,
                length,
                front,
                left,
            }
        })
    };

    let front = side(tuning.wheel_mount_front, true);
    let back = side(tuning.wheel_mount_back, false);
    [front[0], front[1], back[0], back[1]]
}

/// Suspension ray length: `suspension_travel + wheel_radius`.
///
/// Casting from `anchor + wheel_radius` downward for this length reaches `anchor - travel`: the
/// ground is hit from the measured rest pose down to the bump stop.
pub fn ray_length(tuning: &Tuning) -> f32 {
    tuning.suspension_travel + tuning.wheel_radius
}

/// Suspension compression for a ray hit distance: `clamp(ray_length - distance, 0, travel)`.
///
/// Zero compression puts the wheel centre at the measured rest pose (`chassis_center_y` above the
/// ground); full compression is the bump stop at `suspension_travel`.
pub fn compression(distance: f32, tuning: &Tuning) -> f32 {
    (ray_length(tuning) - distance).clamp(0.0, tuning.suspension_travel)
}

/// Normal suspension force for one wheel: `max(0, stiffness * compression + damper * velocity)`.
///
/// `compression_velocity` is the rate of change of the compression (positive while compressing),
/// i.e. the body velocity at the wheel anchor along the downward ray direction. A rebounding
/// damper never pulls the chassis down: the force is clamped at zero.
pub fn spring_damper_force(compression: f32, compression_velocity: f32, tuning: &Tuning) -> f32 {
    (tuning.suspension_stiffness * compression + tuning.suspension_damper * compression_velocity)
        .max(0.0)
}

/// Steer angle of the front wheels: `-steer_input * clamp(|speed|, 0.2, 1) * max_steer_angle`.
///
/// Mirrors the arcade steering grip factor `clamp(|speed|, 0.2, 1)`; a positive (right) input
/// turns the front wheels clockwise about the chassis up axis, like Godot's `-input.x`.
pub fn steer_angle(steer_input: f32, plan_speed: f32, tuning: &Tuning) -> f32 {
    -steer_input
        * plan_speed
            .abs()
            .clamp(tuning.steering_grip_min, tuning.steering_grip_max)
        * tuning.max_steer_angle
}

/// Plan speed 0..1 for camera, visuals and audio: `clamp(|linear| / Vmax, 0, 1)`.
///
/// Keeps the `VehicleState.speed` contract identical to the arcade controller (§4.2).
pub fn plan_speed(linear_velocity: Vec3, tuning: &Tuning) -> f32 {
    (linear_velocity.length() / tuning.plan_speed_reference).clamp(0.0, 1.0)
}

/// Lateral grip force along the wheel's lateral axis.
///
/// The force is the impulse that kills the lateral slip of one wheel's mass in one step
/// (`-wheel_mass * lateral_speed / delta`), limited by the friction circle
/// `lateral_grip * normal_force`. Positive `lateral_speed` (sliding toward the lateral axis'
/// positive side) yields a negative force opposing the slip.
pub fn lateral_grip_force(
    lateral_speed: f32,
    normal_force: f32,
    wheel_mass: f32,
    delta: f32,
    tuning: &Tuning,
) -> f32 {
    let limit = tuning.lateral_grip * normal_force.max(0.0);
    (-wheel_mass * lateral_speed / delta).clamp(-limit, limit)
}

/// Signed engine force along the wheel forward axis for one wheel.
///
/// Only driven wheels (the rear pair) produce engine force: `throttle * engine_force`. Negative
/// throttle does not reverse while rolling forward past `reverse_speed_threshold` — that is the
/// brake's job — and reverses below it.
pub fn engine_force(throttle: f32, forward_speed: f32, driven: bool, tuning: &Tuning) -> f32 {
    if !driven {
        return 0.0;
    }
    if throttle < 0.0 && forward_speed > tuning.reverse_speed_threshold {
        return 0.0;
    }
    throttle * tuning.engine_force
}

/// Signed brake force along the wheel forward axis for one wheel.
///
/// Brakes only when the driver brakes (negative throttle) while the chassis still rolls forward
/// past `reverse_speed_threshold`. The force opposes the wheel's own forward motion and never
/// overshoots it within one step (`|v| * wheel_mass / delta`).
pub fn brake_force(
    throttle: f32,
    forward_speed: f32,
    wheel_forward_speed: f32,
    wheel_mass: f32,
    delta: f32,
    tuning: &Tuning,
) -> f32 {
    if throttle >= 0.0 || forward_speed <= tuning.reverse_speed_threshold {
        return 0.0;
    }
    let stop = (wheel_forward_speed.abs() * wheel_mass / delta).min(tuning.brake_force);
    -wheel_forward_speed.signum() * stop
}

/// Exclusive fixed-step system: one suspension step for the vehicle body.
pub fn drive(world: &mut World) {
    let tuning = *world.resource::<Tuning>();
    let delta = world.resource::<Time<Fixed>>().delta_secs();
    let input = *world.resource::<VehicleInput>();

    let Some(body) = world
        .query_filtered::<Entity, (
            With<VehicleBody>,
            With<VehicleState>,
            With<GroundRay>,
            With<Transform>,
        )>()
        .iter(world)
        .next()
    else {
        return;
    };
    let Some(state) = world.get::<VehicleState>(body).copied() else {
        return;
    };
    let Some(transform) = world.get::<Transform>(body).copied() else {
        return;
    };

    let position = transform.translation;
    let rotation = transform.rotation;
    let body_up = rotation * Vec3::Y;
    let chassis_forward = rotation * Vec3::Z;
    let heading = chassis_forward.x.atan2(chassis_forward.z);

    let velocity = physics::read_velocity(world, body);
    // The measured wheelbase centre sits 0.05 m ahead of the chassis centre, so the vertical
    // spring forces at the contacts would otherwise integrate into a pitch/roll torque. The
    // ground-alignment rule owns chassis tilt (plan §4.2 "keeps the parity alignment rule"),
    // so only the yaw part of the angular velocity is kept and used for point velocities.
    let yaw_angular = body_up * velocity.angular.dot(body_up);
    physics::write_angular_velocity(world, body, yaw_angular);

    let steer = steer_angle(input.steer, plan_speed(velocity.linear, &tuning), &tuning);
    let wheel_mass = tuning.body_mass / 4.0;
    let forward_speed = velocity.linear.dot(chassis_forward);
    let ray_dir = Dir3::new(-body_up).unwrap_or(Dir3::NEG_Y);

    let mut normals = Vec3::ZERO;
    let mut contacts = 0usize;
    for ray in wheel_rays(&tuning) {
        let origin_world = position + rotation * ray.origin;
        let Some(hit) = physics::probe_ray(world, origin_world, ray_dir, ray.length, body) else {
            continue;
        };

        let comp = compression(hit.distance, &tuning);
        let anchor_world = position + rotation * ray.anchor;
        let v_anchor = velocity.linear + yaw_angular.cross(anchor_world - position);
        let compression_velocity = v_anchor.dot(-body_up);
        let normal_force = spring_damper_force(comp, compression_velocity, &tuning);

        let forward = if ray.front {
            Quat::from_axis_angle(body_up, steer) * chassis_forward
        } else {
            chassis_forward
        };
        let lateral = body_up.cross(forward).normalize_or_zero();
        let v_contact = velocity.linear + yaw_angular.cross(hit.point - position);
        let v_long = v_contact.dot(forward);
        let v_lat = v_contact.dot(lateral);

        let f_lat = lateral_grip_force(v_lat, normal_force, wheel_mass, delta, &tuning);
        let f_eng = engine_force(input.throttle, forward_speed, !ray.front, &tuning);
        let f_brake = brake_force(
            input.throttle,
            forward_speed,
            v_long,
            wheel_mass,
            delta,
            &tuning,
        );
        let total = hit.normal * normal_force + lateral * f_lat + forward * (f_eng + f_brake);
        physics::apply_force_at_point(world, body, total, hit.point);

        normals += hit.normal;
        contacts += 1;
    }

    let up = if contacts > 0 {
        let avg = normals.normalize_or_zero();
        align_up_step(body_up, avg, &tuning)
    } else {
        body_up
    };
    physics::set_body_rotation(world, body, model_basis(heading, up));

    let speed = plan_speed(velocity.linear, &tuning);
    let acceleration = state.acceleration
        + ((speed - state.speed) / delta - state.acceleration)
            * (delta * tuning.acceleration_smoothing);
    let grounded = contacts > 0;

    if let Some(mut vehicle_state) = world.get_mut::<VehicleState>(body) {
        *vehicle_state = VehicleState {
            speed,
            acceleration,
            steer: yaw_angular.dot(body_up),
            grounded,
            heading,
            up,
            body_offset: state.body_offset,
        };
    }
}
