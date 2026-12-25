# M2 — Arcade driving parity (starter_kit_racing)

Feature: third vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §5 M2). Completes
`controller/arcade.rs` to Godot `scripts/vehicle.gd` parity (braking/reverse and speed-scaled steering
landed in M0; M2 adds normal alignment, landing position nudge, model offset and the JS respawn on
`y < -10`) and adds the headless acceptance suite (straight-line steady speed, wall hit reduces speed).
No backend changes: the Rapier adapter is M3.

## Specs

S1 — M2 scope and acceptance (plan §5 M2, verbatim):

> Complete `controller/arcade.rs`: braking/reverse, speed-scaled steering, normal alignment, landing position nudge, model offset, respawn on y < −10 (JS parity).
> **Acceptance**: unit tests for steering/speed/accel curves match Godot formulas at sampled inputs; headless test on the Avian backend asserts a straight-line run reaches steady speed and a wall hit reduces it.

S2 — Steering/speed/accel curves (plan §4.1 rows, verbatim):

| Accel target (forward) | `input.z`, lerp rate `delta*6` | `speed + .25*speed*|speed|`, rate `dt` | port Godot formula first; add JS curve as variant |
| Brake/reverse | brake lerp `delta*8` to 0; reverse target ½ at `delta*2` | same family | `Tuning` |
| Steering target | `-input.x * clamp(|speed|,.2,1) * 4` | same | `Tuning` |
| Steering smoothing | angular speed lerp `delta*4` | same | `Tuning` |
| Drive torque | `angular_velocity += model.basis.x * speed * 100 * delta` | `setAngularVelocity` equivalent | `Tuning::drive_torque = 100` |

Source (`origin/kit-Racing-godot/scripts/vehicle.gd`, verbatim):

```gdscript
	var direction = sign(linear_speed)
	if direction == 0: direction = sign(input.z) if abs(input.z) > 0.1 else 1

	var steering_grip = clamp(abs(linear_speed), 0.2, 1.0)

	var target_angular = -input.x * steering_grip * 4 * direction
	angular_speed = lerp(angular_speed, target_angular, delta * 4)

	vehicle_model.rotate_y(angular_speed * delta)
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

	acceleration = lerpf(acceleration, linear_speed + (abs(sphere.angular_velocity.length() * linear_speed) / 100), delta * 1)
```

```gdscript
func handle_input(delta):

	if raycast.is_colliding():
		input.x = Input.get_axis("left", "right")
		input.z = Input.get_axis("back", "forward")

	sphere.angular_velocity += vehicle_model.get_global_transform().basis.x * (linear_speed * 100) * delta
```

S3 — Normal alignment (plan §4.1 row + Godot source, verbatim):

| Normal alignment | if `normal·up > 0.5`: slerp 0.2 orthonormalized | align to world up if dot > 0.5 | controller + visuals split |

```gdscript
	# Ground alignment

	if raycast.is_colliding():
		if !colliding:
			if vehicle_body != null: vehicle_body.position = Vector3(0, 0.1, 0) # Bounce
			input.z = 0

		normal = raycast.get_collision_normal()

		# Orient model to colliding normal

		if normal.dot(vehicle_model.global_basis.y) > 0.5:
			var xform = align_with_y(vehicle_model.global_transform, normal)
			vehicle_model.global_transform = vehicle_model.global_transform.interpolate_with(xform, 0.2).orthonormalized()

	colliding = raycast.is_colliding()
```

```gdscript
# Align vehicle with normal

func align_with_y(xform, new_y):

	xform.basis.y = new_y
	xform.basis.x = -xform.basis.z.cross(new_y)
	xform.basis = xform.basis.orthonormalized()
	return xform
```

JS reference (`origin/kit-Racing-js/js/Vehicle.js`, verbatim):

```js
	alignWithY( quaternion, newY ) {

		_zAxis.set( 0, 0, 1 ).applyQuaternion( quaternion );
		const xAxis = _tmpVec.crossVectors( _zAxis, newY ).negate().normalize();
		_newZ.crossVectors( xAxis, newY ).normalize();

		_mat4.makeBasis( xAxis, newY, _newZ );
		return _quat.setFromRotationMatrix( _mat4 );

	}
```

S4 — Landing position nudge (plan §5 M2 + Godot source, verbatim):

> landing position nudge

```gdscript
		if !colliding:
			if vehicle_body != null: vehicle_body.position = Vector3(0, 0.1, 0) # Bounce
			input.z = 0
```

(The landing edge is the `!colliding` → `raycast.is_colliding()` transition; the same frame clears the
throttle and resets the body child offset to `(0, 0.1, 0)`.)

S5 — Model offset (plan §4.1 row + Godot/JS source, verbatim):

| Model offset | sphere pos − (0, 0.65, 0) | − 0.5 | `Tuning::model_offset_y` |

```gdscript
	# Match vehicle model to physics sphere

	vehicle_model.position = sphere.position - Vector3(0, 0.65, 0)
	raycast.position = sphere.position
```

```js
		this.container.position.set(
			this.spherePos.x,
			this.spherePos.y - 0.5,
			this.spherePos.z
		);
```

S6 — Respawn on `y < -10` (plan §5 M2 + JS reference, verbatim):

> respawn on y < −10 (JS parity)

```js
		if ( this.spherePos.y < - 10 ) {

			if ( this.rigidBody ) {

				rigidBody.setPosition( this.physicsWorld, this.rigidBody, [ 3.5, 0.5, 5 ], false );
				rigidBody.setLinearVelocity( this.physicsWorld, this.rigidBody, [ 0, 0, 0 ] );
				rigidBody.setAngularVelocity( this.physicsWorld, this.rigidBody, [ 0, 0, 0 ] );

			}

			this.spherePos.set( 3.5, 0.5, 5 );
			this.sphereVel.set( 0, 0, 0 );
			this.linearSpeed = 0;
			this.angularSpeed = 0;
			this.acceleration = 0;
			this.container.rotation.set( 0, 0, 0 );
			this.container.quaternion.identity();

		}
```

S7 — Module layout and seam rules for the files M2 creates (plan §3.1, §3.0, verbatim, scoped to
M2: `controller/mod.rs` `Suspension` and `controller/suspension.rs` belong to plan milestone M5 and
are not part of M2 — the quoted plan lines that name them are marked below):

> `vehicle/`
>   `mod.rs`                 `Vehicle` bundle + shared contract components (LSP)
>   `state.rs`               `VehicleState { speed, acceleration, steer, grounded, .. }` - pure data
>   `controller/`
>     `mod.rs`               `ControllerStyle { Arcade, Suspension }` resource + shared wheel queries
>     `arcade.rs`            Arcade rules only (Godot/JS sphere-drive parity); calls `physics::*`
>     `suspension.rs`        Realistic rules only (own raycast suspension); calls `physics::*`
>   `visuals.rs`             Model offset, body tilt, wheel spin/yaw; reads state, never physics
>   `respawn.rs`             Fall-below-track respawn (JS parity)

M2 owns: `vehicle/mod.rs` (shared vocabulary), `vehicle/state.rs`, `vehicle/controller/arcade.rs`,
`vehicle/visuals.rs`, `vehicle/respawn.rs`. `ControllerStyle::Suspension` + `controller/suspension.rs`
are M5 (plan §5 M5); M2 does not add them. Shared alignment math (`model_basis`) lives in
`vehicle/mod.rs` because both the controller (drive axis) and presentation (`visuals`) need it.

> Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).

> `visuals.rs` = presentation only; `input.rs` = devices only

S8 — Contract services M2 may add (plan §3.2, §3.4, verbatim):

> pub fn read_velocity(body: Entity) -> VelocitySnapshot;      // linear, angular
> pub fn write_angular_velocity(body: Entity, w: Vec3);

> Every backend implements these functions with the same observable behaviour and re-exports
> them through this module; game code never sees which engine is linked.

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S2, S1 | Sampled-input parity table for the steering/speed/accel curves in `tests/math.rs` (replay of the Godot formulas; fills the gaps: brake from speed, reverse while already reversing, sampled steering speeds, acceleration readout) | inline | 27ec710 |
| T2 | S3, S7 | Normal alignment: `VehicleState::up`, pure `align_up_step` (dot>0.5 gate, slerp 0.2) and `model_basis` (Godot `align_with_y` + `orthonormalized`), `Tuning` alignment constants, controller wiring from the probe hit normal; unit tests | inline | 7aaaa19 |
| T3 | S4, S7 | Landing position nudge: grounded edge detect in `arcade::drive`, effective throttle 0 on the landing frame, `VehicleState::body_offset` reset to `(0, 0.1, 0)`; unit + headless test | inline | fa6f6b3 |
| T4 | S5, S7 | Model offset: `Tuning::model_offset_y` 0.65, `src/vehicle/visuals.rs` (`model_transform` pure + `place_vehicle_model` system), `main.rs` wiring; tests | inline | 554238e |
| T5 | S6, S7, S8 | Respawn on `y < -10`: contract `write_linear_velocity`, `src/vehicle/respawn.rs` (`RespawnPoint`, `respawn_step`), `main.rs` wiring; headless test | inline | 28e81c8 |
| T6 | S1 | Headless Avian acceptance: straight-line run reaches and holds steady plan speed; wall hit reduces physical travel speed (plan speed stays on the throttle target, Godot parity) and logs an `ImpactEvent`; plus verification sweep (`cargo test`, feature guards, boundary grep, clippy, fmt, xvfb boot) | inline | ccaef57 + 8c1177f |

## Log

L1 — (user request, verbatim) "follow @docs/bevy-port-plan.md do 'M2 — Arcade driving parity' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step."

L2 — (source evidence, local reads) `origin/kit-Racing-godot/scripts/vehicle.gd` (196 lines) read in
full: steering/speed/accel block plus `handle_input` (`sphere.angular_velocity +=
vehicle_model.get_global_transform().basis.x * (linear_speed * 100) * delta`, input only read while
`raycast.is_colliding()`), the landing edge (`if !colliding: vehicle_body.position = Vector3(0,0.1,0)
# Bounce; input.z = 0`), normal alignment (`if normal.dot(vehicle_model.global_basis.y) > 0.5` →
`align_with_y` + `interpolate_with(xform, 0.2).orthonormalized()`), `align_with_y` (`basis.y = new_y;
basis.x = -basis.z.cross(new_y); basis = basis.orthonormalized()`), the model offset
(`vehicle_model.position = sphere.position - Vector3(0, 0.65, 0)`) and `raycast.position =
sphere.position`. JS reference (`origin/kit-Racing-js/js/Vehicle.js:192-209`) has the respawn block at
`spherePos.y < -10`: `rigidBody.setPosition(..., [3.5, 0.5, 5], false)`, zero linear and angular
velocity, `linearSpeed = angularSpeed = acceleration = 0`, container rotation reset to identity. JS
model offset is `spherePos.y - 0.5` (Godot 0.65) — Godot value goes into `Tuning`, the JS constant is
recorded as the documented divergence (plan §4.1 row).

L3 — (T1 evidence) `tests/math.rs` grew 4 parity tables (test-only task: the curves landed in M0,
so this is verification, no RED phase): `sampled_speed_curve_matches_vehicle_gd` (8 rows: forward
lerp 6/60, brake 8/60, reverse-while-reversing, coast, fixed point, reverse from rest, half-throttle
target, the strict `speed > 0.01` brake boundary), `sampled_steering_curve_matches_vehicle_gd` (8
rows across the 0.2 grip floor, |speed| segment and 1.0 ceiling, reversing flip, throttle-sign
direction), `sampled_smoothing_rates_match_vehicle_gd` (steer at 1/60 and 1/30, two acceleration
readout samples), `multistep_curves_match_the_closed_form_lerp` (60 steps: speed `1-(1-6/60)^60 =
0.9982030`, steer `-4*(1-(1-4/60)^60) = -3.9362813`). Golden numbers produced by an independent
python replay of the `vehicle.gd` formulas, not by reading our own output. `cargo test --test math`
14 passed, 0 failed.

L4 — (T2 evidence) RED first (`cannot find function align_up_step/model_basis in arcade`, 9
errors), then GREEN: `tests/math.rs` 17 passed, `tests/physics.rs` 7 passed. Added
`Tuning::alignment_gate` 0.5 (strict `>`), `Tuning::alignment_weight` 0.2, `VehicleState::up: Vec3`
(default `+Y`, manual `Default` so the up vector cannot default to zero), and two pure functions in
`controller/arcade.rs`: `align_up_step` (gate on `normal·up > 0.5`, then rotate `up` toward the hit
normal by 20 % of the angle — the up-axis reduction of Godot's `interpolate_with(..., 0.2)` quaternion
slerp) and `model_basis` (Godot `align_with_y` + `Basis::orthonormalized`: `basis.z` = yaw forward,
`basis.y = up`, `basis.x = -(z × up)`, y orthogonalised against x, `z = x × y`). Golden numbers from a
python replay of the Godot math: slerp step 1 `(0.1283452, 0.9917296, 0)`, step 2
`(0.2295939, 0.9732865, 0)`; general basis (heading 0.7, up (0.3, 0.9, 0.2)) columns
`x (0.760108, -0.111096, -0.640230)`, `y (0.309426, 0.928279, 0.206284)`, `z (0.571395, -0.354902,
0.739968)`, asserted orthonormal and right-handed (`z = x × y`). Wiring: `arcade::drive` now keeps the
probe hit and feeds `hit.normal` into `align_up_step`; a headless test
(`surface_normal_alignment_keeps_up_vertical_on_flat_ground`) asserts `up` is untouched while
airborne and stays `+Y` (unit length) on the flat plane, proving the controller wiring, not just the
math. Findings: the Godot gate is strict (`> 0.5`), so a normal exactly at dot 0.5 is ignored;
`model_basis` needs a degenerate branch for yaw forward parallel to `up` (cross product collapses);
`VehicleState` can no longer derive `Default` because `up` must start at `+Y`.

L5 — (T3 evidence) RED first (`unknown field body_offset`, `cannot find function
landing_body_offset`), then GREEN: `tests/math.rs` 19 passed, `tests/physics.rs` 8 passed. Added
`Tuning::landing_body_offset` `(0, 0.1, 0)`, `VehicleState::body_offset` (default `(0, 0.4, 0)` — the
shipped GLB `body` node local translation, i.e. Godot `vehicle_body.position` at spawn) and
`arcade::landing_body_offset(grounded, was_grounded, current, tuning)` (resets only on the airborne →
grounded edge). `arcade::drive` now derives `just_landed` from `state.grounded` and zeroes the
effective throttle for that frame (Godot `input.z = 0` in the same `if !colliding` block) and writes
the offset. Headless test `landing_frame_clears_throttle_and_resets_the_body_offset` drops the sphere
from y 2.5 with throttle held and a deliberately drifted body offset `(0, 0.9, 0)`: on the first
grounded frame the offset is back to `(0, 0.1, 0)` and plan speed is exactly 0 (throttle cleared),
while the frame after landing builds speed again (>0.05) and keeps the offset. Finding: the ground
probe (`origin +0.5`, length 1.2) reports grounded at body y ≈ 0.7, 0.2 m above the resting 0.5 —
matching Godot's `RayCast3D (0,0.5,0) → (0,-0.7,0)` reach, so the landing edge fires before contact;
the offset/`VehicleState::body_offset` spawn value is pinned to the GLB (`tests/math.rs`
`vehicle_state_defaults_match_the_godot_scene`).

L6 — (T4 evidence) RED first (`unresolved import starter_kit_racing::vehicle::visuals`, `no field
model_offset_y`), then GREEN: `tests/math.rs` 20 passed, `tests/physics.rs` 9 passed,
`cargo check --all-targets` clean. Added `Tuning::model_offset_y` 0.65 (Godot
`-Vector3(0, 0.65, 0)`; the JS `-0.5` stays recorded as the documented divergence) and
`src/vehicle/visuals.rs`: `model_basis(heading, up)` (Godot `align_with_y` +
`Basis::orthonormalized`), `model_transform(body, state, tuning)` (body translation −
`(0, model_offset_y, 0)`, rotation = `model_basis`) and the `Update` system `place_vehicle_model`,
which writes the model pose into the vehicle's `VehicleVisualTransform`. Design decision recorded
here: `model_basis` moved out of `controller/arcade.rs` into `vehicle/visuals.rs` because both
controllers write the same `VehicleState` and presentation must stay controller-agnostic (plan §3.1,
§4.2 LSP check) — `align_up_step` stays controller-side, since it produces state, not a pose. The
sphere's own rolling rotation is deliberately not inherited by the model (Godot's model is a sibling of
the rigid body, oriented only by `rotate_y` + ground alignment). `src/main.rs` now inserts
`VehicleVisualTransform::default()` on the vehicle and runs `visuals::place_vehicle_model` in `Update`
beside `input::sample_keyboard`. Tests: `model_transform_subtracts_the_godot_model_offset_and_uses_the_aligned_basis`
(offset y −0.15 from body y 0.5, x/z untouched, scaling 1, aligned basis at heading π/2 + tilted up)
and headless `visuals_apply_the_model_offset_to_the_mirrored_body_pose` (drives 120 frames on the
plane: visual translation = body − 0.65 on y, up stays +Y). Findings: `Transform` lives in
`bevy::prelude`, not `bevy::transform` (root has no `Transform` re-export); `tests/physics.rs` had no
float-tolerance helper, so the suite gained `assert_close` with the plan's 1e-4 golden tolerance.

L7 — (T5 evidence) RED first (`unresolved import starter_kit_racing::vehicle::respawn`, `no field
respawn_below_y`), then one behavioural RED inside the headless suite: the respawn test failed with
the body still at `[2, -12, 7]` after a single `app.update()`. Cause (durable finding): the first
`app.update()` only fills `Time<Fixed>`'s accumulator, so no fixed step ran yet — the test now runs two
updates, and the earlier headless tests passed only because they always ran 5+ frames. GREEN after
that: `tests/math.rs` 22 passed, `tests/physics.rs` 10 passed. Added the contract service
`write_linear_velocity(world, body, v)` (documented in `physics/mod.rs` next to
`write_angular_velocity`, implemented in `physics/avian.rs` on Avian `LinearVelocity` and pinned in
the existing `velocity_and_transform_services_round_trip`), `Tuning::respawn_below_y` −10.0 and
`src/vehicle/respawn.rs`: `RespawnPoint` (default `track::VEHICLE_SPAWN` = `(3.5, 0.5, 5)`, the JS
`[3.5, 0.5, 5]` spawn), `below_track(position, tuning)` (strict `<`), and the exclusive system
`respawn_step`, which teleports the body, zeroes linear and angular velocity and resets `VehicleState`
to its default. `main.rs` inserts `RespawnPoint(track::VEHICLE_SPAWN)` and runs `respawn_step` in
`FixedUpdate` `.after(PhysicsStepSet::PreStep)` so an already-fallen body is not driven in the same
frame. `below_track` gate pinned in `tests/math.rs` at −10.5 (below), −10.0 (not strict), −9.99 and a
high body (not below). Design note: respawn resets `VehicleState` to `VehicleState::default()` —
JS resets linear/angular speed, acceleration and container rotation to identity; `up` returning to
`+Y` and `body_offset` to its spawn value follow from that same reset.

L8 — (T6 acceptance evidence) Headless Avian acceptance, measured first with a throwaway probe test
(deleted afterwards) and then committed as two tests in `tests/physics.rs`, both green (`tests/physics.rs`
12 passed): `straight_line_run_reaches_and_holds_steady_plan_speed` and
`wall_hit_reduces_speed_and_logs_one_impact`. Measured facts worth keeping:
- Steady state on the plane at full throttle: plan speed 1.0000 (converged from 0.9477 at 30 frames,
  0.9978 at 60, 0.9999 at 90), acceleration readout 0.9715, physical travel speed 10.50 m/s along +Z
  with a gravity sag of −0.163 m/s on y, body at radius height y 0.5, heading 0, x 0.
- The 60×60 ground plane (half extent 30) is only ~2.2 s of full-throttle travel: after 240 frames
  z ≈ 35 the sphere drives off the edge, `grounded` drops, throttle is zeroed (Godot gate) and plan
  speed decays — the acceptance run therefore uses 120 + 30 frames (z ≈ 12.9) and stays on the plane.
- Wall hit (4×1.5 half-extent static box placed 2.5 m past the sphere): first contact at frame 12 with
  relative speed 7.467, the sphere bounces (v.y +2.7), loses the ground probe while airborne (plan
  speed decays because the grounded gate zeroes the throttle), re-lands (landing edge clears the
  throttle again) and settles against the wall at z 14.886 = face 15.386 − radius 0.5 with
  |v| = 0.060 and `grounded` true. Plan speed returns to 1.0000 because the arcade controller keeps
  tracking the held throttle (Godot parity) while the wall holds the body: the speed that drops is
  the physical travel speed, which is what the acceptance assertion measures.
- A dropped sphere logs an `ImpactEvent` on its first ground contact (frame ~30 after spawn) — relevant
  for the M7 impact-sound work: the acceptance test drains the queue before placing the wall so the
  wall impact is clean.

L9 — (independent verification + fixes) An independent `gentle-ai-verify` run over S1–S8 returned
FAIL on one check and four unverified checks, and found two real gaps:
- `cargo fmt --check` exit 1 (unformatted hunks in `src/main.rs`, `tests/math.rs`, `tests/physics.rs`) —
  fixed by `cargo fmt`; re-run `cargo fmt --check` clean.
- S2 parity gap: `arcade::drive` built the drive torque from the yaw-only `drive_axis(heading)`
  (`rotation_y(heading) * X`) while Godot uses `vehicle_model.get_global_transform().basis.x` — the
  *aligned* model basis. On flat ground both agree, on a tilted ground the torque tilted with the
  yaw axis only. Fixed: `model_basis(heading, up)` moved from `vehicle/visuals.rs` to the shared
  `vehicle/mod.rs` (both the controller drive axis and presentation need it; a controller importing a
  presentation module is a layering smell), and `arcade::drive_torque_axis(heading, up) =
  model_basis(heading, up) * Vec3::X` now drives the torque. Pinned by
  `tests/math.rs::drive_torque_uses_the_aligned_model_basis_axis` (flat: equals `drive_axis` at 5
  headings; tilted up `(0.6, 0.8, 0)` at heading 0: axis `(0.8, -0.6, 0)`, differs from the yaw axis)
  and the existing `drive_axis_is_model_right_axis_and_torque_scales_with_speed` still pins the flat
  case.
- S3 test gap: the alignment wiring was only asserted on flat ground. Added headless
  `tests/physics.rs::surface_normal_alignment_tilts_up_toward_a_sloped_ground` (static box tilted
  0.3 rad about X, normal `(0, 0.955, 0.296)`, sphere settled 60 frames: `up` within 0.99 dot of the
  ramp normal, no longer world up, and `model_basis y` equals `up`).
- S7 spec scoping: the quoted plan lines listed `ControllerStyle { Arcade, Suspension }`,
  `controller/suspension.rs` and shared wheel queries, which are plan milestone M5, not M2. S7 now
  quotes those lines marked as M5 scope and states exactly which files M2 owns.
- S8/S6/S5/S4 source verdicts were covered; the remaining checks (`cargo test`, `cargo clippy`,
  `scripts/feature_guard.sh`, `xvfb-run cargo run`) were unverified in that run because the host disk
  was temporarily full (`No space left on device`, ~90 MB free) — re-run inline afterwards.
- Clippy follow-up: `-D warnings` rejected `0.9982030` in `tests/math.rs` as excessive precision
  (`clippy::excessive_precision`); truncated to `0.998203` (still inside the 1e-4 tolerance).

L10 — (T6 verification sweep, re-run inline after the disk-full block) All checks green on the
final code (`8c1177f`): `cargo test` 52 passed, 0 failed — assets 2, boundaries 1, bounds 1,
math 23, physics 13, track 12 (plus the 0-test lib/bin/doc-test targets); `cargo fmt --check` clean;
`cargo clippy --all-targets -- -D warnings` clean (after the excessive-precision fix on `0.9982030`);
boundary grep `grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs"`
prints nothing; `bash scripts/feature_guard.sh` prints OK for both guards (zero backends → "no physics
backend selected", two backends → "two physics backends selected", exit as expected); boot
`xvfb-run -a timeout 20 cargo run` created the window "Starter Kit Racing" on Vulkan llvmpipe
(`AdapterInfo` llvmpipe LLVM 20.1.2), exit 124 (alive until the timeout), 0 panic lines in the full
log. The boot run exercises the new `Update` visuals system and the `FixedUpdate` respawn step in the
real app. Verifier regression pin: `git diff 0ebdc5f..HEAD -- tests/` removed no assertion line, only
added.

L11 — (slice boundary and residuals, M2 close) Work units on `feat/m2-arcade-parity` (based on M1
`0ebdc5f`): `9696795` docs (feature board), `27ec710` T1 math parity tables, `7aaaa19` T2 normal
alignment, `fa6f6b3` T3 landing nudge, `554238e` T4 model offset + visuals, `28e81c8` T5 respawn +
contract `write_linear_velocity`, `ccaef57` T6 acceptance tests, `8c1177f` verifier follow-up (aligned
drive axis, `model_basis` relocated, sloped-ground test, S7 spec scoping, rustfmt). Diff vs the M1
base: 12 files, +1413/−12 (production ≈ +230 lines across `config.rs`, `main.rs`, `physics/{avian,mod}.rs`,
`vehicle/{mod,state,visuals,respawn}.rs`, `vehicle/controller/arcade.rs`; the rest is tests 801 lines
and the feature document 364 lines) — past the ~400-line slice: the slice boundary is recorded here
and per-milestone review slices / PR shape are the human's decision. Residual gaps, honestly
recorded: (1) no human manual play check on a real display (headless Avian suite + Xvfb boot only, no
screenshot proof); (2) the Rapier backend is still unimplemented (feature `rapier` hits the M0
`compile_error!` guard; parity is M3) so every runtime result here is Avian-only; (3) the sloped
ground alignment is proven headless on a tilted static box and the *tilted* drive-torque axis is
proven by unit test only (no headless assertion of a tilted torque run); (4) `align_up_step` remains
controller-side in `arcade.rs` and a shared lift (for the M5 suspension controller's "keeps the parity
alignment rule") is deferred; (5) the 60×60 ground plane caps a full-throttle run at ~2.2 s before the
sphere drives off its edge — M4 camera / M3 acceptance scenarios must account for it or enlarge the
plane; (6) the Godot `effect_body` resting lerp of the body offset toward `(0, 0.2, 0)` and the
wheel/lean visuals are M6, not M2 (`body_offset` is carried in state for them).
