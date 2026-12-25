//! Every gameplay constant in one place: `Tuning` holds numbers only, never logic.

use bevy::prelude::*;

/// Godot `vehicle.gd` parity values (`docs/bevy-port-plan.md` §4.1) unless noted.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// World gravity magnitude (m/s²): Godot`project.godot` 9.81.
    pub gravity: f32,

    /// Plan-speed target ceiling; Godot feeds `input.z` directly (range -1..=1).
    pub max_plan_speed: f32,
    /// Lowest steering grip at standstill: `clamp(|speed|, 0.2, 1.0)`.
    pub steering_grip_min: f32,
    /// Highest steering grip: `clamp(|speed|, 0.2, 1.0)`.
    pub steering_grip_max: f32,
    /// Steering target gain: `-input.x * grip * steering_gain * direction`.
    pub steering_gain: f32,
    /// Steering smoothing rate: `lerp(angular_speed, target, delta * steering_smoothing)`.
    pub steering_smoothing: f32,
    /// Forward speed lerp rate: `lerp(speed, target, delta * acceleration_rate)`.
    pub acceleration_rate: f32,
    /// Brake-to-zero lerp rate while moving forward and braking.
    pub brake_rate: f32,
    /// Reverse lerp rate toward half the reverse input.
    pub reverse_rate: f32,
    /// Reverse target divisor: `target_speed / reverse_divisor`.
    pub reverse_divisor: f32,
    /// Drive torque gain: `angular_velocity += axis * speed * drive_torque * delta`.
    pub drive_torque: f32,
    /// Acceleration readout smoothing rate: `lerp(acc, speed + |ω·speed|/100, delta * 1)`.
    pub acceleration_smoothing: f32,
    /// Speed factor the acceleration readout divides by: `abs(ω.length() * speed) / readout_divisor`.
    pub readout_divisor: f32,

    /// Arcade parity body: sphere radius (Godot `vehicle.tscn` 0.5).
    pub sphere_radius: f32,
    /// Body mass (Godot `RigidBody3D` 1000).
    pub body_mass: f32,
    /// Body friction (Godot PhysicsMaterial 5).
    pub body_friction: f32,
    /// Restitution (JS reference `Physics.js` 0.1; Godot leaves it unset).
    pub body_restitution: f32,
    /// Gravity scale (Godot `gravity_scale` 1.5).
    pub body_gravity_scale: f32,
    /// Linear damping (Godot 0.1).
    pub body_linear_damping: f32,
    /// Angular damping (Godot 4.0).
    pub body_angular_damping: f32,
    /// Continuous collision detection (Godot `continuous_cd` on).
    pub body_ccd: bool,

    /// Static ground collision surface friction (Godot StaticBody default 1.0).
    pub ground_friction: f32,
    /// Static ground collision surface restitution (Godot leaves bounce unset).
    pub ground_restitution: f32,

    /// Realistic suspension chassis collider half extents (§4.2, used from M5), measured in M1
    /// from `vehicle-truck-yellow.glb` node `body` bounds × the 0.5 vehicle root scale
    /// (raw bounds ±0.75/0.575/1.4 → 0.375/0.2875/0.70). The arcade controller keeps the sphere.
    pub chassis_half_extents: Vec3,
    /// Chassis collider centre height above the vehicle root (M5), measured from the same body
    /// bounds: raw centre y 0.975 × 0.5 = 0.4875.
    pub chassis_center_y: f32,
    /// Wheel radius (M5), measured in M1 from the truck GLB wheel bounds × 0.5 root scale
    /// (raw diameter 0.6 → 0.15 m; the §4.2 0.35 m value was a working guess).
    pub wheel_radius: f32,
    /// Left front wheel mount in model space (M5): measured `wheel-front-left` centre × 0.5.
    pub wheel_mount_front: Vec3,
    /// Left back wheel mount in model space (M5): measured `wheel-back-left` centre × 0.5.
    pub wheel_mount_back: Vec3,
    /// Chassis angular damping (M5, §4.2): 2.0, tuned down from Godot 4.0 for chassis stability.
    pub chassis_angular_damping: f32,
    /// Chassis collider friction (M5, §4.2): traction comes from the suspension model, so the
    /// chassis collider itself adds no grip.
    pub chassis_friction: f32,
    /// Suspension travel from full droop to the bump stop (§4.2: 0.15 m).
    pub suspension_travel: f32,
    /// Spring stiffness per wheel (§4.2: 40 000 N/m; four wheels carry the 14 715 N weight at
    /// ~0.092 m compression).
    pub suspension_stiffness: f32,
    /// Damper rate per wheel (§4.2: 2 500 N·s/m; tuned against bounce and oscillation).
    pub suspension_damper: f32,
    /// Max engine force per drive wheel (§4.2: 2 000 N on the two rear wheels).
    pub engine_force: f32,
    /// Brake force per wheel (§4.2: 3 000 N).
    pub brake_force: f32,
    /// Max steering angle on the front wheels in radians (§4.2: 0.45).
    pub max_steer_angle: f32,
    /// Lateral grip friction coefficient (§4.2: 1.0 × the wheel normal load).
    pub lateral_grip: f32,
    /// Linear speed mapped to plan speed 1.0 (§4.2: Vmax ≈ 25 m/s).
    pub plan_speed_reference: f32,
    /// Forward speed at or below which negative throttle reverses instead of braking (§4.2
    /// "reverse at low speed").
    pub reverse_speed_threshold: f32,

    /// Ground ray origin relative to the body centre; Godot `(0, 0.5, 0)`.
    pub ground_ray_origin: Vec3,
    /// Ground ray length; Godot probes `(0, 0.5, 0)` → `(0, -0.7, 0)` = 1.2 m.
    pub ground_ray_length: f32,

    /// Normal-alignment gate: Godot `if normal.dot(vehicle_model.global_basis.y) > 0.5`.
    pub alignment_gate: f32,
    /// Normal-alignment slerp weight: Godot `interpolate_with(xform, 0.2)`.
    pub alignment_weight: f32,

    /// Body child offset written on the landing edge: Godot
    /// `if !colliding: vehicle_body.position = Vector3(0, 0.1, 0) # Bounce`.
    pub landing_body_offset: Vec3,

    /// Model offset below the body centre: Godot `vehicle_model.position = sphere.position -
    /// Vector3(0, 0.65, 0)` (the JS reference uses 0.5; the Godot value is parity).
    pub model_offset_y: f32,
    /// Suspension-style model offset below the body centre (M6 per-style visual tuning): the M5
    /// measured equilibrium body-centre height above the ground plane (0.395385), so the GLB root
    /// sits on the ground at rest.
    pub suspension_model_offset_y: f32,

    /// Body lean gain: Godot `-input.x / 5 * linear_speed` -> `1/5`.
    pub body_lean_gain: f32,
    /// Body lean smoothing rate: Godot `delta * 5`.
    pub body_lean_rate: f32,
    /// Body pitch divisor: Godot `-(linear_speed - acceleration) / 6` -> `6`.
    pub body_pitch_divisor: f32,
    /// Body pitch smoothing rate: Godot `delta * 10`.
    pub body_pitch_rate: f32,
    /// Body child rest offset: Godot `vehicle_body.position.lerp(Vector3(0, 0.2, 0), ...)`.
    pub body_rest_offset: Vec3,
    /// Body child rest-offset follow rate: Godot `delta * 5`.
    pub body_rest_rate: f32,
    /// Front wheel yaw divisor: Godot `-input.x / 1.5`.
    pub wheel_yaw_divisor: f32,
    /// Front wheel yaw smoothing rate: Godot `delta * 10`.
    pub wheel_yaw_rate: f32,
    /// Wheel spin readout gain: Godot `wheel.rotation.x += acceleration` (readout, no delta).
    pub wheel_spin_scale: f32,
    /// Motorcycle lean gain: Godot `vehicle-motorcycle.gd` `input.x * linear_speed`.
    pub motorcycle_lean_gain: f32,
    /// Motorcycle lean smoothing rate: Godot `vehicle-motorcycle.gd` `delta * 3`.
    pub motorcycle_lean_rate: f32,
    /// Motorcycle fork yaw divisor: Godot `vehicle-motorcycle.gd` `-input.x / 1.5`.
    pub motorcycle_fork_yaw_divisor: f32,
    /// Motorcycle fork yaw smoothing rate: Godot `vehicle-motorcycle.gd` `delta * 5`.
    pub motorcycle_fork_yaw_rate: f32,

    /// Drift threshold: Godot `should_emit = drift_intensity > 0.25` (§4.1, affects smoke and
    /// audio in M7).
    pub drift_threshold: f32,
    /// Drift lean weight: Godot `abs(calculated_lean) * 2.0`.
    pub drift_lean_weight: f32,
    /// Smoke sprite pool size: JS `Particles.js` `POOL_SIZE = 1280`.
    pub smoke_pool_size: usize,
    /// Smoke sprites emitted per rear wheel while drifting: JS `PARTICLES_PER_EMIT = 3`.
    pub smoke_particles_per_emit: usize,
    /// Smoke emission jitter: JS `EMIT_JITTER = 0.15`.
    pub smoke_emit_jitter: f32,
    /// Smoke base size: JS `BASE_SIZE = 1`.
    pub smoke_base_size: f32,
    /// Smoke particle lifetime in seconds: JS `MAX_LIFE = 2.5`.
    pub smoke_max_life: f32,
    /// Smoke peak opacity: JS `(1 - t) * 0.25` -> `0.25`.
    pub smoke_opacity_max: f32,
    /// Smoke size curve start: JS `size = initialSize * (0.5 + t * 2.5)` -> `0.5`.
    pub smoke_size_start: f32,
    /// Smoke size curve growth: JS `size = initialSize * (0.5 + t * 2.5)` -> `2.5`.
    pub smoke_size_growth: f32,
    /// Smoke velocity y floor: JS `0.5 + Math.random() * 0.5` -> `0.5`.
    pub smoke_velocity_y_min: f32,
    /// Smoke velocity y range: JS `0.5 + Math.random() * 0.5` -> spread `0.5`.
    pub smoke_velocity_y_range: f32,
    /// Smoke velocity x/z spread: JS `(Math.random() - 0.5) * 0.2` -> `0.2`.
    pub smoke_velocity_xz_spread: f32,
    /// Smoke spawn height above the road: JS `vehicle.container.position.y + 0.05`.
    pub smoke_road_y_offset: f32,
    /// Smoke velocity damping rate per second: JS `damping = 1 - dt` -> `1`.
    pub smoke_damping_rate: f32,
    /// Smoke material color: JS `0x5E5F6B` as linear RGB components (94, 95, 107)/255.
    pub smoke_color: Vec3,
    /// Deterministic seed for the visual jitter sequence (L1: no unseeded RNG).
    pub smoke_seed: u32,
    /// Drift-mark ring buffer size in segments: JS `MAX_SEGMENTS = 4096`.
    pub drift_mark_max_segments: usize,
    /// Drift-mark ribbon half-width: JS `WIDTH = 0.08`.
    pub drift_mark_width: f32,
    /// Drift-mark height above the ground plane: JS `Y_OFFSET = 0.05`.
    pub drift_mark_y_offset: f32,
    /// Drift-mark minimum segment length: JS `MIN_SEGMENT_LENGTH = 0.02`.
    pub drift_mark_min_segment_length: f32,
    /// Drift-mark intensity gate: JS `INTENSITY_MIN = 0.5`.
    pub drift_mark_threshold: f32,
    /// Drift-mark intensity ceiling: JS `INTENSITY_MAX = 2.0`.
    pub drift_mark_intensity_max: f32,
    /// Drift-mark speed gate: JS `|linearSpeed| > 0.15`.
    pub drift_mark_emit_speed_min: f32,
    /// Drift-mark ribbon opacity: JS material `opacity: 0.5`.
    pub drift_mark_opacity: f32,
    /// Drift-mark material color: JS `0x111111` as RGB components (17, 17, 17)/255.
    pub drift_mark_color: Vec3,

    /// Engine volume floor: Godot `vehicle.gd:154` remap -15 dB.
    pub engine_volume_db_min: f32,
    /// Engine volume ceiling: Godot `vehicle.gd:154` remap -5 dB.
    pub engine_volume_db_max: f32,
    /// Engine volume input ceiling: Godot `speed_factor + throttle_factor * 0.5` up to 1.5.
    pub engine_volume_input_max: f32,
    /// Engine volume smoothing rate: Godot `delta * 5`.
    pub engine_volume_rate: f32,
    /// Engine pitch at standstill: Godot `vehicle.gd:157` remap 0.5.
    pub engine_pitch_min: f32,
    /// Engine pitch at full plan speed: Godot `vehicle.gd:157` remap 3.0.
    pub engine_pitch_max: f32,
    /// Engine pitch smoothing rate: Godot `delta * 2`.
    pub engine_pitch_rate: f32,
    /// Engine pitch bonus under throttle: Godot `+0.2`.
    pub engine_throttle_pitch_bonus: f32,
    /// Throttle gate for the pitch bonus: Godot `if throttle_factor > 0.1`.
    pub engine_throttle_pitch_threshold: f32,
    /// Skid volume floor when screeching: Godot `vehicle.gd:173` remap -10 dB.
    pub skid_volume_db_min: f32,
    /// Skid volume ceiling when screeching: Godot `vehicle.gd:173` remap 0 dB.
    pub skid_volume_db_max: f32,
    /// Skid volume when silent: Godot `target_volume = -80.0`.
    pub skid_volume_db_off: f32,
    /// Skid volume smoothing rate: Godot `10.0 * delta`.
    pub skid_volume_rate: f32,
    /// Skid intensity ceiling: Godot `clamp(drift_intensity, 0.25, 2.0)`.
    pub skid_intensity_max: f32,
    /// Skid pitch floor: Godot `clamp(abs(linear_speed), 1.0, 3.0)`.
    pub skid_pitch_min: f32,
    /// Skid pitch ceiling: Godot `clamp(abs(linear_speed), 1.0, 3.0)`.
    pub skid_pitch_max: f32,
    /// Skid pitch per-frame lerp factor: Godot `lerp(.., 0.1)` (no delta).
    pub skid_pitch_rate: f32,
    /// Impact velocity ceiling: Godot `remap(impact_velocity, 0.0, 6.0, ..)`.
    pub impact_max_velocity: f32,
    /// Impact volume floor: Godot `remap(.., -20.0, 0.0)`.
    pub impact_volume_db_min: f32,
    /// Impact volume ceiling: Godot `remap(.., -20.0, 0.0)`.
    pub impact_volume_db_max: f32,
    /// Number of gears in the JS 3-gear engine model: `NUM_GEARS = 3`.
    pub engine_gear_count: usize,
    /// Upshift threshold on the 0..1 rpm scale: JS `UPSHIFT_RPM = 0.92`.
    pub engine_upshift_rpm: f32,
    /// Downshift threshold on the 0..1 rpm scale: JS `DOWNSHIFT_RPM = 0.35`.
    pub engine_downshift_rpm: f32,
    /// Seconds a shift blocks the next shift: JS `SHIFT_COOLDOWN = 0.35`.
    pub engine_shift_cooldown: f32,
    /// Throttle cut window at the start of a shift: JS `SHIFT_CUT = 0.12`.
    pub engine_shift_cut: f32,
    /// Rising rpm approach rate: JS `riseRate = 4`.
    pub engine_rpm_rise_rate: f32,
    /// Falling rpm approach rate: JS `fallRate = 4`.
    pub engine_rpm_fall_rate: f32,
    /// Load floor of the rising rate: JS `riseRate * (0.3 + load)`.
    pub engine_rpm_rise_load_base: f32,
    /// In-gear rpm weight: JS `inGear * 0.85`.
    pub engine_in_gear_gain: f32,
    /// Load rpm weight: JS `load * 0.2`.
    pub engine_load_rpm_gain: f32,
    /// Upper clamp of the target rpm: JS `clamp(targetRpm, 0, 1.05)`.
    pub engine_rpm_clamp_max: f32,
    /// Rpm reset after an upshift: JS `this.rpm = 0.45`.
    pub engine_upshift_rpm_reset: f32,
    /// Rpm reset after a downshift: JS `this.rpm = 0.78`.
    pub engine_downshift_rpm_reset: f32,
    /// Minimum load for an upshift: JS `load > 0.1`.
    pub engine_upshift_load_gate: f32,
    /// Synth idle rpm: JS `EngineWorklet.js` `RPM_IDLE = 1000`.
    pub synth_rpm_idle: f32,
    /// Synth redline rpm: JS `EngineWorklet.js` `RPM_MAX = 6700`.
    pub synth_rpm_max: f32,
    /// Synth engine gain floor: JS `remap(.., 0, 1.5, 0.06, 0.3)`.
    pub synth_gain_min: f32,
    /// Synth engine gain ceiling: JS `remap(.., 0, 1.5, 0.06, 0.3)`.
    pub synth_gain_max: f32,
    /// Synth gain input ceiling: JS `remap(.., 0, 1.5, ..)`.
    pub synth_gain_input_max: f32,
    /// Synth gain exponential time constant in seconds: JS `setTargetAtTime(.., 0.08)`.
    pub synth_gain_time_constant: f32,
    /// Procedural impact length in seconds: JS `ImpactSound.js` `DURATION = 0.6`.
    pub impact_duration: f32,
    /// Impact velocity separating the soft and hard hardness sets: JS `2.5`.
    pub impact_hard_velocity: f32,
    /// Hardness of the soft impact set: JS `0.4`.
    pub impact_hardness_soft: f32,
    /// Hardness of the hard impact set: JS `1.0`.
    pub impact_hardness_hard: f32,
    /// Seeded variations per hardness set: JS three buffers per set.
    pub impact_variations: usize,
    /// Peak normalization of a rendered impact buffer: JS `0.9 / peak`.
    pub impact_normalize_peak: f32,
    /// Audible distance ceiling from the listener (camera far plane, plan §4.1
    /// `camera_far = 60`): beyond it the vehicle is off-screen and silent.
    pub audio_max_distance: f32,

    /// Fall-below-track respawn threshold: JS `if (this.spherePos.y < - 10)`.
    pub respawn_below_y: f32,

    /// Camera vertical field of view in degrees: Godot `main.tscn` `Camera.fov = 40.0`.
    pub camera_fov_deg: f32,
    /// Camera near plane: Godot `Camera3D` default 0.05 (`main.tscn` sets only fov and far).
    pub camera_near: f32,
    /// Camera far plane: Godot `main.tscn` `Camera.far = 60.0`.
    pub camera_far: f32,
    /// Camera azimuth in degrees: Godot `main.tscn` `View` basis is `Ry(45°) * Rx(-35°)`
    /// (the JS reference offset (9.27, 9.18, 9.27) is the same direction at 45°/35°).
    pub camera_yaw_deg: f32,
    /// Camera elevation in degrees above the view origin: 35 (see `camera_yaw_deg`).
    pub camera_elevation_deg: f32,
    /// Initial `View` node world position: Godot `main.tscn` `View` origin (3.5, 0, 5).
    pub camera_view_start: Vec3,
    /// Initial camera distance along the view basis' `+Z`: Godot `main.tscn` `Camera` local z 16.
    pub camera_distance_start: f32,
    /// View position follow rate: Godot `view.gd` `self.position.lerp(.., delta * 4)`.
    pub camera_follow_rate: f32,
    /// Camera distance zoom rate: Godot `view.gd` `lerp(.., delta * 0.5)`.
    pub camera_zoom_rate: f32,
    /// Camera distance at standstill: Godot `view.gd` `remap(speed_factor, 0, 1, 10, 20)` near 10.
    pub camera_distance_near: f32,
    /// Camera distance at full plan speed: Godot `view.gd` `remap(speed_factor, 0, 1, 10, 20)` far 20.
    pub camera_distance_far: f32,

    /// Fixed physics step rate in hertz (plan §3.2: 60 Hz default).
    pub fixed_hz: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            max_plan_speed: 1.0,
            steering_grip_min: 0.2,
            steering_grip_max: 1.0,
            steering_gain: 4.0,
            steering_smoothing: 4.0,
            acceleration_rate: 6.0,
            brake_rate: 8.0,
            reverse_rate: 2.0,
            reverse_divisor: 2.0,
            drive_torque: 100.0,
            acceleration_smoothing: 1.0,
            readout_divisor: 100.0,
            sphere_radius: 0.5,
            body_mass: 1000.0,
            body_friction: 5.0,
            body_restitution: 0.1,
            body_gravity_scale: 1.5,
            body_linear_damping: 0.1,
            body_angular_damping: 4.0,
            body_ccd: true,
            ground_friction: 1.0,
            ground_restitution: 0.0,
            chassis_half_extents: Vec3::new(0.375, 0.2875, 0.70),
            chassis_center_y: 0.4875,
            wheel_radius: 0.15,
            wheel_mount_front: Vec3::new(0.275, 0.15, 0.4285),
            wheel_mount_back: Vec3::new(0.275, 0.15, -0.3285),
            chassis_angular_damping: 2.0,
            chassis_friction: 0.0,
            suspension_travel: 0.15,
            suspension_stiffness: 40_000.0,
            suspension_damper: 2_500.0,
            engine_force: 2_000.0,
            brake_force: 3_000.0,
            max_steer_angle: 0.45,
            lateral_grip: 1.0,
            plan_speed_reference: 25.0,
            reverse_speed_threshold: 0.5,
            ground_ray_origin: Vec3::new(0.0, 0.5, 0.0),
            ground_ray_length: 1.2,
            alignment_gate: 0.5,
            alignment_weight: 0.2,
            landing_body_offset: Vec3::new(0.0, 0.1, 0.0),
            model_offset_y: 0.65,
            suspension_model_offset_y: 0.3954,
            body_lean_gain: 0.2,
            body_lean_rate: 5.0,
            body_pitch_divisor: 6.0,
            body_pitch_rate: 10.0,
            body_rest_offset: Vec3::new(0.0, 0.2, 0.0),
            body_rest_rate: 5.0,
            wheel_yaw_divisor: 1.5,
            wheel_yaw_rate: 10.0,
            wheel_spin_scale: 1.0,
            motorcycle_lean_gain: 1.0,
            motorcycle_lean_rate: 3.0,
            motorcycle_fork_yaw_divisor: 1.5,
            motorcycle_fork_yaw_rate: 5.0,
            drift_threshold: 0.25,
            drift_lean_weight: 2.0,
            smoke_pool_size: 1280,
            smoke_particles_per_emit: 3,
            smoke_emit_jitter: 0.15,
            smoke_base_size: 1.0,
            smoke_max_life: 2.5,
            smoke_opacity_max: 0.25,
            smoke_size_start: 0.5,
            smoke_size_growth: 2.5,
            smoke_velocity_y_min: 0.5,
            smoke_velocity_y_range: 0.5,
            smoke_velocity_xz_spread: 0.2,
            smoke_road_y_offset: 0.05,
            smoke_damping_rate: 1.0,
            smoke_color: Vec3::new(94.0 / 255.0, 95.0 / 255.0, 107.0 / 255.0),
            smoke_seed: 1,
            drift_mark_max_segments: 4096,
            drift_mark_width: 0.08,
            drift_mark_y_offset: 0.05,
            drift_mark_min_segment_length: 0.02,
            drift_mark_threshold: 0.5,
            drift_mark_intensity_max: 2.0,
            drift_mark_emit_speed_min: 0.15,
            drift_mark_opacity: 0.5,
            drift_mark_color: Vec3::new(17.0 / 255.0, 17.0 / 255.0, 17.0 / 255.0),
            engine_volume_db_min: -15.0,
            engine_volume_db_max: -5.0,
            engine_volume_input_max: 1.5,
            engine_volume_rate: 5.0,
            engine_pitch_min: 0.5,
            engine_pitch_max: 3.0,
            engine_pitch_rate: 2.0,
            engine_throttle_pitch_bonus: 0.2,
            engine_throttle_pitch_threshold: 0.1,
            skid_volume_db_min: -10.0,
            skid_volume_db_max: 0.0,
            skid_volume_db_off: -80.0,
            skid_volume_rate: 10.0,
            skid_intensity_max: 2.0,
            skid_pitch_min: 1.0,
            skid_pitch_max: 3.0,
            skid_pitch_rate: 0.1,
            impact_max_velocity: 6.0,
            impact_volume_db_min: -20.0,
            impact_volume_db_max: 0.0,
            engine_gear_count: 3,
            engine_upshift_rpm: 0.92,
            engine_downshift_rpm: 0.35,
            engine_shift_cooldown: 0.35,
            engine_shift_cut: 0.12,
            engine_rpm_rise_rate: 4.0,
            engine_rpm_fall_rate: 4.0,
            engine_rpm_rise_load_base: 0.3,
            engine_in_gear_gain: 0.85,
            engine_load_rpm_gain: 0.2,
            engine_rpm_clamp_max: 1.05,
            engine_upshift_rpm_reset: 0.45,
            engine_downshift_rpm_reset: 0.78,
            engine_upshift_load_gate: 0.1,
            synth_rpm_idle: 1000.0,
            synth_rpm_max: 6700.0,
            synth_gain_min: 0.06,
            synth_gain_max: 0.3,
            synth_gain_input_max: 1.5,
            synth_gain_time_constant: 0.08,
            impact_duration: 0.6,
            impact_hard_velocity: 2.5,
            impact_hardness_soft: 0.4,
            impact_hardness_hard: 1.0,
            impact_variations: 3,
            impact_normalize_peak: 0.9,
            audio_max_distance: 60.0,
            respawn_below_y: -10.0,
            camera_fov_deg: 40.0,
            camera_near: 0.05,
            camera_far: 60.0,
            camera_yaw_deg: 45.0,
            camera_elevation_deg: 35.0,
            camera_view_start: Vec3::new(3.5, 0.0, 5.0),
            camera_distance_start: 16.0,
            camera_follow_rate: 4.0,
            camera_zoom_rate: 0.5,
            camera_distance_near: 10.0,
            camera_distance_far: 20.0,
            fixed_hz: 60.0,
        }
    }
}
