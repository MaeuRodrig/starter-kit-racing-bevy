# Macroquad port plan — replacing Bevy (starter_kit_racing)

Status: implemented through R9 (cleanup + validation closed). The live runtime is macroquad 0.4.16
+ standalone rapier3d 0.36.1 with plain owned structs (no ECS). Manual low-end play check and
real-device checks remain manual (`README.md`).
Supersedes: `docs/bevy-port-plan.md` (for the target runtime/architecture). That document stays as
the historical record of the Bevy implementation.
Current tree: Bevy 0.20.1 implementation landed through M8 — 48 `.rs` files (31 under `src/`, 17 under
`tests/`, ~17.5k lines), 27 of 31 `src/` files import `bevy::`, `Cargo.lock` holds **580 packages of
which 68 are `bevy*`** (`Cargo.toml`, `Cargo.lock`).
Motive: Bevy is too heavy for low-end PCs (user report). Target: **macroquad 0.4.16** (OpenGL via
miniquad, no ECS, no asset server, no wgpu) with a standalone physics engine.
Physics decision (recommended, §2): dependency-only physics unchanged; single shipped backend
**`rapier3d` 0.36.1 standalone** (the Bevy-bound `avian3d` / `bevy_rapier3d` are dropped with Bevy);
`oxijolt` 2.0.1+jolt-5.7.0 stays a documented optional second backend, not built now.
Determinism: **L1 only**, unchanged (`docs/physics-engines.md` §7).
Human decisions confirmed after review: **plain structs** (no ECS, no `hecs`), **no shadow maps**,
**second physics backend dropped** (single backend `rapier3d` 0.36.1).

---

## 1. What changes and what stays

Removing Bevy removes the whole engine layer the port was built on; it is a migration of existing
code, not a greenfield port. The gaps are concrete:

| Bevy piece used today | Evidence | macroquad equivalent | Replacement |
|---|---|---|---|
| ECS (`Component`, `Resource`, `Query`, `SystemSet`, `Plugin`, `App`) | 27/31 `src/` files; `src/main.rs:39-107`, `src/physics/mod.rs:37` | **none** | plain owned structs + hand-ordered calls per tick (§3.2) |
| Schedules `Startup` / `Update` / `FixedUpdate` / `FixedPostUpdate` | `src/main.rs:67-107`, `src/physics/{avian,rapier}.rs` | **none** | single loop: fixed-step accumulator + per-frame render/audio (§3.3) |
| `Time<Fixed>::from_hz(60)`, `Time` | `src/main.rs:55`, controllers, `src/audio/mod.rs` | `get_frame_time()` | own accumulator; 60 Hz fixed tick |
| `AssetServer`, `bevy_scene` (`WorldAssetRoot`), `GltfAssetLabel::Scene(0)` | `src/scene_assets.rs:13-17,67,89-98`, `src/track/mod.rs:66`, `src/track/decor.rs:70`, `src/vehicle/visuals.rs:215-263` | **none** (no glTF loader, no scene graph) | `gltf` 1.4.1 + `image` 0.25 pure loader → `macroquad::models::Mesh` + `Texture2D` + own node table (§3.5) |
| 3D materials `StandardMaterial`, `DirectionalLight`, PBR, shadows | `src/main.rs:124-136`, `src/effects/drift_marks.rs:130-166` | `Material` + `ShaderSource` (GLSL), `models::Mesh`, `draw_mesh` | one custom lit shader (directional + ambient); **no shadow maps** (documented parity gap, §6) |
| `bevy_audio` (`AudioPlayer`, `AudioSource`, `SpatialAudioSink`, custom streaming `Source`) | `src/audio/mod.rs:13-16,321-338,586-592`, `src/audio/engine_synth.rs:383,434`, `src/audio/impact.rs:388,417` | `macroquad::audio` is volume-only, no pitch, no streaming, no spatial (`load_sound`, `play_sound`, `set_sound_volume`) | own mixer on **`cpal` 0.18.2** + `symphonia` 0.6.1 (or `lewton` 0.10.2) decoder, reusing the pure `EngineCore` DSP (§3.6) |
| `ButtonInput<KeyCode>`, `Gamepad`, `Touches` | `src/input.rs:28,46,71-86,167-191` | keyboard/mouse/**touch** built in; **no gamepad** ("gamepads soon") | macroquad input + **`gilrs` 0.11.2** for gamepad (§3.7) |
| `bevy::math` re-exports (`Vec3`, `Quat`, `Dir3`, `Transform`, `EulerRot`) | every module; no direct `glam` dep in `Cargo.toml` | `macroquad::math` re-exports `glam` 0.34.4; no `Dir3`, no Bevy `Transform` | `Vec3`/`Quat` from `macroquad::math`; own `Transform`; normalized `Vec3` replaces `Dir3` |
| Window / `DefaultPlugins` / `WindowPlugin` | `src/main.rs:40-49` | `Conf` + `#[macroquad::main]` | window size 1280×720, vsync |
| `States` / `Events` | **not used in `src/`** (only engine `MessageReader`) | — | plain fields / per-tick queues |

Stays unchanged:
- Gameplay values and formulas in `src/config.rs` (only the `#[derive(Resource)]` is removed), all
  `vehicle/controller/*`, steering/accel/remap curves, spring/damper model, camera formulas.
- Assets: all 21 files in `assets/` (13 GLB, 4 OGG, `colormap.png`, `smoke.png`, 2 reference FBX)
  and the `root_scale = 0.5` vehicle convention; track cell data `src/track/cells.rs`; map codec
  `src/track/codec.rs` (zero Bevy imports); lap timer persistence; pure DSP cores.
- Physics contract *vocabulary* (`BodyConfig`, `BodyShape`, `GroundHit`, `ImpactEvent`,
  `VelocitySnapshot`) and its observable behaviour; both controller styles; L1 determinism rules.
- CI concepts: boundary grep test, feature guards, L1 repeatability test.

Note on motivation: Bevy's heaviness is not quantified in the repo (`target/debug` holds no built
artifact; no build-size or frame-time numbers exist), and it does not need to be: the replacement is
a **settled human decision** (after review). There is **no measurement gate**; R0 (§4) is only a
short technical spike proving each macroquad gap has a working mechanism.

---

## 2. Physics engine research — arcade, low-end PC

Question: which Rust physics engine gives a simple, performant arcade racing game on low-end PCs?
Web search providers were unavailable during this research (HTTP 403); crate metadata below was
verified directly from crates.io and docs.rs on 2026-12-25. Throughput benchmarks were therefore
**not re-verified**; the requirement analysis below is what decides the verdict, not solver
micro-benchmarks.

### 2.1 Workload this game actually has

From `docs/physics-engines.md` §1–§2 and `src/`:
- static cuboid track geometry (`src/track/colliders.rs:165-171`, `src/physics/mod.rs` contract);
- **one** dynamic vehicle body at a time (sphere for arcade, cuboid for suspension), 3 static NPC
  trucks, no constraints, no joints, no triangle meshes, no ragdolls, no character controller;
- CCD on the vehicle body, one down-ray per wheel/ground probe, per-tick force/impulse application,
  contact events for the impact sound, fixed 60 Hz step;
- determinism L1 only (same-binary repeatability), no `enhanced-determinism` feature.

That is O(1) work per tick: a handful of bodies against static boxes. Physics CPU time is
microseconds for any candidate here.

### 2.2 What "performance" means on a low-end PC at this scale

- **Runtime physics cost** is negligible for every candidate — benchmarks for hundreds/thousands of
  contacts do not describe this game. Adding a multithreaded solver for ≤8 bodies buys nothing and
  costs threads on 1–2 core machines.
- **Build cost** matters to end users on low-end machines more than throughput: dependency count,
  compile time, toolchain (C++/CMake vs pure Rust), binary size, startup.
- **So the criteria, in order:** pure Rust with no C++ toolchain and a small dep graph; single
  threaded operation (no `parallel`); maintained and mature API; no ECS lock-in (macroquad has
  none); L1 determinism; low cost to keep a second backend optional.

### 2.3 Candidates (crate metadata verified 2026-12-25)

| Engine | Version / status | Pure Rust build | Determinism feature | Fit for macroquad |
|---|---|---|---|---|
| **rapier3d** (Dimforge) | 0.36.1, Apache-2.0, 2.66M downloads, updated 2026-10-10; pulls `parry3d ^0.31.1`, `nalgebra ^0.35` | yes (pure Rust) | local determinism by default; optional `enhanced-determinism` (off) | **Exact fit**: standalone pipeline (no ECS), colliders/rays/CCD/contact events/joints; features `dim3`,`f32`,`std` default; optional `parallel` (off), `simd8`, `serde-serialize`, `debug-render` |
| **oxijolt** (safe Jolt bindings) | 2.0.1+jolt-5.7.0, updated 2026-12-15; crate created 2026-10-04, 11.7k downloads | **no** — builds C++ Jolt 5.7 (CMake/clang toolchain) | Jolt built for determinism (strongest) | works, but heavier toolchain and very young bindings; Jolt is Godot 4.6's upstream backend |
| avian3d | 0.8.0 — "ECS-driven physics engine for the Bevy game engine" | yes | optional | **Excluded**: Bevy-ECS-bound, cannot run under macroquad |
| bevy_rapier3d | 0.37.0 — Bevy wrapper around `rapier3d ^0.36.1` | yes | same as Rapier | **Replaced** by standalone `rapier3d` (same solver, one fewer layer) |
| parry3d alone | 0.31.1 (collision/query only) | yes | n/a | **Rejected**: no solver or dynamics; we would author integration + CCD/contacts — violates dependency-only physics |
| custom mini-physics | ~200–400 lines (sphere vs static boxes) | yes | ours | **Rejected**: re-authors physics the repo deliberately does not own (`docs/bevy-port-plan.md` §3.0, `docs/physics-engines.md` §8) and reintroduces CCD/raycast/contact correctness risk |
| crashcat port | TS engine | — | untested per its README | Already rejected (`docs/physics-engines.md` §5) |

The only available throughput comparison in the repo is the (self-described biased) oxijolt
benchmark cited in `docs/physics-engines.md` §3; it does not change the verdict because the game
sits far below every candidate's envelope.

### 2.4 Recommended verdict

- **Single shipped backend: standalone `rapier3d` 0.36.1.**
  - Build: pure Rust, no C++/CMake toolchain — the simplest dependency to keep for low-end dev
    machines and CI; feature footprint minimal.
  - Runtime: single-threaded (`parallel` **off**) — no worker threads to schedule on 1–2 core CPUs;
    `enhanced-determinism` **off** (L1 only); `debug-render`, `serde-serialize` off; evaluate
    `simd8` stays off unless a later profiling pass shows a need.
  - Parity: `bevy_rapier3d` 0.37 wraps `rapier3d ^0.36.1` (`docs/physics-engines.md` §3), so the
    Rapier backend's numbers/behaviour are preserved by construction — the existing cross-backend
    golden snapshots and controller expectations keep their meaning.
  - Simplicity: the contract (`spawn_body`, `spawn_static_cuboid`, `set_body_position/rotation`,
    `probe_ray`, `read_velocity`, `write_linear/angular_velocity`, `apply_force`,
    `apply_force_at_point`, `take_impacts`, `set_gravity`, plus `body_transform` for mirroring)
    maps directly onto the Rapier pipeline owned by a single `PhysicsWorld` value.
- **Cargo feature:** `default = ["rapier"]`, `rapier = ["dep:rapier3d"]`; the existing
  `compile_error!` guard for zero backends stays; the `avian` feature and `bevy_rapier3d` disappear.
- **Second backend dropped (human decision):** `oxijolt` is not built and not planned. The engine
  seam (dependency inversion inside `src/physics/`, backend crate names only in
  `src/physics/<backend>.rs`) stays enforced by the boundary test, so a future engine would still be
  one file + one feature — but the project keeps a single `rapier3d` backend. Reason: C++ toolchain
  weight, young bindings, no low-end runtime benefit at this body count.
- No physics engine code is authored here beyond the backend adapter, as settled.

### 2.5 Contract v2 — Bevy-free

`src/physics/mod.rs` keeps the plain-data vocabulary but drops `bevy`:

- `BodyHandle(u32)` (opaque within the crate) replaces `Entity`; `ImpactEvent { body: BodyHandle, .. }`.
- `PhysicsWorld` is the single backend object (richer than Bevy's plugin because there is no
  schedule): owns the Rapier sets (`RigidBodySet`, `ColliderSet`, `QueryPipeline`, `PhysicsPipeline`,
  `IntegrationParameters`, event collector, gravity) and exposes the services above plus
  - `step(dt: f32)` — called once per fixed tick after the controllers, before impact drain;
  - `body_transform(handle) -> Transform` — replaces `mirror_transforms`; interpolation stays our
    own lerp, exactly as in the Bevy plan.
- `PhysicsStepSet` disappears: ordering is explicit in the fixed tick (§3.3).
- Adapter conversion (nalgebra ↔ `macroquad::math`/glam) lives only in `src/physics/rapier.rs`;
  no other module names `nalgebra`/`rapier3d`/`parry3d`.
- CI boundary check becomes: `bevy` must not appear anywhere in `src/`; `rapier3d|oxijolt` only in
  `src/physics/<backend>.rs`.

---

## 3. Target architecture (macroquad)

### 3.1 Crate and dependencies (sketch)

```toml
[features]
default = ["rapier"]
rapier  = ["dep:rapier3d"]

[dependencies]
macroquad = { version = "0.4.16", default-features = false }   # default features are empty
rapier3d  = { version = "0.36", optional = true }               # default: dim3, f32, std
gltf      = "1.4"                                               # pure glTF 2.0 parse (CPU stage)
image     = { version = "0.25", default-features = false, features = ["png"] }
cpal      = "0.18"                                              # audio output callback
symphonia = { version = "0.6", default-features = false, features = ["vorbis"] } # or lewton = "0.10"
gilrs     = "0.11"                                              # gamepad
serde     = { version = "1", features = ["derive"] }
serde_json = "1"
```

- Use `macroquad::math` (`glam` 0.34.4 re-export) rather than adding a second `glam` dependency.
- `macroquad`'s optional `audio` feature (quad-snd) is **not enabled**: its API has no pitch,
  no streaming source and no spatialization, all of which parity requires (§3.6).
- Keep the crate name `starter_kit_racing` and the single-crate layout.

### 3.2 Game model — plain ownership instead of ECS

The object model is fixed and small (player vehicle, 3 static NPC trucks, 16 track tiles, decorations,
body/wheel visual nodes, pooled smoke, drift ribbon, camera, audio voices). A full ECS is
machinery we would only be re-implementing for its own sake, so the recommended model is:

- `Game` owns explicit fields: `vehicle: Vehicle`, `npc_trucks: Vec<StaticVisual>`, `track: Track`,
  `camera: CameraRig`, `effects: FxStore`, `audio: AudioEngine`, `input: InputState`,
  `lap_timer`, `respawn`, `physics: PhysicsWorld`, `tuning: Tuning`.
- "Systems" become free functions taking `&mut Game` / `&Tuning`: `input::sample`, `controller::drive`,
  `vehicle::respawn`, `vehicle::visuals::update`, `effects::smoke::update`, `camera::follow`, …
  Called in a fixed, explicit order from the tick/loop (§3.3) — deterministic iteration by `Vec`
  index, no unordered queries.
- Module layout is preserved (`src/vehicle/{controller,visuals,variant,respawn,state,touch}.rs`,
  `src/track/*`, `src/effects/*`, `src/audio/*`, `src/game/lap_timer.rs`, `src/config.rs`, …), so
  the existing structure and tests map 1:1 with types swapped and markers turned into fields or
  `Vec` members.
- `hecs` 0.11.4 (minimal ECS) is **rejected** (human decision: plain structs, no ECS); it still has
  no schedules/resources and the object count is fixed.
- `src/math.rs` owns the small `Transform { translation: Vec3, rotation: Quat, scale: Vec3 }`
  replacement for `bevy::Transform` with the operations used today (`mul_transform`, lerp/slerp,
  local axis extraction). `Dir3` usages (`GroundRay`, `probe_ray`) become normalized `Vec3`.

### 3.3 Loop, fixed timestep, interpolation

```
#[macroquad::main(window_conf)] async fn main() {
    let mut game = Game::new(Tuning::default());     // preloads assets, sets up PhysicsWorld
    let mut acc = 0.0;
    loop {
        let frame_dt = get_frame_time().min(0.1);    // clamp after hitches/suspend
        acc += frame_dt;
        while acc >= FIXED_DT {                       // 1/60 s
            game.input.sample();                      // per-tick input (L1 rule)
            controller::drive(&mut game);             // Arcade or Suspension from ControllerStyle
            game.physics.step(FIXED_DT);
            let impacts = game.physics.take_impacts();
            game.audio.on_impacts(&impacts);
            vehicle::respawn::update(&mut game);
            lap_timer::update(&mut game, FIXED_DT);
            acc -= FIXED_DT;
        }
        let alpha = acc / FIXED_DT;
        let render_tf = game.vehicle.render_transform(alpha); // own lerp of prev/current
        camera::follow(&mut game, render_tf, frame_dt);
        vehicle::visuals::update(&mut game, render_tf);
        effects::smoke::update(&mut game, FIXED_DT_or_frame_dt);
        game.audio.mix_update(&game.camera, render_tf, &game.vehicle.state);
        renderer::render(&game, render_tf);           // draw_mesh / draw_texture_rect / text
        next_frame().await;
    }
}
```

- No wall clock in simulation; presentation uses frame time only for smoothing/audio mixes.
- `next_frame().await` is macroquad's only yield; no `App`/schedule abstraction.
- `Conf`: 1280×720, vsync on, high_dpi as available.

### 3.4 Renderer (`src/gfx/`)

- Pure CPU stage (headless-testable): `gltf` 1.4.1 parses nodes/meshes/accessors/buffers/textures
  into `MeshData { positions, uvs, normals, colors, indices }` and a **node table** retaining names
  (`wheel-front-left`, `wheel-back-left`, … — the names `src/vehicle/visuals.rs:215-263` walks
  today via Bevy `Name`/`Children`). Vehicle GLBs apply `root_scale = 0.5`; track/decor 1.0.
- Colormap substitution: replicate the JS loader behaviour (shared `colormap.png` atlas replacing
  per-GLB textures) in the loader stage, as the Bevy port did in `src/scene_assets.rs`.
- GPU stage: convert `MeshData` to `macroquad::models::Mesh` + `Texture2D` (PNG via `image` 0.25
  → `from_rgba8`). `Mesh` indices are `u16`: validate vertex count per primitive at load and split
  if > 65535 (track tiles and vehicles should fit; assert in R3).
- Materials: one custom `Material` (`ShaderSource` GLSL) implementing directional light + ambient
  with the existing uniforms (Sun direction/color from the Godot environment), unlit vertex-color
  path for the drift ribbon (the Bevy code uses `unlit` + alpha blend +
  `PrimitiveTopology::TriangleList`, `src/effects/drift_marks.rs:130-166`).
- **No shadow maps** (human decision: accepted; macroquad has no render graph/shadow support).
  This is a documented visual parity delta against the Godot/Bevy look (§6); a fake blob shadow under
  the vehicle stays an optional cheap touch.
- Draw strategy: one `draw_mesh` per node (16 track tiles + ~6 vehicle nodes + 3 NPC trucks +
  decorations ≈ low tens of calls, fine on low-end). If the draw-call count grows, static track
  cells can be merged into one mesh per texture (batching is our own code, not a framework feature).
- Smoke (`src/effects/smoke.rs`): world-space camera-facing quads with `smoke.png`, pooled, drawn
  with `draw_mesh`/textured quads; drift ribbon: vertex-colored mesh rebuilt only when a segment
  is added.
- No `load_texture` async asset server: `macroquad::file` `load_file`/`load_texture` at startup into
  `gfx::Assets` (preload all 13 GLB + textures once) — startup cost is bounded and predictable.

### 3.5 Camera

`CameraRig` keeps the existing follow/deadzone/speed-remap math (`src/camera.rs:88-137`); the Bevy
`Camera3d` + `Projection::Perspective` spawn is replaced by building `macroquad::camera::Camera3D`
per frame from the rig (`fovy` 40° from the Godot parity table, `far` 60) and passing it via
`set_camera`.

### 3.6 Audio (`src/audio/`, own mixer on `cpal`)

Why not `macroquad::audio`: its entire API is `load_sound`, `play_sound`, `play_sound_once`,
`set_sound_volume`, `stop_sound` — no playback rate (pitch), no streaming/custom source, no
spatialization. The game's parity depends on all three (engine pitch/volume remaps, the streaming
`EngineCore` synth, the impact synth, distance attenuation). So:

- `cpal` 0.18.2 opens one output stream; the render callback mixes all active voices into the
  device buffer. One callback, no extra threads, no per-voice allocs.
- Voices: sample voices (engine/skid/impact OGG decoded once at load with `symphonia` 0.6.1
  `vorbis` — or `lewton` 0.10.2 — into `Vec<f32>`; playback rate implements the pitch remaps,
  volume ramp implements the dB remaps), plus the DSP synths.
- Reuse `EngineCore` (`src/audio/engine_synth.rs`, pure DSP) and the impact synth math
  (`src/audio/impact.rs`): only the Bevy `Asset`/`Decodable`/`Source` wrappers
  (`engine_synth.rs:383,434`, `impact.rs:388,417`) are replaced by mixer voices. Spatial
  attenuation uses the camera/listener transform (the listener was a `SpatialListener` +
  `SpatialAudioSink`, `src/audio/mod.rs:586-592`).
- Tests stay headless: `AudioEngine::render_into(&mut buf, frames)` on a `Vec<f32>`; no audio device
  needed (this replaces the Bevy `MinimalPlugins` audio app tests in `tests/audio.rs`,
  `tests/impact.rs`, `tests/synth.rs`).
- Fallback if pitch parity were dropped: `macroquad::audio` (quad-snd) for plain playback — not
  acceptable for parity, documented as a scope cut only.

### 3.7 Input

- Keyboard: macroquad `is_key_down`/`is_key_pressed`/`is_key_released`; mouse unchanged.
- Touch: macroquad `touches()`/`touches_event()`; the existing `TouchStick` logic
  (`src/input.rs:89-90,167-191`) and touch auto-gas are ported as-is.
- Gamepad: **absent from macroquad** — add `gilrs` 0.11.2; poll its events once per frame and fold
  them into `InputState` (`GamepadAxis`/`Button` mapping from `src/input.rs:71-86`), sample at the
  start of each fixed tick as before. Gilrs' `libudev` system library is a Linux build requirement
  (already noted in the current `Cargo.toml` comment about `bevy_gilrs`/`libudev`).
- Deadzone 0.5, mapping tables, and all pure input tests stay unchanged.

---

## 4. Migration slices (R0–R9)

Two frameworks cannot share a main loop, so there is no dual-runtime build. Work proceeds on a
feature branch in slices; a module counts as ported only when its tests are ported and passing.
Tests of not-yet-ported modules are parked under `tests/legacy/` (not compiled) during the move
and must be gone (ported or deleted with justification) by R9. No module is left half-bound.

| Slice | Scope | Acceptance |
|---|---|---|
| **R0 — Foundation spike** (0.5–1 d) | New `Cargo.toml` stub in a branch spike (`examples/`): window 1280×720, parse+draw one GLB with colormap texture under the lit shader, cpal tone, gilrs pad detection, rapier3d sphere stepping on a plane at 60 Hz. No benchmark, no stop gate. | The spike boots and demonstrates each gap has a working mechanism (GLB, texture, shader light, audio callback, gamepad, physics step); it becomes the scaffolding for R1 |
| **R1 — Foundation: loop + physics contract v2 + rapier3d** (2–3 d) | Real `Cargo.toml` (remove `bevy`, `avian3d`, `bevy_rapier3d`); `src/math.rs`; `src/physics/mod.rs` plain-data contract with `BodyHandle` + `PhysicsWorld::step`; `src/physics/rapier.rs` against standalone `rapier3d`; delete `src/physics/avian.rs`; update `tests/boundaries.rs` (no `bevy`; backend names only in `src/physics/<backend>.rs`); port `tests/physics.rs` to headless `PhysicsWorld` scenarios | Physics contract suite green on rapier3d standalone (rests on ground, ray hit + normal, force changes velocity, wall hit yields `ImpactEvent` with positive relative speed, transform continuity); deps from 580 packages to a small count; zero/one-backend `compile_error!` guard works |
| **R2 — Core game model** (2–3 d) | `Game` struct + systems; `config.rs` (drop `Resource` derive); `track/cells.rs`; `vehicle/state.rs`, `controller/{arcade,suspension}.rs`, `respawn.rs`, `touch.rs`; `game/lap_timer.rs`; pure input samplers. Types swapped to `macroquad::math` + own `Transform`; formulas untouched | Pure suites green: `math`, `codec`, `bounds` (GLB JSON vs `Tuning`), steering/accel/remap curves, spring/damper formula, input mapping tables, lap timer progression/persistence |
| **R3 — Assets + renderer** (3–4 d) | `src/gfx/` gltf parse stage (node names, bounds, `root_scale 0.5`, colormap substitution) + GPU mesh/texture upload + lit shader; track 16-cell spawn + colliders via `physics::spawn_static_cuboid`; 3 NPC trucks; 60×60 ground plane; follow camera from `src/camera.rs` formulas | Parse tests decode all 13 GLBs and assert node names/bounds/atlas; manual: track renders textured, 3 NPC trucks, vehicle collides with walls on the physics backend |
| **R4 — Physics integration + arcade parity** (2–3 d) | Wire `PhysicsWorld` into fixed tick; `controller/arcade.rs` on rapier; ground ray, normal alignment, landing nudge, model offset, wall impacts, interpolation alpha | Scripted headless scenarios: straight run reaches steady speed, wall hit lowers it, ground ray normal; manual drive parity with the Godot formulas; L1 repeatability test (two runs, identical state bits) |
| **R5 — Realistic suspension on rapier** (2–3 d) | `controller/suspension.rs` port (4 wheel rays, spring/damper, traction, lateral grip, average-normal alignment); runtime `ControllerStyle` switch | Ride height, no sink/oscillation, drives/steers corners, brake stops; both styles produce identical `VehicleState` contract consumed by camera/audio; switch works without restart |
| **R6 — Visual feedback + camera polish** (2–3 d) | Body tilt, wheel spin/yaw via retained GLB node names, pooled smoke quads, drift ribbon mesh, motorcycle variant (fork/lean, single trail); camera speed remap/fov 40 far 60 | Logic-level visuals tests ported (wheel angles, lean/pitch/roll, smoke threshold, ribbon growth); manual check incl. motorcycle |
| **R7 — Audio** (4–6 d) | `cpal` mixer + OGG decode; sample voice playback with volume/pitch remaps; spatial attenuation from camera transform; port `EngineCore` synth and impact synth to mixer voices; delete Bevy audio wrappers | Buffer-rendered tests green (no device): pitch/volume remaps, 3-gear RPM curve, impact one-shot, no clipping; manual audio check |
| **R8 — Extras + input** (1–2 d) | Keyboard/touch via macroquad; gamepad via `gilrs`; map codec (already engine-free); lap timer persistence; touch auto-gas | Every action reachable from keyboard, gamepad and touch; codec round-trip; best time survives restart |
| **R9 — Cleanup + validation** (1–2 d) | Remove dead Bevy-smoothed code, `tests/legacy/`, stale deps in `Cargo.lock`; clippy `-D warnings`, fmt; README updated; mark `docs/bevy-port-plan.md` superseded; L1 repeatability in CI | All CI steps below green; manual play check on the low-end machine |

Estimate: roughly **4–6 weeks** for the full migration (R0–R9). The uncertainty sits in R3
(renderer/lighting parity) and R7 (audio rewrite); both mechanisms are proven by the R0 spike
before the bulk of that work.

---

## 5. Testing strategy v2

| Test file | Fate |
|---|---|
| `tests/codec.rs` | unchanged (already engine-free) |
| `tests/boundaries.rs` | adapted: pattern `bevy` in `src/` → fail; `rapier3d|oxijolt` outside `src/physics/<backend>.rs` → fail |
| `tests/bounds.rs` | type swap only (GLB JSON vs `Tuning`) |
| `tests/math.rs` | type swap (`macroquad::math`, own `Transform`); same golden numbers to 1e-4 |
| `tests/synth.rs`, `tests/impact.rs` | pure DSP golden numbers kept; Bevy audio trait tests → buffer-render assertions; the one `Assets<ImpactSynth>` app test removed |
| `tests/input.rs` | sampler/mapping tables kept; `MinimalPlugins` app tests → direct function tests; add a gilrs→`InputState` mapping table test |
| `tests/lap_timer.rs` | persistence + progression kept; app-wired test → direct `update` calls with manual dt |
| `tests/physics.rs` | rewritten harness: no `MinimalPlugins`; `PhysicsWorld` scenarios + `step(dt)`; same observables |
| `tests/parity.rs` | golden snapshots move to the contract suite; cross-engine parity (1e-4) is moot with one backend — keep the golden numbers as regression locks for rapier3d |
| `tests/controllers.rs`, `tests/camera.rs`, `tests/visuals.rs`, `tests/effects.rs`, `tests/track.rs`, `tests/assets.rs`, `tests/audio.rs` | rewritten harness: direct `Game`/`PhysicsWorld`/`gfx` calls; `tests/assets.rs` splits into a headless pure-parse test (all 13 GLBs, textures) and a manual GPU smoke check (macroquad needs a GL context, so GPU upload is not in headless CI) |

CI: `cargo test` · `cargo clippy -- -D warnings` · `cargo fmt --check` · boundary grep ·
feature-guard checks (`cargo check` with zero or two backends must fail on `compile_error!`) ·
L1 repeatability (scripted scenario twice in one process, bits equal).

---

## 6. Risks and mitigations

| Risk | Likelihood | Mitigation |
|---|---|---|
| Visual parity gap: no shadow maps, no PBR/Environment, custom shader approximates the Godot look | High | R0 spike demonstrates one lit GLB render; custom lit shader with directional+ambient uniforms; delta accepted by human (no shadows; fake blob shadow optional) and documented |
| Audio rewrite is large (cpal mixer, decoder, pitch resampling, spatial attenuation, two synths) | Medium–High | Reuse the pure DSP cores (`EngineCore`, impact synth) untouched; buffer-rendered tests with no device; R7 isolated slice; open scope cut (drop pitch, use `macroquad::audio`) only if confirmed |
| ECS → plain-struct rewrite touches 27 `/src` files and most test harnesses | Medium | Slice-by-slice R1–R8; pure modules (`codec`, `cells` data, `config` values, synth math) untouched; a ported module lands with its tests; no half-bound modules |
| GLB loader is ours (no AssetServer): node names, root scale, atlas substitution, u16 index limit | Medium | Pure parse stage fully headless-tested against all 13 GLBs; validate vertex counts and split primitives >65535; replicate JS `Loader.js` atlas rule |
| `macroquad` 0.4.16 is the last release (2026-07) and miniquad OpenGL only; low-end GPU with no GL 3.3 | Low–Medium | Version pinned; all rendering hidden behind `src/gfx/` (thin adapter); R0 spike checks GL 3.3 on the low-end target hardware |
| Gamepad missing in macroquad, `gilrs` needs `libudev` on Linux (build host note in current `Cargo.toml`) | Low | `gilrs` 0.11.2 verified; keep gamepad mapping tables testable without a device |
| Physics parity differs from the Bevy Rapier backend | Very low | Same solver: `bevy_rapier3d` 0.37 wraps `rapier3d ^0.36.1`; golden snapshots re-run in the contract suite; contract unchanged |
| oxijolt second backend rot / temptation | Low | Dropped by human decision; seam enforced by grep + contract suite if ever revisited |
| Bevy plan/milestone docs go stale | Low | `docs/bevy-port-plan.md` marked superseded in R9; `odd/` history untouched |

---

## 7. Decisions settled by this plan vs open

Settled (human decisions confirmed after review):
- **Plain structs, no ECS** (§3.2): `hecs` rejected.
- **No shadow maps** (§3.4 / §6): visual delta accepted.
- **Second physics backend dropped** (§2.4): single backend `rapier3d` 0.36.1; oxijolt not planned.
- Physics: standalone **`rapier3d` 0.36.1**, feature `rapier` (default); `parallel` off,
  `enhanced-determinism` off (L1 only), `simd8` off; `avian3d` and
  `bevy_rapier3d` dropped; contract v2 with `BodyHandle` + `PhysicsWorld::step`.
- Runtime: `macroquad` 0.4.16 (miniquad/OpenGL), own main loop and 60 Hz fixed-step accumulator.
- Game model: explicit owned structs + ordered systems.
- Assets/render: `gltf` 1.4.1 + `image` 0.25 pure loader → macroquad `Mesh`/`Texture2D`; custom lit
  shader; no shadow maps; colormap atlas substitution; vehicles `root_scale 0.5`.
- Audio: `cpal` 0.18.2 mixer + `symphonia` 0.6.1 (or `lewton` 0.10.2) + existing DSP cores.
- Input: macroquad keyboard/touch + `gilrs` 0.11.2 gamepad.
- Determinism: L1 only; crate name `starter_kit_racing` unchanged.

**Open: none.** Implementation can start at R0 in the next session; the macroquad replacement is a
settled decision and there is no measurement gate.

Technical defaults (agent-owned, not human decisions; confirmation is not required to start):
- Vorbis decoder: `symphonia` 0.6.1 (updated 2026-08) over `lewton` 0.10.2 (last updated 2021-01).
- `rapier3d` `simd8` feature off.
- In-place migration in this crate on a feature branch (`macroquad`); parked tests under
  `tests/legacy/` during slices; Bevy plan marked superseded in R9.
- `macroquad` `audio` feature (quad-snd) not enabled.

---

## 8. References

- Current tree: `Cargo.toml`, `Cargo.lock` (580 packages, 68 `bevy*`), `src/` (31 files),
  `tests/` (17 files), `assets/` (21 files), `odd/tasks/m0..m8-*.md`, `scripts/ci_matrix.sh`,
  `scripts/feature_guard.sh`.
- `docs/bevy-port-plan.md` — superseded target plan; source of the behavior tables (§4), milestones,
  testing strategy, risks.
- `docs/physics-engines.md` — §1–§2 requirements, §5 crashcat verdict, §7 determinism levels.
- Crates (metadata verified on crates.io/docs.rs, 2026-12-25): `macroquad` 0.4.16,
  `rapier3d` 0.36.1, `avian3d` 0.8.0, `oxijolt` 2.0.1+jolt-5.7.0, `bevy_rapier3d` 0.37.0,
  `gltf` 1.4.1, `image` 0.25.10, `glam` 0.34.4, `cpal` 0.18.2, `symphonia` 0.6.1, `lewton` 0.10.2,
  `gilrs` 0.11.2, `hecs` 0.11.4.
- Web throughput benchmarks: `web_search` providers returned HTTP 403 during this research; not
  re-verified. The oxijolt comparison cited in `docs/physics-engines.md` §3 remains the only
  pointer, and does not affect the verdict at this body count.
