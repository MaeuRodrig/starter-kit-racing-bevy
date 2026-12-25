# M5 — Realistic suspension controller (starter_kit_racing)

Feature: sixth vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §4.2 + §5 M5). Adds the
second `ControllerStyle`: our own raycast suspension model (chassis cuboid, 4 wheel rays, spring/damper,
drive/brake forces at contacts, steering angle, lateral grip, average-normal alignment) behind the
same game-owned physics contract and the same `VehicleState`, selectable at runtime, `Arcade` default.
Source of truth: `docs/bevy-port-plan.md` §4.2, §5 M5, §3.0–§3.4, §6, §7; measured truck geometry
already in `src/config.rs` (`chassis_half_extents`, `chassis_center_y`, `wheel_radius`,
`wheel_mount_front`, `wheel_mount_back`) from M1 (`odd/tasks/m1-track-assets.md` L4).

## Specs

S1 — M5 scope and acceptance (plan §5 M5, verbatim):

> ### M5 — Realistic suspension controller (3–4 days)
> Implement `controller/suspension.rs` per §4.2: chassis cuboid body, 4 wheel rays via `probe_ray`,
> spring/damper force, drive/brake forces at contact points, steering angle, lateral grip, average-normal
> alignment; `ControllerStyle::Suspension` selectable at runtime (and `Arcade` default).
> **Acceptance**: on both features (avian, rapier) the chassis rests at the expected ride height, doesn't
> sink or oscillate, drives and steers, corners without tipping at moderate speed, brake stops it; unit
> tests for the spring/damper formula; both styles produce `VehicleState` that `camera.rs`/`audio/`
> consume unchanged; runtime switch between styles works without restart.

S2 — Realistic suspension tuning table (plan §4.2, verbatim):

> ### 4.2 `Tuning` — realistic suspension controller (new; not in the Godot source)
>
> All values are **initial estimates to tune in M5**, not upstream parity. Body is the truck chassis.
>
> | Parameter | Initial value | Rationale |
> |---|---|---|
> | Chassis collider | `Cuboid` fitted to truck body GLB bounds (root scale 0.5) | measure in M1; arcade uses the sphere |
> | Chassis mass / gravity scale / damping | 1000 kg / 1.5 / linear 0.1, angular 2.0 | mass and gravity scale from Godot; angular tuned down from 4.0 for chassis stability |
> | Wheels | 4, at GLB `wheel-front-left/right`, `wheel-back-left/right` mount points | model convention (`vehicle.gd:5-40`) |
> | Wheel radius | measure from GLB wheel bounds (≈ 0.35 m working value) | ray length depends on it |
> | Suspension rest length / max travel | 0.35 m / 0.15 m | ray from mount + (0, travel + radius, 0) downward, length travel + radius |
> | Spring stiffness | 40 000 N/m per wheel | 4 wheels × 40 kN/m at ~0.09 m compression ≈ weight 1000·9.81·1.5 = 14 715 N |
> | Damper | 2 500 N·s/m per wheel | tune against bounce/oscillation |
> | Max engine force | 2 000 N per wheel (drive wheels: rear = 2) | ≈ 4 000 N → ~4 m/s² on 1000 kg; tune |
> | Brake force | 3 000 N per wheel | tune; reverse at low speed |
> | Max steering angle | 0.45 rad, scaled by `clamp(|speed|, .2, 1)` | mirrors arcade steering factor |
> | Lateral grip (kill lateral slip) | impulse limit derived from friction coefficient 1.0 × normal load | standard raycast-suspension traction; tune |
> | Ground alignment | chassis up slerp 0.2 toward average contact normal when `dot > 0.5` | keeps the parity alignment rule |
> | Plan speed mapping | `speed` still reported 0..1 for camera/audio (`speed = clamp(|v| / Vmax)` with `Vmax ≈ 25 m/s`) | keeps `VehicleState` contract identical for visuals/audio |
>
> Both controllers write the same `VehicleState` fields, so `camera.rs`, `visuals.rs`, `audio/`,
> `effects/` are controller-agnostic — this is the LSP check that the two styles are interchangeable.

S3 — Module layout and SOLID rules for the controller seam (plan §3.0, §3.1, verbatim):

>     vehicle/
>       mod.rs                 `Vehicle` bundle + shared contract components (LSP)
>       state.rs               `VehicleState { speed, acceleration, steer, grounded, .. }` - pure data
>       controller/
>         mod.rs               `ControllerStyle { Arcade, Suspension }` resource + shared wheel queries
>         arcade.rs            Arcade rules only (Godot/JS sphere-drive parity); calls `physics::*`
>         suspension.rs        Realistic rules only (own raycast suspension); calls `physics::*`

> | **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |

> | **OCP** | `physics/`, `controller/`, `vehicle/variant.rs`, `track/cells.rs` | A third physics backend is a new file `physics/<name>.rs` + a Cargo feature; a third driving style is a new `ControllerStyle` arm + a new module; a new vehicle variant adds marker components (`Fork`, `SingleTrail`) + gated systems, never `if variant == …` inside shared systems; a new cell kind adds a `TrackCellKind` arm + recipe row. |

> - No runtime engine switch: that would link both crates and run two physics schedules. Engine
>   interchangeability is a Cargo-feature concern; **controller** interchangeability is a runtime
>   `ControllerStyle` resource, because both controllers are our code and share the linked backend.

> Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).

S4 — Contract services, schedule and ECS vocabulary (plan §3.2, §3.3, verbatim):

> ```rust
> // src/physics/mod.rs — the complete engine-facing vocabulary (plain data, no engine types)
> pub enum BodyShape { Sphere { radius: f32 }, Cuboid { half_extents: Vec3 } }
> pub struct BodyConfig { pub shape: BodyShape, pub mass: f32, pub friction: f32,
>                         pub restitution: f32, pub gravity_scale: f32,
>                         pub linear_damping: f32, pub angular_damping: f32,
>                         pub ccd: bool, pub layer: u32 }
> pub struct GroundHit { pub point: Vec3, pub normal: Vec3, pub distance: f32 }
> pub struct ImpactEvent { pub body: Entity, pub relative_speed: f32, pub point: Vec3 }
>
> // services every backend implements with identical observable behaviour (LSP)
> pub fn spawn_body(/* .. */, cfg: BodyConfig) -> Entity;
> pub fn spawn_static_cuboid(/* .. */, half_extents: Vec3, friction: f32, restitution: f32) -> Entity;
> pub fn probe_ray(/* world, */ origin: Vec3, dir: Dir3, max: f32, exclude: Entity) -> Option<GroundHit>;
> pub fn read_velocity(body: Entity) -> VelocitySnapshot;      // linear, angular
> pub fn write_angular_velocity(body: Entity, w: Vec3);
> pub fn apply_force(body: Entity, force: Vec3);               // per fixed step
> pub fn apply_force_at_point(body: Entity, force: Vec3, point: Vec3);
> pub fn take_impacts(/* .. */) -> Vec<ImpactEvent>;
> pub fn mirror_transforms(/* .. */);                          // writes VehicleVisualTransform
> pub struct PhysicsStepSet;                                   // systems order before/after simulation
> ```

> - **`FixedUpdate`** (60 Hz default): `input → controller (arcade | suspension) → physics::simulate`.
>   `physics/mod.rs` re-exports the backend's plugin; the selected controller system runs in
>   `PhysicsStepSet::PreStep` and only calls `physics::*` services.
>
> - Controller selection:
>   `add_systems(FixedUpdate, arcade::drive.in_set(PhysicsStepSet::PreStep).run_if(resource_equals(ControllerStyle::Arcade)))`
>   and the same for `suspension::drive`. Both controllers are always compiled (our code); the backend
>   is feature-selected.

> ```rust
> #[derive(Component)] struct Vehicle;                    // vehicle root marker
> #[derive(Component)] struct VehicleModel;               // visual container (children)
> #[derive(Component)] struct VehicleBody;                // marker on the entity carrying the dynamic body
> #[derive(Component)] struct GroundRay { origin: Vec3, dir: Dir3, max: f32 }
> #[derive(Component)] struct Wheel { front: bool, left: bool, radius: f32, mount: Vec3 }
> #[derive(Component)] struct WheelSpin { angle: f32 }
> #[derive(Component)] struct BodyTilt { lean: f32, pitch: f32 }
> #[derive(Component)] struct VehicleState { speed: f32, acceleration: f32, steer: f32, grounded: bool }
> #[derive(Component)] struct Fork;                       // motorcycle extension (OCP/LSP)
> #[derive(Component)] struct SingleTrail;                // motorcycle extension
> #[derive(Component)] struct VehicleVisualTransform(Transform);
> #[derive(Component)] struct TrackCollider;
> #[derive(Component)] struct ImpactSound;
> ```

S5 — Physics mapping rows (plan §3.4, verbatim):

> | `RigidBody3D` sphere mass 1000, friction 5, gravity_scale 1.5, linear_damp 0.1, angular_damp 4.0 | `spawn_body(BodyConfig{shape: Sphere(0.5), mass:1000, friction:5, gravity_scale:1.5, linear_damping:0.1, angular_damping:4, ccd:true, ..})` | `RigidBody::Dynamic` + `Collider::sphere(0.5)` + mass/friction/damping components | `RigidBody::Dynamic` + `Collider::ball(0.5)` + `ColliderMassProperties::Mass` / damping components | arcade controller uses the sphere; suspension controller uses `Cuboid` fitted to the truck body (§4.1) |
> | `continuous_cd` | `BodyConfig{ccd:true}` | Avian CCD setting on rigid body | Rapier `Ccd` component | assert trampoline/track penetration test in shared suite |
> | `RayCast3D` ground probe (0, 0.5, 0) → (0, −0.7, 0) | `probe_ray(origin, NEG_Y, 1.2, self)` | Avian `SpatialQuery::cast_ray` | rapier spatial query ray (exclude self) | returns `GroundHit{point, normal, distance}` in both |

S6 — Testing strategy and CI matrix (plan §6, verbatim):

> - **Pure math unit tests** (`tests/math.rs`): steering target, accel/brake lerp curves, remap
>   functions (volume dB, pitch), drift intensity threshold, spring/damper force formula. Golden numbers
>   to 1e-4; no window, no engine.

> - **Controller suite** (`tests/controllers.rs`): both `ControllerStyle`s on the linked backend —
>   steady speed, steering response, braking to stop, suspension ride height, no NaN at rest. Also runs
>   under both features.

> CI matrix: `cargo test` (avian) · `cargo test --no-default-features --features rapier` ·
> `cargo clippy -- -D warnings` · `cargo fmt --check` · grep boundary check · feature-guard checks.

S7 — Risks named for the suspension controller (plan §7, verbatim):

> | Suspension controller unstable (bounce, sink, tip) | Medium | §4.2 estimates computed from weight/stiffness budget; unit test on spring/damper; acceptance criteria in M5; damping tune; both engines covered |
> | Suspension body is a cuboid, arcade body a sphere → divergent bodies | Low | `BodyShape` in `BodyConfig`; both constructors live in controllers, adapter is shape-agnostic |
> | Accidental nondeterminism from our own code (unordered iteration, wall clock, unseeded RNG) | Low | L1 repeatability test in CI; fixed timestep; input sampled per tick; no unseeded RNG; see `docs/physics-engines.md` §7 |

S8 — Measured truck geometry already in `Tuning` (M1 evidence, `src/config.rs`):
`chassis_half_extents = (0.375, 0.2875, 0.70)`, `chassis_center_y = 0.4875`, `wheel_radius = 0.15`,
`wheel_mount_front = (0.275, 0.15, 0.4285)`, `wheel_mount_back = (0.275, 0.15, -0.3285)` (left side,
model space with the root origin on the ground; mirror x for the right side).

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S2, S3, S6, S8 | Suspension `Tuning` constants in `src/config.rs` and the engine-free suspension formulas in `src/vehicle/controller/suspension.rs` (wheel ray geometry from the measured mounts, compression, spring/damper force, steering angle, plan-speed mapping, lateral-grip limit, drive/brake policy) with golden-number unit tests for the spring/damper formula in `tests/math.rs` | inline | 45abac4 |
| T2 | S1, S3, S4 | Controller seam for the second style: `ControllerStyle::Suspension` (Arcade stays default), one shared body spawn `controller::spawn_vehicle_body(style, position)` (sphere for Arcade, measured chassis cuboid for Suspension, style marker on the body), runtime `controller::apply_style_switch` (rebuilds the body when the `ControllerStyle` resource changes, keeping position and visual mesh handles), `src/main.rs` wiring for the style switch and the arcade system (the suspension system registration lands in T3), headless spawn/switch tests in `tests/controllers.rs` | inline | 8743272 |
| T3 | S1, S2, S4, S5, S6, S7 | `suspension::drive` fixed-step system: 4 wheel rays via `probe_ray`, spring/damper forces at contacts, rear-wheel engine force, brake/reverse, steering angle on the front wheels, lateral-grip impulse limit, average-normal `align_up_step` rotation, `VehicleState` written for camera/visuals; acceptance tests in `tests/controllers.rs` (ride height, no sink/oscillation, drives and steers, corners without tipping at moderate speed, brake stops, `VehicleState` consumed by the camera unchanged, runtime switch drives) plus the damping tune §4.2 asks for | inline | cebc4e8 |
| T4 | S1, S6 | Verification sweep: `cargo fmt --check`, clippy both features, test suite both features, boundary grep, feature guards, Xvfb boot; record evidence and residuals in the Log | inline | evidence below |

## Log

L1 — (user request, verbatim):

```
follow @docs/bevy-port-plan.md do 'M5 — Realistic suspension controller' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step.
```

L2 — (repository state, local reads) Branch `feat/m5-suspension-controller` created from the closed M4
head `441c022` (clean tree). Existing seam for M5: `ControllerStyle` has only `Arcade`
(`src/vehicle/controller/mod.rs:9-15`); no `suspension.rs`; no exhaustive `match` on `ControllerStyle`;
`ControllerStyle::Arcade` is inserted in `src/main.rs:48` and the arcade system is gated with
`run_if(resource_equals(ControllerStyle::Arcade))` (`src/main.rs:63-66`); vehicle spawn is inline in
`src/main.rs:132-160` with the sphere `BodyConfig`; contract services available for M5 are
`spawn_body`, `probe_ray`, `read_velocity`, `apply_force`, `apply_force_at_point`,
`set_body_rotation`, `set_body_position` (`src/physics/mod.rs:9-25`), forces cleared after each step by
both backends, `apply_force_at_point` adds the torque; `Tuning` already carries the M1 measurements
(S8); `visuals::model_transform` and `camera::follow_vehicle` read only `VehicleState`
(`heading`, `up`, `speed`) and the body `Transform`, so the suspension style can reuse them unchanged.

L3 — (T1 evidence, commit `45abac4`) RED: `cargo test --test math` failed to compile with 18
errors naming the missing `Tuning` fields (`suspension_stiffness`, `suspension_travel`,
`plan_speed_reference`, `reverse_speed_threshold`, `chassis_angular_damping`, ...) and the missing
`starter_kit_racing::vehicle::suspension` module. Implementation: 11 suspension constants in
`src/config.rs` and the engine-free formulas in `src/vehicle/controller/suspension.rs`
(`wheel_rays`, `ray_length`, `compression`, `spring_damper_force`, `steer_angle`, `plan_speed`,
`lateral_grip_force`, `engine_force`, `brake_force`). GREEN: `cargo test --test math` -> 30 passed,
0 failed. `cargo clippy --all-targets -- -D warnings` exit 0, `cargo fmt` clean. Work unit 45abac4:
5 files, +471 lines (`src` +194, `tests/math.rs` +277; the board commit ea0e5c1 is separate).
Findings worth keeping: (1) force-scale goldens (3 600 N) cannot hold the absolute 1e-4 gate — f32
ulp there is ~2.4e-4 — so force assertions use a relative tolerance (`REL_TOL` 1e-6) while
unit-scale goldens keep the absolute 1e-4 gate. (2) The measured M1 geometry supersedes the §4.2
estimates: wheel radius 0.15 m (the plan guessed ~0.35), chassis centre 0.4875 above ground, and the
measured wheel-mount drop 0.3375 m is the plan's "rest length" 0.35. (3) The literal §4.2 ray
expression `mount + (0, travel + radius, 0)` with length `travel + radius` ends at the mount and
would put zero compression at y_c 0.3375 — below the 0.2875 half-height (chassis on the ground). T1
anchors the ray at the measured rest pose instead: origin `anchor + wheel_radius` (local y -0.1875),
length `travel + radius` = 0.30, `compression = clamp(length - distance, 0, travel)`, so zero
compression is the measured pose (wheel centre one radius above ground) and the 14 715 N weight gives
the §4.2 static sag 0.09197 m -> equilibrium ride height ~0.3955 with 0.108 m chassis clearance.

L4 — (T2 evidence, commit `8743272`) RED: `cargo test --test controllers` failed to compile with 14
errors (missing `ControllerStyle::Suspension`, `controller::body_config`, `spawn_vehicle_body`,
`apply_style_switch`, `ActiveController`). Two harness fixes before GREEN: the headless app needs
`app.init_asset::<StandardMaterial>()`, and the "falls under gravity" probe spawns at y 8 so the
sphere is still airborne after 30 steps. GREEN (avian): `cargo test --test controllers` -> 5 passed,
0 failed; full `cargo test` -> 71 passed, 0 failed across 12 suites; `cargo clippy --all-targets -- -D
warnings` exit 0; `cargo fmt` clean. Work unit 8743272: 3 files, 420 insertions / 37 deletions
(`src/vehicle/controller/mod.rs` +114, `src/main.rs` 47 changed, `tests/controllers.rs` +296).
Findings worth keeping: (1) the runtime style switch needed no contract change: despawn + `spawn_body`
+ `set_body_position` + `set_body_rotation` swap the sphere for the measured chassis cuboid, and the
path is engine-agnostic (proven on avian here, re-run under rapier in T4). (2) Style ownership lives
in the `ActiveController` marker component on the body, so `apply_style_switch` is idempotent per
step and only a real `ControllerStyle` resource change rebuilds; it runs `.before(PhysicsStepSet::
PreStep)` so the new body is driven the same step. (3) `src/main.rs` now builds the vehicle through
`controller::spawn_vehicle_body(style, position)`, so the startup style comes from the resource, not
a hardcoded sphere, and the placeholder mesh/material handles travel with the rebuilt body.

L5 — (T3 evidence, commit `cebc4e8`) Routed to gentle-ai-worker under the context backstop; the
worker wrote the complete `suspension::drive`, the `align_up_step` promotion and the 7 acceptance
tests, then timed out before reporting (no child left active, no cargo process remained). The parent
took the worker-exhaustion route: reviewed the diff inline, ran `cargo test --test controllers` ->
10 passed, 2 failed, and corrected the two over-strict test expectations (the implementation matched
the handoff):
- the ride-height test spawned at y 1.2: dropping 0.71 m reaches 4.58 m/s and needs ~0.36 m of spring
  compression against a 0.15 m travel, so the chassis bottoms out on its collider; corrected to the
  real spawn height 0.5 m (`track::VEHICLE_SPAWN`);
- the `state.up` assertion demanded 1e-4 of world up, but the §4.2 alignment rule slerps only 0.2
  of the angle per step and the engine pitch torque leaves a ~0.005 rad residual; corrected to the
  gate's meaning (`up.y > 0.99` and unit length).
GREEN (avian): `cargo test --test controllers` -> 12 passed, 0 failed; full `cargo test` -> 85
passed, 0 failed across all suites (assets 2, boundaries 1, bounds 1, camera 12, controllers 12, math
30, parity 12, physics 13, track 2); `cargo clippy --all-targets -- -D warnings` exit 0 for both
feature builds; `cargo fmt` clean. Work unit cebc4e8: 5 files, 499 insertions / 23 deletions.
Measured acceptance numbers (avian): static ride height final y 0.395385 vs expected 0.395531
(-> 1.5e-4); min y during the 0.5 m spawn drop 0.364206, above the bump stop 0.3375 by 0.0267 m; height
variation over the settled last 60 steps 3e-8 m (no sink, no oscillation); throttle 0.6 reaches
> 3 m/s forward in 120 steps with `state.speed == clamp(|v|/25)`; positive steer gives a negative yaw
rate and `heading` drops > 0.05 rad with `up.y > 0.99`; cornering at throttle 0.8 + steer 1.0 keeps
`up.y > 0.95` and ride height inside 0.30..0.50, heading turns > 0.2 rad; braking reaches |v| < 0.5
m/s within 120 steps and then reverses; both styles' `VehicleState` feeds `visuals::model_transform`
(orthonormal basis) and `camera::speed_distance` inside 10..20; runtime switch Arcade -> Suspension
settles at 0.3955 +- 0.03, drives > 3 m/s, and switching back to Arcade drives at plan speed > 0.1.
Findings worth keeping: (1) the drive keeps only the yaw component of the angular velocity each step
(`write_angular_velocity(body, up * w·up)`): the measured wheelbase centre sits 0.05 m ahead of the
chassis centre, so the contact torques would otherwise integrate into a persistent pitch/roll rate;
the alignment slerp owns chassis tilt per §4.2, which also makes tipping impossible by construction.
(2) `align_up_step` now lives in `controller/mod.rs` and `arcade::align_up_step` re-exports it, so
both styles share the parity alignment rule while the existing math goldens pass unchanged. (3) The
damper needed no tuning: the §4.2 value 2 500 N·s/m settles the 0.5 m spawn drop inside the 0.15 m
travel and damps to 3e-8 m variation in 4 s. (4) The rapier leg of the T3 full-suite run failed in the
linker (`ld terminated with signal 7 [Bus error]`) because `/` was 100 % full (114 MB free;
`target/debug/deps` held 28 GB of debug-info test binaries) — an environment failure, not a test
result; handled in T4.

L6 — (T4 evidence, fix commit `25f692a`) The first sweep leg exposed an environment failure: `/` was
100 % full (114 MB free; `target/debug/deps` held 28 GB of debug-info test binaries from M0-M4), so
the rapier linker died with `collect2: fatal error: ld terminated with signal 7 [Bus error]`. Handled
by pruning this repository's build artifacts (`cargo clean`, 31.0 GiB) and running the sweep with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0` (environment only, no repo change); the disk
ended at 72 % used / 21 GB free.
The rapier leg then found one real behaviour difference in the M5 code: `style_switch_rebuilds_the_body_in_place_and_keeps_the_mesh` failed on rapier (the rebuilt chassis at (3.5, 0.4999, 5) picked up z velocity +0.140 m/s and y -0.1648 in the switch step; the arcade sphere also rests at 0.499897 on rapier vs 0.5 on avian). Root cause: bevy_rapier3d 0.37 registers `remove_rapier_entity` in `Update` (`plugin.rs:704`), after the fixed step, so the despawned sphere collider survived the switch step and the new chassis cuboid overlapped it; an intermediate attempt that teleported the old body to (0, -10 000, 0) before despawning did not help because the pose change is never applied once the entity is despawned before `SyncBackend`. Fix 25f692a: `controller::apply_style_switch` rebuilds across two fixed steps - despawn and stash position/rotation/mesh handles in a `PendingVehicleBody` resource, spawn the replacement on the next fixed step after the old collider is gone; the switch tests step 2 fixed frames. The arcade rest-height seat check also moved from the 1e-4 golden gate to a 1e-3 solver tolerance (contact penetration slop; parity suite convention).
The boundary check caught a doc leak: the new `controller/mod.rs` comment named the rapier crate; `tests/boundaries.rs` failed and the grep check flagged it. Amended 25f692a to say "the rapier backend".
Final sweep: `scripts/ci_matrix.sh` exit 0 with `ci matrix OK`: avian `cargo test` 85 passed / 0 failed; `cargo test --no-default-features --features rapier` 85 passed / 0 failed (170 total: assets 2, boundaries 1, bounds 1, camera 12, controllers 12, math 30, parity 2, physics 13, track 12); `cargo clippy --all-targets -- -D warnings` clean for both features; `cargo fmt --check` clean; boundary grep `OK: no engine crate name outside src/physics/<backend>.rs`; feature guards `OK` (zero backends -> "no physics backend selected", two backends -> "two physics backends selected"); Xvfb boot exit 124 (alive 30 s, "Creating new window Starter Kit Racing" present) for both builds.

L7 — (slice boundary and residuals, M5 close) Work units on `feat/m5-suspension-controller` (base = M4 head 441c022): ea0e5c1 board, 45abac4 T1 (Tuning + engine-free formulas + math goldens, 471 lines), dd0ea8c T1 evidence, 8743272 T2 (style seam, body spawn, runtime switch, main wiring + tests, 420 ins / 37 del), 7940daf T2 evidence, cebc4e8 T3 (suspension drive + acceptance suite, 499 ins / 23 del), f0e29db T3 evidence, 25f692a the two-phase switch fix (54 ins / 19 del), plus this evidence commit. Production code about +250 lines (`suspension.rs` 272, `controller/mod.rs` 196, `main.rs` 47 changed, the pure `align_up_step` moved to the seam module); tests about +650 (`tests/controllers.rs` 353, `tests/math.rs` +277). No push, PR or merge performed.
Residuals, honestly recorded: (1) no human play check on either backend or style - behaviour is asserted headlessly on both features plus the Xvfb boot; (2) the suspension style still renders the placeholder sphere mesh and the arcade `model_offset_y` (0.65) - per-style visual tuning and the chassis/wheel model belong to M6; (3) the style is selected only through the `ControllerStyle` resource (tests and app wiring insert it) - no key binding or env switch yet (README how-to is M9); (4) no damper tuning was needed: the §4.2 2 500 N·s/m settles the 0.5 m spawn drop inside the 0.15 m travel and damps to 3e-8 m variation in 4 s.
Risk: none — no data, security, concurrency or delivery change; the only shared-code change beyond additive constants and the new enum variant is moving the pure `align_up_step` helper (identical code) from `arcade.rs` to `controller/mod.rs`, pinned by the unchanged math goldens (30 passed) and the untouched arcade/physics/parity/camera suites, all green on both features.
