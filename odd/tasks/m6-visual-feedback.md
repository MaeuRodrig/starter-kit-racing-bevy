# M6 — Visual feedback (starter_kit_racing)

Feature: seventh vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §2, §3.1, §3.3, §4.1,
§5 M6). Presentation only: body tilt, wheel spin/yaw on the GLB children, pooled smoke sprites driven
by the drift threshold, the persistent drift-marks ribbon, the motorcycle variant behind marker
components (`Fork`, `SingleTrail`) and per-style visual tuning. No physics, controller or contract
change; visuals and effects read `VehicleState` + `VehicleInput` and never call physics.
Source of truth: `docs/bevy-port-plan.md` §5 M6, §4.1, §3.0–§3.3, §2, §6, §7; Godot
`origin/kit-Racing-godot/scripts/vehicle.gd`, `vehicle-motorcycle.gd`, `scenes/vehicle.tscn`; JS
`origin/kit-Racing-js/js/Particles.js`, `js/DriftMarks.js`.

## Specs

S1 — M6 scope and acceptance (plan §5 M6, verbatim):

> ### M6 — Visual feedback (3–4 days)
> Body tilt visuals, wheel spin/yaw per GLB child, smoke particle pool (pooled sprites, not GPUParticles),
> drift marks ribbon, motorcycle variant differences, per-style visual tuning.
> **Acceptance**: wheels spin with acceleration and yaw with steering; smoke emits above drift threshold;
> drift marks accumulate on ground; motorcycle variant spawns with fork/lean behavior.

S2 — Module layout and SOLID rows (plan §3.1, §3.0, verbatim):

>     visuals.rs             Model offset, body tilt, wheel spin/yaw; reads state, never physics
>     variant.rs             OCP: truck vs motorcycle deltas via marker components
>     respawn.rs             Fall-below-track respawn (JS parity)
>   effects/
>     smoke.rs               Pooled smoke sprites; driven by drift intensity from state
>     drift_marks.rs         Persistent ribbon mesh (JS parity, first delivery M6)

> | **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |

> | **OCP** | `physics/`, `controller/`, `vehicle/variant.rs`, `track/cells.rs` | A third physics backend is a new file `physics/<name>.rs` + a Cargo feature; a third driving style is a new `ControllerStyle` arm + a new module; a new vehicle variant adds marker components (`Fork`, `SingleTrail`) + gated systems, never `if variant == …` inside shared systems; a new cell kind adds a `TrackCellKind` arm + recipe row. |

S3 — Visual and effect tuning rows (plan §4.1, §2, verbatim):

> | Model offset | sphere pos − (0, 0.65, 0) | − 0.5 | `Tuning::model_offset_y` |
> | Body lean/pitch/roll | lean `-input.x/5*speed` (rate `delta*5`); pitch `-(speed−accel)/6` (rate `delta*10`); roll = lean | same | `vehicle/visuals.rs` |
> | Wheel spin/yaw | front yaw `-input.x/1.5` (rate `delta*10`); all wheels `rotation.x += accel` | same | `vehicle/visuals.rs` |
> | Skid/screech | drift `|speed−accel| + |lean|*2 > 0.25`; vol remap .25..2 → −10..0 dB (rate `delta*10`); pitch `clamp(|speed|,1,3)` (rate 0.1) | threshold 0.7 | `effects` + `audio` |

> | Effects | `TrailLeft`/`TrailRight` GPUParticles3D (32, life 0.5, fixed 60 fps, smoke quad), drift threshold 0.25 | `js/Particles.js` (threshold 0.7), `js/DriftMarks.js` (persistent ribbons) |

> | Motorcycle | `scripts/vehicle-motorcycle.gd` extends `Vehicle`, fork/lean variant, `engine-motorcycle.ogg`, one trail | not ported separately |

S4 — ECS vocabulary, schedule and GLB conventions (plan §3.2, §3.3, §3.1, verbatim):

> - **`Update`**: `vehicle::visuals`, `camera`, `effects::smoke`, `drift_marks`, `audio`, `lap_timer`, UI.

> ```rust
> #[derive(Component)] struct VehicleModel;               // visual container (children)
> #[derive(Component)] struct Wheel { front: bool, left: bool, radius: f32, mount: Vec3 }
> #[derive(Component)] struct WheelSpin { angle: f32 }
> #[derive(Component)] struct BodyTilt { lean: f32, pitch: f32 }
> #[derive(Component)] struct VehicleState { speed: f32, acceleration: f32, steer: f32, grounded: bool }
> #[derive(Component)] struct Fork;                       // motorcycle extension (OCP/LSP)
> #[derive(Component)] struct SingleTrail;                // motorcycle extension
> ```

> - Vehicle GLBs are imported with `root_scale = 0.5`; the JS loader and `CLAUDE.md` confirm the same
>   convention. Track/decor scale is 1.0.

S5 — Godot source rules (source of truth, verbatim with `path:line`):

`origin/kit-Racing-godot/scripts/vehicle.gd:122-151`:

```gdscript
func effect_body(delta):

	calculated_lean = lerp_angle(calculated_lean, -input.x / 5 * linear_speed, delta * 5)

	if vehicle_body != null:

		vehicle_body.rotation.x = lerp_angle(vehicle_body.rotation.x, -(linear_speed - acceleration) / 6, delta * 10)
		vehicle_body.rotation.z = calculated_lean

		vehicle_body.position = vehicle_body.position.lerp(Vector3(0, 0.2, 0), delta * 5)

func effect_wheels(delta):

	for wheel in [wheel_fl, wheel_fr, wheel_bl, wheel_br]:
		if wheel != null:
			wheel.rotation.x += acceleration

	if wheel_fl != null: wheel_fl.rotation.y = lerp_angle(wheel_fl.rotation.y, -input.x / 1.5, delta * 10)
	if wheel_fr != null: wheel_fr.rotation.y = lerp_angle(wheel_fr.rotation.y, -input.x / 1.5, delta * 10)
```

`origin/kit-Racing-godot/scripts/vehicle.gd:166-174`:

```gdscript
	var drift_intensity = abs(linear_speed - acceleration) + (abs(calculated_lean) * 2.0)
	var should_emit = drift_intensity > 0.25

	if trail_left != null: trail_left.emitting = should_emit
	if trail_right != null: trail_right.emitting = should_emit

	var target_volume = -80.0
	if should_emit: target_volume = remap(clamp(drift_intensity, 0.25, 2.0), 0.25, 2.0, -10.0, 0.0)
```

`origin/kit-Racing-godot/scenes/vehicle.tscn:80-107` (smoke trail resource): both trails
`amount = 32`, `lifetime = 0.5`, `fixed_fps = 60`, offsets `(0.25, 0.05, -0.35)` and
`(-0.25, 0.05, -0.35)`; particle material color `0.3696, 0.3738, 0.42`, scale min 0.25 max 0.5,
damping 1.0, billboard.

`origin/kit-Racing-godot/scripts/vehicle-motorcycle.gd:15-38`:

```gdscript
func effect_body(delta):

	var target_lean = -input.x / 5 * linear_speed
	calculated_lean = lerp_angle(calculated_lean, target_lean, delta * 5)

	if motorcycle != null:
		motorcycle.rotation.z = lerp_angle(motorcycle.rotation.z, input.x * linear_speed , delta * 3)
		vehicle_body.rotation.x = lerp_angle(vehicle_body.rotation.x, -(linear_speed - acceleration) / 6, delta * 10)

func effect_wheels(delta):

	for wheel in [wheel_front, wheel_back]:
		if wheel != null:
			wheel.rotation.x += acceleration

	if wheel_front != null:
		fork.rotation.y = lerp_angle(fork.rotation.y, -input.x / 1.5, delta * 5)
		wheel_front.rotation.y = lerp_angle(wheel_front.rotation.y, -input.x / 1.5, delta * 10)
```

S6 — JS reference rules (source of truth, verbatim with `path:line`):

`origin/kit-Racing-js/js/Particles.js:3-8,97-142,159-181`:

```js
const POOL_SIZE = 1280;
const PARTICLES_PER_EMIT = 3;
const EMIT_JITTER = 0.15;
const BASE_SIZE = 1;
const MAX_LIFE = 2.5;
const INV_MAX_LIFE = 1 / MAX_LIFE;
```

```js
		const shouldEmit = vehicle.driftIntensity > 0.7;
		const roadY = vehicle.container.position.y + 0.05;
		...
		const damping = 1 - dt;
		...
			const t = 1 - p.life * INV_MAX_LIFE;
			p.velocity.multiplyScalar( damping );
			...
			this.opacities[ i ] = ( 1 - t ) * 0.25;
			this.sizes[ i ] = p.initialSize * ( 0.5 + t * 2.5 );
```

```js
		const p = this.particles[ i ];
		this.positions[ posIdx ] = x + ( Math.random() - 0.5 ) * EMIT_JITTER;
		this.positions[ posIdx + 1 ] = y + Math.random() * EMIT_JITTER;
		this.positions[ posIdx + 2 ] = z + ( Math.random() - 0.5 ) * EMIT_JITTER;
		p.initialSize = BASE_SIZE * ( 0.5 + Math.random() * 0.5 );
		p.velocity.set(
			( Math.random() - 0.5 ) * 0.2,
			0.5 + Math.random() * 0.5,
			( Math.random() - 0.5 ) * 0.2
		);
		p.life = MAX_LIFE;
```

Material: color `0x5E5F6B`, texture `sprites/smoke.png` (`Particles.js:37,39`).

`origin/kit-Racing-js/js/DriftMarks.js:3-13,269-277`:

```js
const MAX_SEGMENTS = 4096;
const VERTS_PER_SEGMENT = 6;
const WIDTH = 0.08;
const Y_OFFSET = 0.05;
const MIN_SEGMENT_LENGTH = 0.02;
const INTENSITY_MIN = 0.5;
const INTENSITY_MAX = 2.0;
```

```js
		const emit = vehicle.driftIntensity > 0.5 && Math.abs( vehicle.linearSpeed ) > 0.15;
		const groundY = vehicle.container.position.y + Y_OFFSET;
		const intensity = vehicle.driftIntensity;
		this.trails[ 0 ].track( vehicle.wheelBL, groundY, intensity, emit );
		this.trails[ 1 ].track( vehicle.wheelBR, groundY, intensity, emit );
```

Material: `color 0x111111`, `opacity 0.5`, `depthWrite:false`, `side: DoubleSide`
(`DriftMarks.js:243-253`); alpha per segment `clamp((intensity - INTENSITY_MIN) / (MAX - MIN), 0, 1)`
(`DriftMarks.js:83`).

S7 — Testing strategy (plan §6, §7, verbatim):

> - **Pure math unit tests** (`tests/math.rs`): steering target, accel/brake lerp curves, remap
>   functions (volume dB, pitch), drift intensity threshold, spring/damper force formula. Golden numbers
>   to 1e-4; no window, no engine.

> | Accidental nondeterminism from our own code (unordered iteration, wall clock, unseeded RNG) | Low | L1 repeatability test in CI; fixed timestep; input sampled per tick; no unseeded RNG; see `docs/physics-engines.md` §7 |
> | Extras or dependency creep in core modules | Low | extras in own modules (`audio/`, `effects/`, `track/codec.rs`, `game/lap_timer.rs`; M6 drift marks and M8 lap timer are new, isolated modules) |

CI matrix: `cargo test` (avian) · `cargo test --no-default-features --features rapier` ·
`cargo clippy -- -D warnings` · `cargo fmt --check` · grep boundary check · feature-guard checks.

S8 — State and geometry already available for M6 (M1/M5 evidence, local reads):

- `VehicleState` (`src/vehicle/state.rs:16-47`): `speed` (plan speed 0..1), `acceleration`
  (smoothed speed readout), `steer` (yaw rate, rad/s), `grounded`, `heading`, `up`, `body_offset`.
  Godot `linear_speed`/`acceleration` map to `speed`/`acceleration`; Godot `input.x` is
  `VehicleInput.steer` (`src/vehicle/state.rs:7-13`).
- `VehicleVisualTransform(Transform)` (`src/physics/mod.rs:132`) carries the body pose for
  presentation; `visuals::place_vehicle_model` writes it in `Update` (`src/main.rs:53-54`); the
  camera runs after it. `ControllerStyle` (`src/vehicle/controller/mod.rs:19`) is a `Resource`
  (`Arcade` default) and `ActiveController(pub ControllerStyle)` marks the body entity.
- Measured truck geometry in `Tuning` (`src/config.rs`): `model_offset_y = 0.65`,
  `chassis_half_extents = (0.375, 0.2875, 0.70)`, `chassis_center_y = 0.4875`, `wheel_radius = 0.15`,
  `wheel_mount_front = (0.275, 0.15, 0.4285)`, `wheel_mount_back = (0.275, 0.15, -0.3285)`.
- `AssetHandles` (`src/scene_assets.rs:70`): `models` map keyed by the 13 GLB file stems (`MODEL_NAMES`), player truck `vehicle-truck-yellow`, motorcycle `vehicle-motorcycle`, `smoke: Handle<Image>` (`SMOKE_PATH = "sprites/smoke.png"`), `VEHICLE_ROOT_SCALE = 0.5`.
  GLB child node names (Godot convention): `Container/Model/body`, `wheel-front-left`,
  `wheel-front-right`, `wheel-back-left`, `wheel-back-right`; motorcycle:
  `Container/Model/motorcycle/body/fork`, `wheel-front`, `wheel-back`.
- Ground surface plane is y = 0.0 (`GROUND_SURFACE_Y`, `src/main.rs:25-26`); the ground is a static
  cuboid (no `Ground` marker; visual effects can use y = 0 + Y_OFFSET). No placeholder vehicle mesh is
  parented to the body in the current app: `src/main.rs:132-137` spawns the body entity with
  `Mesh3d` + `MeshMaterial3d<StandardMaterial>` handles, and `controller::apply_style_switch` carries
  those handles to the rebuilt body (`PendingVehicleBody`).
- Enabled Bevy features (`Cargo.toml:25-38`): `std`, `default_app`, `multi_threaded`, `bevy_winit`,
  `x11`, `bevy_window`, `3d_bevy_render`, `scene`, `picking`, `png` (no `bevy_sprite` feature; all
  existing meshes are `Mesh3d` + `MeshMaterial3d<StandardMaterial>`).
- Test pattern (`tests/controllers.rs:37-111`): `headless_app(style)` builds `App::new()` +
  `MinimalPlugins`, `TransformPlugin`, `PhysicsBackendPlugin`, `AssetPlugin::default()`, `MeshPlugin`,
  `ScenePlugin`, `init_asset::<StandardMaterial>()`, `Time<Fixed>` at 1/60 with
  `TimeUpdateStrategy::ManualDuration`. Pure math lives in `tests/math.rs` (golden 1e-4, `REL_TOL` for
  force-scale values).

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S3, S5, S6, S7, S8 | Visual and effect `Tuning` constants in `src/config.rs` (body lean/pitch rates, wheel spin/yaw, drift threshold, smoke pool parameters, drift-mark ribbon constants, motorcycle constants, per-style model offsets) plus the engine-free formulas in `src/vehicle/visuals.rs` (drift intensity and thresholds, lean/pitch/yaw/spin targets and steps, per-style offset selection), `src/effects/smoke.rs` and `src/effects/drift_marks.rs` (smoke particle step, ribbon segment geometry and alpha) with golden-number unit tests in `tests/math.rs` (including the drift intensity threshold) | inline | e1919b2 |
| T2 | S1, S3, S4, S5, S8 | Body tilt and wheel spin/yaw on the vehicle GLB children: `VehicleModel`, `BodyTilt`, `Wheel`, `WheelSpin` marker components; spawn the truck GLB model (root scale 0.5, `AssetHandles.models["vehicle"]`) with body/wheel markers attached by GLB node name; `Update` systems applying the body lean/pitch/roll and wheel spin/yaw from `VehicleState`/`VehicleInput`; per-style visual tuning (Arcade sphere offset 0.65, Suspension chassis-centre offset derived so the GLB root sits on the ground plane); headless tests in `tests/visuals.rs` | inline | 07aca89 |
| T3 | S1, S2, S4, S5, S8 | Motorcycle variant behind marker components (`src/vehicle/variant.rs`): `Fork`, `SingleTrail`, variant-aware model spawn (`vehicle-motorcycle`), gated systems for the motorcycle lean (`rotation.z` toward `input.x * linear_speed`, rate `delta * 3`, lean/pitch shared rules), fork yaw and front-wheel yaw, one smoke trail (`SingleTrail`); no `if variant == …` in shared systems; tests in `tests/visuals.rs` | inline | 9e9432f |
| T4 | S1, S2, S3, S6, S7 | Smoke particle pool (`src/effects/smoke.rs`, `src/effects/mod.rs`): pooled sprites (`Mesh3d` quad + `MeshMaterial3d<StandardMaterial>` with the smoke texture and `0x5E5F6B` color), ring-buffer emit from the rear wheel positions when `drift_intensity > 0.25` (Godot parity, §4.1), `PARTICLES_PER_EMIT`, deterministic seeded jitter (L1), life/damping/opacity/size update per `Particles.js`, dead particles hidden and recycled; `Update` registration and tests (`tests/effects.rs`) | inline | 9d05452 |
| T5 | S1, S2, S3, S6, S7 | Drift marks ribbon (`src/effects/drift_marks.rs`): persistent ribbon mesh accumulating segments on the ground plane (`y = 0 + 0.05`) per rear-wheel trail when `drift_intensity > 0.5 && |speed| > 0.15` (JS rule), `WIDTH`/`MIN_SEGMENT_LENGTH`/side vector/per-vertex alpha, ring-buffer wrap at `MAX_SEGMENTS`, material `0x111111` opacity 0.5 double-sided depth-write off; `Update` registration and tests (`tests/effects.rs`) | inline | 360e004 |
| T6 | S7, all | Verification sweep: `cargo fmt --check`, clippy both features, test suite both features, boundary grep, feature guards, Xvfb boot; record evidence, residuals and `Risk:` line in the Log | inline | evidence below |

## Log

L1 — (user request, verbatim):

```
follow @docs/bevy-port-plan.md do 'M6 — Visual feedback' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step.
```

L2 — (repository state, delegated recon) Branch `feat/m6-visual-feedback` created from the closed M5
head `d348ef2` (clean tree). Current presentation: `src/vehicle/visuals.rs` holds only
`model_transform` + `place_vehicle_model`; no `effects/` module, no `variant.rs`, no `Wheel`/`BodyTilt`/
`WheelSpin` components, no `Fork`/`SingleTrail`; no wheel/body markers spawn code (GLB children are not
looked up); motorcycle exists only as asset names; `AssetHandles.smoke` is loaded but unused. Recon by
`gentle-ai-explore` (codegraph unavailable; read/grep/find fallback): M6 plan text, Godot/JS rules,
`Tuning` field list, `main.rs` system order and spawn, test harness pattern.

L3 — (T1 evidence, commit `e1919b2`) RED: `cargo test --test math` failed to compile with 63 errors
naming the missing `Tuning` fields (visual/tilt/wheel/motorcycle/drift/smoke/drift-mark groups) and
the missing `starter_kit_racing::effects` module. Implementation: 46 new `Tuning` fields in
`src/config.rs` (defaults from Godot §4.1 and JS `Particles.js`/`DriftMarks.js`), engine-free formulas
in `src/vehicle/visuals.rs` (`drift_intensity`, `should_emit_smoke`, `body_lean_target/step`,
`body_pitch_target/step`, `body_rest_step`, `wheel_yaw_target/step`, `wheel_spin_step`,
`model_offset_y_for`, `motorcycle_lean_target/step`, `fork_yaw_target/step`), `src/effects/mod.rs`
(`FxRng` deterministic LCG), `src/effects/smoke.rs` (`smoke_t`, `smoke_opacity`, `smoke_size`,
`smoke_damping`, `smoke_emit_sample`), `src/effects/drift_marks.rs` (`should_emit_marks`, `mark_alpha`,
`ground_mark_y`, `next_ring_index`, `ribbon_segment`, `MarkSegment`). GREEN: `cargo test --test math`
-> 37 passed, 0 failed (30 before + 7 new). `cargo clippy --all-targets -- -D warnings` exit 0;
`cargo fmt --check` clean. Work unit e1919b2: 7 files, +698 lines (impl 381, `tests/math.rs` +318;
the board commit e6f6219 is separate).
Findings worth keeping: (1) the environment had lost the rustfmt and clippy rustup components
(`cargo fmt`/`cargo clippy` refused with "not installed for the toolchain"); installed them once
(`rustup component add rustfmt clippy`, rustfmt 1.11.0 / clippy 0.1.100) so the §6 CI checks run
(environment only, no repo change). (2) `Tuning::model_offset_y` stays the Arcade Godot parity
value; `suspension_model_offset_y` (0.3954) is the M5 measured equilibrium body-centre height
above ground (0.395385), so `model_offset_y_for(ControllerStyle::Suspension, ..)` seats the GLB root
on the ground plane without touching the existing `model_transform` tests. (3) The 0.25 smoke
threshold is Godot parity (§4.1 "Godot values unless marked JS"; `vehicle.gd:167`) while drift marks
use the JS-only rule (`0.5` and `|speed| > 0.15`, `DriftMarks.js:269`): both thresholds are separate
`Tuning` knobs (`drift_threshold`, `drift_mark_threshold`). (4) Visual jitter uses a seeded LCG
(`FxRng::new(tuning.smoke_seed)`) rather than `rand`, matching the plan §7 "no unseeded RNG" rule
and keeping the draw order identical to `Particles.js:emitAt` for reproducible tests. (5) The JS
`PARTICLES_PER_EMIT` loop emits at both rear wheels per iteration (3 per wheel, 6 per frame); the
tuning constant stays 3 as the per-wheel count.

L4 — (T2 evidence, commit `07aca89`) Routed to gentle-ai-worker (idea: context backstop) with
surfaces `src/vehicle/mod.rs`, `src/vehicle/visuals.rs`, `src/main.rs`, `tests/visuals.rs`. RED:
`cargo test --test visuals` failed to compile with 16 errors naming the missing components
(`VehicleModel`, `Wheel`, `WheelSpin`, `BodyTilt`) and missing `visuals::{wheel_from_name,
attach_vehicle_markers, tilt_body, spin_wheels, sync_vehicle_model, spawn_vehicle_model}`.
Implementation: components in `src/vehicle/mod.rs`; `src/vehicle/visuals.rs` adds
`wheel_from_name`, `model_transform_for` + per-style `place_vehicle_model`, `sync_vehicle_model`,
`attach_vehicle_markers` (GLB descendant walk by `Name`, idempotent), `tilt_body` (body lean/pitch +
rest-offset lerp written back to `VehicleState.body_offset`), `spin_wheels`, and
`spawn_vehicle_model`; `src/main.rs` spawns the truck model, drops the placeholder sphere mesh and
chains the `Update` systems `input -> place -> sync -> attach -> tilt -> spin` with the camera after
`place`. GREEN: `cargo test --test visuals` -> 6 passed, 0 failed; existing suites -> 74 passed
(math 37, physics 13, camera 12, controllers 12); `cargo clippy --all-targets -- -D warnings` exit
0; `cargo fmt --check` clean. Parent correction after the worker report: `AssetHandles` keys models
by GLB file stem (`MODEL_NAMES`) — there is no `"vehicle"` key; `spawn_vehicle_model` now uses the
real `vehicle-truck-yellow` key and the test inserts that key; the corrected five suites re-ran
`camera 12 + controllers 12 + math 37 + physics 13 + visuals 6 = 80 passed, 0 failed`. Work unit
07aca89: 4 files, +832/-27 (`tests/visuals.rs` +596, `visuals.rs` +197, `mod.rs` +34, `main.rs`
32 changed).
Findings worth keeping: (1) `AssetHandles::load` keys are the 13 GLB file stems; the player truck is
`vehicle-truck-yellow` and the motorcycle is `vehicle-motorcycle` (S8 corrected above after this
task). (2) Bevy 0.20's glTF loader assigns `Name::new(node_name)` to the instantiated node entities,
so the marker system matches `body` and `wheel-front-left`/`wheel-front-right`/`wheel-back-left`/
`wheel-back-right` reliably; tests attach markers on plain named entities (no GLB load needed).
(3) `WheelSpin` carries `yaw` in addition to the §3.3 sketch's `angle`: the front-wheel yaw lerp
needs persistent state across frames and back wheels keep it at 0. (4) `TimePlugin`'s first
`app.update()` has delta 0 under `TimeUpdateStrategy::ManualDuration`, so `tests/visuals.rs` primes
one update before asserting golden deltas (same pattern as `tests/camera.rs`). (5) `tilt_body` owns
the Godot `effect_body` rest-offset lerp by writing the lerped value back into
`VehicleState.body_offset`; arcade's landing edge stays the reset source, matching Godot's split
between `physics_process` and `effect_body`. (6) `place_vehicle_model` reads
`Option<Res<ControllerStyle>>` (default Arcade), so existing headless suites that never insert the
resource keep the 0.65 Godot parity offset unchanged.

L5 — (T3 evidence, commit `9e9432f`) Routed to gentle-ai-worker (context backstop) with surfaces
`src/vehicle/variant.rs`, `src/vehicle/mod.rs`, `src/vehicle/visuals.rs`, `src/main.rs`,
`tests/visuals.rs`. RED: `cargo test --test visuals` failed to compile with 2 errors
(`E0432 unresolved import starter_kit_racing::vehicle::variant` at `tests/visuals.rs:16,21`).
Implementation: `src/vehicle/variant.rs` adds `VehicleVariant::{Truck, Motorcycle}` + `model_name`,
`Fork { yaw }`, `SingleTrail`, `MotorcycleBody`, `MotorcycleLean { angle }`,
`spawn_vehicle_model(world, handles, variant)` and the marker-gated `motorcycle_lean` and `fork_yaw`
systems; `visuals.rs` extends `wheel_from_name` with `wheel-front`/`wheel-back`, attaches `Fork`,
`MotorcycleBody` and `MotorcycleLean`, splits `tilt_body` into truck (`Rx*Rz`) and motorcycle
(pitch-only `Rx`) queries, and keeps `spawn_vehicle_model` as the truck-default delegate;
`main.rs` spawns with `VehicleVariant::Truck` and registers `motorcycle_lean` after
`sync_vehicle_model` plus `fork_yaw`. GREEN (worker + parent re-verification on the final tree):
`cargo test --test visuals` -> 12 passed (6 T2 + 6 T3); `camera 12 + controllers 12 + math 37 +
physics 13 = 74 passed`; total 86 passed, 0 failed; `cargo clippy --all-targets -- -D warnings` exit
0 (after fixing 4 lints: `type_complexity` x3, `assign_op_pattern` x1); `cargo fmt --check` clean.
Work unit 9e9432f: 5 files, +771/-42 (`variant.rs` +134, `visuals.rs` 116 changed, `main.rs` 5,
`mod.rs` 1, `tests/visuals.rs` +557).
Findings worth keeping: (1) `Fork` is a marker carrying the steering yaw state (`Fork { yaw }`), and
two markers beyond the plan §3.3 sketch were added: `MotorcycleBody` (marks the motorcycle body
node for the pitch-only tilt rule so no shared system branches on the variant) and
`MotorcycleLean { angle }` (stored lean state for the model root). (2) The motorcycle wheel names
(`wheel-front`, `wheel-back`) and fork node name (`fork`) come from the Godot `vehicle-motorcycle`
scene convention and are verified on plain named entities, not on a loaded `vehicle-motorcycle.glb`
scene (live Xvfb boot in T6). (3) One stale T2 negative assertion changed from
`wheel_from_name("wheel-front") == None` to an unknown name (`wheel-middle`) because the
motorcycle wheel names now map; the other T2 tests are untouched. (4) Two mutable `BodyTilt`
queries in `tilt_body` stay disjoint via `With<MotorcycleBody>` / `Without<MotorcycleBody>`.
(5) `visuals::spawn_vehicle_model` remains as the truck-default delegate for the T2 spawn test;
`main.rs` uses `variant::spawn_vehicle_model`.

L6 — (T4 evidence, commit `9d05452`) Routed to gentle-ai-worker (context backstop) with surfaces
`src/effects/mod.rs`, `src/effects/smoke.rs`, `src/main.rs`, `tests/effects.rs` (only `smoke.rs`,
`main.rs`, `tests/effects.rs` changed). RED: `cargo test --test effects` exit 101 with 14 compile
errors naming the missing `SmokePool`, `SmokeParticle`, `SmokeSprite`, `spawn_smoke_pool`,
`update_smoke`. Implementation: `src/effects/smoke.rs` adds `SmokeSprite`, `SmokeParticle { life,
initial_size, velocity }`, `SmokePool { slots, materials, next, rng }`, `spawn_smoke_pool(world,
smoke_texture)` (one shared quad mesh and `smoke_pool_size` sprite entities with per-slot cloned
`StandardMaterial`, alpha 0 while dead) and `update_smoke` (emit then integrate, `Particles.js`
order): emission from rear wheels (`Wheel::front == false`, truck two wheels, motorcycle one) when
`should_emit_smoke(drift_intensity(..))`; ring `next = (next+1) % slots.len()`; deterministic
`FxRng::new(tuning.smoke_seed)`; life/damping/opacity/size per `smoke_t/smoke_damping/
smoke_opacity/smoke_size`; `src/main.rs` spawns the pool in `setup_scene` and registers
`update_smoke.after(visuals::spin_wheels)`. GREEN (worker + parent re-verification):
`cargo test --test effects` -> 7 passed; existing 86 passed (visuals 12, math 37, physics 13,
camera 12, controllers 12) -> 93 total, 0 failed; `cargo clippy --all-targets -- -D warnings` exit
0 (after fixing `too_many_arguments` and `needless_range_loop`); `cargo fmt --check` clean. Work unit
9d05452: 3 files, +773/-2 (`smoke.rs` +174, `main.rs` +5, `tests/effects.rs` +596).
Findings worth keeping: (1) Integration mismatch caught by the worker: `BodyTilt` lives on the GLB
`body` child node (`attach_vehicle_markers`), not on the `VehicleBody` entity carrying `VehicleState`,
so `update_smoke` reads `Query<&VehicleState, With<VehicleBody>>` plus `Query<&BodyTilt>` (first
body tilt, single-vehicle game) instead of a single joined query; a test
(`emission_reads_bodystilt_from_a_separate_body_node`) pins the production split layout. (2) Emission
and integration happen in the same update (JS order), so a freshly emitted particle advances one
damped step and takes the post-integration `t` for alpha/size that frame; test bounds account for it.
(3) The pool must be spawned before the first `app.update()` in tests (first frame delta 0 and
`ResMut<SmokePool>` would panic) and wheels need one non-emitting update for `TransformPlugin` to
propagate `GlobalTransform`. (4) Rear-wheel emission follows `Wheel` entities, so the motorcycle's
single rear wheel yields the one-trail behaviour without a variant check; `SingleTrail` is not read
by smoke. (5) Performance trade-off: one cloned `StandardMaterial` per pool slot (1280 default) so
per-particle opacity works; the shared flat quad is not camera-billboarded (residual, not in M6
acceptance).

L7 — (T5 evidence, commit `360e004`) Routed to gentle-ai-worker (context backstop) with surfaces
`src/effects/drift_marks.rs`, `src/effects/mod.rs`, `src/main.rs`, `tests/effects.rs` (only
`drift_marks.rs`, `main.rs`, `tests/effects.rs` changed). RED: `cargo test --test effects` failed to
compile with 3 errors (`E0432` unresolved import `drift_marks::DriftMarks`, `E0425` missing
`update_drift_marks` and `spawn_drift_marks`). Implementation: `src/effects/drift_marks.rs` adds
`TrailState` (per rear-wheel `prev` point + `active`), the `DriftMarks` resource (ring buffer of
`max_segments` `Option<MarkSegment>`, ring index, trail map, mesh/material handles, dirty flag) with
accessors, `drift_mark_material` (base_color `srgba(drift_mark_color, drift_mark_opacity)`,
`AlphaMode::Blend`, `cull_mode: None`, `unlit: true`), `spawn_drift_marks` (one ribbon entity with
`Mesh3d` + `MeshMaterial3d` + `Transform`, inserts the resource), `rebuild_ribbon_mesh` (positions +
per-vertex `Mesh::ATTRIBUTE_COLOR` `[1, 1, 1, alpha]`) and `update_drift_marks` (gate via
`should_emit_marks` / `mark_alpha` / `ground_mark_y` / `ribbon_segment` / `next_ring_index`, stroke
reset when emission stops, ring wrap overwrite, mesh rebuild on dirty). `src/main.rs` spawns the
resource in `setup_scene` and registers `update_drift_marks.after(visuals::spin_wheels)`. GREEN
(worker + parent re-verification): `cargo test --test effects` -> 13 passed (7 smoke + 6 drift marks);
existing 86 passed -> 99 total, 0 failed; `cargo clippy --all-targets -- -D warnings` exit 0;
`cargo fmt --check` clean. Work unit 360e004: 3 files, +712/-3 (`drift_marks.rs` +188, `main.rs` 6
changed, `tests/effects.rs` +521).
Findings worth keeping: (1) Per-vertex alpha renders through `Mesh::ATTRIBUTE_COLOR` (StandardMaterial
multiplies the vertex color by base color); Bevy's alpha-blend pipeline pass disables depth writes
when `AlphaMode::Blend` is used, which matches JS `depthWrite: false` — `StandardMaterial` has no
explicit depth-write field; `cull_mode: None` and `unlit: true` match JS `DoubleSide` and
`MeshBasicMaterial`. (2) Stroke semantics: emission needs both `drift_intensity > 0.5` and
`|speed| > 0.15` (JS rule); the first emitting frame only records the point, a non-emitting frame
clears activity so a later drift never draws a connector across the gap. (3) Trail count follows
the rear-wheel entities (`Wheel::front == false`: two for the truck, one for the motorcycle) with no
variant check. (4) Effects systems read `GlobalTransform`, which the TransformPlugin updates one
frame behind in `PostUpdate`; the headless tests mirror `Transform` into `GlobalTransform` in a
helper so the same update sees the moved wheel. (5) The ribbon is one `Mesh` asset rebuilt from the
ring buffer when dirty (4096-segment cap, small `max_segments` override in the wrap test) rather than
an incrementally patched buffer — acceptable at this segment count, noted as a future optimisation.
(6) Speed gate uses `VehicleState.speed` (the shared 0..1/1.5-style plan speed), matching the T1
math contract.

L8 — (T6 evidence, M6 close) Sweep `scripts/ci_matrix.sh` exit 0 with `ci matrix OK`: avian
`cargo test` -> 117 passed / 0 failed (assets 2, boundaries 1, bounds 1, camera 12, controllers 12,
effects 13, math 37, parity 2, physics 13, track 12, visuals 12); `cargo test --no-default-features
--features rapier` -> 117 passed / 0 failed (same suite counts; 234 total across both legs);
`cargo clippy --all-targets -- -D warnings` clean for both features; `cargo fmt --check` clean;
boundary grep `OK: no engine crate name outside src/physics/<backend>.rs`; feature guards
`feature guards OK`. Binary link check: `cargo build` exit 0 and `cargo build --no-default-features
--features rapier` exit 0 (both app binaries link). Xvfb boot: UNAVAILABLE in this environment —
`Xvfb`/`xvfb-run` are no longer installed anywhere on the host and `sudo` requires a password
(M5 had recorded a 30 s Xvfb boot); not retried/escalated, so the windowed boot check is an open
gap, not a pass.
Slice boundary (branch `feat/m6-visual-feedback`, base = closed M5 head `d348ef2`): e6f6219 board,
e1919b2 T1 (+698; tests +318), a9fccd2 T1 evidence, 07aca89 T2 (+832/-27; tests +596), 51e3484
T2 evidence, 9e9432f T3 (+771/-42; tests +557), 1b9160c T3 evidence, 9d05452 T4 (+773/-2; tests
+596), 55a4290 T4 evidence, 360e004 T5 (+712/-3; tests +521), 4cf4112 T5 evidence, plus this
evidence/close commit. Production code about +970 lines (`config.rs` +125, `visuals.rs` +280
combined, `variant.rs` 134, `effects/` +480, `main.rs` ~50 changed, `mod.rs` +35); tests about +2550
(`tests/math.rs` +318, `tests/visuals.rs` ~1150, `tests/effects.rs` ~1117). Each task is one reviewable
work-unit commit (~700-830 authored lines incl. tests), five units stacked on the M5 branch; the
whole M6 slice is well past the ~400-line single-PR guidance, so delivery shape (chained PRs vs
feature-branch PR) stays the user's decision. No push, PR or merge performed.
Residuals, honestly recorded: (1) no windowed boot or live graphics check (Xvfb unavailable,
see above) — all visual behaviour is asserted headlessly on both physics features plus the binary
link check; (2) the smoke sprites share one flat quad mesh and are not camera-billboarded (JS
`billboard`), and each of the 1280 pool slots carries a cloned `StandardMaterial` for per-particle
alpha — a rendering/perf compromise recorded for M9 polish; (3) the drift ribbon `Mesh` is rebuilt
from the ring buffer whenever dirty instead of being patched incrementally; (4) `StandardMaterial` has no explicit depth-write field: `AlphaMode::Blend` disables depth writes in
Bevy's blend pass, which is the mechanism used to match JS `depthWrite: false`; (5) the suspension
model offset 0.3954 comes from the M5 measured equilibrium height and the motorcycle node names are
tested on plain named entities — neither has a live visual check; (6) the app spawns the Truck
variant only (`VehicleVariant::Truck` at startup); no key/env selection for the motorcycle or a
runtime variant switch; (7) `SingleTrail` is attached at spawn but no effect reads it (rear-wheel
entities already give one trail for the motorcycle); (8) the drift-mark speed gate uses the plan
speed (`VehicleState.speed`) per T1.
Risk: none — the M6 diff is presentation-only (new `effects/` and `variant` modules, additive
`Tuning` constants, `visuals` systems and app wiring); no stored data, security, concurrency,
dependency or delivery change. Behavioural edits to shared code are `place_vehicle_model` reading
`Option<Res<ControllerStyle>>` (Arcade 0.65 preserved, all pre-M6 camera/physics/controller tests
still green) and `tilt_body` writing the Godot rest-offset lerp into `VehicleState.body_offset`
(pinned by the new visuals tests; camera/smoke read speed/lean, not body_offset). Full suite green
on both feature builds (234 tests) and both binaries link.
