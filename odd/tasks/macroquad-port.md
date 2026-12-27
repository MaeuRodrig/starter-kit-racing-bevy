# Macroquad port — replacing Bevy (starter_kit_racing)

Feature: migration of the Bevy 0.20.1 racing game to macroquad 0.4.16 + standalone rapier3d 0.36.1,
plain owned structs and ordered systems, following `docs/macroquad-port-plan.md` slices R0–R9.
Supersedes `docs/bevy-port-plan.md` as the target runtime/architecture (that document stays the
historical record).

## Specs

S1 — Slices R0–R9 (plan §4, verbatim):

> | **R0 — Foundation spike** (0.5–1 d) | New `Cargo.toml` stub in a branch spike (`examples/`): window 1280×720, parse+draw one GLB with colormap texture under the lit shader, cpal tone, gilrs pad detection, rapier3d sphere stepping on a plane at 60 Hz. No benchmark, no stop gate. | The spike boots and demonstrates each gap has a working mechanism (GLB, texture, shader light, audio callback, gamepad, physics step); it becomes the scaffolding for R1 |
> | **R1 — Foundation: loop + physics contract v2 + rapier3d** (2–3 d) | Real `Cargo.toml` (remove `bevy`, `avian3d`, `bevy_rapier3d`); `src/math.rs`; `src/physics/mod.rs` plain-data contract with `BodyHandle` + `PhysicsWorld::step`; `src/physics/rapier.rs` against standalone `rapier3d`; delete `src/physics/avian.rs`; update `tests/boundaries.rs` (no `bevy`; backend names only in `src/physics/<backend>.rs`); port `tests/physics.rs` to headless `PhysicsWorld` scenarios | Physics contract suite green on rapier3d standalone (rests on ground, ray hit + normal, force changes velocity, wall hit yields `ImpactEvent` with positive relative speed, transform continuity); deps from 580 packages to a small count; zero/one-backend `compile_error!` guard works |
> | **R2 — Core game model** (2–3 d) | `Game` struct + systems; `config.rs` (drop `Resource` derive); `track/cells.rs`; `vehicle/state.rs`, `controller/{arcade,suspension}.rs`, `respawn.rs`, `touch.rs`; `game/lap_timer.rs`; pure input samplers. Types swapped to `macroquad::math` + own `Transform`; formulas untouched | Pure suites green: `math`, `codec`, `bounds` (GLB JSON vs `Tuning`), steering/accel/remap curves, spring/damper formula, input mapping tables, lap timer progression/persistence |
> | **R3 — Assets + renderer** (3–4 d) | `src/gfx/` gltf parse stage (node names, bounds, `root_scale 0.5`, colormap substitution) + GPU mesh/texture upload + lit shader; track 16-cell spawn + colliders via `physics::spawn_static_cuboid`; 3 NPC trucks; 60×60 ground plane; follow camera from `src/camera.rs` formulas | Parse tests decode all 13 GLBs and assert node names/bounds/atlas; manual: track renders textured, 3 NPC trucks, vehicle collides with walls on the physics backend |
> | **R4 — Physics integration + arcade parity** (2–3 d) | Wire `PhysicsWorld` into fixed tick; `controller/arcade.rs` on rapier; ground ray, normal alignment, landing nudge, model offset, wall impacts, interpolation alpha | Scripted headless scenarios: straight run reaches steady speed, wall hit lowers it, ground ray normal; manual drive parity with the Godot formulas; L1 repeatability test (two runs, identical state bits) |
> | **R5 — Realistic suspension on rapier** (2–3 d) | `controller/suspension.rs` port (4 wheel rays, spring/damper, traction, lateral grip, average-normal alignment); runtime `ControllerStyle` switch | Ride height, no sink/oscillation, drives/steers corners, brake stops; both styles produce identical `VehicleState` contract consumed by camera/audio; switch works without restart |
> | **R6 — Visual feedback + camera polish** (2–3 d) | Body tilt, wheel spin/yaw via retained GLB node names, pooled smoke quads, drift ribbon mesh, motorcycle variant (fork/lean, single trail); camera speed remap/fov 40 far 60 | Logic-level visuals tests ported (wheel angles, lean/pitch/roll, smoke threshold, ribbon growth); manual check incl. motorcycle |
> | **R7 — Audio** (4–6 d) | `cpal` mixer + OGG decode; sample voice playback with volume/pitch remaps; spatial attenuation from camera transform; port `EngineCore` synth and impact synth to mixer voices; delete Bevy audio wrappers | Buffer-rendered tests green (no device): pitch/volume remaps, 3-gear RPM curve, impact one-shot, no clipping; manual audio check |
> | **R8 — Extras + input** (1–2 d) | Keyboard/touch via macroquad; gamepad via `gilrs`; map codec (already engine-free); lap timer persistence; touch auto-gas | Every action reachable from keyboard, gamepad and touch; codec round-trip; best time survives restart |
> | **R9 — Cleanup + validation** (1–2 d) | Remove dead Bevy-smoothed code, `tests/legacy/`, stale deps in `Cargo.lock`; clippy `-D warnings`, fmt; README updated; mark `docs/bevy-port-plan.md` superseded; L1 repeatability in CI | All CI steps below green; manual play check on the low-end machine |

S2 — Settled human decisions (plan §7, verbatim):

> Settled (human decisions confirmed after review):
> - **Plain structs, no ECS** (§3.2): `hecs` rejected.
> - **No shadow maps** (§3.4 / §6): visual delta accepted.
> - **Second physics backend dropped** (§2.4): single backend `rapier3d` 0.36.1; oxijolt not planned.
> - Physics: standalone **`rapier3d` 0.36.1**, feature `rapier` (default); `parallel` off,
>   `enhanced-determinism` off (L1 only), `simd8` off; `avian3d` and
>   `bevy_rapier3d` dropped; contract v2 with `BodyHandle` + `PhysicsWorld::step`.
> - Runtime: `macroquad` 0.4.16 (miniquad/OpenGL), own main loop and 60 Hz fixed-step accumulator.
> - Game model: explicit owned structs + ordered systems.
> - Assets/render: `gltf` 1.4.1 + `image` 0.25 pure loader → macroquad `Mesh`/`Texture2D`; custom lit
>   shader; no shadow maps; colormap atlas substitution; vehicles `root_scale 0.5`.
> - Audio: `cpal` 0.18.2 mixer + `symphonia` 0.6.1 (or `lewton` 0.10.2) + existing DSP cores.
> - Input: macroquad keyboard/touch + `gilrs` 0.11.2 gamepad.
> - Determinism: L1 only; crate name `starter_kit_racing` unchanged.

S3 — Crate and dependencies (plan §3.1, verbatim):

> ```toml
> [features]
> default = ["rapier"]
> rapier  = ["dep:rapier3d"]
>
> [dependencies]
> macroquad = { version = "0.4.16", default-features = false }   # default features are empty
> rapier3d  = { version = "0.36", optional = true }               # default: dim3, f32, std
> gltf      = "1.4"                                               # pure glTF 2.0 parse (CPU stage)
> image     = { version = "0.25", default-features = false, features = ["png"] }
> cpal      = "0.18"                                              # audio output callback
> symphonia = { version = "0.6", default-features = false, features = ["vorbis"] } # or lewton = "0.10"
> gilrs     = "0.11"                                              # gamepad
> serde     = { version = "1", features = ["derive"] }
> serde_json = "1"
> ```

> - Use `macroquad::math` (`glam` 0.34.4 re-export) rather than adding a second `glam` dependency.
> - `macroquad`'s optional `audio` feature (quad-snd) is **not enabled**: its API has no pitch,
>   no streaming source and no spatialization, all of which parity requires (§3.6).
> - Keep the crate name `starter_kit_racing` and the single-crate layout.

S4 — Game model, loop and interpolation (plan §3.2, §3.3, verbatim):

> - `Game` owns explicit fields: `vehicle: Vehicle`, `npc_trucks: Vec<StaticVisual>`, `track: Track`,
>   `camera: CameraRig`, `effects: FxStore`, `audio: AudioEngine`, `input: InputState`,
>   `lap_timer`, `respawn`, `physics: PhysicsWorld`, `tuning: Tuning`.
> - "Systems" become free functions taking `&mut Game` / `&Tuning`: `input::sample`, `controller::drive`,
>   `vehicle::respawn`, `vehicle::visuals::update`, `effects::smoke::update`, `camera::follow`, …
>   Called in a fixed, explicit order from the tick/loop (§3.3) — deterministic iteration by `Vec`
>   index, no unordered queries.

> ```
> #[macroquad::main(window_conf)] async fn main() {
>     let mut game = Game::new(Tuning::default());     // preloads assets, sets up PhysicsWorld
>     let mut acc = 0.0;
>     loop {
>         let frame_dt = get_frame_time().min(0.1);    // clamp after hitches/suspend
>         acc += frame_dt;
>         while acc >= FIXED_DT {                       // 1/60 s
>             game.input.sample();                      // per-tick input (L1 rule)
>             controller::drive(&mut game);             // Arcade or Suspension from ControllerStyle
>             game.physics.step(FIXED_DT);
>             let impacts = game.physics.take_impacts();
>             game.audio.on_impacts(&impacts);
>             vehicle::respawn::update(&mut game);
>             lap_timer::update(&mut game, FIXED_DT);
>             acc -= FIXED_DT;
>         }
>         let alpha = acc / FIXED_DT;
>         let render_tf = game.vehicle.render_transform(alpha); // own lerp of prev/current
>         camera::follow(&mut game, render_tf, frame_dt);
>         vehicle::visuals::update(&mut game, render_tf);
>         effects::smoke::update(&mut game, FIXED_DT_or_frame_dt);
>         game.audio.mix_update(&game.camera, render_tf, &game.vehicle.state);
>         renderer::render(&game, render_tf);           // draw_mesh / draw_texture_rect / text
>         next_frame().await;
>     }
> }
> ```

S5 — Renderer and camera (plan §3.4, §3.5, verbatim):

> - Pure CPU stage (headless-testable): `gltf` 1.4.1 parses nodes/meshes/accessors/buffers/textures
>   into `MeshData { positions, uvs, normals, colors, indices }` and a **node table** retaining names
>   (`wheel-front-left`, `wheel-back-left`, … — the names `src/vehicle/visuals.rs:215-263` walks
>   today via Bevy `Name`/`Children`). Vehicle GLBs apply `root_scale = 0.5`; track/decor 1.0.
> - Colormap substitution: replicate the JS loader behaviour (shared `colormap.png` atlas replacing
>   per-GLB textures) in the loader stage, as the Bevy port did in `src/scene_assets.rs`.
> - GPU stage: convert `MeshData` to `macroquad::models::Mesh` + `Texture2D` (PNG via `image` 0.25
>   → `from_rgba8`). `Mesh` indices are `u16`: validate vertex count per primitive at load and split
>   if > 65535 (track tiles and vehicles should fit; assert in R3).
> - Materials: one custom `Material` (`ShaderSource` GLSL) implementing directional light + ambient
>   with the existing uniforms (Sun direction/color from the Godot environment), unlit vertex-color
>   path for the drift ribbon (the Bevy code uses `unlit` + alpha blend +
>   `PrimitiveTopology::TriangleList`, `src/effects/drift_marks.rs:130-166`).
> - **No shadow maps** (human decision: accepted; macroquad has no render graph/shadow support).
>   This is a documented visual parity delta against the Godot/Bevy look (§6); a fake blob shadow under
>   the vehicle stays an optional cheap touch.
> - Draw strategy: one `draw_mesh` per node (16 track tiles + ~6 vehicle nodes + 3 NPC trucks +
>   decorations ≈ low tens of calls, fine on low-end). If the draw-call count grows, static track
>   cells can be merged into one mesh per texture (batching is our own code, not a framework feature).

> `CameraRig` keeps the existing follow/deadzone/speed-remap math (`src/camera.rs:88-137`); the Bevy
> `Camera3d` + `Projection::Perspective` spawn is replaced by building `macroquad::camera::Camera3D`
> per frame from the rig (`fovy` 40° from the Godot parity table, `far` 60) and passing it via
> `set_camera`.

S6 — Audio (plan §3.6, verbatim):

> - `cpal` 0.18.2 opens one output stream; the render callback mixes all active voices into the
>   device buffer. One callback, no extra threads, no per-voice allocs.
> - Voices: sample voices (engine/skid/impact OGG decoded once at load with `symphonia` 0.6.1
>   `vorbis` — or `lewton` 0.10.2 — into `Vec<f32>`; playback rate implements the pitch remaps,
>   volume ramp implements the dB remaps), plus the DSP synths.
> - Reuse `EngineCore` (`src/audio/engine_synth.rs`, pure DSP) and the impact synth math
>   (`src/audio/impact.rs`): only the Bevy `Asset`/`Decodable`/`Source` wrappers
>   (`engine_synth.rs:383,434`, `impact.rs:388,417`) are replaced by mixer voices. Spatial
>   attenuation uses the camera/listener transform (the listener was a `SpatialListener` +
>   `SpatialAudioSink`, `src/audio/mod.rs:586-592`).
> - Tests stay headless: `AudioEngine::render_into(&mut buf, frames)` on a `Vec<f32>`; no audio device
>   needed (this replaces the Bevy `MinimalPlugins` audio app tests in `tests/audio.rs`,
>   `tests/impact.rs`, `tests/synth.rs`).

S7 — Input (plan §3.7, verbatim):

> - Keyboard: macroquad `is_key_down`/`is_key_pressed`/`is_key_released`; mouse unchanged.
> - Touch: macroquad `touches()`/`touches_event()`; the existing `TouchStick` logic
>   (`src/input.rs:89-90,167-191`) and touch auto-gas are ported as-is.
> - Gamepad: **absent from macroquad** — add `gilrs` 0.11.2; poll its events once per frame and fold
>   them into `InputState` (`GamepadAxis`/`Button` mapping from `src/input.rs:71-86`), sample at the
>   start of each fixed tick as before. Gilrs' `libudev` system library is a Linux build requirement
>   (already noted in the current `Cargo.toml` comment about `bevy_gilrs`/`libudev`).

S8 — Testing strategy and CI (plan §5, verbatim):

> CI: `cargo test` · `cargo clippy -- -D warnings` · `cargo fmt --check` · boundary grep ·
> feature-guard checks (`cargo check` with zero or two backends must fail on `compile_error!`) ·
> L1 repeatability (scripted scenario twice in one process, bits equal).

> - Gameplay values and formulas in `src/config.rs` (only the `#[derive(Resource)]` is removed), all
>   `vehicle/controller/*`, steering/accel/remap curves, spring/damper model, camera formulas.
> - Assets: all 21 files in `assets/` (13 GLB, 4 OGG, `colormap.png`, `smoke.png`, 2 reference FBX)
>   and the `root_scale = 0.5` vehicle convention; track cell data `src/track/cells.rs`; map codec
>   `src/track/codec.rs` (zero Bevy imports); lap timer persistence; pure DSP cores.
> - Physics contract *vocabulary* (`BodyConfig`, `BodyShape`, `GroundHit`, `ImpactEvent`,
>   `VelocitySnapshot`) and its observable behaviour; both controller styles; L1 determinism rules.

## Tasks

| ID | Spec | Task | Route | Commit |
| --- | --- | --- | --- | --- |
| T1 | S1, S5, S6, S7 | R0 — Foundation spike: window 1280x720, parse+draw one GLB with colormap texture under the lit shader, cpal tone, gilrs pad detection, rapier3d sphere stepping on a plane at 60 Hz. | inline | 857d702 |
| T2 | S1, S2, S3, S8 | R1 — Foundation: new Cargo.toml (remove bevy/avian3d/bevy_rapier3d, add macroquad/rapier3d/gltf/image/cpal/symphonia/gilrs), `src/math.rs`, `src/physics/mod.rs` contract v2 (`BodyHandle` + `PhysicsWorld::step`), standalone `rapier3d` backend, delete `avian.rs`, update boundary test, headless physics suite green, feature guards. | inline | e1157ca |
| T3 | S1, S2, S4 | R2 — Core game model: `Game` struct + ordered systems; `config.rs` without Resource; `track/cells.rs`, `vehicle/state.rs`, controllers, `respawn.rs`, `touch.rs`, `game/lap_timer.rs`, pure input samplers; `macroquad::math` + own `Transform`; pure suites green. | inline | 4299cb5 |
| T4 | S1, S5 | R3 — Assets + renderer: `src/gfx/` gltf parse (node names, bounds, root_scale 0.5, colormap substitution) + GPU mesh/texture upload + lit shader; track 16-cell spawn + colliders; 3 NPC trucks; 60x60 ground; follow camera; parse tests on all 13 GLBs. | worker `gentle-ai-worker` (`my3oq3a9-1-x9zh`) + parent verify/commit | b519000 |
| T5 | S1, S4 | R4 — Physics integration + arcade parity: `PhysicsWorld` in fixed tick, arcade controller on rapier, ground ray, normal alignment, landing nudge, model offset, wall impacts, interpolation alpha; scripted headless scenarios + L1 repeatability. | worker `gentle-ai-worker` (`my4cw9ac-1-5b77`) + parent verify/commit | 827b409 |
| T6 | S1, S2 | R5 — Suspension on rapier: 4 wheel rays, spring/damper, traction, lateral grip, average-normal alignment; runtime ControllerStyle switch; ride height/no sink/drive/steer/brake tests. | worker `gentle-ai-worker` (`my4dfwql-2-211v`) + parent verify/commit | 5ae5dd9 |
| T7 | S1, S4, S5 | R6 — Visual feedback + camera polish: body tilt, wheel spin/yaw via GLB node names, pooled smoke quads, drift ribbon mesh, motorcycle variant, camera remap/fov 40/far 60; logic-level visuals tests ported. | worker `gentle-ai-worker` (`my4qijds-1-akx0`) + parent verify/commit | 173c93d |
| T8 | S1, S6 | R7 — Audio: cpal mixer + OGG decode (symphonia or lewton), sample voices with volume/pitch remaps, spatial attenuation, EngineCore synth and impact synth as mixer voices, delete Bevy wrappers; buffer-rendered tests green. | worker `gentle-ai-worker` + parent verify/commit | 7be9885 |
| T9 | S1, S7, S8 | R8 — Extras + input: keyboard/touch via macroquad, gamepad via gilrs, map codec, lap timer persistence, touch auto-gas; reachability table, codec round-trip, persistence tests. | worker `gentle-ai-worker` (my4t89k0-1-djpg) + parent verify/commit | 27d65f3 |
| T10 | S1, S8 | R9 — Cleanup + validation: remove dead Bevy code, `tests/legacy/`, stale deps; clippy -D warnings, fmt; README updated; mark bevy plan superseded; L1 repeatability in CI; CI green. | inline (parent) | 37171ce (+ baaaf22 correction) |

## Log

L1 — (user request, verbatim):

```
do @docs/macroquad-port-plan.md, divide in tasks,
after each task report findings and next step,
when finish all report findings and next step.
```

L2 — (evidence, branch + plan status, verbatim summary):

The port starts on branch `feat/macroquad-port` from the M8-complete Bevy tree (HEAD `6132933`,
`docs/macroquad-port-plan.md` untracked in the source tree, 580 Cargo packages of which 68 bevy*).
Task board created before the first source write with 10 tasks (R0–R9). Host state: cargo 1.100.1,
rustc 1.100.1, crates registry reachable (index.crates.io HTTP 200); local registry cache already
holds macroquad 0.4.16, rapier3d 0.36.1, gltf 1.4.1, image 0.25.10, cpal 0.17.3, gilrs 0.11.2,
lewton 0.10.2.

L3 — T1 (R0) evidence, 2026-12-25:

`spike/` standalone crate (edition 2024, macroquad 0.4.16, rapier3d 0.36.1, gltf 1.4.1, image
0.25.10, cpal 0.18.2, gilrs 0.11.2) instead of `examples/`: the base crate still links the Bevy
0.20.1 tree, so a standalone crate was needed to compile the spike without building Bevy. It is
intended to become the R1 scaffolding (pure parse stage + physics adapter + shader source + tone
callback).

`cargo run --manifest-path spike/Cargo.toml --bin checks` → exit 0, `R0 spike checks OK`:
- gltf-parse: `assets/models/vehicle-truck-red.glb` → 6 nodes (names `underside`,
  `wheel-back-left`, `wheel-back-right`, `wheel-front-left`, `wheel-front-right`, `body`), 6 meshes,
  1664 vertices, 2838 indices, bounds `[-0.75, -0.3, -1.4]..[0.75, 0.9, 1.4]`.
- png-decode: `assets/models/Textures/colormap.png` → 512×512 RGBA (1048576 bytes).
- lit-shader-source: GLSL `#version 100` vertex/fragment strings with `position`, `normal`
  attributes and `Texture`, `light_dir`, `light_color`, `ambient_color` uniforms (directional +
  ambient, no shadow maps).
- rapier-step: `PhysicsWorld` (rapier3d 0.36.1 standalone) at `dt = 1/60`, dynamic CCD sphere on a
  fixed cuboid ground → final_y 0.5999, min_y 0.5538, `cast_ray_and_get_normal` hit with normal
  `[0, 1, 0]`.
- cpal-callback: default output device `Default Audio Device`, 48000 Hz, 15 callbacks in 300 ms,
  peak 0.200 (two harmless underrun warnings on stream stop).
- gilrs-init: initialized, 0 gamepads connected on the host.

`cargo build --manifest-path spike/Cargo.toml` → exit 0, windowed binary `macroquad_spike` built
(1280×720 `Conf`, high_dpi, `Camera3D` fovy 40°/z_far 60, `load_material` with the GLSL lit shader,
`Texture2D::from_rgba8`, `draw_mesh`, cpal tone thread, gilrs detection in `main.rs`). Running the
windowed binary on this host panics at miniquad `XOpenDisplay() failed!` because the host has no X
or Wayland display; the GL draw path itself could not be visually verified here. No stop gate per
plan §4; every non-GL mechanism is proven, and the GL code path compiles.

API deltas observed: cpal 0.18.2 has `SupportedStreamConfig::config()` → `StreamConfig` passed by
value, `sample_rate()` returns `u32`, error callback takes `cpal::Error`, device name via
`device.description().name()`; rapier3d 0.36.1 ships the bundled `PhysicsWorld` wrapper
(`step`, `insert`, `insert_body`, `insert_collider`, `cast_ray_and_get_normal`, handles and
`IntegrationParameters.dt`); macroquad `Camera3D` uses `z_near`/`z_far` fields and
`ShaderSource`/`UniformDesc` come from `macroquad::miniquad`.

Risk: item 5 (Cargo.toml dependency/installer surface added in the spike; no release, CI or
dependency of the shipped crate changed yet — spike is a standalone scratch crate).

L4 — T2 (R1) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my3kmtny-2-ghu2`, parent
verified + committed e1157ca):

Slice boundary: this foundation slice parks every not-yet-ported module byte-identically under
`legacy/src/<path>` (26 files; `src/physics/avian.rs` included as history) and the 15 unported
tests under `tests/legacy/<name>.rs`; `src/` now holds only `lib.rs`, `main.rs` (macroquad
1280x720 stub), `math.rs`, `physics/mod.rs`, `physics/rapier.rs`. `cargo metadata` confirms only
`tests/boundaries.rs`, `tests/math.rs`, `tests/physics.rs` are test targets. This slice is a
migration foundation (41 file moves + 1775 inserted lines): recorded as one work-unit commit;
the branch also carries the historical M0–M8 commits from its base branch.

Changes: `Cargo.toml` drops bevy/avian3d/bevy_rapier3d and declares macroquad 0.4.16
(default-features=false), rapier3d 0.36.1 optional behind default `rapier`, gltf 1.4.1, image
0.25.10 (png), cpal 0.18.2, symphonia 0.6.1 (vorbis), gilrs 0.11.2, serde/serde_json;
`Cargo.lock` regenerated to 189 packages (no bevy*, no avian3d/bevy_rapier3d/oxijolt);
`src/math.rs` adds the crate `Transform` (IDENTITY, Default, from_translation/rotation/scale/
xyz, mul_transform, lerp with slerp, normalized local_x/y/z) and re-exports macroquad math types;
`src/physics/mod.rs` is contract v2 (`BodyHandle(pub u32)`, BodyShape, BodyConfig, GroundHit,
ImpactEvent{body: BodyHandle}, VelocitySnapshot, VEHICLE_LAYER=8, zero-backend compile_error!);
`src/physics/rapier.rs` implements `PhysicsWorld` over standalone rapier3d 0.36.1 (bundled
PhysicsWorld wrapper, glamx↔macroquad conversions confined to this file, InteractionGroups 3-arg,
ColliderBuilder::mass, ActiveEvents::COLLISION_EVENTS, reset_forces+reset_torques after each
step, pre-step sample for ImpactEvent relative speed/midpoint, probe_ray via
cast_ray_and_get_normal with QueryFilter excluding the excluded body, take_impacts drains queue,
body_transform replaces mirror_transforms); boundary test scans `src/` recursively for `bevy`
(anywhere) and `rapier3d|oxijolt` outside `src/physics/rapier.rs`; feature guard checks zero
backends fails with `no physics backend selected` and default/`rapier` pass; ci_matrix.sh is
single-backend.

Parent verification: `cargo test` exit 0 — boundaries 2/2, math 4/4, physics 8/8 (sphere rests
at y≈0.49990; probe hit normal +Y, distance/miss; velocity round-trip; force pushes and clears
after one step; force_at_point +Y angular; falling body ImpactEvent relative_speed>2.0 with
point.y in range and queue drain; body_transform follows set position/rotation scale ONE; static
cuboid velocity zero); `cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check`
clean; `bash scripts/feature_guard.sh` OK; grep finds no `bevy` in src and no
`rapier3d|oxijolt` outside the backend file.

Residuals: (a) R1 physics tests use literal `body_restitution = 0.0` from the R1 task brief while
`legacy/src/config.rs` `Tuning::default().body_restitution` is 0.1 — R2 restores config and keeps
the literal goldens (real physics scenarios in R4 use Tuning values); (b) `legacy/src/physics/
avian.rs` is archived history, not compiled (deletion deferred to R9 cleanup); (c)
`[lints.cargo] unused_dependencies = "allow"` is temporary because R1 declares later-slice
crates before use; remove it as slices land.

Risk: item 5 (Cargo.toml/Cargo.lock dependency surface replaced: bevy tree removed, macroquad +
rapier3d + later-slice crates added; `scripts/ci_matrix.sh` and `scripts/feature_guard.sh`
changed and observed green).

L5 — T3 (R2) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my3o6gyj-4-3j35`, parent
verified + committed 4299cb5):

Slice boundary: R2 ports 13 parked source files into `src/` (config, input, track cells/codec +
minimal track/mod.rs with VEHICLE_SPAWN, vehicle mod/state/respawn/touch, controller mod/arcade/
suspension, game mod/lap_timer) and 3 parked tests into `tests/` (bounds, codec, lap_timer), plus
rewrites tests/input.rs, tests/controllers.rs and tests/math.rs (35 tests incl. R1 Transform).
`src/` now holds 20 compiled files (R1 foundation + R2 model); `src/main.rs` stays the macroquad
1280x720 stub (game-loop wiring is R3/R4). Commit 4299cb5 is a migration work unit with moved
files tracked as deletions + additions; the branch also carries the historical M0–M8 base commits
(24 022 authored changed lines in 79 commits since main, lock files excluded). Recorded slice
boundary in this log; delivery shape (PR slices/chained) is a user decision, no push/PR done.

Changes: `src/config.rs` plain `Tuning` (values unchanged, `body_restitution = 0.1` restored);
`src/track/cells.rs` + `codec.rs` with `crate::math::Vec3` and serde; `src/vehicle/state.rs`
plain `VehicleInput`/`VehicleState`; `src/vehicle/mod.rs` keeps `model_basis`, `GroundRay`
(normalized `Vec3` dir), plain marker/state structs and pure model placement helpers extracted
from the still-parked visuals (`model_transform`, `model_transform_for`, `model_offset_y_for`);
`src/vehicle/controller/mod.rs` `ControllerStyle`, `align_up_step`, `body_config`, `ground_ray_for`,
`spawn_body`/`spawn_vehicle_body`, documented minimal `switch_controller_style` seam (retired body
left in `PhysicsWorld` because contract v2 has no despawn; full switch acceptance is R5);
`arcade.rs`/`suspension.rs` formulas untouched, Bevy systems replaced by `drive(&mut Game)`
reading `Game` fields and using the `PhysicsWorld` contract; `respawn.rs` plain `update(&mut Game)`;
`touch.rs` pure `touch_control` + `apply_touch_auto_gas`; `src/game/mod.rs` `Game` with R2 fields
(tuning, physics, input, touch_stick, controller_style, body, vehicle_state, ground_ray,
respawn_point, lap_timer) and `new`/`with_lap_timer`/`with_style`/`fixed_dt`; `lap_timer.rs`
plain `LapTimer` + `update_lap_timer(&mut Game, dt)` (JS goldens and persistence kept);
`src/input.rs` pure samplers (`apply_deadzone`, `gamepad_input`, `TouchStick` state machine and an
engine-free `Key` abstraction for keyboard mapping, R8 maps macroquad keys); `src/lib.rs` declares
config, game, input, math, physics, track, vehicle.

Parent verification: `cargo test` exit 0 — 82 passed, 0 failed across tests/boundaries (2),
bounds (1), codec (8), controllers (9), input (9), lap_timer (10), math (35), physics (8);
`cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean;
`bash scripts/feature_guard.sh` OK; `bash scripts/ci_matrix.sh` OK per worker; grep finds no `bevy`
in src and no `rapier3d|oxijolt` outside the backend file; R1 goldens remain green.

Parked remainders for later slices: sources `legacy/src/audio/{engine_synth,impact,mod}.rs`,
`camera.rs`, `effects/{drift_marks,mod,smoke}.rs`, `physics/avian.rs`, `scene_assets.rs`,
`track/{colliders,decor,mod}.rs`, `vehicle/{variant,visuals}.rs`; tests
`tests/legacy/{assets,audio,camera,controllers,effects,impact,input,math,parity,synth,track,visuals}.rs`.
Deferred inside those parked suites: style-switch tests (`needs R5`, presentation unchanged test
needs parked camera), gamepad/touch device polling systems (`R8`), audio_* and drift/smoke/
motorcycle visuals math sections (`R6/R7`), R3+ track/render/asset tests. `tests/bounds.rs` carries
local `VEHICLE_ROOT_SCALE`/`model_path` because `scene_assets.rs` stays parked until R3;
`Game::new` uses `default_storage_dir` and is not exercised by R2 tests (tests use isolated temp
dirs via `with_lap_timer`). Cargo.toml/Cargo.lock/scripts unchanged in R2.

Handoff to next session: T4 (R3 — Assets + renderer) is the next runnable task; R1 foundation and
R2 model suites are green at commit 4299cb5 (docs commit follows). Nothing in T4+ has been started
(no gfx, track spawn, camera, effects, audio, or input device wiring yet).

Risk: none (behavior-preserving port with pure suites green; dependencies, CI scripts and the
public contract were not changed in R2).

L6 — T4 (R3) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my3oq3a9-1-x9zh`, parent
verified + committed b519000):

Slice boundary: R3 adds `src/gfx/` (mod, assets, gltf, mesh, shader, gpu), `src/camera.rs`,
`src/track/{colliders,decor}.rs`, merges `src/track/mod.rs` with VEHICLE_SPAWN, extends
`src/game/mod.rs` (camera, track, npc_trucks), `src/lib.rs`, replaces the `src/main.rs` stub with
a real macroquad asset-load/camera/draw loop (R4 tick wiring still marked stub), updates
`tests/bounds.rs` to use `gfx::assets` constants, and adds headless tests `tests/assets.rs` (7),
`tests/camera.rs` (12), `tests/track.rs` (13). The same commit deletes the 8 fully ported parked
copies: `legacy/src/scene_assets.rs`, `legacy/src/camera.rs`, `legacy/src/track/{mod,colliders,
decor}.rs`, `tests/legacy/{assets,camera,track}.rs` (git records three as renames).

Changes: pure glTF parse stage (gltf 1.4.1) decodes all 13 GLBs into `MeshData {positions, uvs,
normals, colors, indices}` with a node table retaining GLB node names and world-space bounds,
vehicle `root_scale = 0.5` via `root_scale_for`, and the JS loader colormap rule (image uri
`Textures/colormap.png` resolves to the shared atlas loaded once); CPU mesh packing/validation
against macroquad `Mesh` u16 indices with split above 65535 plus ground-box mesh; GPU stage
(`gpu.rs`) uploads textures via `image` PNG decode → `Texture2D::from_rgba8` and meshes, one lit
`Material`/GLSL shader (directional + ambient from the Godot main environment/Sun, no shadow maps,
normals transformed by the model matrix) and the unlit vertex-color shader ready for R6; camera
rig keeps legacy follow/deadzone/speed-remap math and builds `Camera3D` fovy 40 / z_far 60;
track spawns 16 cell visuals, 86 colliders via `physics::spawn_static_cuboid`, 3 NPC trucks from
the JS table and the 60×60 ground plane. Formulas, paths, scale and collider recipes are unchanged
from the ported legacy sources.

Parent verification at b519000: `cargo test --all-targets` exit 0 — 114 passed, 0 failed across 11
targets (assets 7, boundaries 2, bounds 1, camera 12, codec 8, controllers 9, input 9, lap_timer
10, math 35, physics 8, track 13); `cargo clippy --all-targets -- -D warnings` clean;
`cargo fmt --check` clean; `bash scripts/feature_guard.sh` OK (zero backends fails with `no physics
backend selected`, default and `rapier` pass); `cargo build` OK; grep finds no `bevy` in `src/`, no
`rapier3d|oxijolt` outside `src/physics/rapier.rs`, no `macroquad::audio`; `scripts/ci_matrix.sh`
OK per worker.

Parity deltas recorded: no shadow maps (settled); custom directional+ambient shader replaces
PBR/StandardMaterial/Environment/SSAO/glow/tonemap; GLB materials are double-sided baseColorTexture
so culling stays off and the shared colormap is bound once; ground grey comes from vertex color with
a white fallback texture; node normals transformed in the vertex shader (rotated-node lighting
improvement). Not verifiable on this host: windowed GL run (no X/Wayland display), so the R3 manual
acceptance `track renders textured, 3 NPC trucks, vehicle collides with walls` is compile/headless
verified only and stays a pending manual check on a machine with a display.

Parked remainders for later slices: `legacy/src/audio/{engine_synth,impact,mod}.rs` (R7),
`legacy/src/effects/{drift_marks,mod,smoke}.rs` (R6), `legacy/src/physics/avian.rs` (R9 archive),
`legacy/src/vehicle/{variant,visuals}.rs` (R6/R5), and
`tests/legacy/{audio,controllers,effects,impact,input,math,parity,synth,visuals}.rs`. Deferred
sections stay as noted in L5 plus R4 physics tick wiring, R5 style-switch tests, R6 visuals and
R7/R8 audio/input device wiring. Cargo.toml/Cargo.lock/scripts unchanged in R3.

Risk: item 5 (delivery/environment: GPU upload/draw and shader compile paths can only be verified
by a windowed run, unavailable on this host); item 6 (no automated test would catch a regression in
actual lit brightness/UV orientation).

Handoff to next session: T5 (R4 — Physics integration + arcade parity) is the next runnable task;
R1–R3 suites are green at commit b519000 (docs commit follows). Nothing in R4+ has been started
(no fixed-tick physics wiring, arcade-on-rapier scenarios, L1 repeatability, effects, audio or
input device polling yet).

L7 — (user decision, verbatim, after R3 was closed):

```
stop after R3 before R4, we'll continue tomorrow
```

Session closes after R3; R4 waits for the next session.

L8 — (user request, verbatim, next session):

```
do @docs/macroquad-port-plan.md, do from R4 to R9.
delegate each task. it's done from R0 to R3
after each task report findings and next step,
when finish all report findings and next step.
```

Route change per this request: T5–T10 are delegated to `gentle-ai-worker` (parent verifies,
commits the work unit and records evidence here after each task).

L9 — T5 (R4) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my4cw9ac-1-5b77`, parent
verified + committed 827b409):

Slice boundary: R4 wires the fixed 60 Hz tick and arcade-on-rapier parity. Commit 827b409
(1343 insertions / 386 deletions incl. the deleted parked `tests/legacy/parity.rs`, 1212 of the
insertions being new headless test code); delivery shape (PR slices/chained) stays a user
decision, no push/PR done.

Changes: `src/main.rs` runs the accumulator loop (`frame_dt.min(0.1)`, `while accumulator >=
fixed_dt`), samples `input::sample_keyboard()` per tick, calls `game::fixed_tick`, renders with
alpha-interpolated `Game::render_transform(alpha)` and follows the camera on the interpolated
translation; `src/game/mod.rs` adds `render_previous`/`render_current` poses,
`capture_render_pose`, `render_transform` (own prev/current lerp) and the ordered `fixed_tick`
(drive -> `physics.step(dt)` -> `take_impacts` -> `respawn::update` -> `lap_timer::update` ->
pose capture, returning drained `ImpactEvent`s); `src/vehicle/controller/mod.rs` adds
`controller::drive` dispatching by `ControllerStyle`; `src/input.rs` adds macroquad keyboard
`sample_keyboard` + `KeyCode` mapping; `src/lib.rs` docs; `tests/controllers.rs` step helper
exercises the dispatcher; new `tests/arcade_parity.rs` (13 scripted arcade scenarios: ground
ray/normal, alignment, landing nudge, model offset, wall impact, respawn, straight-run steady
speed, fixed tick drains impacts/lap timer, interpolation alpha), new `tests/parity.rs`
(2 golden-snapshot regression locks on `PhysicsWorld`/`Game`, no ECS harness), new
`tests/repeatability.rs` (L1 scripted scenario twice in one process, bit-exact f32 compare);
`tests/legacy/parity.rs` deleted after full port.

Parent verification at 827b409: `cargo test --all-targets` exit 0 — 130 passed, 0 failed across
14 targets (arcade_parity 13, assets 7, boundaries 2, bounds 1, camera 12, codec 8, controllers
9, input 9, lap_timer 10, math 35, parity 2, physics 8, repeatability 1, track 13);
`cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean; `bash
scripts/feature_guard.sh` OK (zero backends fails with `no physics backend selected`, default
and `rapier` pass); boundary grep: `bevy` in `src/` 0, `rapier3d|oxijolt` outside
`src/physics/rapier.rs` 0, `macroquad::audio` 0; `cargo build` OK. Golden snapshot numbers from
the legacy parity suite are preserved as rapier3d regression locks.

Manual acceptance "manual drive parity with the Godot formulas": pending, not runnable on this
host (no X/Wayland display); never claimed green.

Residuals: `tests/legacy/controllers.rs` remains parked (4 tests: style switch in place/unchanged,
both styles' `VehicleState`, runtime switch without restart) for R5; R4 only samples keyboard in
the windowed loop (gamepad/touch/touch auto-gas are R8); drained impacts are discarded in
`src/main.rs` until the R7 audio impact lane; R7 audio and R6 effects/camera polish untouched.
Cargo.toml/Cargo.lock/scripts unchanged in R4.

Risk: none (no dependency/contract/CI change; physics contract, tuning values and CI scripts
untouched, all suites green; the windowed path compiles and the manual display check stays
pending as recorded in L6).

Handoff: T6 (R5 — Realistic suspension on rapier) is the next runnable task; R1–R4 suites green
at 827b409 (docs commit follows).

L10 — T6 (R5) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my4dfwql-2-211v`, parent
verified + committed 5ae5dd9):

Slice boundary: R5 completes the suspension controller slice on rapier and the runtime
`ControllerStyle` switch. Commit 5ae5dd9 (515 insertions / 675 deletions, incl. the deleted
parked `tests/legacy/controllers.rs`). Delivery shape stays a user decision; no push/PR.

Changes: `src/physics/mod.rs` documents a new additive contract service
`PhysicsWorld::remove_body` (retires a body and its collider, drops queued impacts naming it,
retired/unknown handles are no-ops, queries observe removal immediately); `src/physics/rapier.rs`
implements it over rapier body removal + impact purge; `src/vehicle/controller/mod.rs`
`switch_controller_style` reads the current pose, retires the old body, spawns the replacement at
the preserved position/rotation for the new style and resets contract state; `src/input.rs` adds
`style_switch_pressed()` (Tab, `is_key_pressed`) and `src/main.rs` toggles Arcade/Suspension per
frame without restart; `src/lib.rs` docs; `tests/controllers.rs` ports the 4 parked tests
(`style_switch_rebuilds_the_body_in_place_and_keeps_the_mesh`,
`style_switch_does_nothing_while_the_style_is_unchanged`,
`both_styles_produce_vehicle_state_the_presentation_consumes_unchanged`,
`runtime_switch_drives_without_restart`) plus a new suspension `fixed_tick`/render-pose test;
`tests/physics.rs` adds 2 retirement contract tests (geometry removed + retired handle no-op;
queued impact purge while other bodies keep stepping/querying); `tests/legacy/controllers.rs`
deleted (fully ported, nothing parked left). Suspension formulas and tuning values unchanged
from R2/R4; no Cargo.toml/Cargo.lock/scripts changes.

Parent verification at 5ae5dd9: `cargo test --all-targets` exit 0 — 137 passed, 0 failed across
14 test targets (arcade_parity 13, assets 7, boundaries 2, bounds 1, camera 12, codec 8,
controllers 14, input 9, lap_timer 10, math 35, parity 2, physics 10, repeatability 1, track
13); `cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean; `bash
scripts/feature_guard.sh` OK; boundary grep: `bevy` in `src/` 0, `rapier3d|oxijolt` outside
`src/physics/rapier.rs` 0, `macroquad::audio` 0.

Not verified: manual windowed Tab style-switch and suspension ride/drive visual check remain
pending on a host with a display (no X/Wayland here); headless contract and compile paths green.

Residuals: audio consumer of `VehicleState` lands in R7; `tests/legacy/{audio,effects,impact,
input,math,synth,visuals}.rs` and parked legacy sources remain for R6–R9.

Risk: none (additive contract service, requested behavior change; dependencies, tuning values
and CI scripts untouched, all suites green).

Handoff: T7 (R6 — Visual feedback + camera polish) is the next runnable task; R1–R5 suites green
at 5ae5dd9.

L11 — T7 (R6) evidence, 2026-12-25 (worker `gentle-ai-worker`, task `my4qijds-1-akx0`, parent
verified + committed 173c93d):

Slice boundary: R6 completes the visual-feedback and camera-polish slice on macroquad. Commit
173c93d (3314 insertions / 2269 deletions, incl. the deleted parked `tests/legacy/visuals.rs`
and `tests/legacy/effects.rs`). Delivery shape stays a user decision; no push/PR.

Changes: new `src/effects/{mod,smoke,drift_marks}.rs` (seeded jitter, ring-buffer smoke pool and
billboard mesh data following Particles.js curves, drift-marks gate/alpha/segment/ring buffer
following DriftMarks.js); new `src/vehicle/{variant,visuals}.rs` (body tilt/rest, wheel spin/yaw
via retained GLB node names, `VehicleVariant` with motorcycle fork/lean/single trail); new
`src/gfx/nodes.rs` (pure node-override merge and parent-tree world-transform resolution) with
`src/gfx/gpu.rs` retaining node parent/local transforms and `draw_model_with_overrides`;
`src/game/mod.rs` gains `visual: VehicleVisual` and `effects: FxStore`; `src/main.rs` attaches
GLB node markers, updates visuals/effects per frame, draws the overridden vehicle and the unlit
smoke/ribbon paths; `src/lib.rs` declares `effects`. Camera speed remap/fov 40/far 60 and the
per-frame `Camera3D` rig path were already implemented in R3 (`tests/camera.rs`, 12 tests,
unchanged and green). Formulas/tuning values unchanged from the legacy sources; no
Cargo.toml/Cargo.lock/scripts changes.

Parent verification at 173c93d: `cargo test --all-targets` exit 0 — 169 passed, 0 failed across
17 targets (arcade_parity 13, assets 7, boundaries 2, bounds 1, camera 12, codec 8, controllers
14, input 9, lap_timer 10, math 35, parity 2, physics 10, repeatability 1, track 13, visuals 32);
`cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean; `bash
scripts/feature_guard.sh` OK; boundary grep: `bevy` in `src/` 0, `rapier3d|oxijolt` outside
`src/physics/rapier.rs` 0, `macroquad::audio` 0.

Native review of this candidate (base `5ae5dd97f1b25e5f499d6020ccf4c6281f3a462d`, committedOnly)
was STOPPED at `review.start` with `lens_context_budget_exceeded`: the candidate's complete
reviewer evidence exceeds the native context budget, so no review authority was created and
nothing has to be abandoned or repaired. Ledger continuation: review the change as smaller
candidates under the budget, or disable the switch for this clone. R1–R5 candidates have no
native review lineages either, so review coverage lags the slices; this is not claimed green.

Not verified: manual windowed visuals check (draw wiring, smoke billboards, drift ribbon,
motorcycle variant) is pending on a host with a display (no X/Wayland here).

Residuals: `tests/legacy/{audio,impact,input,math,synth}.rs` remain parked for R7–R9 (effects
and visuals are now ported and deleted). Audio consumer of `VehicleState` lands in R7.

Risk: item 6 (GPU node-override, smoke billboard and drift-ribbon draw paths compile with green
logic tests, but no automated test covers actual GL draw output on this headless host).

Handoff: T8 (R7 — Audio) is the next runnable task; R1–R6 suites green at 173c93d.

L12 — T8 (R7) evidence, 2026-12-26 (worktree left by the previous session, parent verified +
committed 7be9885):

Slice boundary: R7 completes the audio slice on macroquad, replacing the Bevy audio wrappers
with an engine-free buffer-rendered mixer plus the single `cpal` output stream. Commit 7be9885
(4104 insertions / 1212 deletions incl. the deleted parked `tests/legacy/audio.rs` and the moved
`tests/legacy/impact.rs`/`synth.rs`; 169 of the insertions are the new `tests/audio.rs` after the
renames). Delivery shape stays a user decision; no push/PR.

Changes: new `src/audio/mod.rs` (Godot `vehicle.gd` volume/pitch remap goldens, JS `Audio.js`
3-gear RPM model, spatial attenuation/cutoff from the camera/listener transform, skid gate,
engine sample/synth mode switching, pooled one-shot impact voices, soft limiter keeping the mix
inside (-1, 1), `AudioEngine::render_into`/`next_sample`/`mix_update`/`on_impacts`/`load_samples`,
`lewton` 0.10.2 OGG Vorbis decode because symphonia 0.6.1 with only `vorbis` ships no OGG
demuxer); new `src/audio/output.rs` (`cpal` 0.18.2 one stream, one callback mixing through the
shared `AudioEngine` handle, samples `f32`/`i16`/`u16`, logs and keeps running when no device);
new `src/audio/engine_synth.rs` and `src/audio/impact.rs` (pure DSP cores ported with the Bevy
`Asset`/`Decodable`/`Source` wrappers replaced by mixer voices; goldens unchanged);
`src/game/mod.rs` gains `audio: AudioEngine`; `src/main.rs` opens `AudioOutput`, loads OGGs from
the assets root, feeds `fixed_tick` impacts to `game.audio.on_impacts` and calls `mix_update`
with the camera rig transform, render transform and vehicle state; `src/lib.rs` docs;
`tests/audio.rs` (22 buffer-rendered tests: Godot/JS remap goldens, 3-gear curve, spatial
attenuation from the camera transform, impact one-shot drain, engine mode switching, decoded
shipped OGGs, pitch/volume remap in the rendered buffer, mix never exceeds unity); `tests/synth.rs`
(6) and `tests/impact.rs` (7) ported to buffer-render assertions (the two Bevy decoder-wrapper
tests replaced by mono-stream/monobank buffer assertions); `Cargo.toml` adds `lewton = "0.10.2"`
(plan §7 allows lewton 0.10.2) and `Cargo.lock` grows 27 lines. `tests/legacy/audio.rs` deleted
(fully ported; the 3 Bevy `spawn_*` wrapper tests were replaced by direct mixer tests);
`tests/legacy/{impact,synth}.rs` moved to `tests/`.

Parent verification at 7be9885: `cargo test --all-targets` exit 0 — 199 passed, 0 failed across
19 targets (arcade_parity 13, assets 7, audio 22, boundaries 2, bounds 1, camera 12, codec 8,
controllers 14, impact 7, input 9, lap_timer 10, math 35, parity 2, physics 10, repeatability 1,
synth 6, track 13, visuals 32); `cargo clippy --all-targets -- -D warnings` clean;
`cargo fmt --check` clean; `bash scripts/feature_guard.sh` OK (zero backends fails with `no
physics backend selected`, default and `rapier` pass); `scripts/ci_matrix.sh` OK; boundary grep:
`bevy` in `src/` 0, `rapier3d|oxijolt` outside `src/physics/rapier.rs` 0, `macroquad::audio` 0.

Not verified: manual audio check through the windowed game path is pending on a host with a
display (no X/Wayland here; `AudioOutput::open` degrades to logged silence without a device). The
`cpal` callback path itself was proven in the R0 spike on this host (48000 Hz, callbacks).

Residuals: `tests/legacy/{input,math}.rs` remain parked for R8 (the audio section of
`tests/legacy/math.rs` is now ported into `tests/audio.rs`); `legacy/src/audio/*` and the other
`legacy/src/` history files stay until R9 cleanup; `lewton` 0.10.2 is kept alongside `symphonia`
(the plan allows either; only lewton decodes OGG as configured).

Risk: item 5 (Cargo.toml/Cargo.lock dependency surface adds `lewton`; audio device callback path
is compile/buffer-test verified here but the windowed manual check is pending) and item 6 (no
automated test covers the actual `cpal` callback output on a real device; buffer-rendered tests
cover the mixer math).

Handoff: T9 (R8 — Extras + input) is the next runnable task; R1–R7 suites green at 7be9885.

L13 — T9 (R8) evidence, 2026-12-26 (worker `gentle-ai-worker`, task `my4t89k0-1-djpg`, parent
verified + committed 27d65f3):

Slice boundary: R8 completes the input/extras slice on macroquad. Commit 27d65f3 (775 insertions /
18 deletions across 3 files plus the deleted parked `tests/legacy/input.rs` and
`tests/legacy/math.rs`); branch carries 28483 authored changed lines in 91 commits since main
(lock files excluded), past the ~400-line review slice (recorded per delivery-shape note).
Delivery shape stays a user decision; no push/PR done.

Changes: `src/input.rs` adds `GamepadControl` + the JS `Controls.js` element tables
(`gilrs_axis_control` LeftStickX→Steer, `gilrs_button_control` RightTrigger2/LeftTrigger2/Start),
`GamepadPad` raw state with `apply_gilrs_axis`/`apply_gilrs_button`, `fold_gamepad` (lowest-pad,
active-axis overwrite preserving keyboard values on untouched axes), `style_switch_edge`,
`GamepadInput` gilrs adapter (`open`/`disabled`/`poll`/`pads`/`take_style_switch`) draining events
once per frame and rebuilding pads in ascending id order, `Key::Tab` +
`keyboard_style_switch`, engine-free `TouchPhase`/`TouchPoint`/`update_touch_stick` (captured pointer
drags, ends on release/cancel, lowest-id pressed touch captures the stick) plus
`touch_style_switch` (two-finger gesture, second finger toggles style while the lowest-id pointer
keeps the steering stick) and the `sample_touches` macroquad `touches()` adapter; `src/main.rs`
opens `GamepadInput::open()` with logged fallback to `disabled()`, polls gilrs and macroquad
touches once per frame, edge-switches Arcade/Suspension from Tab, gamepad Start or two-finger
touch, and per fixed tick folds keyboard+gamepad (`fold_gamepad`) then applies
`touch::apply_touch_auto_gas`; `tests/input.rs` ports the remaining legacy input sections to direct
pure-function tests and adds gilrs mapping/fold/disabled-poller tests, pure touch-stick/style-switch
tests, and extends the reachability table with style switch and touch auto-gas. Map codec
(`tests/codec.rs`, 8 tests incl. round-trip) and lap-timer restart persistence
(`tests/lap_timer.rs`, 10 tests incl. `complete_loop_crossing_increments_lap_sets_best_and_persists`)
already satisfied the R8 acceptance through public interfaces (unchanged, re-verified).
`tests/legacy/input.rs` deleted (fully ported); `tests/legacy/math.rs` deleted (content fully covered
by `tests/math.rs` 35, `tests/visuals.rs` 32 and `tests/audio.rs` 22 — every legacy test name maps
to a current test). No Cargo.toml/Cargo.lock/scripts changes; tuning/physics/audio/gfx untouched.

Parent verification at 27d65f3: `cargo test --all-targets` exit 0 — 209 passed, 0 failed across
18 integration targets (arcade_parity 13, assets 7, audio 22, boundaries 2, bounds 1, camera 12,
codec 8, controllers 14, impact 7, input 14, lap_timer 10, math 35, parity 2, physics 10,
repeatability 1, synth 6, track 13, visuals 32); `cargo clippy --all-targets -- -D warnings`
clean; `cargo fmt --check` clean; `bash scripts/feature_guard.sh` OK (zero backends fails with
`no physics backend selected`, default and `rapier` pass); boundary grep: `bevy` in `src/` 0,
`rapier3d|oxijolt` outside `src/physics/rapier.rs` 0, `macroquad::audio` 0; `cargo build` OK;
`tests/legacy/` is now empty (no parked tests remain).

Not verified: manual windowed gamepad/touch/keyboard play (real gilrs device, real macroquad
touch events, two-finger style switch, touch auto-gas on screen) is pending on a host with a
display and input hardware (no X/Wayland here); the mapping/fold/touch-stick logic is headless
tested and the windowed adapter path compiles.

Residuals: R9 (T10) remains: remove `legacy/src/` history files (incl. `legacy/src/audio/*`, `physics/
avian.rs`, `scene_assets.rs`), drop the now-empty `tests/legacy/` reference from docs, stale deps
(`symphonia` alongside `lewton` in Cargo.toml/Cargo.lock, `[lints.cargo] unused_dependencies =
"allow"`), clippy `-D warnings` + fmt in CI, README updated, `docs/bevy-port-plan.md` marked
superseded, L1 repeatability in CI. TDD note: worker authored tests and implementation in one
pass, so a separate pre-implementation RED run was not captured for the new bindings; existing
keyboard/touch mapping tests stayed green and new regression assertions were added.

Risk: item 6 (real gilrs gamepad polling, macroquad touch sampling and windowed style-switch /
auto-gas paths compile and have headless mapping tests, but no automated test exercises the real
windowed input devices on this host).

Handoff: T10 (R9 — Cleanup + validation) is the next runnable task; R1–R8 suites green at 27d65f3
(docs commit follows).

L14 — T10 (R9) evidence, 2026-12-26 (parent inline, commits 37171ce + baaaf22):

Slice boundary: R9 closes the macroquad port (T1–T10 / R0–R9 all done). Commit 37171ce (18 changed
paths, ~3721 changed lines of which ~3536 are deletions of 9 parked `legacy/src/**` files) plus the
correction commit baaaf22 (`README.md`, `Cargo.toml` comment, `docs/macroquad-port-plan.md` status,
`tests/r9_cleanup.rs`). Branch carries 25157 authored changed lines in 94 commits since main (lock
files excluded), past the ~400-line review slice; delivery shape stays a user decision, no push/PR.

Changes: deleted tracked `legacy/src/**` (9 Bevy-era `.rs` files) and the empty `tests/legacy/`;
refreshed the stale parked-tests comments in `src/lib.rs`, `tests/audio.rs` (2), `tests/parity.rs`
(2); removed the unused `symphonia` dependency and the temporary `[lints.cargo] unused_dependencies
= "allow"` from `Cargo.toml` and regenerated `Cargo.lock` (193 -> 187 packages, no symphonia/bevy/
avian/oxijolt; `lewton` stays the OGG decoder); added the L1 repeatability step
(`cargo test --test repeatability`) to `scripts/ci_matrix.sh`; created root `README.md` (build/run,
controls, requirements, physics/determinism, tests/CI, module layout, no-shadow-maps note); marked
`docs/bevy-port-plan.md` superseded by `docs/macroquad-port-plan.md`; updated the macroquad plan
status to implemented through R9. Correction batch baaaf22 fixed the one verifier blocker
(`README.md` stated touch deadzone 0.5 while the code uses `TOUCH_DEADZONE = 0.15`,
`TOUCH_STEER_RANGE = 40.0`; keyboard `DEADZONE = 0.5` kept on the keyboard column; auto-gas
hemisphere wording matches `src/vehicle/touch.rs`), the stale `Cargo.toml` cpal/symphonia comment
(cpal/lewton), and added `tests/r9_cleanup.rs` (4 locks: README/code constant agreement, removed
dependency/lint/legacy trees stay gone, CI repeatability step, superseded/status markers).

Verification: independent `gentle-ai-verify` run `my5pahsz-2-z5ge` on 00bda73..37171ce gave 6 PASS
and 1 FAIL blocker (the README touch deadzone mismatch above; advisories: stale Cargo.toml comment,
plan status still R9-in-progress, historical plan mentions of `tests/legacy/`, R0 `spike/` crate
kept). After the baaaf22 correction batch, the limited recheck `my5pmp5f-3-pi6f` returned PASS for
the blocker with `cargo test --all-targets` exit 0 — 213 passed, 0 failed, 0 ignored across 21 test
binaries — `cargo fmt --check` exit 0 and `cargo clippy --all-targets -- -D warnings` exit 0.
Parent spot check at baaaf22: `bash scripts/ci_matrix.sh` exit 0 (test, clippy, repeatability 1
passed, fmt, boundary grep `bevy` in src/ 0 and backend names only `src/physics/rapier.rs`,
feature guards OK: zero backends fails with `no physics backend selected`, default and `rapier`
succeed); `cargo check --locked --all-targets` consistent with Cargo.lock.

Native review (RDD on): `gentle_review` assess over 00bda73..37171ce escalated item 5 and returned
`risk: high`, `reviewDue: true`, `independentVerifier: true` (writer profile large, runtime).
`gentle_review_run` on 00bda73..baaaf22 first stopped `lens_context_budget_exceeded` with
`docs/macroquad-port-plan.md` as request context (candidate alone fits; no authority created);
the retry without `requestContextPath` reached provider consent and the host recorded
`consent-declined-this-candidate` (`lineage_created: false`, no authority, no mutation). The
candidate therefore remains unreviewed; no retry was attempted around the recorded decline.

Not verified: manual play check on the low-end target machine and real-device gamepad/touch/audio
checks (no display or device on this host; headless suites and CI matrix stand). Native review was
not obtained for this candidate (consent declined by the host).

Risk: item 5 (removed dependency from Cargo.toml/Cargo.lock and added a step to scripts/ci_matrix.sh);
self-verified by the independent verifier and the green CI matrix above.

Handoff: R0–R9 are implemented and verified; remaining are user-owned decisions — manual play check
on the low-end machine, delivery shape (push/PR/merge), and whether to request native review consent
again for this candidate; optional cleanup: tracked R0 `spike/` crate (done — see L15).

L15 — (user request, verbatim) "delete it": removed the tracked R0 `spike/` crate (`git rm -r -f spike`) after the R0–R9 port completed; its mechanisms live in `src/gfx/`, `src/physics/rapier.rs` and `src/audio/`.
