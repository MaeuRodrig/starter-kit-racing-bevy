# Starter Kit Racing

A small arcade racing game build in Rust, ported from the Godot 4.6 starter kit.
The runtime is **macroquad 0.4.16** (OpenGL via miniquad, no ECS, no asset server) with
a standalone **rapier3d 0.36.1** physics backend behind a thin seam in `src/physics/`.
The earlier Bevy implementation stays as the historical record in `docs/bevy-port-plan.md`;
the migration that replaced it (slices R0–R9) is `docs/macroquad-port-plan.md`.

- Arcade-like vehicle controls
- Smoke effect
- GridMap based track creation
- 3D Models & sounds _(CC0 licensed)_

### Screenshot

<p align="center"><img src="img/screenshot.webp"/></p>

based on:
- A Godot 4 [Kenney's Starter Kit Racing](https://github.com/KenneyNL/Starter-Kit-Racing).
- A JavaScript/Three.js port [MrDoob's Starter Kit Racing](https://mrdoob.github.io/Starter-Kit-Racing/)

## Credits

- Game assets by [Kenney](https://kenney.nl/) (CC0)
- Physics engine: [Rapier](https://rapier.rs/)
- Game engine: [Bevy](https://bevy.org/)

## Build and run

```sh
cargo run --release      # opens the 1280x720 window
```

System build requirements: a C linker plus `pkg-config`, `libudev-dev` (gamepad via `gilrs`) and
`libasound2-dev` (audio via `cpal`) on Debian-like systems; a GL 3.3-capable GPU/driver at runtime.
Assets under `assets/` are loaded at startup (`gltf` + `image` for the 13 models and the shared
colormap atlas, `lewton` for the OGG sound banks).

## Controls

| Action | Keyboard | Gamepad | Touch |
| --- | --- | --- | --- |
| Throttle / brake | Arrow Up/Down or W/S | Right/left trigger | Auto-gas while the touch drag is outside the deadzone 0.15 (forward hemisphere +1, behind -1) |
| Steer | Arrow Left/Right or A/D (deadzone 0.5) | Left stick X (threshold 0.15) | Drag from lowest-id touch, 40 px range, deadzone 0.15 |
| Controller style (Arcade / Suspension) | Tab | Start | Two-finger tap |

Both driving styles (arcade and realistic 4-wheel suspension) run on the same `VehicleState`
contract; the toggle switches at runtime without restart.

## Physics and determinism

- Single shipped backend: standalone `rapier3d`, default feature `rapier`; a build with zero
  backends fails the crate's `compile_error!` guard (`scripts/feature_guard.sh`).
- Determinism is L1 only: same-binary repeatability (one scripted scenario run twice in one process
  produces identical state bits). `enhanced-determinism`, `parallel` and `simd8` are off.
- `src/physics/mod.rs` is the plain-data contract (`BodyHandle`, `PhysicsWorld::step`); only
  `src/physics/rapier.rs` names the backend crates.

## Tests and CI

```sh
cargo test --all-targets                  # pure suites + scripted headless scenarios
cargo clippy --all-targets -- -D warnings
cargo fmt --check
bash scripts/ci_matrix.sh                 # all of the above + L1 repeatability + boundary grep + feature guards
bash scripts/feature_guard.sh             # zero-backend failure and rapier/default success
```

All suites are headless: physics runs on plain `PhysicsWorld` scenarios, audio renders into a
buffer via `AudioEngine::render_into` (no device needed), and the glTF parse stage is tested against
all 13 GLBs. GPU upload and windowed input/audio need a real display and are checked manually.

## Known parity notes

- **No shadow maps**: macroquad has no render graph or shadow support; lighting is one custom
  directional + ambient GLSL shader (`src/gfx/shader.rs`). The Bevy/Godot look is otherwise kept
  (colormap atlas substitution, vehicle `root_scale = 0.5`).
- **Manual play checks** on the low-end target machine and real gamepad/touch hardware are pending
  where no display or device is available.

## Layout

| Path | Contents |
| --- | --- |
| `src/config.rs` | `Tuning`: all gameplay values mirrored from the Godot/JS sources |
| `src/game/` | `Game` (plain owned structs, hand-ordered systems) and lap timer |
| `src/vehicle/` | state, arcade + suspension controllers, respawn, touch, variants, visuals |
| `src/physics/` | `BodyConfig`/`PhysicsWorld` contract and the `rapier` adapter |
| `src/gfx/` | glTF parse stage, mesh upload, textures, lit/unlit shaders |
| `src/track/` | cell data, map codec, colliders, decor, ground |
| `src/effects/` | pooled smoke quads and drift ribbon |
| `src/audio/` | `cpal` mixer, OGG voices, spatial attenuation, engine + impact synths |
| `src/input.rs` | macroquad keyboard/touch, `gilrs` gamepad and pure mapping tables |
| `src/camera.rs` | follow camera and speed remap |
| `tests/` | the test suites (boundaries, parity goldens, repeatability, pure suites) |
| `scripts/` | `ci_matrix.sh`, `feature_guard.sh` |
| `docs/` | port plans and physics engine research |

