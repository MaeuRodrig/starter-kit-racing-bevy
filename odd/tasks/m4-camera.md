# M4 — Camera (starter_kit_racing)

Feature: fifth vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §5 M4). Replaces the
M0 static scene camera with the Godot `view.gd` follow camera: view position eased toward the
vehicle model position, camera distance eased from the speed remap (10..20), fov 40 and far 60.
Source of truth: `origin/kit-Racing-godot/scripts/view.gd`,
`origin/kit-Racing-godot/scenes/main.tscn` (`View` + `Camera` nodes),
`origin/kit-Racing-godot/scripts/vehicle.gd:47`.

## Specs

S1 — M4 scope and acceptance (plan §5 M4, verbatim):

> ### M4 — Camera (1–2 days)
> `view.gd` follow + speed remap (fov 40, far 60). Optional deadzone tuning from `js/Camera.js`.
> **Acceptance**: camera lerps to vehicle position, distance 10–20 by speed, no jitter with fixed step.

S2 — Camera module placement and inputs (plan §3.1, verbatim):

> `camera.rs`                Follow + deadzone camera; reads state/transform only

S3 — Schedule placement (plan §3.2, verbatim):

> - **`Update`**: `vehicle::visuals`, `camera`, `effects::smoke`, `drift_marks`, `audio`, `lap_timer`, UI.
>   Visuals read `VehicleVisualTransform`, which `physics::mirror_transforms` writes from previous/current
>   transforms — our own interpolation, not a backend feature, so both backends behave the same.

> Resources: `VehicleInput { throttle, steer }`, `Tuning` (§4), `ControllerStyle` (§3.2),
> `AssetHandles`, `LapTimer`, `EngineAudioState`.

S4 — Tuning parity row for the camera (plan §4.1, verbatim):

> | Camera | `position` lerp `delta*4` to vehicle; `camera.z` remap 0..1 → 10..20 at `delta*0.5`; fov 40, far 60 | deadzone 5, lead 3, smoothing 2, offset ≈16 @ 45°/35° | `camera.rs` (Godot parity first, deadzone optional) |

> | **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |

S5 — Godot source of truth (verbatim `origin/kit-Racing-godot/scripts/view.gd`):

```gdscript
extends Node3D

@export_group("Properties")
@export var target: Vehicle

@onready var camera = $Camera

# Functions

func _physics_process(delta):
	
	# Ease position towards target vehicle position
	
	self.position = self.position.lerp(target.get_vehicle_position(), delta * 4)

	# Zoom camera based on the speed of the vehicle

	var speed_factor = clamp(abs(target.linear_speed), 0.0, 1.0)
	var target_z = remap(speed_factor, 0.0, 1.0, 10, 20)
	
	camera.position.z = lerp(camera.position.z, target_z, delta * 0.5)
```

Vehicle position source (verbatim `origin/kit-Racing-godot/scripts/vehicle.gd:47`):

```gdscript
func get_vehicle_position() -> Vector3: return vehicle_model.global_position
```

Scene placement (verbatim `origin/kit-Racing-godot/scenes/main.tscn`, `View` and `Camera` nodes):

```
[node name="View" type="Node3D" parent="." unique_id=1807530472 node_paths=PackedStringArray("target")]
transform = Transform3D(0.707107, -0.40558, 0.579228, 0, 0.819152, 0.573576, -0.707107, -0.40558, 0.579228, 3.5, 0, 5)
script = ExtResource("5_0lrhn")
target = NodePath("../Vehicle")

[node name="Camera" type="Camera3D" parent="View" unique_id=1079798936]
transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 16)
current = true
fov = 40.0
far = 60.0
```

`vehicle.gd` sets `vehicle_model.position = sphere.position - Vector3(0, 0.65, 0)`, so
`target.get_vehicle_position()` is the model position our `visuals::place_vehicle_model` writes
into `VehicleVisualTransform` (`src/vehicle/visuals.rs:model_transform`). The `Camera` child sits
`16` m along the `View` basis local `+Z` with the view basis `Ry(45°) * Rx(-35°)` (45° azimuth,
35° elevation; the JS reference offset ≈ (9.27, 9.18, 9.27) at the same angles).

S6 — Testing, determinism and CI matrix (plan §6, verbatim):

> - **Pure math unit tests** (`tests/math.rs`): steering target, accel/brake lerp curves, remap
>   functions (volume dB, pitch), drift intensity threshold, spring/damper force formula. Golden numbers
>   to 1e-4; no window, no engine.

> CI matrix: `cargo test` (avian) · `cargo test --no-default-features --features rapier` ·
> `cargo clippy -- -D warnings` · `cargo fmt --check` · grep boundary check · feature-guard checks.

> | Fixed timestep + visual stutter at high refresh | Medium | Own interpolation in `mirror_transforms`; test at 144 Hz |

> Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S2, S4, S5, S6 | Camera core module `src/camera.rs`: camera constants in `Tuning` (`config.rs`), pure follow/zoom/aim functions (`speed_distance`, `follow_position`, `zoom_distance`, `view_basis`, `camera_transform`, `camera_projection`, `CameraRig`, `FollowCamera`) and golden-number unit tests in `tests/camera.rs` | inline | 695e16e |
| T2 | S1, S2, S3, S5, S6 | App wiring: `camera::spawn_follow_camera` replacing the M0 static camera in `src/main.rs`, `camera::follow_vehicle` in `Update` after `visuals::place_vehicle_model`; headless acceptance tests (lerp to vehicle position, distance 10–20 by speed, no jitter at 144 Hz updates with the fixed 60 Hz step) | inline | cb95111 |
| T3 | S1, S3, S6 | Verification sweep: `cargo fmt --check`, clippy (both features), test suite (both features), boundary grep, feature guards, Xvfb boot; record evidence and residuals in the Log | inline | evidence below (L5–L6) |

## Log

L1 — (user request, verbatim) "follow @docs/bevy-port-plan.md do 'M4 — Camera' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step."

L2 — (repository state, local reads) Branch base `feat/m3-rapier-parity` at `f9c13bb` (M3 closed),
new branch `feat/m4-camera` created from it. `src/main.rs` spawned a static M0 camera
(`Camera3d::default()` at `(10, 8, 14)` looking at `(0, 0.5, 0)`); `src/camera.rs` did not exist;
`Tuning` held no camera constants. Host disk 3.9 GB free (95 % full) and `target/` at 18 GB, so
two stale link `.tmp*` files (2.05 GB) and 18 old test executables (2.56 GB) were deleted first
(8.4 GB free), and every sweep run uses `--config build.jobs=2`.

Godot source facts used for the spec (`origin/kit-Racing-godot/scenes/main.tscn`,
`scripts/view.gd:12-24`, `scripts/vehicle.gd:47`): the `View` node sits at `(3.5, 0, 5)` with
basis `Ry(45°) * Rx(-35°)` (Godot prints `Transform3D` row-major; the columns are
`x = (0.707107, 0, -0.707107)`, `y = (-0.40558, 0.819152, -0.40558)`,
`z = (0.579228, 0.573576, 0.579228)`), its `Camera` child at local `(0, 0, 16)` with `fov = 40.0`
and `far = 60.0` (near unset → Godot `Camera3D` default 0.05). `view.gd` runs in
`_physics_process` and does exactly two lerps: `position.lerp(target.get_vehicle_position(),
 delta * 4)` and `camera.position.z = lerp(camera.position.z, remap(clamp(|linear_speed|, 0, 1),
0, 1, 10, 20), delta * 0.5)`.

L3 — (T1 evidence, commit `695e16e`) `src/camera.rs` added with the pure parity math
(`speed_distance`, `follow_position`, `zoom_distance`, `view_basis`, `camera_transform`,
`rig_transform`, `camera_projection`, `CameraRig`), 11 camera constants added to `Tuning`
(`camera_fov_deg` 40, `camera_near` 0.05, `camera_far` 60, `camera_yaw_deg` 45,
`camera_elevation_deg` 35, `camera_view_start` (3.5, 0, 5), `camera_distance_start` 16,
`camera_follow_rate` 4, `camera_zoom_rate` 0.5, `camera_distance_near` 10, `camera_distance_far`
20), and 8 golden-number tests in `tests/camera.rs`. RED observed: `cargo test --test camera`
failed to compile (12 errors, unresolved `starter_kit_racing::camera` + unknown `Tuning` camera
fields). GREEN: 8 passed, 0 failed; `cargo fmt --check` clean; `cargo clippy --test camera -- -D
warnings` clean after fixing unused imports, one excessive-precision literal, and allowing
`clippy::approx_constant` on the Godot-matrix test (the 6-decimal literals Godot prints in
`main.tscn` are golden values, not approximations of constants). Findings worth keeping:
- The `View` basis equals `Quat::from_euler(EulerRot::YXZ, 45°, -35°, 0)`; `basis * Vec3::Z * 16` =
  `(9.267648, 9.177223, 9.267646)`, which is the JS reference offset `(9.27, 9.18, 9.27)`
  printed to 2 decimals (`js/Camera.js`) — both references agree on the same rig placement.
- The camera is a fixed-rotation child of the `View`: it never looks at the vehicle with
  `looking_at`, it simply rides the rigid arm `basis * (0, 0, distance)` and its `-Z` points at
  the View origin (`camera_transform` test asserts `-Z` equals the direction to the view origin).
- Godot `lerp`/`remap` do not clamp their weight: `t = delta * rate` extrapolates for large
  delta. `follow_position`/`zoom_distance` reproduce that literally (`Vec3::lerp` with
  `t = delta * 4`), pinned by tests at `delta = 0.25` (t = 1, lands on the target) and
  `delta = 0.5/4.0` (t = 2, extrapolates).
- `view.gd` follows `target.get_vehicle_position()` = `vehicle_model.global_position`
  (`vehicle.gd:47`), which is exactly what `visuals::place_vehicle_model` writes into
  `VehicleVisualTransform` (`body - (0, 0.65, 0)`), so the camera reads no physics — plan §3.1's
  "reads state/transform only" holds and both controller styles feed it identically.
- Near plane decision: `main.tscn` sets only `fov`/`far`; Godot's `Camera3D` default near is
  0.05 (the JS reference used 0.1). Godot parity chosen: `camera_near = 0.05`.

L4 — (T2 evidence, commit `cb95111`) `src/camera.rs` gained `FollowCamera`,
`spawn_follow_camera` and `follow_vehicle`; `src/main.rs` replaced the M0 static camera with
`camera::spawn_follow_camera(world, &tuning)` and registered
`camera::follow_vehicle.after(visuals::place_vehicle_model)` in `Update` (plan §3.2). RED confirmed
by stashing the T2 sources and building the test target: `E0432` unresolved import `FollowCamera`,
`E0425` no `follow_vehicle`/`spawn_follow_camera` in `camera` (the acceptance tests were authored
with the wiring, so RED is the compile failure against the pre-change API). GREEN:
`cargo test --test camera` 12 passed, 0 failed (11.2 s); `cargo clippy --all-targets -- -D
warnings` clean; `cargo fmt --check` clean. Findings worth keeping:
- f32 lerp stall: `zoom_distance` reaches a fixed point short of the target once
  `gap * rate` falls below half an ulp — at `20.0` the f32 ulp is 1.9e-6, so the settled distance
  stops at `19.999886` (0.114 mm) after either 1800 or 2400 frames. Not a defect; the settled
  assertion uses a documented 5e-4 (0.5 mm) tolerance instead of 1e-4.
- Schedule: the camera runs in `Update` with the frame delta (plan §3.2), not in `FixedUpdate`
  like Godot's `_physics_process`. The plan §7 risk ("Fixed timestep + visual stutter at high
  refresh — test at 144 Hz") is covered by
  `camera_does_not_jitter_at_144hz_updates_with_a_fixed_60hz_step`: 144 Hz updates with a 60 Hz
  fixed staircase (vehicle advanced `10 m/s / 60` per fixed step). Measured on the steady-state
  window: every frame advances toward the vehicle (no stalled or reversed frame), the
  frame-to-frame displacement band `max/min < 1.5` (measured ≈ 1.07, while a raw 60 Hz staircase
  follow would produce near-zero and jump frames), zero vertical/lateral bob (`< 1e-4`), bounded
  lag behind the body, rigid arm length equal to `rig.distance`, distance inside 10..20.
- Distance band acceptance: `speed_distance` = 10..20 for `clamp(|speed|, 0, 1)`; the headless
  app test settles at 10 (speed 0), 12.5 (0.25), 15 (0.5), 20 (1.0) and asserts per-frame that
  the distance never leaves 10..20 and the world camera-to-view distance equals `rig.distance`.
- Initial placement parity: `spawn_follow_camera` places the camera at
  `(3.5, 0, 5) + 16 * (0.579228, 0.573576, 0.579228)` = `(12.767648, 9.177223, 14.267648)` with
  `fov = 40°` (0.6981317 rad), `near = 0.05`, `far = 60`.
- Deferred on purpose: the optional JS deadzone (`js/Camera.js` radius 5, lead 3, smoothing 2) is
  not implemented — plan §5 M4 calls it optional and §4.1 says Godot parity first.

L5 — (T3 verification sweep, parent-observed) One background job ran the plan §6 CI matrix,
host-constrained: test executables deleted between runs (`target/` was 18 GB on a 95 %-full disk)
and every cargo call used `--config build.jobs=2`, default dev/test profile (8.0 GB free at the
end). Results:
- `cargo fmt --check` exit 0; boundary grep empty (no `avian3d`/`bevy_rapier3d` name outside
  `src/physics/<backend>.rs`); `scripts/feature_guard.sh` OK (zero backends → "no physics backend
  selected", two backends → "two physics backends selected").
- avian (default features): lib 0, math 23, bounds 1, assets 2, track 12, boundaries 1, physics 13,
  parity 2, camera 12 — **66 passed, 0 failed**.
- rapier (`--no-default-features --features rapier`): lib 0, math 23, bounds 1, assets 2, track
  12, boundaries 1, physics 13, parity 2, camera 12 — **66 passed, 0 failed**.
- `cargo clippy --all-targets -- -D warnings` exit 0 for both feature builds.
- Xvfb boot (25 s timeout): exit **124** (alive until the timeout, no panic) for both builds; log
  shows adapter llvmpipe Vulkan and `Creating new window Starter Kit Racing`, so
  `camera::spawn_follow_camera` ran in `setup_scene` without panicking.
Residual gaps, honestly recorded: (1) no human play check on either backend — visible camera
behaviour is asserted headlessly (follow settle, 10..20 distance band, 144 Hz update / 60 Hz fixed
step jitter, projection and placement) plus the Xvfb boot; (2) the optional JS deadzone camera
(`js/Camera.js`) is not implemented by design; (3) the camera eases in `Update` with the frame
delta (plan §3.2) rather than Godot's `_physics_process` delta, so behaviour differs slightly at
low framerates — the high-refresh case is covered by the 144 Hz test.

L6 — (slice boundary and residuals, M4 close) Work units on `feat/m4-camera` (base = M3 head
`f9c13bb`): `af83a27` board docs, `695e16e` T1 (new `src/camera.rs` + `Tuning` camera constants +
`tests/camera.rs` golden math, 343 lines), `cb95111` T2 (`FollowCamera`,
`spawn_follow_camera`, `follow_vehicle`, `src/main.rs` wiring, headless acceptance tests, 334
changed lines), `0d9fae2` T1/T2 evidence, plus this evidence commit. Production code ≈ +190 lines
(`src/camera.rs` 137 new, `src/config.rs` +35, `src/lib.rs` +1, `src/main.rs` 13 changed), tests
≈ +490 (`tests/camera.rs`), one new doc file. No push, PR or merge performed: review shape and
PR decision are the human's.
