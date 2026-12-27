# Bevy port plan — Starter Kit Racing (Godot → pure Rust)

**Superseded by `docs/macroquad-port-plan.md`** (the Bevy runtime was replaced by macroquad
0.4.16 + standalone rapier3d 0.36.1 in migration slices R0–R9). This document stays as the
historical record of the Bevy implementation landed through M8.

Status: superseded (historical record; Bevy 0.20.1 implementation landed through M8)
Source of truth: `origin/kit-Racing-godot/` (Godot 4.6, 196-line `vehicle.gd`, built-in physics on the Jolt backend)
Reference implementation: `origin/kit-Racing-js/` (three.js + crashcat 0.0.3 imported from esm.sh, 13 JS modules)
Physics decision: **dependency only, interchangeable backends** — one physics crate linked per build
(`avian3d` or `bevy_rapier3d`), selected by Cargo feature; both driving styles (arcade, realistic) ship
as interchangeable game controllers. No physics engine is authored, vendored or ported here
(see `docs/physics-engines.md`). Determinism: **L1 only** — no engine `enhanced-determinism` feature
enabled (see `docs/physics-engines.md` §7)
Target baseline: **Bevy 0.20.1** (Dec 2026), `avian3d` 0.8 (default feature) / `bevy_rapier3d` 0.37

---

## 1. Goal

Port the Godot racing starter kit to **pure Rust on Bevy**: same starter-kit scope, no physics engine
owned, with two swappable seams.

1. **Parity** with the Godot version — the delivery: track grid, arcade vehicle, camera, smoke/skid,
   audio, impact sound.
2. **Dependency-only physics** (upstream pattern): Godot used its engine's built-in physics on the Jolt
   backend (`project.godot:75-77`); the JS port imported crashcat 0.0.3 (`index.html:35`). Neither ships
   physics code. The Bevy port declares physics crates in `Cargo.toml` and keeps zero physics code in
   `src/` outside `src/physics/` adapters.
3. **Two orthogonal seams (human decision)** — see §3.0:
   - **Engine seam:** `avian3d` (default) and `bevy_rapier3d` (feature `rapier`) are interchangeable
     backends behind one game-owned contract; each build links exactly one crate.
   - **Controller seam:** *arcade* (Godot/JS sphere-drive parity) and *realistic* (our own raycast
     suspension model) are interchangeable `ControllerStyle`s, both implemented on top of the same
     contract, so every engine/style combination works (4 combinations).
4. **Bevy-native shape**: ECS components and systems, asset pipeline via `bevy_asset`, fixed-timestep
   physics, no scripting layer, no Godot runtime, no JS.
5. **JS extras in the first delivery** (human decision): map codec, lap timer, drift marks, procedural
   engine synth, keyboard/gamepad/touch input (`js/Controls.js`).

Settled naming and defaults: crate **`starter_kit_racing`** (Rust snake_case convention); default
controller style **`Arcade`**; determinism **L1 only** (no engine `enhanced-determinism` feature).

Non-goals: netcode, replay/ghosts, a full track editor UI, and — explicitly — authoring or porting a
physics engine.

---

## 2. What the game is (from the source map)

| Area | Godot source | JS reference |
|---|---|---|
| Main scene | `scenes/main.tscn` — `Main`, WorldEnvironment, 60×60 ground box, `View` + `Camera` (fov 40, far 60), `Sun` DirectionalLight, `GridMap` (cell 9.99, scale 0.75, y −0.5), 3 static NPC trucks, `Vehicle` instance at (3.5, 0, 5) | `js/main.js`, `js/Track.js`, `js/Camera.js` |
| Vehicle physics | `RigidBody3D` sphere, y 0.5, mass 1000, friction 5, gravity_scale 1.5, continuous_cd, contact monitor, linear_damp 0.1, angular_damp 4.0 | crashcat dynamic sphere, r 0.5, restitution 0.1, `MotionQuality.LINEAR_CAST` (`js/Physics.js:123-138`) |
| Driving | `scripts/vehicle.gd` — steer target from `-input.x * clamp(|speed|, .2, 1) * 4`, angular-speed lerp `delta*4`, drive torque `sphere.angular_velocity += model.basis.x * speed * 100 * delta` (:51-119) | `js/Vehicle.js:120-190` — same idea, `MAX_SPEED 1.5`, quadratic accel term |
| Grounding | `RayCast3D` from (0, 0.5, 0) to (0, −0.7, 0); on land: `body.position = (0, 0.1, 0)`; align model to surface normal when `normal·up > 0.5` (:63-79) | no raycast; align to world up if `up·up > 0.5` (`js/Vehicle.js:148-155`) |
| Body/wheels | `effect_body` lean/pitch/roll, `effect_wheels` spin + front yaw | `js/Vehicle.js:212-281` |
| Effects | `TrailLeft`/`TrailRight` GPUParticles3D (32, life 0.5, fixed 60 fps, smoke quad), drift threshold 0.25 | `js/Particles.js` (threshold 0.7), `js/DriftMarks.js` (persistent ribbons) |
| Audio | 3 `AudioStreamPlayer3D` (`skid.ogg`, `engine.ogg`, `impact.ogg`) with volume/pitch remaps | `js/Audio.js` (429 lines, 3-gear model, distance lowpass/IR), `js/EngineWorklet.js` (4-cyl synth), `js/ImpactSound.js` (procedural) |
| Camera | `scripts/view.gd` — lerp position to vehicle, `camera.z` remap 0..1 → 10..20 | `js/Camera.js` — deadzone radius 5, lead 3, smoothing 2, offset ≈ (9.27, 9.18, 9.27) |
| Motorcycle | `scripts/vehicle-motorcycle.gd` extends `Vehicle`, fork/lean variant, `engine-motorcycle.ogg`, one trail | not ported separately |
| Track data | GridMap `cells` packed data + `mesh-library.tres` (ArrayMesh + `ConcavePolygonShape3D` for straight/corner/finish) | `js/Track.js` `TRACK_CELLS` (16 cells) + codec; `editor.html` standalone grid editor |
| Extras | none | `js/LapTimer.js` (localStorage), `js/DriftMarks.js`, `editor.html` |

Assets inventory (copy from Godot): **13 GLB** (track-straight/corner/bump/finish/tents, 4 trucks,
motorcycle, decoration-empty/forest/tents), 2 reference FBX (collision), `models/Textures/colormap.png`,
`sprites/smoke.png`, 4 OGG (`engine`, `engine-motorcycle`, `impact`, `skid`).

Notes:
- Vehicle GLBs are imported with `root_scale = 0.5`; the JS loader and `CLAUDE.md` confirm the same
  convention. Track/decor scale is 1.0.
- Godot `mesh-library.tres` embeds `track-ramp` without a `track-bump` entry; JS `TRACK_CELLS` skips
  `track-bump`. Treat track cell types as data (`TrackCellKind`) and support bump as optional.
- The `bounce` input action (Space) exists in `project.godot` but is never read.
- `Physics.js` restitution 0.1 differs from Godot's vehicle PhysicsMaterial (no bounce specified).

---

## 3. Target architecture (Bevy)

### 3.0 SOLID principles applied to the port

The upstream pattern is already Dependency Inversion in spirit: physics is a dependency of the
platform, never project code (see `docs/physics-engines.md` §1). The two seams chosen by the human —
**engine** (`avian3d` | `bevy_rapier3d`) and **controller** (arcade | realistic suspension) — are
independent axes. SOLID keeps them independent: the engine seam is compile-time, the controller seam
is a game resource, and nothing in game code knows either a crate type or a driving style.

| Principle | Where it lives | Rule enforced in this plan |
|---|---|---|
| **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |
| **OCP** | `physics/`, `controller/`, `vehicle/variant.rs`, `track/cells.rs` | A third physics backend is a new file `physics/<name>.rs` + a Cargo feature; a third driving style is a new `ControllerStyle` arm + a new module; a new vehicle variant adds marker components (`Fork`, `SingleTrail`) + gated systems, never `if variant == …` inside shared systems; a new cell kind adds a `TrackCellKind` arm + recipe row. |
| **LSP** | two contracts | **(a) Backend contract:** both backends expose identical observable behaviour for every service (`spawn_body`, `probe_ray`, `apply_drive`, `read_velocity`, `take_impacts`, `mirror_transforms`), proven by running **one shared test suite under both features**. **(b) Vehicle contract:** truck and motorcycle share `VehicleBody`, `GroundRay`, `VehicleInput`, `VehicleState`; the motorcycle only extends it. **(c) Controller contract:** arcade and suspension controllers satisfy the same invariants (given `VehicleInput`, they produce `VehicleState` and drive the body only through contract services). |
| **ISP** | contract surface + components | `physics/mod.rs` exposes a short list of plain-data types (`BodyConfig`, `BodyShape`, `GroundHit`, `ImpactEvent`) and service functions — no god trait, no leak of engine handle types. Components stay small: `VehicleModel`, `Wheel`, `WheelSpin`, `BodyTilt`, `GroundRay`, `Fork`. Each system queries exactly what it uses. |
| **DIP** | `src/physics/` | Game logic depends on the `physics::*` contract and our components (`VehicleState`, `ImpactEvent`, `ControllerStyle`), never on a crate's types. Only `src/physics/avian.rs` may name `avian3d`; only `src/physics/rapier.rs` may name `bevy_rapier3d` (CI grep check). High-level rules call our services; the crate is plugged in by re-export under a Cargo feature. |

**Deliberate non-goals (pushback kept honest):**
- No `trait PhysicsBackend` with dynamic dispatch: the backend is chosen at **compile time** by a
  Cargo feature; `physics/mod.rs` re-exports exactly one implementation module, so game code calls
  `physics::apply_drive(...)` with zero indirection and zero `dyn`.
- No runtime engine switch: that would link both crates and run two physics schedules. Engine
  interchangeability is a Cargo-feature concern; **controller** interchangeability is a runtime
  `ControllerStyle` resource, because both controllers are our code and share the linked backend.

### 3.1 Workspace layout

Single crate **`starter_kit_racing`** (binary + lib; package name `starter_kit_racing`, Rust snake_case
convention), no workspace split at this size.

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

```
src/
  main.rs                  App wiring, plugins, states, schedule ordering only
  config.rs                `Tuning` resource: every gameplay constant (§4 tables) - no logic
  physics/
    mod.rs                 CONTRACT: BodyConfig/BodyShape, GroundHit, ImpactEvent, physics service
                           function signatures, PhysicsStepSet, feature guards (compile_error! if 0 or
                           2 backends), `pub use <backend>::*` under cfg(feature). Names NO crate type.
    avian.rs               IMPL 1 (feature "avian"): the only file importing avian3d
    rapier.rs              IMPL 2 (feature "rapier"): the only file importing bevy_rapier3d
  input.rs                 Devices -> `VehicleInput` (deadzone 0.5); no vehicle or physics knowledge
  vehicle/
    mod.rs                 `Vehicle` bundle + shared contract components (LSP)
    state.rs               `VehicleState { speed, acceleration, steer, grounded, .. }` - pure data
    controller/
      mod.rs               `ControllerStyle { Arcade, Suspension }` resource + shared wheel queries
      arcade.rs            Arcade rules only (Godot/JS sphere-drive parity); calls `physics::*`
      suspension.rs        Realistic rules only (own raycast suspension); calls `physics::*`
    visuals.rs             Model offset, body tilt, wheel spin/yaw; reads state, never physics
    variant.rs             OCP: truck vs motorcycle deltas via marker components
    respawn.rs             Fall-below-track respawn (JS parity)
  track/
    mod.rs                 Grid spawn driver
    cells.rs               `TrackCellKind` + default `TRACK_CELLS` layout - pure data
    colliders.rs           Cell kind -> collider recipe; calls `physics::spawn_track_collider`
    codec.rs               Map encode/decode (serde) - first delivery (M8)
    decor.rs               Decorations + 3 static NPC trucks
  camera.rs                Follow + deadzone camera; reads state/transform only
  effects/
    smoke.rs               Pooled smoke sprites; driven by drift intensity from state
    drift_marks.rs         Persistent ribbon mesh (JS parity, first delivery M6)
  audio/
    mod.rs                 Sample playback + volume/pitch remaps; reads state
    engine_synth.rs        Procedural engine synth (JS parity, first delivery M7)
  game/
    state.rs               AppState, pause, reset
    lap_timer.rs           Lap/best timing (JS parity, first delivery M8)
  scene_assets.rs          GLB/OGG/PNG handles, colormap fix; no gameplay logic
assets/
  models/*.glb, models/textures/colormap.png, sprites/smoke.png, audio/*.ogg
tests/
  math.rs                  Steering/speed/remap unit tests (controller math, engine-free)
  physics.rs               Shared engine-contract suite, runs under BOTH features
  controllers.rs           Both ControllerStyle runs on the linked backend
```

Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).
Everything else imports `physics::*` services and our components.

### 3.2 The contracts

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

Schedules and ordering:

- **`FixedUpdate`** (60 Hz default): `input → controller (arcade | suspension) → physics::simulate`.
  `physics/mod.rs` re-exports the backend's plugin; the selected controller system runs in
  `PhysicsStepSet::PreStep` and only calls `physics::*` services.
- **`Update`**: `vehicle::visuals`, `camera`, `effects::smoke`, `drift_marks`, `audio`, `lap_timer`, UI.
  Visuals read `VehicleVisualTransform`, which `physics::mirror_transforms` writes from previous/current
  transforms — our own interpolation, not a backend feature, so both backends behave the same.
- Controller selection:
  `add_systems(FixedUpdate, arcade::drive.in_set(PhysicsStepSet::PreStep).run_if(resource_equals(ControllerStyle::Arcade)))`
  and the same for `suspension::drive`. Both controllers are always compiled (our code); the backend
  is feature-selected.
- **States**: `AppState::Menu | Driving` (minimal now).

### 3.3 ECS components (our vocabulary; an engine type never appears here)

```rust
#[derive(Component)] struct Vehicle;                    // vehicle root marker
#[derive(Component)] struct VehicleModel;               // visual container (children)
#[derive(Component)] struct VehicleBody;                // marker on the entity carrying the dynamic body
#[derive(Component)] struct GroundRay { origin: Vec3, dir: Dir3, max: f32 }
#[derive(Component)] struct Wheel { front: bool, left: bool, radius: f32, mount: Vec3 }
#[derive(Component)] struct WheelSpin { angle: f32 }
#[derive(Component)] struct BodyTilt { lean: f32, pitch: f32 }
#[derive(Component)] struct VehicleState { speed: f32, acceleration: f32, steer: f32, grounded: bool }
#[derive(Component)] struct Fork;                       // motorcycle extension (OCP/LSP)
#[derive(Component)] struct SingleTrail;                // motorcycle extension
#[derive(Component)] struct VehicleVisualTransform(Transform);
#[derive(Component)] struct TrackCollider;
#[derive(Component)] struct ImpactSound;
```

Resources: `VehicleInput { throttle, steer }`, `Tuning` (§4), `ControllerStyle` (§3.2),
`AssetHandles`, `LapTimer`, `EngineAudioState`.

### 3.4 Physics mapping — adapter-internal (same numbers, two engines)

| Godot | Contract call | Avian backend (`physics/avian.rs`) | Rapier backend (`physics/rapier.rs`) | Notes |
|---|---|---|---|---|
| `RigidBody3D` sphere mass 1000, friction 5, gravity_scale 1.5, linear_damp 0.1, angular_damp 4.0 | `spawn_body(BodyConfig{shape: Sphere(0.5), mass:1000, friction:5, gravity_scale:1.5, linear_damping:0.1, angular_damping:4, ccd:true, ..})` | `RigidBody::Dynamic` + `Collider::sphere(0.5)` + mass/friction/damping components | `RigidBody::Dynamic` + `Collider::ball(0.5)` + `ColliderMassProperties::Mass` / damping components | arcade controller uses the sphere; suspension controller uses `Cuboid` fitted to the truck body (§4.1) |
| `continuous_cd` | `BodyConfig{ccd:true}` | Avian CCD setting on rigid body | Rapier `Ccd` component | assert trampoline/track penetration test in shared suite |
| `RayCast3D` ground probe (0, 0.5, 0) → (0, −0.7, 0) | `probe_ray(origin, NEG_Y, 1.2, self)` | Avian `SpatialQuery::cast_ray` | rapier spatial query ray (exclude self) | returns `GroundHit{point, normal, distance}` in both |
| `body_entered` signal → impact sound | `take_impacts()` → `Vec<ImpactEvent>` | Avian collision/contact event reader, `linear_velocity·basis.z` | Rapier `CollisionEvent` reader, same measure | identical `ImpactEvent`s (LSP test asserts both) |
| collision_layer 8 | `BodyConfig{layer: 8}` | Avian layers/memberships | Rapier groups | layer constants in `config.rs` |
| Static track 60×60 plane + tile `ConcavePolygonShape3D` | `spawn_static_cuboid` (now) / `spawn_static_trimesh` (later) | Avian static body + `Collider::cuboid` / `Collider::trimesh` | Rapier fixed body + `Collider::cuboid` / `Collider::trimesh` | start with cuboids (JS parity) |
| Interpolation | `mirror_transforms()` → `VehicleVisualTransform` | adapter copies transform (own lerp) | adapter copies transform (own lerp) | no reliance on either engine's interpolation feature |

### 3.5 Decided vs open

Decided (human):
- Physics is dependency-only; no engine authored or ported.
- **Engine seam:** Avian3d 0.8 (default feature) and bevy_rapier3d 0.37 (feature `rapier`) are
  interchangeable backends behind `src/physics/mod.rs`; exactly one linked per build.
- **Controller seam:** arcade (Godot/JS parity) and realistic (own raycast suspension) are both built
  and selected at runtime by `ControllerStyle`; all four combinations work. **`Arcade` is the default.**
- **JS extras are in the first delivery**: map codec, lap timer, drift marks, procedural engine synth,
  keyboard/gamepad/touch input (M6 drift marks, M7 synth, M8 codec/lap/input).
- **Crate name:** `starter_kit_racing`.
- **Determinism:** L1 only — no engine `enhanced-determinism` feature enabled; fixed timestep, per-tick
  input, ordered data, no unseeded RNG, CI repeatability test (`docs/physics-engines.md` §7).

Open: none — every decision is settled (`docs/physics-engines.md` §8).

---

## 4. Behavior to reproduce

### 4.1 `Tuning` — arcade parity (Godot values unless marked JS)

| Constant | Godot | JS reference | Bevy target |
|---|---|---|---|
| Max plan speed (target) | 1.0 (input directly) | `MAX_SPEED 1.5` | start at Godot 1.0, expose in `Tuning` |
| Accel target (forward) | `input.z`, lerp rate `delta*6` | `speed + .25*speed*|speed|`, rate `dt` | port Godot formula first; add JS curve as variant |
| Brake/reverse | brake lerp `delta*8` to 0; reverse target ½ at `delta*2` | same family | `Tuning` |
| Steering target | `-input.x * clamp(|speed|,.2,1) * 4` | same | `Tuning` |
| Steering smoothing | angular speed lerp `delta*4` | same | `Tuning` |
| Drive torque | `angular_velocity += model.basis.x * speed * 100 * delta` | `setAngularVelocity` equivalent | `Tuning::drive_torque = 100` |
| Ground ray | origin (0, 0.5, 0), target (0, −0.7, 0) | — | `GroundRay` → `probe_ray` |
| Normal alignment | if `normal·up > 0.5`: slerp 0.2 orthonormalized | align to world up if dot > 0.5 | controller + visuals split |
| Model offset | sphere pos − (0, 0.65, 0) | − 0.5 | `Tuning::model_offset_y` |
| Body lean/pitch/roll | lean `-input.x/5*speed` (rate `delta*5`); pitch `-(speed−accel)/6` (rate `delta*10`); roll = lean | same | `vehicle/visuals.rs` |
| Wheel spin/yaw | front yaw `-input.x/1.5` (rate `delta*10`); all wheels `rotation.x += accel` | same | `vehicle/visuals.rs` |
| Engine volume/pitch | volume remap `clamp(|speed|)+throttle*.5` 0..1.5 → −15..−5 dB (rate `delta*5`); pitch remap 0..1 → 0.5..3, +0.2 if throttle>.1 (rate `delta*2`) | 3-gear model, worklet | `audio/mod.rs` (samples + M7 synth, both in first delivery) |
| Skid/screech | drift `|speed−accel| + |lean|*2 > 0.25`; vol remap .25..2 → −10..0 dB (rate `delta*10`); pitch `clamp(|speed|,1,3)` (rate 0.1) | threshold 0.7 | `effects` + `audio` |
| Impact | `|linear_velocity·body.basis.z|` remap 0..6 → −20..0 dB, one-shot | procedural, 2 hardness sets | `audio` |
| Camera | `position` lerp `delta*4` to vehicle; `camera.z` remap 0..1 → 10..20 at `delta*0.5`; fov 40, far 60 | deadzone 5, lead 3, smoothing 2, offset ≈16 @ 45°/35° | `camera.rs` (Godot parity first, deadzone optional) |
| Track cell | 9.99 m, GridMap scale .75, y −0.5 | `CELL_SIZE` 9.99, walls x ±4.75 half .25, corner arcs 8 outer / 3 inner, r_outer `2*CELL_HALF − .25` | `track/cells.rs` + `colliders.rs` |
| Gravity | 9.81 | −9.81 | `Tuning::gravity` |

### 4.2 `Tuning` — realistic suspension controller (new; not in the Godot source)

All values are **initial estimates to tune in M5**, not upstream parity. Body is the truck chassis.

| Parameter | Initial value | Rationale |
|---|---|---|
| Chassis collider | `Cuboid` fitted to truck body GLB bounds (root scale 0.5) | measure in M1; arcade uses the sphere |
| Chassis mass / gravity scale / damping | 1000 kg / 1.5 / linear 0.1, angular 2.0 | mass and gravity scale from Godot; angular tuned down from 4.0 for chassis stability |
| Wheels | 4, at GLB `wheel-front-left/right`, `wheel-back-left/right` mount points | model convention (`vehicle.gd:5-40`) |
| Wheel radius | measure from GLB wheel bounds (≈ 0.35 m working value) | ray length depends on it |
| Suspension rest length / max travel | 0.35 m / 0.15 m | ray from mount + (0, travel + radius, 0) downward, length travel + radius |
| Spring stiffness | 40 000 N/m per wheel | 4 wheels × 40 kN/m at ~0.09 m compression ≈ weight 1000·9.81·1.5 = 14 715 N |
| Damper | 2 500 N·s/m per wheel | tune against bounce/oscillation |
| Max engine force | 2 000 N per wheel (drive wheels: rear = 2) | ≈ 4 000 N → ~4 m/s² on 1000 kg; tune |
| Brake force | 3 000 N per wheel | tune; reverse at low speed |
| Max steering angle | 0.45 rad, scaled by `clamp(|speed|, .2, 1)` | mirrors arcade steering factor |
| Lateral grip (kill lateral slip) | impulse limit derived from friction coefficient 1.0 × normal load | standard raycast-suspension traction; tune |
| Ground alignment | chassis up slerp 0.2 toward average contact normal when `dot > 0.5` | keeps the parity alignment rule |
| Plan speed mapping | `speed` still reported 0..1 for camera/audio (`speed = clamp(|v| / Vmax)` with `Vmax ≈ 25 m/s`) | keeps `VehicleState` contract identical for visuals/audio |

Both controllers write the same `VehicleState` fields, so `camera.rs`, `visuals.rs`, `audio/`,
`effects/` are controller-agnostic — this is the LSP check that the two styles are interchangeable.

---

## 5. Milestones

Each milestone is a vertical slice with acceptance criteria. Risk-first order: the seams are proven
before content is built on them.

### M0 — Engine-seam spike (2–3 days)
`Cargo.toml` with Bevy 0.20.1 + feature scaffolding (`default=["avian"]`, `avian`, `rapier`), the
`physics/mod.rs` contract, the Avian backend, and `ControllerStyle::Arcade` with the `vehicle.gd`
steering/drive formulas; app boots at 1280×720 on a grey plane with one sphere + ground ray.
**Acceptance**: sphere drives, steers with speed-scaled steering, grounds on the ray, lands on the
plane; `cargo test` (avian) green; `cargo check` fails with a clear `compile_error!` when zero or two
backends are enabled; CI grep check fails if any file outside `src/physics/<backend>.rs` names a crate.

### M1 — Track + assets (3–4 days)
Copy Godot assets into `assets/`; GLB loader; spawn the default 16-cell track (JS `TRACK_CELLS` as the
first layout) with static cuboid colliders from cell kind; NPC trucks placed; ground plane 60×60;
measure chassis/wheel bounds for §4.2.
**Acceptance**: track renders with texturing (`colormap.png` shared atlas), vehicle collides with walls
and does not escape, 3 NPC trucks present.

### M2 — Arcade driving parity (4–5 days)
Complete `controller/arcade.rs`: braking/reverse, speed-scaled steering, normal alignment, landing
position nudge, model offset, respawn on y < −10 (JS parity).
**Acceptance**: unit tests for steering/speed/accel curves match Godot formulas at sampled inputs;
headless test on the Avian backend asserts a straight-line run reaches steady speed and a wall hit
reduces it.

### M3 — Rapier backend parity (2–3 days)
Implement `physics/rapier.rs` against the same contract; add the shared contract suite to `tests/physics.rs`
and the CI matrix. **No game code changes** are allowed in this milestone — a needed change means the
contract leaked.
**Acceptance**: `cargo test --no-default-features --features rapier` runs the full shared suite green;
both features produce identical `GroundHit`/`ImpactEvent`/velocity behaviour within tolerance (1e-4)
for scripted scenarios.

### M4 — Camera (1–2 days)
`view.gd` follow + speed remap (fov 40, far 60). Optional deadzone tuning from `js/Camera.js`.
**Acceptance**: camera lerps to vehicle position, distance 10–20 by speed, no jitter with fixed step.

### M5 — Realistic suspension controller (3–4 days)
Implement `controller/suspension.rs` per §4.2: chassis cuboid body, 4 wheel rays via `probe_ray`,
spring/damper force, drive/brake forces at contact points, steering angle, lateral grip, average-normal
alignment; `ControllerStyle::Suspension` selectable at runtime (and `Arcade` default).
**Acceptance**: on both features (avian, rapier) the chassis rests at the expected ride height, doesn't
sink or oscillate, drives and steers, corners without tipping at moderate speed, brake stops it; unit
tests for the spring/damper formula; both styles produce `VehicleState` that `camera.rs`/`audio/`
consume unchanged; runtime switch between styles works without restart.

### M6 — Visual feedback (3–4 days)
Body tilt visuals, wheel spin/yaw per GLB child, smoke particle pool (pooled sprites, not GPUParticles),
drift marks ribbon, motorcycle variant differences, per-style visual tuning.
**Acceptance**: wheels spin with acceleration and yaw with steering; smoke emits above drift threshold;
drift marks accumulate on ground; motorcycle variant spawns with fork/lean behavior.

### M7 — Audio (4–6 days; sample playback + engine synth)
Spatial engine/skid playback with volume/pitch remaps from `Tuning`; impact one-shot from `ImpactEvent`;
speed mapping shared by both controllers. Then port `EngineWorklet.js` to `audio/engine_synth.rs`
(oscillator bank, 3-gear RPM mapping) — in the first delivery.
**Acceptance**: engine pitch/volume tracks speed and throttle; skid plays only above threshold; impact
plays once per contact; synth follows the 3-gear RPM curve and can replace the sample engine; no audio
when off-screen.

### M8 — Reference extras (in the first delivery, 3–6 days)
Map codec + `TRACK_CELLS` serialization (serde); lap timer with best time persisted; keyboard/gamepad/touch
input mapping (`js/Controls.js` parity, including touch auto-gas). **Acceptance**: lap increments per
completed loop and best survives restart; decoded map == encoded map round trip; every action is
reachable from keyboard, gamepad and touch.

### M9 — Polish and wrap (2–3 days)
Lighting/sky parity, shadows, README (how to switch backend feature and controller style), clippy/fmt,
physics step timing note, final tuning pass.

Total estimate: ~6–8 weeks for the full first delivery (M0–M9, seams and extras included). Additional
cost of the two seams versus a single backend/style path: roughly **+4–6 days** (second adapter + tests,
suspension controller).

---

## 6. Testing strategy

- **Pure math unit tests** (`tests/math.rs`): steering target, accel/brake lerp curves, remap
  functions (volume dB, pitch), drift intensity threshold, spring/damper force formula. Golden numbers
  to 1e-4; no window, no engine.
- **Shared engine-contract suite** (`tests/physics.rs`): build a `MinimalPlugin` + backend app, spawn
  ground + body, step fixed frames, assert the contract observables: body rests on ground; ray hits
  plane and returns expected normal; `apply_force` changes velocity in the right direction; wall
  collision yields an `ImpactEvent` with positive relative speed; transform mirroring is continuous.
  **Runs under both features**:
  `cargo test` (avian, default) and `cargo test --no-default-features --features rapier`.
- **Controller suite** (`tests/controllers.rs`): both `ControllerStyle`s on the linked backend —
  steady speed, steering response, braking to stop, suspension ride height, no NaN at rest. Also runs
  under both features.
- **Feature guard tests**: `cargo check --no-default-features` and `cargo check --features
  avian,rapier` each fail with the `compile_error!` text (asserted in CI by expecting non-zero exit).
- **Boundary check (CI)**:
  `grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs" && exit 1 || true`.
- **Extras tests**: map codec round-trip (encode == decode), lap timer progression + persistence in a
  temp dir, input mapping table (each action has a keyboard, gamepad and touch source), engine-synth
  pitch/RPM curve at sampled speeds.
- **Repeatability check (same-binary determinism, L1)**: run one scripted scenario twice in the same
  process and assert identical state bits — catches unseeded RNG, unordered accumulation or wall-clock
  use introduced by our own code. Cross-engine parity stays tolerance-based (1e-4); cross-platform
  bit-exact determinism is not required today (see `docs/physics-engines.md` §7).
- **Asset smoke test**: load the GLB/OGG/PNG set, assert handles non-empty and colormap exists.
- **Manual play check** each milestone: both controller styles, both backends.

CI matrix: `cargo test` (avian) · `cargo test --no-default-features --features rapier` ·
`cargo clippy -- -D warnings` · `cargo fmt --check` · grep boundary check · feature-guard checks.

---

## 7. Risks and mitigations

| Risk | Likelihood | Mitigation |
|---|---|---|
| Backend #2 (`rapier.rs`) rots or drifts from `avian.rs` | Medium | Shared contract suite runs in CI under both features; contract changes must land in both files in the same commit; M3 forbids game-code changes |
| A contract leaks engine semantics (CCD, event kinds, interpolation) | Medium | Contract types are plain data; interpolation is our own lerp from mirrored transforms; grep boundary check fails the build |
| Driving feel differs from Godot's `RigidBody3D` sphere (friction 5, gravity 1.5, damping 4) across engines | High | M0/M2 spike on Avian; M3 parity scenario asserts both; `Tuning` holds every magic number |
| Suspension controller unstable (bounce, sink, tip) | Medium | §4.2 estimates computed from weight/stiffness budget; unit test on spring/damper; acceptance criteria in M5; damping tune; both engines covered |
| Suspension body is a cuboid, arcade body a sphere → divergent bodies | Low | `BodyShape` in `BodyConfig`; both constructors live in controllers, adapter is shape-agnostic |
| Two seams over-engineer the starter kit | Medium | Seams are compile-time (engine) + one resource enum (controller); no traits, no runtime engine switch; extra cost bounded to ~4–6 days and stated in §5 |
| SOLID rules degrade into ceremony or violations | Low | Each rule in §3.0 has a concrete check (module boundaries, grep check, marker components, shared contract suite) |
| GLB vehicles load at wrong scale or texture (colormap atlas; `root_scale 0.5`) | Medium | Verify in M1; replicate JS `Loader.js` shared-texture substitution as asset hook |
| Track cell data (`GridMap` packed cells) not decoded from Godot | Medium | JS `TRACK_CELLS` as canonical default layout; cell kinds as data |
| `mesh-library.tres` embeds `track-ramp` but no `track-bump` entry | Low | Bump treated as optional cell kind; documented gap |
| Audio: Godot samples vs JS WebAudio worklet differ; synth is 428 lines JS | Medium | Sample playback lands in M7 before the synth port; the synth is in the first delivery and must follow the 3-gear RPM acceptance test |
| Fixed timestep + visual stutter at high refresh | Medium | Own interpolation in `mirror_transforms`; test at 144 Hz |
| Bevy 0.20 API churn during the port | Medium | Pin versions in `Cargo.toml`; keep plugins thin |
| JS extras now in the first delivery inflate scope and review size | Medium | Extras live in their own modules (M6 drift marks, M7 synth, M8 codec/lap/touch) and never block parity (M0–M7); land them as separate work units |
| Accidental nondeterminism from our own code (unordered iteration, wall clock, unseeded RNG) | Low | L1 repeatability test in CI; fixed timestep; input sampled per tick; no unseeded RNG; see `docs/physics-engines.md` §7 |

---

## 8. Settled decisions

Every decision is settled; nothing is open.

- Dependency-only physics; no engine authored or ported.
- Interchangeable Avian/Rapier backends (Cargo feature, exactly one linked per build); Avian default.
- Interchangeable arcade/realistic controllers (`ControllerStyle`), `Arcade` default; all four
  engine × style combinations work; realistic controller is our own raycast suspension.
- JS extras in the first delivery: map codec, lap timer, drift marks, procedural engine synth,
  keyboard/gamepad/touch input.
- Crate name: `starter_kit_racing`.
- Determinism: **L1 only** — no engine `enhanced-determinism` feature enabled (performance first);
  repeatability discipline + CI L1 test; L2 not planned. See `docs/physics-engines.md` §7.

---

## 9. References

- `origin/kit-Racing-godot/`: `project.godot`, `scenes/main.tscn`, `scenes/vehicle.tscn`,
  `scenes/vehicle-motorcycle.tscn`, `scenes/main-environment.tres`, `scripts/vehicle.gd`,
  `scripts/vehicle-motorcycle.gd`, `scripts/view.gd`, `README.md`
- `origin/kit-Racing-js/`: `js/*.js` (13 modules), `CLAUDE.md`, `index.html`, `editor.html`
- `docs/physics-engines.md` (this repo) — engine comparison, contract decision, crashcat verdict
- Bevy 0.20.1, Avian3d 0.8, bevy_rapier3d 0.37 — versions current as of December 2026
