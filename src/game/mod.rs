//! Game model: explicit owned structs and ordered systems (plan §3.2).
//!
//! [`Game`] owns tuning, physics world, input, touch stick, controller style, vehicle body and
//! state, ground ray, respawn point, lap timer, camera rig, track visuals/colliders/NPC trucks,
//! the render interpolation poses, the vehicle presentation visual, the effects store and the
//! audio mixer handle.
//! [`fixed_tick`] is the ordered 60 Hz tick used by the main loop (plan §3.3): controller drive ->
//! `PhysicsWorld::step` -> `take_impacts` -> respawn update -> lap timer update -> render-pose
//! capture; input is sampled into `game.input` by the loop immediately before each fixed tick.
//! The loop forwards the returned impact events to `game.audio.on_impacts`.

pub mod lap_timer;

use self::lap_timer::{LapTimer, default_storage_dir};
use crate::audio::{AudioEngine, DEFAULT_SAMPLE_RATE};
use crate::camera::CameraRig;
use crate::config::Tuning;
use crate::effects::FxStore;
use crate::input::TouchStick;
use crate::math::{Transform, Vec3};
use crate::physics::{BodyHandle, ImpactEvent, PhysicsWorld};
use crate::track::cells::default_track;
use crate::track::{StaticVisual, Track, VEHICLE_SPAWN};
use crate::vehicle::controller::{self, ControllerStyle};
use crate::vehicle::respawn::{self, RespawnPoint};
use crate::vehicle::variant::VehicleVariant;
use crate::vehicle::visuals::VehicleVisual;
use crate::vehicle::{GroundRay, VehicleInput, VehicleState, model_transform_for};

/// The owned game state for the macroquad port.
pub struct Game {
    /// Gameplay tuning values.
    pub tuning: Tuning,
    /// Engine-facing physics contract service.
    pub physics: PhysicsWorld,
    /// Driving input for the current fixed step.
    pub input: VehicleInput,
    /// Touch joystick capture and drag state.
    pub touch_stick: TouchStick,
    /// Active controller style.
    pub controller_style: ControllerStyle,
    /// Handle of the dynamic vehicle body in `physics`.
    pub body: BodyHandle,
    /// Observable vehicle state shared by both controller styles.
    pub vehicle_state: VehicleState,
    /// Ground probe relative to the body centre.
    pub ground_ray: GroundRay,
    /// World position a fallen vehicle returns to.
    pub respawn_point: RespawnPoint,
    /// Lap and best-lap timing state.
    pub lap_timer: LapTimer,
    /// Follow camera rig (Godot `View` + `Camera` state).
    pub camera: CameraRig,
    /// Track layout, placed visuals, collider handles and ground handle.
    pub track: Track,
    /// Static NPC truck placements (3 from the JS table after setup).
    pub npc_trucks: Vec<StaticVisual>,
    /// Model pose from the previous completed fixed tick (interpolation start).
    pub render_previous: Transform,
    /// Model pose from the latest completed fixed tick (interpolation end).
    pub render_current: Transform,
    /// Vehicle presentation state (variant markers, body tilt, wheel/fork animation).
    pub visual: VehicleVisual,
    /// Presentation effects store (pooled smoke quads and drift-marks ribbon).
    pub effects: FxStore,
    /// Audio mixer handle (sample/synth/dsp voices, runtime audio state).
    pub audio: AudioEngine,
}

impl Game {
    /// Creates the game with default input/state, world gravity from `tuning`, a fresh
    /// [`PhysicsWorld`], the default controller style and its vehicle body spawned at the track
    /// spawn point.
    pub fn new(tuning: Tuning) -> Self {
        let lap_timer = LapTimer::new(default_track(), "", default_storage_dir());
        Self::with_lap_timer(tuning, lap_timer)
    }

    /// Creates the game with a caller-supplied [`LapTimer`] and the default controller style
    /// (useful for headless tests that keep persistence in an isolated temporary directory).
    pub fn with_lap_timer(tuning: Tuning, lap_timer: LapTimer) -> Self {
        Self::with_style(tuning, ControllerStyle::default(), lap_timer)
    }

    /// Creates the game with an explicit controller style and [`LapTimer`].
    pub fn with_style(
        tuning: Tuning,
        controller_style: ControllerStyle,
        lap_timer: LapTimer,
    ) -> Self {
        let mut physics = PhysicsWorld::new();
        physics.set_gravity(Vec3::new(0.0, -tuning.gravity, 0.0));
        let body = controller::spawn_body(&mut physics, &tuning, controller_style, VEHICLE_SPAWN);
        let vehicle_state = VehicleState::default();
        let render_pose = model_transform_for(
            physics.body_transform(body),
            &vehicle_state,
            controller_style,
            &tuning,
        );
        let visual = VehicleVisual::new(VehicleVariant::Truck);
        let effects = FxStore::new(&tuning);
        let audio = AudioEngine::new(&tuning, DEFAULT_SAMPLE_RATE);
        Self {
            ground_ray: controller::ground_ray_for(&tuning),
            tuning,
            physics,
            input: VehicleInput::default(),
            touch_stick: TouchStick::default(),
            controller_style,
            body,
            vehicle_state,
            respawn_point: RespawnPoint::default(),
            lap_timer,
            camera: CameraRig::new(&tuning),
            track: Track::new(default_track()),
            npc_trucks: Vec::new(),
            render_previous: render_pose,
            render_current: render_pose,
            visual,
            effects,
            audio,
        }
    }

    /// Captures the current model pose after a fixed tick and shifts the interpolation window:
    /// the previous pose becomes the prior current pose and the current pose is rebuilt from the
    /// body transform and shared `VehicleState` (plan §3.3, own lerp of prev/current).
    pub fn capture_render_pose(&mut self) {
        self.render_previous = self.render_current;
        let body = self.physics.body_transform(self.body);
        self.render_current = model_transform_for(
            body,
            &self.vehicle_state,
            self.controller_style,
            &self.tuning,
        );
    }

    /// Interpolated model pose for a frame: own lerp of previous/current with `alpha =
    /// accumulator / FIXED_DT` (plan §3.3). `scale` stays `ONE`; the renderer applies the GLB
    /// root scale.
    pub fn render_transform(&self, alpha: f32) -> Transform {
        self.render_previous.lerp(&self.render_current, alpha)
    }

    /// Fixed simulation step in seconds, derived from `tuning.fixed_hz` (`1/60` by default).
    pub fn fixed_dt(&self) -> f32 {
        1.0 / self.tuning.fixed_hz as f32
    }
}

/// Runs one fixed 60 Hz simulation tick after input has been sampled into `game.input`
/// (plan §3.3): controller drive (Arcade/Suspension by `ControllerStyle`), `PhysicsWorld::step`,
/// drain impacts, respawn update, lap timer update and render-pose capture. Returns the impact
/// events drained for the presentation/audio layers (the loop feeds them to `game.audio`).
pub fn fixed_tick(game: &mut Game) -> Vec<ImpactEvent> {
    let dt = game.fixed_dt();
    controller::drive(game);
    game.physics.step(dt);
    let impacts = game.physics.take_impacts();
    respawn::update(game);
    lap_timer::update_lap_timer(game, dt);
    game.capture_render_pose();
    impacts
}
