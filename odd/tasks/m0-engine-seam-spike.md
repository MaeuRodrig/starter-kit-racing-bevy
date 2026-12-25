# M0 — Engine-seam spike (starter_kit_racing)

Feature: first vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §5 M0). Greenfield crate:
Cargo scaffolding + compile-time engine seam + physics contract + Avian backend + Arcade controller
formulas + boot scene + acceptance tests.

## Specs

S1 — Cargo scaffolding (plan §5 M0 + §3.1 sketch, verbatim):

> `Cargo.toml` with Bevy 0.20.1 + feature scaffolding (`default=["avian"]`, `avian`, `rapier`)

```toml
# Cargo.toml (sketch)
[package]
name = "starter_kit_racing"

[features]
default = ["avian"]
avian  = ["dep:avian3d"]
rapier = ["dep:bevy_rapier3d"]

[dependencies]
bevy = "0.20.1"
avian3d = { version = "0.8", optional = true }
bevy_rapier3d = { version = "0.37", optional = true }
```

S2 — Physics contract (plan §3.2, verbatim vocabulary and services):

```rust
// src/physics/mod.rs — the complete engine-facing vocabulary (plain data, no engine types)
pub enum BodyShape { Sphere { radius: f32 }, Cuboid { half_extents: Vec3 } }
pub struct BodyConfig { pub shape: BodyShape, pub mass: f32, pub friction: f32,
                        pub restitution: f32, pub gravity_scale: f32,
                        pub linear_damping: f32, pub angular_damping: f32,
                        pub ccd: bool, pub layer: u32 }
pub struct GroundHit { pub point: Vec3, pub normal: Vec3, pub distance: f32 }
pub struct ImpactEvent { pub body: Entity, pub relative_speed: f32, pub point: Vec3 }

// services every backend implements with identical observable behaviour (LSP)
pub fn spawn_body(/* .. */, cfg: BodyConfig) -> Entity;
pub fn spawn_static_cuboid(/* .. */, half_extents: Vec3, friction: f32, restitution: f32) -> Entity;
pub fn probe_ray(/* world, */ origin: Vec3, dir: Dir3, max: f32, exclude: Entity) -> Option<GroundHit>;
pub fn read_velocity(body: Entity) -> VelocitySnapshot;      // linear, angular
pub fn write_angular_velocity(body: Entity, w: Vec3);
pub fn apply_force(body: Entity, force: Vec3);               // per fixed step
pub fn apply_force_at_point(body: Entity, force: Vec3, point: Vec3);
pub fn take_impacts(/* .. */) -> Vec<ImpactEvent>;
pub fn mirror_transforms(/* .. */);                          // writes VehicleVisualTransform
pub struct PhysicsStepSet;                                   // systems order before/after simulation
```

S3 — Seam boundaries (plan §3.1, §3.2, §5, §6, verbatim):

> Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).

> `physics/mod.rs` ... CONTRACT: ... feature guards (compile_error! if 0 or 2 backends), `pub use <backend>::*` under cfg(feature). Names NO crate type.

> **Acceptance**: ... `cargo check` fails with a clear `compile_error!` when zero or two backends are enabled; CI grep check fails if any file outside `src/physics/<backend>.rs` names a crate.

> - **Boundary check (CI)**:
>   `grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs" && exit 1 || true`.

S4 — Arcade controller = `vehicle.gd` steering/drive formulas (plan §5 M0, §4.1; source
`origin/kit-Racing-godot/scripts/vehicle.gd`, verbatim):

```gdscript
	var direction = sign(linear_speed)
	if direction == 0: direction = sign(input.z) if abs(input.z) > 0.1 else 1

	var steering_grip = clamp(abs(linear_speed), 0.2, 1.0)

	var target_angular = -input.x * steering_grip * 4 * direction
	angular_speed = lerp(angular_speed, target_angular, delta * 4)
```

```gdscript
	var target_speed = input.z

	if (target_speed < 0 and linear_speed > 0.01):
		linear_speed = lerp(linear_speed, 0.0, delta * 8)
	else:
		if (target_speed < 0):
			linear_speed = lerp(linear_speed, target_speed / 2, delta * 2)
		else:
			linear_speed = lerp(linear_speed, target_speed, delta * 6)
```

```gdscript
	sphere.angular_velocity += vehicle_model.get_global_transform().basis.x * (linear_speed * 100) * delta
```

Plan §4.1 rows that hold these numbers:

| Constant | Godot | Bevy target |
|---|---|---|
| Max plan speed (target) | 1.0 (input directly) | start at Godot 1.0, expose in `Tuning` |
| Accel target (forward) | `input.z`, lerp rate `delta*6` | port Godot formula first |
| Brake/reverse | brake lerp `delta*8` to 0; reverse target ½ at `delta*2` | `Tuning` |
| Steering target | `-input.x * clamp(|speed|,.2,1) * 4` | `Tuning` |
| Steering smoothing | angular speed lerp `delta*4` | `Tuning` |
| Drive torque | `angular_velocity += model.basis.x * speed * 100 * delta` | `Tuning::drive_torque = 100` |
| Ground ray | origin (0, 0.5, 0), target (0, −0.7, 0) | `GroundRay` → `probe_ray` |
| Gravity | 9.81 | `Tuning::gravity` |

S5 — Boot scene (plan §5 M0, verbatim):

> **M0 — Engine-seam spike (2–3 days)** ... app boots at 1280×720 on a grey plane with one sphere + ground ray.

S6 — Acceptance (plan §5 M0, verbatim):

> **Acceptance**: sphere drives, steers with speed-scaled steering, grounds on the ray, lands on the plane; `cargo test` (avian) green; `cargo check` fails with a clear `compile_error!` when zero or two backends are enabled; CI grep check fails if any file outside `src/physics/<backend>.rs` names a crate.

S7 — File layout + DIP rule for the files M0 creates (plan §3.1, §3.0, verbatim):

> `physics/mod.rs` ... Names NO crate type.
> `avian.rs` IMPL 1 (feature "avian"): the only file importing avian3d
> `rapier.rs` IMPL 2 (feature "rapier"): the only file importing bevy_rapier3d

> Only `src/physics/avian.rs` may name `avian3d`; only `src/physics/rapier.rs` may name `bevy_rapier3d` (CI grep check).

> Config: `config.rs` `Tuning` resource: every gameplay constant (§4 tables) - no logic

Scope note (M0 only): the rapier backend is milestone M3 (`M3 — Rapier backend parity`), so the
`rapier` feature exists in `Cargo.toml` and the two-backend / zero-backend guards are live, while a
`rapier`-only build reports a clear not-yet-implemented message instead of a wall of missing-item
errors. The shared contract suite in `tests/physics.rs` lands in M3 per plan.

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S1, S3, S7 | Cargo scaffolding: package, feature table, feature guards, boundary check test | inline | yes |
| T2 | S2, S3, S7 | Physics contract in `src/physics/mod.rs` + Avian backend `src/physics/avian.rs` | inline | yes |
| T3 | S4 | `Tuning` + `VehicleState`/`VehicleInput` + `controller/arcade.rs` formulas, math tests (test-first) | inline | yes |
| T4 | S5 | `src/main.rs` boot: 1280×720 window, grey plane, sphere + ground ray, fixed-step wiring | inline | yes |
| T5 | S6 | Headless avian acceptance test: drives, speed-scaled steering, grounds on ray, lands on plane | inline | yes |
| T6 | S6 | Verification sweep: `cargo test`, feature-guard checks, boundary check, clippy, fmt | inline | yes |

## Log

L1 — (user request, verbatim) "follow @docs/bevy-port-plan.md do 'M0 — Engine-seam spike' divide in tasks when finish each task report results, your findings and next step. when finish all report results, your findings and next step."

L2 — (environment finding, 2026-12-18) The build host has X11 + Xvfb but no `wayland-client`,
`alsa`, `libudev` or `xkbcommon` pkg-config packages; `cargo check` with `bevy` default features
failed in `wayland-sys/build.rs` (`pkg-config --libs --cflags wayland-client`). Decision: keep
`bevy = "0.20.1"` pinned but `default-features = false` with the 3D surface declared explicitly
(`std, default_app, multi_threaded, bevy_winit, x11, bevy_window, 3d_bevy_render, scene, picking, png`),
i.e. bevy's `3d` feature minus `default_platform`'s `wayland` and `bevy_gilrs`. `wayland`, audio
(alsa, M7) and gamepad (udev, M8) stay deferred until the host provides those system libraries.


L3 — (implementation decisions, M0) Contract shape landed in `src/physics/mod.rs` with the backend in
`src/physics/avian.rs`:
- `PhysicsStepSet` is an enum with a `PreStep` variant (the plan's usage line
  `arcade::drive.in_set(PhysicsStepSet::PreStep)` requires a variant; the sketch showed a unit struct).
  The Avian adapter registers physics in Bevy's fixed timestep (`FixedPostUpdate`); `PreStep` systems
  live in `FixedUpdate`, so controllers act before the step they drive.
- Services take `&mut World`/`&World` plus plain data only: `spawn_body`, `spawn_static_cuboid`,
  `probe_ray`, `read_velocity -> VelocitySnapshot`, `write_angular_velocity`, `apply_force`,
  `apply_force_at_point`, `take_impacts(&mut ImpactQueue)`, `mirror_transforms`, and two additions the
  plan's tables need: `set_body_position` (boot placement, later respawn) and `set_gravity`
  (`Tuning::gravity`). The backend fills `ImpactQueue` from engine contact messages; `take_impacts`
  drains it. Engine types never appear outside `avian.rs`.
- Impact semantics are defined in the contract so both backends can match (LSP): one event per started
  contact involving a dynamic body; `body` = faster-moving side; `relative_speed` = magnitude of the
  relative linear velocity projected on the line of centres; `point` = midpoint of the two body
  translations.
- `BodyConfig.ccd` inserts Avian's `SweptCcd` (Avian 0.8 sweeps fast dynamic bodies automatically;
  there is no boolean CCD enable). Body restitution 0.1 comes from the JS reference (`Physics.js`).
- M0 controller scope (plan M0): steering direction/grip/target/smoothing, speed accel-brake-reverse
  lerp, drive torque, ground-ray gating, `VehicleState` (adds `heading`, the Godot `vehicle_model`
  yaw the drive axis is derived from). Normal alignment, landing nudge, model offset and respawn stay
  in M2 as planned. `src/input.rs` is a minimal keyboard sampler (arrows/WASD + deadzone 0.5) so the
  spike scene is drivable; full keyboard/gamepad/touch parity is M8.
- Headless test apps add `AssetPlugin`, `MeshPlugin`, `ScenePlugin` next to `MinimalPlugins`,
  `TransformPlugin`: Avian's default features include mesh colliders and scene support, and its own
  test app does the same.
- Process deviation: T3/T5 test files were written after their implementation, so no RED observation
  exists for those units; the T6 sweep runs the suites for GREEN evidence. The boundary check
  (`tests/boundaries.rs`) was written with T1 scaffolding before the contract landed.

L4 — (verification findings, M0) `cargo test` (avian) green: `tests/boundaries.rs` 1 passed,
`tests/math.rs` 10 passed, `tests/physics.rs` 6 passed. Three real defects were found and fixed:
- `f32::signum()` returns 1.0 for `+0.0` while Godot `sign(0)` is 0, so `drive_direction(0.0, -0.5)`
  returned +1.0 (RED at `tests/math.rs:56`). Fixed with `arcade::godot_sign` + regression test
  `godot_sign_matches_godot_at_zero`; this is why Rust's `signum` cannot stand in for Godot's `sign`.
- Forward axis: the `basis.x`-torque rolls the sphere toward **+Z** (`v = -omega x r`), matching the JS
  reference `_forward.set(0, 0, 1)`; the headless test asserted -Z and was corrected. At heading 0
  forward is +Z and the vehicle's right side is -X, which keeps the Godot steering sign consistent
  (right steer -> negative yaw rate -> nose swings to -X).
- `ImpactEvent::relative_speed` was read after the solver had already resolved the contact
  (0.43 m/s instead of the ~8 m/s approach speed). The contract now measures it from velocities
  sampled before the step; the Avian adapter snapshots `(translation, linear velocity)` of all
  rigid bodies in a `BTreeMap` before `PhysicsSystems::Prepare` and reads that when translating
  `CollisionStart` messages.

L5 — (evidence, M0 close) Checks observed on `feat/m0-engine-seam-spike` with the default `avian`
feature: `cargo test` green (`tests/boundaries.rs` 1 passed, `tests/math.rs` 10 passed,
`tests/physics.rs` 6 passed, doc-tests 0); `scripts/feature_guard.sh` OK for zero backends
("no physics backend selected") and two backends ("two physics backends selected");
`cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean. Boot check:
`xvfb-run -a timeout 15 cargo run` created the window "Starter Kit Racing" on Vulkan llvmpipe,
0 panics, exit 124 from the timeout (the app stayed alive). Not verifiable on this host: an
interactive human play check and the real GPU/wayland/audio surfaces (`wayland-client`, `alsa`,
`libudev` system libraries absent).

Work-unit commits (slice boundary: 1886 authored changed lines across 5 commits, above the
~400-line slice guideline; the seam files compile together, so T1+T2 are one slice):
- `7e96163` T1+T2 Cargo scaffolding, feature seam, physics contract, Avian backend, boundary test
- `746c563` T1 feature document (specs, tasks, log)
- `aac3bf9` T3 `Tuning` + Arcade controller formulas + `tests/math.rs`
- `7acad42` T4 boot scene + keyboard input sampler
- `e246d62` T5+T6 headless acceptance suite + `scripts/feature_guard.sh`

Task status at close: T1-T3, T5, T6 done; T4 code complete and booted under Xvfb, with an
interactive human play check still open.
