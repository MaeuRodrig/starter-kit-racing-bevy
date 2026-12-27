//! L1 repeatability (plan §5, §8): one scripted scenario run twice in one process must produce
//! identical state bits (bit-exact f32 comparison).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::game::{self, Game};
use starter_kit_racing::math::Vec3;
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::{ControllerStyle, VehicleInput};

const DT: f32 = 1.0 / 60.0;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
const TICKS: usize = 180;

/// Unique temporary directory removed when the scenario ends.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_repeat_{pid}_{id}_{label}",
            pid = std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the unique temp directory is created");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn push_f32(bits: &mut Vec<u32>, value: f32) {
    bits.push(value.to_bits());
}

fn push_vec3(bits: &mut Vec<u32>, value: Vec3) {
    push_f32(bits, value.x);
    push_f32(bits, value.y);
    push_f32(bits, value.z);
}

/// Runs one scripted arcade scenario and returns every observable float as bits, tick by tick.
fn run_scripted_scenario(label: &str) -> Vec<u32> {
    let dir = TempDir::new(label);
    let tuning = Tuning::default();
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let mut game = Game::with_style(tuning, ControllerStyle::Arcade, timer);

    // Ground and one wall ahead so the script covers contact events and a wall impact.
    let ground = game.physics.spawn_static_cuboid(
        Vec3::new(30.0, 0.5, 30.0),
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics
        .set_body_position(ground, Vec3::new(0.0, -0.5, 0.0));
    let wall =
        game.physics
            .spawn_static_cuboid(Vec3::new(4.0, 1.5, 0.5), 0.0, tuning.body_restitution);
    game.physics
        .set_body_position(wall, Vec3::new(0.0, 1.5, 20.0));
    // Scene queries observe freshly spawned geometry after one fixed step.
    game.physics.step(DT);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 1.5, 0.0));
    game.physics.write_linear_velocity(game.body, Vec3::ZERO);
    game.physics.write_angular_velocity(game.body, Vec3::ZERO);
    game.vehicle_state = starter_kit_racing::vehicle::VehicleState::default();

    let mut bits = Vec::new();
    for tick in 0..TICKS {
        game.input = VehicleInput {
            throttle: if tick >= 130 { -1.0 } else { 1.0 },
            steer: if (70..120).contains(&tick) { 1.0 } else { 0.0 },
        };
        let impacts = game::fixed_tick(&mut game);

        let state = game.vehicle_state;
        push_f32(&mut bits, state.speed);
        push_f32(&mut bits, state.acceleration);
        push_f32(&mut bits, state.steer);
        bits.push(u32::from(state.grounded));
        push_f32(&mut bits, state.heading);
        push_vec3(&mut bits, state.up);
        push_vec3(&mut bits, state.body_offset);

        let body = game.physics.body_transform(game.body);
        push_vec3(&mut bits, body.translation);
        push_f32(&mut bits, body.rotation.x);
        push_f32(&mut bits, body.rotation.y);
        push_f32(&mut bits, body.rotation.z);
        push_f32(&mut bits, body.rotation.w);

        let velocity = game.physics.read_velocity(game.body);
        push_vec3(&mut bits, velocity.linear);
        push_vec3(&mut bits, velocity.angular);

        bits.push(impacts.len() as u32);
        for impact in &impacts {
            bits.push(impact.body.0);
            push_f32(&mut bits, impact.relative_speed);
            push_vec3(&mut bits, impact.point);
        }

        let render = game.render_transform(0.5);
        push_vec3(&mut bits, render.translation);
        push_f32(&mut bits, render.rotation.x);
        push_f32(&mut bits, render.rotation.y);
        push_f32(&mut bits, render.rotation.z);
        push_f32(&mut bits, render.rotation.w);

        push_f32(&mut bits, game.lap_timer.current_lap_time);
        bits.push(u32::from(game.lap_timer.running));
        bits.push(game.lap_timer.lap);
    }
    bits
}

#[test]
fn scripted_scenario_is_bit_identical_when_run_twice_in_one_process() {
    let first = run_scripted_scenario("first");
    let second = run_scripted_scenario("second");
    assert_eq!(
        first.len(),
        second.len(),
        "both runs record the same number of observable bits"
    );
    let mismatch = first.iter().zip(&second).position(|(a, b)| a != b);
    assert!(
        mismatch.is_none(),
        "run twice diverged at bit index {:?}: first {:?} vs second {:?}",
        mismatch,
        mismatch.map(|index| first[index]),
        mismatch.map(|index| second[index]),
    );
}
