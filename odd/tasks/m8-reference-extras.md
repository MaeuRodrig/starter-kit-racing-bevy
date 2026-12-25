# M8 — Reference extras (starter_kit_racing)

Feature: ninth vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §2, §3.1, §3.3, §5 M8,
§6). The JS-only extras carried into the first delivery: map codec + `TRACK_CELLS` serialization
(serde), lap timer with persisted best time, and the full keyboard/gamepad/touch input mapping with
`js/Controls.js` parity including touch auto-gas. No physics, controller or contract change; the
existing `VehicleInput` contract stays the only input seam.
Source of truth: `docs/bevy-port-plan.md` §5 M8, §3.1, §3.0, §3.2–§3.3, §2, §6, §7; JS
`origin/kit-Racing-js/js/Controls.js`, `js/LapTimer.js`, `js/Track.js`, `js/Vehicle.js`,
`js/main.js`; existing Rust API anchors from the repository.

## Specs

S1 — M8 scope and acceptance (plan §2, §3.5, §5 M8, §7, verbatim):

> | Extras | none | `js/LapTimer.js` (localStorage), `js/DriftMarks.js`, `editor.html` |

> 5. **JS extras in the first delivery** (human decision): map codec, lap timer, drift marks, procedural
>    engine synth, keyboard/gamepad/touch input (`js/Controls.js`).

> ### M8 — Reference extras (in the first delivery, 3–6 days)
> Map codec + `TRACK_CELLS` serialization (serde); lap timer with best time persisted; keyboard/gamepad/touch
> input mapping (`js/Controls.js` parity, including touch auto-gas). **Acceptance**: lap increments per
> completed loop and best survives restart; decoded map == encoded map round trip; every action is
> reachable from keyboard, gamepad and touch.

> | JS extras now in the first delivery inflate scope and review size | Medium | Extras live in their own modules (M6 drift marks, M7 synth, M8 codec/lap/touch) and never block parity (M0–M7); land them as separate work units |

S2 — Module layout and SOLID rows (plan §3.0, §3.1, verbatim):

>   track/
>     codec.rs               Map encode/decode (serde) - first delivery (M8)
>   input.rs                 Devices -> `VehicleInput` (deadzone 0.5); no vehicle or physics knowledge
>   game/
>     state.rs               AppState, pause, reset
>     lap_timer.rs           Lap/best timing (JS parity, first delivery M8)

> | **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |

> | **DIP** | `src/physics/` | ... |

S3 — Extras tests (plan §6, verbatim):

> - **Extras tests**: map codec round-trip (encode == decode), lap timer progression + persistence in a
>   temp dir, input mapping table (each action has a keyboard, gamepad and touch source), engine-synth
>   pitch/RPM curve at sampled speeds.

S4 — ECS/resources/schedule and track driver anchors (plan §3.2, §3.3, §2, verbatim):

> - **`Update`**: `vehicle::visuals`, `camera`, `effects::smoke`, `drift_marks`, `audio`, `lap_timer`, UI.

> Resources: `VehicleInput { throttle, steer }`, `Tuning` (§4), `ControllerStyle` (§3.2),
> `AssetHandles`, `LapTimer`, `EngineAudioState`.

> | Track data | GridMap `cells` packed data + `mesh-library.tres` (ArrayMesh + `ConcavePolygonShape3D` for straight/corner/finish) | `js/Track.js` `TRACK_CELLS` (16 cells) + codec; `editor.html` standalone grid editor |

> | Extras | none | `js/LapTimer.js` (localStorage), `js/DriftMarks.js`, `editor.html` |

S5 — JS map codec source (source of truth, verbatim with `path:line`):

`origin/kit-Racing-js/js/Track.js:325-373,432-451`:

```js
const TYPE_NAMES = [ 'track-straight', 'track-corner', 'track-bump', 'track-finish' ];
const TYPE_INDEX = {};
for ( let i = 0; i < TYPE_NAMES.length; i ++ ) TYPE_INDEX[ TYPE_NAMES[ i ] ] = i;
const ORIENT_TO_GODOT = [ 0, 16, 10, 22 ];
const GODOT_TO_ORIENT = { 0: 0, 16: 1, 10: 2, 22: 3 };
export { TYPE_NAMES };
export function encodeCells( cells ) {
    const bytes = new Uint8Array( cells.length * 3 );
    for ( let i = 0; i < cells.length; i ++ ) {
        const [ gx, gz, name, godotOrient ] = cells[ i ];
        const ti = TYPE_INDEX[ name ] ?? 0;
        const oi = GODOT_TO_ORIENT[ godotOrient ] ?? 0;
        bytes[ i * 3 ] = gx + 128;
        bytes[ i * 3 + 1 ] = gz + 128;
        bytes[ i * 3 + 2 ] = ( ti << 2 ) | oi;
    }
    return bytesToBase64url( bytes );
}
export function decodeCells( str ) {
    const bytes = base64urlToBytes( str );
    const cells = [];
    for ( let i = 0; i + 2 < bytes.length; i += 3 ) {
        const gx = bytes[ i ] - 128;
        const gz = bytes[ i + 1 ] - 128;
        const packed = bytes[ i + 2 ];
        const ti = ( packed >> 2 ) & 0x03;
        const oi = packed & 0x03;
        cells.push( [ gx, gz, TYPE_NAMES[ ti ], ORIENT_TO_GODOT[ oi ] ] );
    }
    return cells;
}
```

`origin/kit-Racing-js/js/Track.js:432-451` (base64url helpers, from the recon read):

```js
function bytesToBase64url( bytes ) {
    let binary = '';
    for ( let i = 0; i < bytes.length; i ++ ) binary += String.fromCharCode( bytes[ i ] );
    return btoa( binary ).replace( /\+/g, '-' ).replace( /\//g, '_' ).replace( /=+$/, '' );
}
function base64urlToBytes( str ) {
    const b64 = str.replace( /-/g, '+' ).replace( /_/g, '/' );
    const binary = atob( b64 );
    const bytes = new Uint8Array( binary.length );
    for ( let i = 0; i < binary.length; i ++ ) bytes[ i ] = binary.charCodeAt( i );
    return bytes;
}
```

`origin/kit-Racing-js/js/Track.js:375-400` (spawn position used by the lap timer line):

```js
export function computeSpawnPosition( cells ) {
    // first finish cell, else cells[0]; x = (gx + 0.5) * CELL_RAW * GRID_SCALE,
    // z = (gz + 0.5) * CELL_RAW * GRID_SCALE, angle = degToRad(ORIENT_DEG[orient] || 0).
}
```

Port decision (recorded in L2): `track/codec.rs` keeps the JS-parity 3-byte base64url wire format
(`encode_cells`/`decode_cells`, URL-safe, unpadded, explicit validation errors instead of silent
truncation) **and** serde derives on `TrackCell`/`TrackCellKind`/`TrackOrient` with
`encode_cells_json`/`decode_cells_json` (the plan's `serde` requirement). `TRACK_CELLS` encodes to a
fixed golden string asserted against the reference bytes.

S6 — JS lap timer source (source of truth, verbatim):

`origin/kit-Racing-js/js/LapTimer.js:4-42`:

```js
const FINISH = TYPE_NAMES[ 3 ];
const STORAGE_PREFIX = 'racing.bestLap.';
const _tmp = new THREE.Vector3();

function loadBest( key ) {
    try {
        const v = localStorage.getItem( key );
        const n = v !== null ? Number( v ) : NaN;
        return Number.isFinite( n ) ? n : null;
    } catch {
        return null;
    }
}

function saveBest( key, value ) {
    try {
        localStorage.setItem( key, String( value ) );
    } catch {}
}

function formatTime( t ) {
    if ( t === null || t === undefined ) return '0:00.00';
    const m = Math.floor( t / 60 );
    const s = t - m * 60;
    return `${ m }:${ s.toFixed( 2 ).padStart( 5, '0' ) }`;
}
```

`origin/kit-Racing-js/js/LapTimer.js:44-78`:

```js
export class LapTimer {
    constructor( cells, trackId ) {
        this.storageKey = STORAGE_PREFIX + ( trackId || 'default' );
        this.lap = 1;
        this.bestLap = loadBest( this.storageKey );
        this.lastLap = null;
        this.currentLapTime = 0;
        this.running = false;
        this.lineCenter = new THREE.Vector3();
        this.lineForward = new THREE.Vector3( 0, 0, 1 );
        this.lineRight = new THREE.Vector3( 1, 0, 0 );
        this.prevForwardProj = null;
        this.cellSize = CELL_RAW * GRID_SCALE;
        this.requiredCells = new Set();
        this.visitedCells = new Set();
        const list = cells || TRACK_CELLS;
        this.enabled = list.some( ( c ) => c[ 2 ] === FINISH );
        if ( this.enabled ) {
            const spawn = computeSpawnPosition( list );
            this.lineCenter.set( spawn.position[ 0 ], 0, spawn.position[ 2 ] );
            this.lineForward.set( Math.sin( spawn.angle ), 0, Math.cos( spawn.angle ) );
            this.lineRight.set( this.lineForward.z, 0, - this.lineForward.x );
            for ( const c of list ) {
                if ( c[ 2 ] !== FINISH ) this.requiredCells.add( c[ 0 ] + ',' + c[ 1 ] );
            }
            this.buildUI();
        }
    }
```

`origin/kit-Racing-js/js/LapTimer.js:133-190`:

```js
    update( dt, position, hasInput ) {
        if ( ! this.enabled ) return;
        if ( ! this.running && ! hasInput ) return;
        this.running = true;
        this.currentLapTime += dt;
        this.currentEl.textContent = formatTime( this.currentLapTime );
        const gx = Math.floor( position.x / this.cellSize );
        const gz = Math.floor( position.z / this.cellSize );
        const key = gx + ',' + gz;
        if ( this.requiredCells.has( key ) ) this.visitedCells.add( key );
        _tmp.copy( position ).sub( this.lineCenter );
        const forwardProj = _tmp.dot( this.lineForward );
        const lateralProj = Math.abs( _tmp.dot( this.lineRight ) );
        if ( this.prevForwardProj !== null ) {
            const onLine = lateralProj <= this.cellSize * 0.5;
            const noTeleport = Math.abs( forwardProj - this.prevForwardProj ) < 5;
            const crossedForward = this.prevForwardProj < 0 && forwardProj >= 0;
            if ( onLine && noTeleport && crossedForward ) {
                if ( this.visitedCells.size === this.requiredCells.size ) this.completeLap();
                this.visitedCells.clear();
            }
        }
        this.prevForwardProj = forwardProj;
    }

    completeLap() {
        const isBest = this.bestLap === null || this.currentLapTime < this.bestLap;
        this.lastLap = this.currentLapTime;
        if ( isBest ) {
            this.bestLap = this.currentLapTime;
            saveBest( this.storageKey, this.bestLap );
        }
        this.lap += 1;
        this.currentLapTime = 0;
        // UI: lap/last/best text + best colour animation (no DOM in the Bevy port).
    }
```

`origin/kit-Racing-js/js/main.js:282` (has-input rule):

```js
const hasInput = input.touchActive || Math.abs( input.x ) > 0.05 || Math.abs( input.z ) > 0.05;
```

S7 — JS controls and touch auto-gas source (source of truth, verbatim):

`origin/kit-Racing-js/js/Controls.js:53-109` (touch joystick: range 40 px, clamp magnitude to 1):

```js
const steerRange = 40;
// pointerdown: ignore if steerPointerId !== null; capture pointer; store start x/y; touchActive=true;
// pointermove: dx = (clientX - startX) / steerRange; dy = (clientY - startY) / steerRange;
//   if (mag > 1) { dx /= mag; dy /= mag; } touchDirX = dx; touchDirY = dy;
// pointerup/cancel (matching id): clear id, touchActive=false, dirs 0.
```

`origin/kit-Racing-js/js/Controls.js:111-159`:

```js
    update() {
        let x = 0, z = 0;
        // Keyboard
        if ( this.keys[ 'KeyA' ] || this.keys[ 'ArrowLeft' ] ) x -= 1;
        if ( this.keys[ 'KeyD' ] || this.keys[ 'ArrowRight' ] ) x += 1;
        if ( this.keys[ 'KeyW' ] || this.keys[ 'ArrowUp' ] ) z += 1;
        if ( this.keys[ 'KeyS' ] || this.keys[ 'ArrowDown' ] ) z -= 1;
        // Gamepad
        const gamepads = navigator.getGamepads();
        for ( const gp of gamepads ) {
            if ( ! gp ) continue;
            const stickX = gp.axes[ 0 ];
            if ( Math.abs( stickX ) > 0.15 ) x = stickX;
            const rt = gp.buttons[ 7 ] ? gp.buttons[ 7 ].value : 0;
            const lt = gp.buttons[ 6 ] ? gp.buttons[ 6 ].value : 0;
            if ( rt > 0.1 || lt > 0.1 ) z = rt - lt;
            break;
        }
        // Touch — joystick mapped to world space (camera is 45° azimuth)
        if ( this.touchActive ) {
            const jx = this.touchDirX;
            const jy = this.touchDirY;
            const mag = Math.sqrt( jx * jx + jy * jy );
            if ( mag > 0.15 ) {
                x = ( jx + jy ) * Math.SQRT1_2 / mag;
                z = ( - jx + jy ) * Math.SQRT1_2 / mag;
            }
        }
        this.x = x;
        this.z = z;
        return { x, z, touchActive: this.touchActive };
    }
```

`origin/kit-Racing-js/js/Vehicle.js:104-116` (touch auto-gas):

```js
if ( controlsInput.touchActive && ( this.inputX !== 0 || this.inputZ !== 0 ) ) {
    // Touch: joystick defines world-space direction, auto-gas
    const targetAngle = Math.atan2( this.inputX, this.inputZ );
    _quat.setFromAxisAngle( _up, targetAngle );
    this.container.quaternion.slerp( _quat, 1 - Math.exp( - 3 * dt ) );
    _forward.set( 0, 0, 1 ).applyQuaternion( this.container.quaternion );
    const cross = _forward.x * this.inputZ - _forward.z * this.inputX;
    this.inputX = THREE.MathUtils.clamp( - cross * 2, - 1, 1 );
    this.linearSpeed = THREE.MathUtils.lerp( this.linearSpeed, MAX_SPEED, dt * 1.5 );
}
```

S8 — repository anchors and constraints (local read, `path:line`):

- `src/input.rs:1-40`: `DEADZONE = 0.5` (plan §3.1), `apply_deadzone`, `sample_keyboard` (arrows + WASD),
  `axis` helper; header says the M8 device layer replaces this. `src/vehicle/state.rs:6-13`:
  `VehicleInput { throttle, steer }` (throttle = `input.z` forward ±, steer = `input.x` right ±).
- `src/track/cells.rs:8-141`: `CELL_RAW 9.99`, `GRID_SCALE 0.75`, `CELL_SIZE 7.4925`,
  `TRACK_VISUAL_Y`, `TrackCellKind::{Straight,Corner,Bump,Finish}` (`model_name`/`has_colliders`),
  `TrackOrient::{Deg0,Deg90,Deg180,Deg270}` (`from_code`, `degrees`, `radians`), `TrackCell`
  (`grid_x`, `grid_z`, `kind`, `orient`, `yaw`, `world_center`), `TRACK_CELLS` (16 cells),
  `default_track()`. No serde derives today.
- `src/track/mod.rs:8-13,26,30,42,52,77`: `pub mod cells, colliders, decor`; `VEHICLE_SPAWN`;
  `TrackSpawn`; `spawn_track_visuals(world, handles, cells)`; `spawn_track(world, handles)` hardcodes
  `cells::default_track()`.
- `src/lib.rs:5-13`: modules `audio, camera, config, effects, input, physics, scene_assets, track,
  vehicle` (no `game`).
- `src/main.rs:58-99`: inserts `VehicleInput`, `ControllerStyle::Arcade`, etc.; `Update` chain starts
  with `input::sample_keyboard` then visuals; `FixedUpdate` runs controllers in
  `PhysicsStepSet::PreStep` (`arcade::drive` / `suspension::drive`) and `respawn_step`.
- `Cargo.toml:15-42`: Bevy 0.20.1 `default-features = false` with explicit features (`std`,
  `default_app`, `multi_threaded`, `bevy_winit`, `x11`, `bevy_window`, `3d_bevy_render`, `scene`,
  `picking`, `png`, `bevy_audio`, `vorbis`); **no `gamepad` or `touch` feature, no direct
  `serde`/`serde_json`** (both exist in `Cargo.lock`: serde 1.0.230, serde_derive 1.0.230,
  serde_json 1.0.157; registry sources cached). Comments say gamepad features were deferred to M8 and
  `bevy_gilrs` needs `libudev` (absent on this host).
  Bevy 0.20 API facts (registry sources): gamepad module is gated by `bevy_input/gamepad`
  (`bevy` feature `gamepad`); `Gamepad` is a **Component** with `get(GamepadAxis::LeftStickX)`
  (`GamepadAxis::LeftStickX`, `GamepadButton::RightTrigger2` = JS `buttons[7]`,
  `GamepadButton::LeftTrigger2` = JS `buttons[6]`), `Default` implemented; `bevy_gilrs` is the OS
  backend and stays off. Touch types `Touches`/`Touch`/`TouchInput` are gated by `bevy_input/touch`
  (`bevy` feature `touch`); `Touch::id() -> u64`, `position() -> Vec2`, `Touches::iter`,
  `get_pressed(id)`.
- Tests conventions: headless `App::new()` + `MinimalPlugins` (+ `TransformPlugin`, optional
  `PhysicsBackendPlugin` / `VehicleAudioPlugin`), `TimeUpdateStrategy::ManualDuration(1/60)`,
  `app.finish(); app.update();`, golden numbers tolerance `1e-4` (`tests/math.rs`,
  `tests/audio.rs`, `tests/track.rs`). CI: `scripts/ci_matrix.sh` (avian tests, rapier tests, clippy
  both features `-D warnings`, `cargo fmt --check`, boundary grep, `scripts/feature_guard.sh`); host
  has no `pkg-config` binary so cargo runs with `PKG_CONFIG=/tmp/pkgshim/pkg-config` from M7.
- Existing tests referencing input: `tests/math.rs` imports `apply_deadzone` (golden values 0.4/0.5
  etc.); other suites insert `VehicleInput::default()` and write fields directly.

## Tasks

| ID | Spec | Task | Route | Commit |
| --- | --- | --- | --- | --- |
| T1 | S1, S2, S3, S5, S8 | Map codec: add direct `serde` (derive) + `serde_json` deps to `Cargo.toml`; derive `Serialize`/`Deserialize` on `TrackCell`, `TrackCellKind`, `TrackOrient` in `src/track/cells.rs`; new `src/track/codec.rs` with JS-parity 3-byte base64url `encode_cells`/`decode_cells` (type order straight/corner/bump/finish index 0..3, orient codes `[0,16,10,22]`, coordinate offset 128, unpadded base64url, validation `CodecError` for invalid char/length/coordinate/packed index) plus serde JSON `encode_cells_json`/`decode_cells_json`; export `pub mod codec` in `src/track/mod.rs`; tests in `tests/codec.rs` (default `TRACK_CELLS` + custom/Bump layouts round-trip both formats, JS golden encoded string, invalid inputs rejected, decode==encode). | inline | |
| T2 | S1, S2, S3, S4, S6, S8 | Lap timer: new `src/game/mod.rs` + `src/game/lap_timer.rs` with `format_lap_time` (JS `formatTime` golden), `storage_key` (`racing.bestLap.<track_id>`, default `default`), file-backed `load_best`/`save_best` (value text like localStorage, written in a caller-provided temp/data dir), `LapTimer` resource (enabled only with a Finish cell, finish spawn line center/forward/right, required non-finish cells, visited set, running/has-input gate, cell visit + line crossing + no-teleport guards, `complete_lap` best logic and persistence), Bevy system `update_lap_timer` driving it from the vehicle body `Transform`, `Time`, `VehicleInput`/`TouchStick` has-input and the `LapTimer.storage_dir` field carrying the storage directory (no separate resource; corrected in L9); default storage dir helper outside the repo data dir; `pub mod game;` in `src/lib.rs`; wire resource + system into `src/main.rs` Update; tests in `tests/lap_timer.rs` (format goldens, lap increment after complete loop, incomplete loop crossing does not count, teleport/backward/off-line guards, best persisted and reloaded across a new timer in the same temp dir, slower lap keeps best, headless system test). | inline | |
| T3 | S1, S2, S3, S7, S8 | Input mapping: extend `src/input.rs` (keyboard pure sampler preserving `DEADZONE 0.5` and `sample_keyboard`/`apply_deadzone` API; gamepad sampler matching JS thresholds LeftStickX 0.15, RT button 7 = `RightTrigger2` / LT button 6 = `LeftTrigger2`, gate 0.1, `z = rt - lt`, first gamepad; `TouchStick` resource pointer-drag state machine 40 px range clamped to unit magnitude, `PointerCapture` semantics per active pointer; 45° world direction with 0.15 deadzone); `src/vehicle/touch.rs` world-direction → relative steer (`clamp(-cross*2, -1, 1)`) and auto-gas throttle with rear-half reverse so every action is reachable from touch (JS `Vehicle.js` slerp not applied by the controller seam; documented in Log); enable Bevy `gamepad` + `touch` features in `Cargo.toml`; wire `sample_keyboard`/`sample_gamepad`/touch drag + auto-gas systems in `src/main.rs`; tests in `tests/input.rs` action-reachability table (throttle, brake/reverse, steer left, steer right each from keyboard, gamepad, touch), deadzones/thresholds, touch stick drag/clamp/release, gamepad override semantics. | inline | |
| T4 | all | Verification sweep: `cargo fmt --check`, clippy both features, test suites both features, boundary grep, feature guards, both binary builds; record evidence, residuals and `Risk:` line in the Log. | inline | evidence below |

## Log

L1 — (user request, verbatim):

```
follow @docs/bevy-port-plan.md do 'M8 — Reference extras' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step.
```

L2 — (repository state, recon) Branch `feat/m8-reference-extras` created from the closed M7 head
`5db4aea` (`feat/m7-audio`). M0–M7 complete: modules `audio, camera, config, effects, input, physics,
scene_assets, track, vehicle`; no `game/` or `track/codec.rs`; `src/input.rs` only keyboard with
`DEADZONE = 0.5`; `Cargo.toml` has no direct serde/serde_json dep and no `gamepad`/`touch` Bevy
features (M7 note deferred gamepad; `bevy_gilrs` needs `libudev`, absent on host); `Cargo.lock` has
serde 1.0.230 / serde_derive 1.0.230 / serde_json 1.0.157 and base64 0.23.1 cached; `track::spawn_track`
hardcodes `cells::default_track()` (custom maps can call `spawn_track_visuals` /
`spawn_track_colliders` with decoded cells). Recon read the JS sources (`Controls.js`, `LapTimer.js`,
`Track.js`, `Vehicle.js`, `main.js`) and Bevy 0.20.1 `bevy_input` gamepad/touch APIs.
Port decisions recorded here:
- Codec: JS-parity 3-byte base64url wire format (URL-safe, unpadded) + serde derives/JSON helpers for
  the plan's `serde` requirement; decoding is strict (rejects bad characters, length not a multiple of
  3, coordinates outside the 128-offset byte range, packed type/orient bits).
- Lap timer: no DOM HUD in the port (`bevy_ui`/text UI is outside the enabled Bevy feature set); the
  resource + `update_lap_timer` system + file persistence deliver the acceptance (lap increments per
  completed loop, best survives restart). `LapTimer.storage_dir` field carries the directory
  (corrected in L9: no separate `LapTimerStorage` resource exists); tests use a unique temp dir and remove it.
- Input: touch auto-gas `throttle` is +1 when the joystick world direction lies in the vehicle's
  forward hemisphere and -1 when it points behind (reverse/brake reachable from touch per S1), with
  the JS cross-product relative steering `clamp(-cross*2, -1, 1)`. JS `Vehicle.js` slerps the vehicle
  container toward the direction; the Bevy controller seam consumes `VehicleInput` only, so the
  slerp stays out of scope (recorded residual). Real gamepad hardware cannot connect in this build
  (`bevy_gilrs` off); `Gamepad` component state is still sampled and tested through pure samplers and
  input events.

L3 — (T1 evidence, board `53820fc`, commit `09c51ee`) RED: `cargo test --offline --test codec` failed to
compile (`unresolved import starter_kit_racing::track::codec`). GREEN: `cargo test --offline --test
codec` → 8 passed / 0 failed (default layout encodes to JS golden
`fX0Ffn0Df30DgH0EfX4AgH4AfX8Gfn8EgH8AfoACgIAMfoECgIEAfoIGf4IBgIIH`, default + custom/Bump/empty
round trips both orders, coordinate byte-offset boundaries, strict invalid input rejection, serde JSON
round trip). `cargo clippy --offline --all-targets -- -D warnings` exit 0 and `cargo fmt --check`
exit 0 after fixing the rust 1.100 `chunks_exact` clippy lint with `as_chunks::<3>()`. Files:
`Cargo.toml` (+ direct `serde` derive + `serde_json` deps; `Cargo.lock` +2 lines), `src/track/cells.rs`
(serde derives on `TrackCellKind`/`TrackOrient`/`TrackCell`), `src/track/codec.rs` (241 lines:
`CodecError`, `Axis`, `encode_cells`/`decode_cells`, `encode_cells_json`/`decode_cells_json`, manual
unpadded base64url), `src/track/mod.rs` (`pub mod codec`), `tests/codec.rs` (180 lines). Findings: the
locked serde 1.0.230 / serde_json 1.0.157 sources were in the offline registry so `--offline` builds
worked; the JS wire format has unrepresentable packed bits (2-bit type and orient indexes are always
valid), so strict decoding errors are alphabet, base64 length % 4 == 1, byte length % 3 != 0 and
encode-side coordinate range checks; `serde_json::Value` order keeps `"kind":"Finish"` readable.
No residual on T1.

L4 — (T2 evidence, board `53820fc`, commit `2e7e41e`) Delegated to `gentle-ai-worker`
(`Spec: odd/tasks/m8-reference-extras.md, T2, S1-S4, S6, S8`, allowed edit surfaces `src/game/mod.rs`,
`src/game/lap_timer.rs`, `src/lib.rs`, `src/main.rs`, `tests/lap_timer.rs`). Worker RED:
`cargo test --offline --test lap_timer` failed compiling with E0433 (`cannot find game in
starter_kit_racing`); after implementation 9/10 passed and the worker stopped for a parent decision:
`complete_loop_crossing_increments_lap_sets_best_and_persists` expected `Some(12.5)` while JS
`LapTimer.update` (`currentLapTime += dt` before the crossing check) yields 12.52 when the helper's
crossing updates use dt 0.01. The implementation was JS-verbatim; the parent fixed the test fixture
(crossing updates use dt 0.0, with a comment) instead of deviating. Parent also swapped `HashSet` →
`BTreeSet` for the required/visited cell sets (plan L1 ordered data; no behaviour change). GREEN:
`cargo test --offline --test lap_timer` → 10 passed / 0 failed; regression `cargo test --offline --test
math --test track` passed (math green, track 12/12); `cargo clippy --offline --all-targets -- -D
warnings` exit 0; `cargo fmt --check` exit 0. Files: `src/game/mod.rs` (3 lines), `src/game/lap_timer.rs`
(233 lines: JS formatTime/`storageKey`/`loadBest`/`saveBest`, `LapTimer` resource with public fields,
`update`/`complete_lap`, `has_input`, `default_storage_dir`, `update_lap_timer` system), `src/lib.rs`
(+1 `pub mod game;`), `src/main.rs` (+7: inserts `LapTimer::new(track::cells::default_track(), "",
lap_timer::default_storage_dir())` and `lap_timer::update_lap_timer.after(input::sample_keyboard)`),
`tests/lap_timer.rs` (~410 lines, 10 tests incl. temp-dir persistence and headless system test).
Findings: JS `LapTimer` has no explicit reset besides the constructor; `storage_key("default")` stays
`racing.bestLap.default`; load rejects missing/unparseable/non-finite values; `complete_lap` swallows
save errors like the JS try/catch; the `has_input(input, touch_active)` signature keeps the touch flag
parameter for T3. Residuals: (1) no DOM HUD/UI in the port (Bevy UI text features are not enabled),
so lap/last/best are resource fields only; (2) `update_lap_timer` runs in `Update` on variable frame
delta (JS `animate()` does the same), reading the first `VehicleBody` `Transform`; its touch-active
flag is still `false` until T3 wires `TouchStick`; (3) best-lap file writes are best-effort (errors
ignored), matching the JS `saveBest` catch.

L5 — (T3 evidence, board `53820fc`, commit `66b38bb`) Delegated to `gentle-ai-worker`
(`Spec: odd/tasks/m8-reference-extras.md, T3, S1-S4, S7, S8`, allowed edit surfaces `src/input.rs`,
`src/vehicle/touch.rs`, `src/vehicle/mod.rs`, `src/game/lap_timer.rs`, `src/main.rs`, `Cargo.toml`,
`Cargo.lock`, `tests/input.rs`, `tests/lap_timer.rs`). Worker RED: `cargo test --offline --test input`
failed compiling with E0432 unresolved imports (`input::{GAMEPAD_STICK_THRESHOLD,
GAMEPAD_TRIGGER_THRESHOLD, TOUCH_DEADZONE, TOUCH_STEER_RANGE, TouchStick, gamepad_input,
keyboard_input, sample_gamepad, update_touch_stick}`, `vehicle::touch`). First GREEN run 9/11 then two
test-fixture corrections (first-frame `Time` delta 0; Bevy 0.20 `Entity` `Ord` is opaque bit order, not
spawn order — worker changed `sample_gamepad` to select the lowest `entity.index_u32()`, a real
finding kept in the implementation). Worker validated in `/tmp/kitRacing-verify-target` because the
repo `target/` filesystem hit 100% after a failed linker temp (`ld` SIGBUS); parent deleted the failed
`target/debug/build/starter_kit_racing/6909181d125b6c8b/out/starter_kit_racing.tmpb310a0d`, 27 stale
>200 MiB test binaries under `target/debug/build/starter_kit_racing/*/out`, and the worker scratch
`/tmp/kitRacing-verify-target` + `/tmp/rf_test*.rs` (build artifacts/scratch only, no repository
files), freeing ~30 GiB (root 34 GiB free, `target/` 13 GiB), then re-verified in the default target:
`cargo test --offline --test input --test lap_timer --test codec --test math` → input 11 passed,
lap_timer 10 passed, codec 8 passed, math 41 passed (0 failed each); `cargo clippy --offline
--all-targets -- -D warnings` exit 0; `cargo fmt --check` exit 0. Files: `Cargo.toml` +5/-2 (Bevy
`gamepad` + `touch` features enabled on the `bevy` dependency with `bevy_gilrs` still off; offline
resolution added no crates, `Cargo.lock` unchanged), `src/input.rs` +162/-9 (191 lines: `keyboard_input`
pure sampler preserving `DEADZONE`/`apply_deadzone`/`sample_keyboard`; `GAMEPAD_STICK_THRESHOLD 0.15`,
`GAMEPAD_TRIGGER_THRESHOLD 0.1`, `gamepad_input`, `sample_gamepad` overwrite-active-axis system;
`TOUCH_STEER_RANGE 40`, `TOUCH_DEADZONE 0.15`, `TouchStick` begin/drag/clamp/end/active/world_direction
state machine and `update_touch_stick` from `Touches`), `src/vehicle/touch.rs` 50 lines (`touch_control`
JS cross-product steering `clamp(-cross*2,-1,1)` + auto-gas +1 forward / -1 behind; system
`apply_touch_auto_gas` reading `VehicleState.heading`), `src/vehicle/mod.rs` +1 (`pub mod touch;`),
`src/game/lap_timer.rs` +5/-2 (`update_lap_timer` now takes `Res<TouchStick>` and passes
`has_input(&input, touch.active())`), `src/main.rs` +7/-2 (`.init_resource::<TouchStick>()`; Update
chain `sample_keyboard → sample_gamepad → update_touch_stick → apply_touch_auto_gas → visuals`;
`update_lap_timer.after(apply_touch_auto_gas)`), `tests/input.rs` 967 lines (11 tests: action
reachability table for throttle/brake/steer-left/steer-right across keyboard/gamepad/touch; keyboard
preservation; JS thresholds and overwrite semantics; lowest-entity gamepad; `TouchStick` state machine;
45° deadzone/world direction; `touch_control`; headless `apply_touch_auto_gas`; `update_touch_stick` via
`TouchInput` messages + `touch_screen_input_system`; active touch counts as lap-timer input),
`tests/lap_timer.rs` +2 (`TouchStick::default()` resource in the system test). Findings: gamepad
system-level tests are feasible via `Gamepad::default()` + `analog_mut().set(...)` and touch via
`add_message::<TouchInput>()` + `PreUpdate touch_screen_input_system` without `InputPlugin`;
`sample_gamepad` picks the deterministic lowest `index_u32()`; enabling `gamepad`/`touch` pulled no new
crates offline. Residuals: (1) real gamepad hardware cannot connect in this build (`bevy_gilrs` off,
no libudev) — only component-state/event tests; (2) JS `Vehicle.js` container slerp toward the touch
direction stays out of scope (controller seam consumes `VehicleInput` only) and the port makes the
rear hemisphere auto-reverse so brake/reverse is reachable from touch (S1); (3) no on-screen mobile
joystick widget (JS draws DOM elements; the port reads pointer positions into `TouchStick` and
exposes state); (4) touch positions are Bevy window logical pixels while JS clientX/Y are CSS pixels —
the 40 px range constant matches the source.

L8 — (T4 evidence, M8 close) Sweep run with `CARGO_NET_OFFLINE=true
PKG_CONFIG=/tmp/pkgshim/pkg-config`. Avian full suite (`cargo test --offline`, exit 0 after a 39m19s
link-bound run in the first session; its temp log was removed by the session restart but the counts
were observed): 174 passed / 0 failed across 17 integration suites — assets 2, audio 11, boundaries 1,
bounds 1, camera 12, codec 8, controllers 12, effects 13, impact 7, input 11, lap_timer 10, math 41,
parity 2, physics 13, synth 6, track 12, visuals 12 — plus 0-test lib/bin/doc-test targets. The
remaining-leg background job was interrupted by a session restart mid-run (no cargo processes
survived, temp log gone) and relaunched (exit 0, 11m17s): `cargo build --offline` exit 0; `cargo fmt
--check` exit 0; boundary grep `OK: no engine crate name outside src/physics/<backend>.rs`;
`bash scripts/feature_guard.sh` → zero-backends and two-backends both fail with their `compile_error!`
text (`feature guards OK`); rapier leg `cargo test --offline --no-default-features --features rapier`
→ 174 passed / 0 failed across the same 17 suites (same per-suite counts), exit 0; `cargo clippy
--offline --all-targets --no-default-features --features rapier -- -D warnings` exit 0 (45.34s);
rapier `cargo build` exit 0 (13.00s); avian `cargo clippy --offline --all-targets -- -D warnings` exit
0 (3.98s). Disk hygiene: root `/` hit 100% during T3 (a failed `ld` SIGBUS linker temp plus 27 stale
~1.3 GiB test binaries); the parent deleted the failed temp, 27 stale test binaries under
`target/debug/build/starter_kit_racing/*/out`, worker scratch `/tmp/kitRacing-verify-target` and
`/tmp/rf_test*.rs` (build artifacts and scratch only, no repository files), freeing ~30 GiB; the
avian test binaries were deleted again before the rapier leg (cargo relinks on demand); root ended
26 GiB free (target 36 GiB of rebuilt artifacts).

Slice boundary (branch `feat/m8-reference-extras`, base = closed M7 head `5db4aea`, 7 commits before
this close commit): `53820fc` board, `09c51ee` T1 codec/cells/Cargo (+ `tests/codec.rs`), `b76e49c` T1
evidence, `2e7e41e` T2 lap timer (+ `tests/lap_timer.rs`), `4c90ecc` T2 evidence, `66b38bb` T3 input
mapping/touch (+ `tests/input.rs`), `1779ee5` T3 evidence, plus this L8 close commit. Diff vs base: 16
files, +2756/−15 (board 478 lines; production ~730 lines across `src/` + `Cargo.toml`/`Cargo.lock`;
tests 1559 lines: codec 180, lap_timer 412, input 967). Each task is one reviewable work-unit commit
(T1 ~430 lines incl. tests, T2 ~650, T3 ~1200); the whole M8 slice (~2300 authored code+test lines) is
past the ~400-line single-PR guidance, so the delivery shape (chained PRs vs feature-branch PR) stays
the user's decision. No push, PR or merge performed.

Residuals, honestly recorded: (1) no on-screen lap-timer HUD and no drawn mobile touch joystick widget
(Bevy UI text/widget features are not enabled; the JS drew DOM elements) — the port exposes
`LapTimer` fields and `TouchStick` state; (2) real gamepad hardware cannot connect in this build
(`bevy_gilrs` off; host lacks libudev/wayland) — gamepad code is covered via `Gamepad` component
state and input events, not a physical pad; (3) JS `Vehicle.js` touch container slerp is not ported
(the controller seam consumes `VehicleInput` only); touch auto-gas extends to the rear hemisphere as
−1 throttle so brake/reverse is reachable from touch (plan §5 M8 acceptance), recorded in L2; (4)
codec decoding is strict — it rejects padded base64url, length % 4 == 1 and non-multiple-of-3 bytes
where JS `atob`/byte loops would tolerate or silently truncate (L2 decision); (5) `LapTimer`
persists best laps best-effort in a caller-provided dir (`save_best` errors swallowed like JS
try/catch), default dir `$XDG_DATA_HOME` / `$HOME/.local/share` / temp joined `starter_kit_racing`,
no locking or atomic write; (6) serde JSON helpers use derived field/variant names, not the JS wire
format (the base64url codec is the JS-compatible wire format); (7) `main.rs` boots the lap timer for
the default 16-cell layout with track id `""` (key `racing.bestLap.default`); decoded custom maps can
be spawned through `spawn_track_visuals`/`spawn_track_colliders` but the `?map=` startup path is not
ported; (8) host environment: no `pkg-config` binary (shim `/tmp/pkgshim/pkg-config` outside the
repo) and disk pressure needed artifact cleanup between legs.

Risk: item 5 (Cargo.toml adds direct `serde` (derive) + `serde_json` dependencies — both already
present transitively in Cargo.lock — and enables Bevy `gamepad` + `touch` features; offline resolution
pulled no new crates and kept `bevy_gilrs` off; physical gamepad hardware is untestable on this host
without libudev). Full suite green on both feature builds (348 tests across the two legs), both
binaries link.

L9 — (independent verification + native review outcome) Independent `gentle-ai-verify` over branch
`feat/m8-reference-extras` (base `5db4aea`, head `54882b7`, clean tree): every S1–S8 covered — S1
acceptance met (codec round trip, lap increment + best survival, keyboard/gamepad/touch action
reachability), S2 modules/SRP, S3 tests, S5 codec wire format (verifier independently reproduced the
JS golden `fX0F…gIIH` with verbatim Node probes and confirmed decode/encode round trips), S6
LapTimer semantics (JS `formatTime` vs Rust matched on 13 sampled values), S7 controls/touch with
the documented seam adaptation, S8 anchors preserved. S4 is partial only for the quoted HUD/`UI` and
`editor.html` rows, recorded residuals L8 #1/#7. Re-observed focused checks:
`cargo test --offline --no-default-features --features rapier --test codec --test lap_timer --test
input --test math` → codec 8, input 11, lap_timer 10, math 41 passed / 0 failed, exit 0; `cargo fmt
--check` exit 0; boundary grep empty. No reproduced code blockers. It did not re-run the full
avian/rapier suites, clippy, builds, feature guards or a windowed boot (recorded in L8). Verifier
advisories: (1) multi-touch lingering press (after the captured pointer ends, the next frame can
capture a still-pressed second finger where JS requires a fresh pointerdown; pinned by tests/input.rs);
(2) JS auto-gas condition can trigger inside the 0.15 deadzone when keyboard/gamepad axes are nonzero,
the port only acts when `world_direction()` is `Some`; (3) `load_best` treats an empty/whitespace file
as `None` while JS `Number("")` gives `0` (and JS `Number` accepts hex/binary); (4) board wording
cited a `LapTimerStorage` resource that does not exist — corrected in this L9 commit (T2 row and L2
now name the `LapTimer.storage_dir` field); (5) `tests/lap_timer.rs` is 412 lines, not 414 — corrected
in L8 above; (6) physical gamepad untestable without `bevy_gilrs`/libudev (L8 residual #2); (7) no
lap-timer HUD/UI and no `editor.html` port (L8 residuals #1/#7). Verifier scratch paths
(`/tmp/gpfPWXNQ/...` Node probes, `/tmp/m8-focused-test.log`) were removed by the parent.

Native review outcome: `gentle_review assess` on committed range `5db4aea..54882b7` (16 changed
paths, 2826 changed lines) with `escalate` item 5 → `risk: high`, `nativeRisk: high`,
`agentEscalation.applied: true` (reasons `executable_change` Cargo.lock and `agent_escalation`),
`reviewDue: true` (`high_risk`), `writerProfile: large` (runtime), plan `writerSelfVerification:
true`, `independentVerifier: true`. `gentle_review inspect` → `action: start` (`fresh_target_ready`);
START created lineage `review-3b5a15584772c3f8` (target
`sha256:dbdcccc71957dd140b22da02e336da75ec66fbbc9af86cc6485dd66c9b21e719`, risk tier medium, 4 lenses
`review-risk`, `review-resilience`, `review-readability`, `review-reliability`, correction budget
200). Status offered a 4-lens materialize reviewer group; forecast relayed (`transport:
pi_host_relay`, `model_runs: 4`, lenses as above), then the acknowledged group run returned partial:
4 prepared, 2 submitted (risk admitted, resilience admitted; the readability payload was refused at
admission — malformed reviewer JSON scan ending at byte 4867 — preserved at
`.git/gentle-ai/rejected-results/review-3b5a15584772c3f8/review-readability-1-872f4ab5bfa2.json`,
lens slot not consumed, nothing retried automatically). Fresh bound STATUS reoffered exactly the
remaining readability + reliability group; second forecast relayed (`transport: pi_host_relay`,
`model_runs: 2`, lenses `review-readability`, `review-reliability`), then the acknowledged run closed
approved: 2 prepared / 2 submitted, `store_revision:
sha256:4b02c361a4ec32095b1baa388cdf0ebba839e8499d254668b8f9825725a05251`. Closure carries 16
advisory findings, all informational/non-blocking, no correction transition offered: R1-MKDIR-RACE
(risk, `src/game/lap_timer.rs:60-63`, non-atomic create_dir_all + fs::write, temp_dir fallback when
HOME/XDG unset), R1-STORAGE-TRAVERSAL (risk, `src/game/lap_timer.rs:39-46`, `storage_key` interpolates
track_id verbatim into a file path — untrusted track ids could traverse), R1-UNTRUSTED-JSON (risk,
`src/track/codec.rs:159-166`, JSON decode path has no cell-count cap and no coordinate range check),
R2-001..R2-006 (readability: finish-line constants/dead fallback, duplicate bit masks, stale
`TouchStick.origin`, hardcoded `""` track id, duplicated forward construction, duplicated temp-dir
helper), R3-1..R3-5 (reliability: touch-only lap gating nuance, arbitrary first `VehicleBody` query
order, gamepad stale axis after stick release, non-canonical base64url tail bits accepted,
`update_touch_stick` release race; R3-1's claim is truncated at the 1 024-byte claim cap),
R4-001..R4-002 (resilience: crash-unsafe best-lap write, touch-in-deadzone has-input vs input
mismatch). Then `gentle_review acknowledge-approved` on the exact bound continuation returned
`native-approved-acknowledgement-completed`, `consumed_revision:
sha256:4b02c361a4ec32095b1baa388cdf0ebba839e8499d254668b8f9825725a05251`, `authority: burned`,
`burn_evidence: gentle-ai.review-acknowledged/v1`, `delivery: ordinary-repository-policy`. The review
outcome is informational and never authorizes delivery; no push, PR or merge was performed. The
advisories are recorded as later work candidates (path-validation/atomic-write hardening, gamepad
stale-axis reset, JSON coordinate range check, touch HUD/UI remain out of M8 scope).

Memory note: Engram HTTP server (`127.0.0.1:7437`) timed out on `mem_search`/`mem_doctor` during T3/T4,
so the T3/T4 Engram mirror updates are unconfirmed (write outcome unknown, not blindly retried); the
board file `odd/tasks/m8-reference-extras.md` remains the authoritative record.
