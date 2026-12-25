# Physics engines for the Bevy port

Status: research note + decision (dependencies only; no physics engine is authored in this repo)
Date: December 2026
Scope: which physics engine the Bevy (pure Rust) port of `origin/kit-Racing-godot/` should use,
and whether `origin/crashcat/` must be ported to Rust.

**Decision (human, settled):** the starter kit keeps the upstream pattern — physics is a declared
external dependency crate, never project code. No physics engine is written, vendored or ported here.
**Both surveyed engines are selected as interchangeable backends** behind one game-owned contract
(one Cargo feature per build), and **both driving styles are built as interchangeable game
controllers**: arcade (Godot/JS parity) and realistic (our own raycast suspension).
**Determinism: L1 only** (same-binary repeatability; fixed timestep, per-tick input, ordered data) —
no engine `enhanced-determinism` feature is enabled, keeping full performance.

---

## 1. The question

1. Do we need to port **crashcat** (the TypeScript physics engine used by the JavaScript port) to Rust?
2. Or is there a better, already-maintained alternative in the Bevy ecosystem?

### Do the upstream versions include a physics engine?

**Yes — both, as a platform dependency rather than project code:**

- **Godot** (`origin/kit-Racing-godot/`): the engine's built-in physics, run on the Jolt backend
  (`project.godot:75-77`, `3d/physics_engine="Jolt Physics"`). `RigidBody3D`, `RayCast3D`,
  `StaticBody3D` and the `ConcavePolygonShape3D` shapes in `mesh-library.tres` are Godot engine
  classes, not project source. The project tree holds zero lines of physics code: 3 GDScript files,
  4 scenes, assets.
- **JavaScript** (`origin/kit-Racing-js/`): crashcat **0.0.3**, imported from esm.sh through an import
  map (`index.html:35`). Again a dependency, not vendored code — the repo contains no physics
  implementation.

Neither project *ships* a physics engine; both *use* one. The starter-kit pattern is therefore:
**physics is always available as a declared dependency and is never authored here.** The Bevy port
keeps exactly that pattern. Bevy ships no physics, so the one visible difference is that a crate name
appears in `Cargo.toml` (`avian3d` or `bevy_rapier3d`) — and no physics code may live in `src/` beyond
the `src/physics/` adapter directory (`mod.rs` contract + one implementation file per engine; see
`docs/bevy-port-plan.md` §3.0).

### What that means for the requirement size

Two further facts frame the comparison before any table:

- Because game physics is a dependency, the port inherits the chosen crate's solver, colliders, CCD,
  raycasts and maintenance — for free and for every Bevy release.
- The JavaScript port uses crashcat for **two shapes only**: static box walls and one dynamic sphere per
  vehicle (see §5). It is not a physics-heavy game: no constraints, no triangle-mesh track, no ragdolls,
  no character controller, no multi-body simulation.

So the real requirement is small: static collision geometry for the track, one dynamic rigid body per
vehicle with CCD, contact events for impact sounds, and raycasts/forces for the vehicle controller.
Only the vehicle controller is game code — exactly the role `vehicle.gd` plays upstream.

---

## 2. Requirements taken from the actual game

| # | Requirement | Evidence |
|---|---|---|
| R1 | Static collision geometry for track tiles (boxes today; triangle meshes optional later) | `origin/kit-Racing-js/js/Physics.js:54-60` |
| R2 | One dynamic rigid body per vehicle, CCD / continuous motion quality | `js/Physics.js:125-137` (sphere r=0.5, mass 1000, friction 5, angularDamping 4, gravityFactor 1.5, `MotionQuality.LINEAR_CAST`) |
| R3 | Contact / collision events for impact audio | `js/main.js:242,265` (collision listener) |
| R4 | Per-wheel raycasts + force/impulse application for suspension, drive, steering, braking | `js/Vehicle.js:159-183` (currently faked with angular velocity), Godot `VehicleBody3D` wheels |
| R5 | Fixed timestep, deterministic ordering | `js/Physics.js`, `js/main.js` fixed-step loop |
| R6 | Runs inside an ECS schedule with Bevy 0.20, ECS-native plugins preferred | port target |
| R7 | Optional: cross-platform deterministic replay (hard requirement only if netcode/ghosts/replays are planned) | not requested today |

Nothing in R1–R6 requires porting a general-purpose solver. R7 is the only requirement that would
change the verdict, and it has not been requested.

---

## 3. Candidate survey (as of December 2026)

Target baseline: **Bevy 0.20.1** (released 2026-10-28; <https://bevy.org/news/>,
<https://crates.io/api/v1/crates/bevy>).

| Engine | Version / status | License | Determinism | Vehicle controller | Fit |
|---|---|---|---|---|---|
| **Avian3d** (ex-`bevy_xpbd`) | 0.8.0 (2026-10-20), Bevy ^0.20, active | MIT OR Apache-2.0 | optional `enhanced-determinism` feature; determinism example in repo | **No first-party vehicle/wheel module**; third-party `avian3d-car` exists and its own README admits "jankiness to sort out" | **Best ECS-native fit**; XPBD joints, Parry colliders incl. `Collider::trimesh`, CCD, raycast/shapecast, interpolation, debug render |
| **bevy_rapier3d** | 0.37.0 (2026-10-10), Bevy ^0.20, wraps `rapier3d` ^0.36.1, active | Apache-2.0 | Rapier: locally deterministic; cross-platform bit-identical with `enhanced-determinism` | **Built-in `RayCastVehicleController`** — one ray per wheel, applies suspension/engine/braking/friction impulses to the chassis, documented as best used with a fixed timestep | **Only mature, ready-made Bevy raycast vehicle controller**; large ecosystem, SIMD always on, `parallel` feature |
| **oxijolt** (safe Jolt 5.7 bindings) | 2.0.1+jolt-5.7.0 (2026-12-15), not ECS-native | MIT OR Apache-2.0 | Jolt built for deterministic simulation; same results across 1/4/8/16 threads per its benchmark | Wheeled/tracked vehicles and motorcycles in Jolt | Young (~24 stars), optional glam/Bevy integration but not ECS components |
| **bevy_jolt** (emberlightstudios) | created 2026-10-04, 0 stars, **not on crates.io** | Apache-2.0 | Jolt | `src/vehicle.rs` present | Too young to depend on |
| **bevy_physx / bevy_physx5** | repo created 2026-11-28, 0 stars, not on crates.io; vendored PhysX 5, `src/vehicle.rs` | MIT/Apache-2.0 | n/a | PhysX vehicle API | Unproven; `bevy_mod_physx` 0.9.0 (2025-10) is stale |
| **salva / bevy_salva** | Dimforge fluid library (SPH) | Apache-2.0 | n/a | none | Not applicable — fluids, not rigid bodies |
| **crashcat** (port candidate) | 0.0.5, TypeScript→JS, commit 2026-10-30 | MIT | "not deeply tested yet" | none built in (userland example only) | See §5 |

Performance reputation: oxijolt's own benchmark (biased: Avian 0.7 / Rapier 0.36) reports Rapier faster
on many-contact scenes and oxijolt faster on some multi-threaded joint scenes, with Avian slowest of the
three — noting it includes the whole Bevy update
(<https://github.com/pockerhead/oxijolt/blob/main/docs/comparison.md>). Community benchmarks show Avian
much faster since 0.4.0. For **≤ 8 vehicles plus a static track**, all candidates are orders of magnitude
beyond the required performance; maintenance and API fit decide this, not throughput.

---

## 4. Verdict for this game

**Decision (human): both engines, both driving styles, as two independent interchangeable seams.**

- **Engine seam (compile time):** `avian3d` 0.8 and `bevy_rapier3d` 0.37 implement the same
  game-owned contract (`src/physics/mod.rs`: `spawn_body`, `spawn_static_cuboid`, `probe_ray`,
  `apply_force`/`apply_force_at_point`, `read_velocity`/`write_angular_velocity`, `take_impacts`,
  `mirror_transforms`). A Cargo feature selects exactly one backend per build; `avian3d` is the
  default and first implementation.
- **Controller seam (runtime `ControllerStyle` resource):** arcade (sphere with injected angular
  velocity, Godot/JS parity) and realistic (own raycast suspension) are both our own game code and
  run on either backend — all four combinations work.

Note the boundary: the *engine* is the dependency; the *controller* is game logic, the same thing
`vehicle.gd` already is upstream. Nothing here asks us to author solver, collider or scene-query code.

**Consequence for the realistic path:** it uses **our own raycast suspension controller**, not Rapier's
built-in `RayCastVehicleController` (a bevy_rapier3d component, available on the Rapier backend only;
using it would break engine interchangeability). Rapier's controller stays a tuning reference and a
sanity check for our suspension model.

Why Avian is the default first backend:
- It is the de-facto ECS-native physics solution for Bevy; components, schedules and queries compose
  with the rest of the game (`avian3d` rigid bodies as components, systems in fixed schedule).
- MIT OR Apache-2.0, actively maintained against current Bevy.
- Parry colliders give primitives, compounds and `Collider::trimesh` for a later mesh-based track,
  plus CCD, raycast and shapecast for the wheel rays.
- Optional `enhanced-determinism` feature keeps a cross-platform replay path open if it is ever needed.

Why include Rapier as the second backend: it is the other actively maintained, permissively licensed
ECS-native option with a different solver lineage, so the seam is a genuine portability proof — if game
code runs unchanged on both, the contract has no leak. Its `RayCastVehicleController`
(<https://docs.rs/bevy_rapier3d/latest/bevy_rapier3d/control/struct.RayCastVehicleController.html>)
and determinism mode are useful references for §4.2 of the plan.

**Not recommended now:** Jolt/PhysX bindings. Their Bevy integrations are weeks old, 0-star, not on
crates.io. Only pick Jolt if cross-platform bit-exact replay (R7) becomes a hard requirement, because
Jolt's determinism guarantee is the strongest of the set.

### Decision matrix (settled shape)

| Combination | Backend | Controller | Status in the plan |
|---|---|---|---|
| Arcade on Avian | `avian3d` 0.8 | our sphere-drive (Godot/JS parity) | default build + default style; M0–M2 |
| Arcade on Rapier | `bevy_rapier3d` 0.37 | our sphere-drive | M3 parity |
| Realistic on Avian | `avian3d` 0.8 | our raycast suspension | M5 |
| Realistic on Rapier | `bevy_rapier3d` 0.37 | our raycast suspension | M5 |
| Rapier built-in `RayCastVehicleController` | `bevy_rapier3d` | crate component | not used — Rapier-only, would break the engine seam; reference for tuning our suspension |
| Port crashcat | — | — | rejected, §5 |

Effort bound: two adapters (~200 lines each), arcade controller (~80 lines, port of `vehicle.gd`),
suspension controller (~250 lines). This is the deliberate price of two seams in a starter kit; the
plan states the extra cost as ~4–6 days and keeps the abort path simple (drop `rapier.rs` + feature).

---

## 5. Do we port crashcat? — No

### What crashcat is

`origin/crashcat/` is a TypeScript physics engine (compiled to plain JS, **no WASM build**;
`package.json:3` v0.0.5, `package.json:13` MIT, last commit 2026-10-30). Roughly 90 `src` TS modules.
Its solver is Jolt/Box2D-inspired: per-island sequential impulses with warm starting, velocity
iterations (default 10) and position iterations (2), Baumgarte 0.2, penetration slop, CCD
(`src/world-settings.ts:145-197`, `src/update.ts:190-218`).

Features it has: primitives, convex hulls, compounds, triangle meshes, scaled/offset-CoM bodies,
static compounds, 8 constraint types with motors and springs, CCD, sensors, collision layers/groups,
contact listener, raycast and shape queries, a kinematic character controller (`src/character/kcc.ts`),
a DBVT broadphase (`src/broadphase/dbvt.ts`), islands and JSON world serialization.

Features it does **not** have: a raycast vehicle module. The "Raycast Vehicle" example is userland code
built from `castRay` and `addImpulseAtPosition`
(`examples/src/example-raycast-vehicle.ts:1-26,451,632`). Determinism is documented as an
"implementation consideration" that is "not deeply tested yet" (`README.md:2495-2510`).

### How much of it the JavaScript port actually uses

Very little:

- `js/Physics.js:54-60,94-109` — creates **static box walls** for the track (not triangle meshes).
- `js/Physics.js:125-137` — creates **one dynamic sphere per vehicle** (r = 0.5, mass 1000, friction 5,
  angularDamping 4, gravityFactor 1.5, `MotionQuality.LINEAR_CAST` CCD).
- `js/Vehicle.js:159-183` — drives by injecting angular velocity (`setAngularVelocity`) from
  `linearSpeed`; reads sphere position/velocity. Wheels and body tilt are **visual only**
  (`js/Vehicle.js:266-281`).
- `js/main.js:242,265` — collision listener used for impact sounds.

No constraints, no triangle mesh, no character controller, no sensors, no serialization.

### Porting assessment

| Dimension | Assessment |
|---|---|
| Cost | Full Rust rewrite of ~90 TS modules plus its `math` dependency and JS semantics: GJK/EPA, manifold clipping, 8 constraint types, CCD, DBVT broadphase, KCC, serialization. Months of work, and every piece is a correctness risk. |
| Benefit | Only bit-exact parity with the JS build. But crashcat's determinism is explicitly untested, so even that benefit is unproven. |
| Blockers | MIT license is fine; there is no Rust/WASM target, and there is no vehicle module to port in the first place. No parity requirement has been expressed. |
| What Bevy gives free | Collision detection, narrowphase, trimesh support, CCD, constraints and motors, raycasts and shapecasts, layers/filters, debug rendering, fixed-step interpolation, enhanced determinism, serialization hooks, and ongoing maintenance against each Bevy release. |
| What is genuinely game-specific | The vehicle controller (`js/Vehicle.js`) — small, and it must be rewritten for Bevy anyway. |

**Verdict: do not port crashcat.** Port the *vehicle controller* (game-specific, small), not the
*engine* (generic, large, already available in Rust). If we later need a feature only crashcat had
(unlikely given the list above), it is a small function in an existing engine, not a reason to own one.

---

## 6. Practical shape of the choice

One physics crate linked per build, and **crate names appear only in the backend files**:
`src/physics/avian.rs` (imports `avian3d`) and `src/physics/rapier.rs` (imports `bevy_rapier3d`).
`src/physics/mod.rs` declares the contract (plain data types + service functions) and re-exports the
selected backend under a Cargo feature; every other module talks to our own components and
`VehicleState`. A CI grep check enforces the boundary:

```sh
grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs" && exit 1 || true
```

`docs/bevy-port-plan.md` §3.0 states the same rule as Dependency Inversion, and §3.2 gives the
contract surface, feature setup and the controller selection. Controller styles (arcade, realistic)
are our code and are selected at runtime; they do not depend on which backend is linked.

---

## 7. Determinism in practice

Determinism is not one property — it comes in levels with very different costs.

| Level | Guarantee | Requires | Needed for |
|---|---|---|---|
| **L1 Repeatability** | Same machine, same build, same initial state and tick-indexed inputs → identical result every run | fixed timestep, no wall clock in simulation, no unseeded RNG, ordered iteration | reproducible tests, bug reports, the starter kit itself |
| **L2 Cross-platform bit-exact** | Same build and inputs → bit-identical results on every OS, CPU and compiler | deterministic math (no platform `sin`/`cos`), no SIMD/FMA variance, ordered solver, deterministic parallel reduction | lockstep multiplayer netcode, shared replay/ghost verification, server-side anti-cheat |
| **L3 Cross-engine exact** | Avian and Rapier produce the same numbers | impossible: different solver algorithms | nothing; engine parity is tested with a 1e-4 tolerance (plan M3) |

### Sources of nondeterminism (cheapest fix first)

1. **Frame dt into integration** — the classic cause; the fixed 60 Hz step removes it (already in the
   plan). A replay must step exactly N ticks and record inputs per tick, not per rendered frame.
2. **Input sampled at render rate** — sample `VehicleInput` at the start of the fixed tick, so a press
   lands on a tick, not on a frame.
3. **Our own unordered data** — `HashMap` iteration, float sums accumulated over unordered queries: use
   `BTreeMap` and order by entity id when summing.
4. **RNG** — fixed-seed resource; never `rand::thread_rng()` inside gameplay.
5. **Solver ordering / parallelism inside the engine** — Avian `enhanced-determinism` feature
   (deterministic math, slight perf cost); Rapier `enhanced-determinism` feature (libm math, no
   SIMD/parallel variance, canonicalized signed zero). Both are **off by default** and only L2 needs them.
6. **Transcendental math in our code** — `sin`/`cos`/`powf` from the platform libm differ in the last
   bits; if L2 is ever required, route gameplay math through a deterministic math crate.
7. **Compiler fast-math / denormals** — never enable `-ffast-math`; keep NaN assertions in tests.

### What this game needs

- The starter kit is single-player with no netcode and no server, so **L1 is sufficient** and costs
  nothing beyond the discipline above (fixed step, per-tick input, ordered data, no unseeded RNG).
- Both engines are "locally deterministic" — that is L1 on the same machine. Their cross-platform
  bit-exactness is the optional `enhanced-determinism` feature, not the default behaviour.
- If a lap ghost is ever stored as an input log and replayed by re-simulation, it needs L2 plus a build
  identifier and a physics-version hash, and any engine upgrade invalidates old ghosts. For a starter
  kit, storing recorded transforms (or sampled positions) is cheaper and survives upgrades.

### Decision posture (settled: L1 only, no engine determinism feature)

- **Enable no engine determinism feature** — Avian and Rapier both keep `enhanced-determinism` off for
  performance. The shipped target is **L1** (same-binary repeatability), which is sufficient for a
  single-player starter kit.
- L1 discipline is required and enforced: fixed timestep, input sampled per tick, no wall clock in
  gameplay, no unseeded RNG, ordered data structures, plus the CI same-binary repeatability test
  (`docs/bevy-port-plan.md` §6).
- L2 stays a documented, unused option: only if cross-platform bit-exact replay/lockstep netcode is
  ever requested would `enhanced-determinism` be turned on in **both** backends symmetrically, with a
  cross-platform CI determinism job and physics-versioned replays. L3 (cross-engine exact) is not
  achievable and not requested; engine parity remains tolerance-based (1e-4).

---

## 8. Decisions settled by the human

No open questions remain.

- Physics is a dependency crate only; no engine is authored, vendored or ported in the starter kit.
- Avian (`avian3d` 0.8, default) and Rapier (`bevy_rapier3d` 0.37, feature `rapier`) are both included
  as interchangeable backends behind one contract; exactly one linked per build.
- Arcade (Godot/JS parity) and realistic (own raycast suspension) driving styles are both built as
  interchangeable game controllers (`ControllerStyle`); `Arcade` is the default on boot; all four
  engine × style combinations work.
- JS extras are in the first delivery: map codec, lap timer, drift marks, procedural engine synth,
  keyboard/gamepad/touch input.
- Crate name: `starter_kit_racing`.
- Determinism: **L1 only** — no engine `enhanced-determinism` feature enabled; repeatability discipline
  plus CI L1 test; L2 not planned (§7).

---

## 9. Sources

- Bevy releases: <https://bevy.org/news/>, <https://crates.io/api/v1/crates/bevy>
- Avian3d: crates.io / docs.rs `avian3d` 0.8.0; <https://taintedcoders.com/bevy/physics/avian>
- Third-party `avian3d-car` (README: "jankiness to sort out")
- Rapier: <https://rapier.rs/docs/user_guides/rust/determinism/>
- `bevy_rapier3d`: <https://docs.rs/bevy_rapier3d/latest/bevy_rapier3d/control/struct.RayCastVehicleController.html>
- Jolt bindings: `oxijolt` on crates.io; <https://github.com/pockerhead/oxijolt/blob/main/docs/comparison.md>
- Local: `origin/crashcat/README.md`, `origin/crashcat/package.json`, `origin/kit-Racing-js/js/Physics.js`,
  `origin/kit-Racing-js/js/Vehicle.js`, `origin/kit-Racing-godot/project.godot`
