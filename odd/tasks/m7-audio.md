# M7 — Audio (starter_kit_racing)

Feature: eighth vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §2, §3.1, §3.3, §4.1,
§5 M7). Sound only: spatial engine/skid playback with volume/pitch remaps from `Tuning`, impact
one-shot from `ImpactEvent`, the shared speed mapping both controllers feed, the procedural engine
synth ported from `EngineWorklet.js` (3-gear RPM model) that can replace the sample engine, and the
JS procedural impact sound (`ImpactSound.js`). No physics, controller or contract change; audio
reads `VehicleState`, `VehicleInput`, `BodyTilt` and `ImpactQueue`.
Source of truth: `docs/bevy-port-plan.md` §5 M7, §4.1, §3.0–§3.3, §2, §6, §7; Godot
`origin/kit-Racing-godot/scripts/vehicle.gd`, `scenes/vehicle.tscn`; JS `origin/kit-Racing-js/js/Audio.js`,
`js/EngineWorklet.js`, `js/ImpactSound.js`.

## Specs

S1 — M7 scope and acceptance (plan §5 M7, verbatim):

> ### M7 — Audio (4–6 days; sample playback + engine synth)
> Spatial engine/skid playback with volume/pitch remaps from `Tuning`; impact one-shot from `ImpactEvent`;
> speed mapping shared by both controllers. Then port `EngineWorklet.js` to `audio/engine_synth.rs`
> (oscillator bank, 3-gear RPM mapping) — in the first delivery.
> **Acceptance**: engine pitch/volume tracks speed and throttle; skid plays only above threshold; impact
> plays once per contact; synth follows the 3-gear RPM curve and can replace the sample engine; no audio
> when off-screen.

S2 — Module layout and SOLID rows (plan §3.1, §3.0, verbatim):

>   audio/
>     mod.rs                 Sample playback + volume/pitch remaps; reads state
>     engine_synth.rs        Procedural engine synth (JS parity, first delivery M7)

> | **SRP** | module layout (§3.1) | One reason to change per module: `physics/avian.rs` / `physics/rapier.rs` adapt engines only; `physics/mod.rs` declares the contract only; `controller/arcade.rs` = arcade rules only; `controller/suspension.rs` = suspension rules only; `visuals.rs` = presentation only; `input.rs` = devices only; `audio/` = sound only; `track/cells.rs` = layout data only. Tuning a value changes `config.rs` only. |

S3 — Audio tuning rows and asset inventory (plan §4.1, §2, §7, verbatim):

> | Engine volume/pitch | volume remap `clamp(|speed|)+throttle*.5` 0..1.5 → −15..−5 dB (rate `delta*5`); pitch remap 0..1 → 0.5..3, +0.2 if throttle>.1 (rate `delta*2`) | 3-gear model, worklet | `audio/mod.rs` (samples + M7 synth, both in first delivery) |
> | Skid/screech | drift `|speed−accel| + |lean|*2 > 0.25`; vol remap .25..2 → −10..0 dB (rate `delta*10`); pitch `clamp(|speed|,1,3)` (rate 0.1) | threshold 0.7 | `effects` + `audio` |
> | Impact | `|linear_velocity·body.basis.z|` remap 0..6 → −20..0 dB, one-shot | procedural, 2 hardness sets | `audio` |

> | Audio | 3 `AudioStreamPlayer3D` (`skid.ogg`, `engine.ogg`, `impact.ogg`) with volume/pitch remaps | `js/Audio.js` (429 lines, 3-gear model, distance lowpass/IR), `js/EngineWorklet.js` (4-cyl synth), `js/ImpactSound.js` (procedural) |

> | Audio: Godot samples vs JS WebAudio worklet differ; synth is 428 lines JS | Medium | Sample playback lands in M7 before the synth port; the synth is in the first delivery and must follow the 3-gear RPM acceptance test |

> | Extras or dependency creep in core modules | Low | extras in own modules (`audio/`, `effects/`, `track/codec.rs`, `game/lap_timer.rs`; M6 drift marks and M8 lap timer are new, isolated modules) |

S4 — ECS vocabulary, schedule and audio assets (plan §3.2, §3.3, §3.1, verbatim):

> - **`Update`**: `vehicle::visuals`, `camera`, `effects::smoke`, `drift_marks`, `audio`, `lap_timer`, UI.

> ```rust
> #[derive(Component)] struct ImpactSound;
> ```

> Resources: `VehicleInput { throttle, steer }`, `Tuning` (§4), `ControllerStyle` (§3.2),
> `AssetHandles`, `LapTimer`, `EngineAudioState`.

> Assets inventory (copy from Godot): **13 GLB** ..., 2 reference FBX (collision), `models/Textures/colormap.png`,
> `sprites/smoke.png`, 4 OGG (`engine`, `engine-motorcycle`, `impact`, `skid`).

S5 — Godot source rules (source of truth, verbatim with `path:line`):

`origin/kit-Racing-godot/scripts/vehicle.gd:149-176`:

```gdscript
func effect_engine(delta):

	var speed_factor = clamp(abs(linear_speed), 0.0, 1.0)
	var throttle_factor = clamp(abs(input.z), 0.0, 1.0)

	var target_volume = remap(speed_factor + (throttle_factor * 0.5), 0.0, 1.5, -15.0, -5.0)
	engine_sound.volume_db = lerp(engine_sound.volume_db, target_volume, delta * 5.0)

	var target_pitch = remap(speed_factor, 0.0, 1.0, 0.5, 3)
	if throttle_factor > 0.1: target_pitch += 0.2

	engine_sound.pitch_scale = lerp(engine_sound.pitch_scale, target_pitch, delta * 2.0)

# Show trails (and play skid sound)

func effect_trails():

	var drift_intensity = abs(linear_speed - acceleration) + (abs(calculated_lean) * 2.0)
	var should_emit = drift_intensity > 0.25

	if trail_left != null: trail_left.emitting = should_emit
	if trail_right != null: trail_right.emitting = should_emit

	var target_volume = -80.0
	if should_emit: target_volume = remap(clamp(drift_intensity, 0.25, 2.0), 0.25, 2.0, -10.0, 0.0)

	screech_sound.pitch_scale = lerp(screech_sound.pitch_scale, clamp(abs(linear_speed), 1.0, 3.0), 0.1)
	screech_sound.volume_db = lerp(screech_sound.volume_db, target_volume, 10.0 * get_physics_process_delta_time())
```

`origin/kit-Racing-godot/scripts/vehicle.gd:187-196`:

```gdscript
# Detect collisions and play impact sound

func _on_sphere_body_entered(_body: Node) -> void:
	
	if vehicle_body == null: return
	
	if not impact_sound.playing:
		var impact_velocity := absf(linear_velocity.dot(vehicle_body.global_basis.z))
		impact_sound.volume_db = clampf(remap(impact_velocity, 0.0, 6.0, -20.0, 0.0), -20.0, 0.0)
		impact_sound.play()
```

`origin/kit-Racing-godot/scenes/vehicle.tscn:93-103`: three `AudioStreamPlayer3D` nodes
`ScreechSound` (`skid.ogg`, autoplay), `EngineSound` (`engine.ogg`, autoplay), `ImpactSound`
(`impact.ogg`, one-shot); no stream properties overridden (engine default `unit_size = 10`,
`max_distance = 2000`).

S6 — JS reference rules (source of truth, verbatim with `path:line`):

`origin/kit-Racing-js/js/Audio.js:11-30,86-100,110-118,270-300,323-397`:

```js
const NUM_GEARS = 3;
const UPSHIFT_RPM = 0.92;
const DOWNSHIFT_RPM = 0.35;
const SHIFT_COOLDOWN = 0.35;
const SHIFT_CUT = 0.12; // throttle-cut at the start of a shift ("bra-ap braap")

const IMPACT_HARD_VELOCITY = 2.5;
const IMPACT_MAX_VELOCITY = 6;
const REF_DISTANCE = 7;
const ENGINE_REF_DISTANCE = 11;
const ENGINE_CUTOFF = 5500;

function distanceCutoff( distance ) {
	return THREE.MathUtils.clamp(
		24000 * Math.pow( 6 / Math.max( distance, 6 ), 1.9 ),
		1200, 24000
	);
}
```

`origin/kit-Racing-js/js/Audio.js:323-397` (update):

```js
	update( dt, speed, throttle, driftIntensity ) {

		const absSpeed = THREE.MathUtils.clamp( Math.abs( speed ), 0, 1 );
		// Only forward throttle counts as engine load. Brake/reverse (throttle < 0)
		// should let RPM fall so downshifts can fire as the car decelerates.
		const load = THREE.MathUtils.clamp( Math.max( 0, throttle ), 0, 1 );

		const gearWindow = 1 / NUM_GEARS;
		const gearStart = this.gear * gearWindow;
		const inGear = THREE.MathUtils.clamp( ( absSpeed - gearStart ) / gearWindow, 0, 1 );

		let targetRpm = inGear * 0.85 + load * 0.2;
		targetRpm = THREE.MathUtils.clamp( targetRpm, 0, 1.05 );

		const riseRate = 4;
		const fallRate = 4;
		const rate = targetRpm > this.rpm ? ( riseRate * ( 0.3 + load ) ) : fallRate;
		this.rpm = THREE.MathUtils.lerp( this.rpm, targetRpm, Math.min( 1, dt * rate ) );

		this.shiftCooldown = Math.max( 0, this.shiftCooldown - dt );

		if ( this.shiftCooldown === 0 ) {
			if ( this.rpm > UPSHIFT_RPM && this.gear < NUM_GEARS - 1 && load > 0.1 ) {
				this.gear ++;
				this.rpm = 0.45;
				this.shiftCooldown = SHIFT_COOLDOWN;
			} else if ( this.rpm < DOWNSHIFT_RPM && this.gear > 0 ) {
				this.gear --;
				this.rpm = 0.78;
				this.shiftCooldown = SHIFT_COOLDOWN;
			}
		}

		const now = this.listener.context.currentTime;
		this.listener.getWorldPosition( _listenerPos );
		this.target.getWorldPosition( _targetPos );
		const cutoff = distanceCutoff( _listenerPos.distanceTo( _targetPos ) );
		for ( const filter of this.distanceFilters ) {
			filter.frequency.setTargetAtTime( cutoff, now, 0.1 );
		}

		if ( this.engineRpmParam ) {
			// Cut throttle at the start of each shift so the synth sputters
			const shifting = this.shiftCooldown > SHIFT_COOLDOWN - SHIFT_CUT;
			this.engineRpmParam.value = RPM_IDLE + ( RPM_MAX - RPM_IDLE ) * this.rpm;
			this.engineLoadParam.value = shifting ? 0 : load;
			const targetVol = remap( absSpeed + load * 0.5, 0, 1.5, 0.06, 0.3 );
			this.engineGain.gain.setTargetAtTime( targetVol, now, 0.08 );
		}

		if ( this.skidSound.buffer ) {
			const shouldSkid = driftIntensity > 0.5;
			let skidVol = 0;
			if ( shouldSkid ) {
				skidVol = remap(
					THREE.MathUtils.clamp( driftIntensity, 0.5, 2.0 ),
					0.5, 2.0, 0.08, 0.35
				);
			}
			this.skidSound.gain.gain.setTargetAtTime( skidVol, now, 0.05 );
			const skidPitch = THREE.MathUtils.clamp( Math.abs( speed ), 1, 3 );
			const curPitch = this.skidSound.getPlaybackRate();
			this.skidSound.setPlaybackRate( THREE.MathUtils.lerp( curPitch, skidPitch, 0.1 ) );
			const intensity01 = THREE.MathUtils.clamp(
				remap( driftIntensity, 0.5, 1.6, 0, 1 ), 0, 1
			);
			this.skidTone.frequency.setTargetAtTime( 2500 + intensity01 * 7500, now, 0.1 );
		}
	}
```

`origin/kit-Racing-js/js/Audio.js:399-427` (playImpact):

```js
	playImpact( impactVelocity ) {
		if ( ! this.unlocked ) return;
		const { sound, tone } = this.impactPlayers[ this.impactIndex % this.impactPlayers.length ];
		this.impactIndex ++;
		const set = impactVelocity < IMPACT_HARD_VELOCITY ? 0 : 3;
		const buffer = this.impactBuffers[ set + ( Math.random() * 3 | 0 ) ];
		if ( sound.isPlaying ) sound.stop();
		sound.setBuffer( buffer );
		const volume = THREE.MathUtils.clamp(
			remap( impactVelocity, 0, IMPACT_MAX_VELOCITY, 0.01, 1.0 ), 0.01, 1.0 );
		sound.setVolume( volume );
		sound.setPlaybackRate( 0.9 + Math.random() * 0.2 );
		const brightness = THREE.MathUtils.clamp( impactVelocity / IMPACT_MAX_VELOCITY, 0, 1 );
		tone.frequency.value = ( 2500 + brightness * 9000 ) * ( 0.8 + Math.random() * 0.4 );
		sound.play();
		sound.updateMatrixWorld( true );
	}
```

`origin/kit-Racing-js/js/EngineWorklet.js:13-24,58-74,120-131,168-190,300-345,405-427`:

```js
const CYLINDERS = 4;
const TABLE_SIZE = 2048;
const CRANK_OFFSETS = [ 0, 0.21, 0.495, 0.72 ];
const CYL_GAINS = [ 1.08, 0.94, 1.03, 0.92 ];
export const RPM_IDLE = 1000;
export const RPM_MAX = 6700;
```

```js
			const attack = Math.sin( Math.PI * 0.5 * Math.min( u * 12, 1 ) );
			this.thumpTable[ i ] = attack * (
				Math.sin( Math.PI * 2 * ( u * 1.4 + 0.9 * u * u ) ) * Math.exp( - 3.2 * u ) * 0.5 +
				Math.sin( Math.PI * 2 * ( u * 3.7 + 0.8 ) ) * Math.exp( - 6.5 * u ) * 0.55
			);
			const softAttack = Math.sin( Math.PI * 0.5 * Math.min( u * 6, 1 ) );
			this.thumpSoftTable[ i ] = softAttack * (
				Math.sin( Math.PI * 2 * ( u * 1.3 + 0.4 * u * u ) ) * Math.exp( - 3 * u ) * 0.85 +
				Math.sin( Math.PI * 2 * ( u * 2.9 + 0.6 ) ) * Math.exp( - 5.5 * u ) * 0.3
			);
			this.gateTable[ i ] = attack * Math.exp( - 6 * u );
```

```js
		const cutoff = Math.min( 7000, 1400 * Math.pow( 2, load * 1.5 + rpm01 * 1.1 ) );
		const drive = 2.2 + load * 2.2 + rpm01 * 0.8;
		const post = 0.62 / Math.tanh( drive * 0.9 );
		const levelScale = Math.pow( combustion, 0.35 );
		const gateFloor = ( 0.06 + load * 0.3 ) * combustion;
		const raspGain = ( 2.6 + load * 0.9 ) * levelScale;
		const thumpGain = 1.4 * levelScale;
		const softMix = Math.min( 1, combustion * 2.2 );
		const subGain = 0.085 * ( 1 - rpm01 * 0.4 ) * levelScale;
		const whineGain = rpm01 * rpm01 * ( 0.25 + 0.75 * load ) * 0.045;
		const amDepth = 0.22 + load * 0.3;
		const mechGain = 0.02 + 0.045 * rpm01;
		const tickGain = 0.5 + rpm01 * 0.5;
		const popP = this.liftOffSamples > 0 ? 0.22 : 0.05;
		const wobbleAmt = 0.004 - 0.002 * rpm01;
```

```js
			// Combustion noise: white -> bandpass -> gated by firing envelope
			const white = this.random() * 2 - 1;
			this.svfLow += svfF * this.svfBand;
			const svfHigh = white - this.svfLow - svfQ * this.svfBand;
			this.svfBand += svfF * svfHigh;
			const rasp = this.svfBand * gate * raspGain;
			const sub = Math.sin( 6.2831853 * this.phase * CYLINDERS ) * subGain;
			const whine = Math.sin( 6.2831853 * this.phase * 2 * 12.6 ) * whineGain;
			let x = thump * thumpGain + rasp + sub + whine;
			...
			// Exhaust pipe comb: feedback breathes with the exhaust valve
			const fb = Math.min( 0.85, 0.7 - 0.62 * valveOpen + 0.3 * this.popRing );
			const read = this.pipeBuffer[ ( this.pipeIndex - this.pipeDelay ) & pipeMask ];
			this.pipeLp += ( read - this.pipeLp ) * 0.32;
			const pipe = x + this.pipeLp * fb;
			this.pipeBuffer[ this.pipeIndex & pipeMask ] = pipe;
			this.pipeIndex ++;
			x = x * 0.4 + pipe * 0.6;
			x = Math.tanh( x * drive ) * post;
			...
			// DC blocker / bass trim
			const dc = x - this.dcPrev + this.dcR * this.dcState;
			this.dcPrev = x;
			this.dcState = dc;
			// Output soft limit — formant ringing can peak past unity
			output[ i ] = Math.tanh( dc * 0.9 );
```

```js
	random() {
		this.noiseSeed = ( this.noiseSeed * 1664525 + 1013904223 ) | 0;
		return ( this.noiseSeed >>> 9 ) / 8388608;
	}
```

Full `EngineCore` state (rpmSmooth/loadSmooth, jitter/prevPos, svf, wobble, amNoise, mechLp,
tickEnv/Decay/Amp, popEnv/Decay/Ring, pipe, muff, formants, dc) and the per-sample loop are in
`origin/kit-Racing-js/js/EngineWorklet.js` (the port is line-faithful; the deterministic LCG seed is
`22222`).

`origin/kit-Racing-js/js/ImpactSound.js:16-18,40-52,56-70,160-203`:

```js
const DURATION = 0.6;
const RES_FREQS = [ 380, 620, 1050, 1480, 2100, 2950 ];
const RES_DAMP = [ 0.20, 0.18, 0.20, 0.26, 0.34, 0.42 ];
```

```js
export function fillImpact( data, sampleRate, seed, hardness ) {
	let noiseSeed = seed * 48271 + 11;
	const random = () => {
		noiseSeed = ( noiseSeed * 1664525 + 1013904223 ) | 0;
		return ( noiseSeed >>> 9 ) / 8388608;
	};
```

```js
	// Normalize
	let peak = 0;
	for ( let i = 0; i < n; i ++ ) peak = Math.max( peak, Math.abs( data[ i ] ) );
	if ( peak > 0 ) {
		const norm = 0.9 / peak;
		for ( let i = 0; i < n; i ++ ) data[ i ] *= norm;
	}
```

S7 — Testing strategy (plan §6, §7, verbatim):

> - **Pure math unit tests** (`tests/math.rs`): steering target, accel/brake lerp curves, remap
>   functions (volume dB, pitch), drift intensity threshold, spring/damper force formula. Golden numbers
>   to 1e-4; no window, no engine.

> - **Extras tests**: map codec round-trip (encode == decode), lap timer progression + persistence in a
>   temp dir, input mapping table (each action has a keyboard, gamepad and touch source), engine-synth
>   pitch/RPM curve at sampled speeds.

CI matrix: `cargo test` (avian) · `cargo test --no-default-features --features rapier` ·
`cargo clippy -- -D warnings` · `cargo fmt --check` · grep boundary check · feature-guard checks.

S8 — State and wiring already available for M7 (M6 evidence, local reads):

- `VehicleState` (`src/vehicle/state.rs:16-47`): `speed` (plan speed 0..1), `acceleration`, `steer`,
  `grounded`, `heading`, `up`, `body_offset`. Godot `linear_speed` maps to `speed`; Godot
  `input.z` is `VehicleInput.throttle` (`src/vehicle/state.rs:7-13`); Godot `input.x` is `steer`.
- `BodyTilt { lean, pitch }` lives on the GLB `body` child node (`src/vehicle/visuals.rs`),
  `drift_intensity(state, lean, tuning)` and `should_emit_smoke(intensity, tuning)` are public in
  `src/vehicle/visuals.rs:35-42`; `Tuning::drift_threshold = 0.25` is the Godot gate (§4.1).
- `ImpactQueue` (`src/physics/mod.rs:111-119`) is a resource filled by the linked backend in fixed
  step; `physics::take_impacts(&mut ImpactQueue) -> Vec<ImpactEvent>` drains it. No game system
  drains it yet (M7 is the first consumer). `ImpactEvent { body, relative_speed, point }`.
- `AssetHandles` (`src/scene_assets.rs:70`): `models`, `colormap`, `smoke`; `AUDIO_SAMPLES` and
  `audio_path(name)` exist but no `Handle<AudioSource>` field yet (M1 note: "Audio handles land in
  M7: the build host has no `alsa`, so `bevy_audio` is not enabled yet"). Host check in this
  session: ALSA headers (`/usr/include/alsa/asoundlib.h`) and `alsa.pc` exist; only the
  `pkg-config` binary is missing (a `PKG_CONFIG` shim was validated for `alsa-sys`).
- `Cargo.toml` Bevy feature list: no `bevy_audio`/`vorbis` yet. Bevy 0.20.1 `bevy_audio` API:
  `AudioPlayer`, `PlaybackSettings { spatial, mode, volume, speed, .. }`, `AudioSink`,
  `SpatialAudioSink`, `AudioSinkPlayback` (`set_volume(Volume::Decibels|Linear)`, `set_speed`),
  `SpatialListener`, `Decodable` + `App::add_audio_source::<T>()` for custom streaming sources.
  `AudioPlugin` degrades gracefully with no device (`AudioOutput::default()` warns; playback systems
  are skipped) so headless tests can register it safely.
- `main.rs` `Update` chain (`src/main.rs:44-63`): `input -> place -> sync -> attach -> motorcycle_lean
  -> tilt -> fork_yaw -> spin_wheels`, then `camera::follow_vehicle.after(place)`,
  `smoke::update_smoke.after(spin_wheels)`, `drift_marks::update_drift_marks.after(spin_wheels)`.
  `FixedUpdate`: `apply_style_switch`, `arcade::drive`/`suspension::drive`, `respawn_step`.
  `variant::spawn_vehicle_model` returns the model root entity (`Option<Entity>`), currently
  discarded in `setup_scene` (`src/main.rs:139`); `camera::spawn_follow_camera` returns the camera
  entity (`src/camera.rs:99`).
- Enabled Bevy features (`Cargo.toml:25-38`): `std`, `default_app`, `multi_threaded`, `bevy_winit`,
  `x11`, `bevy_window`, `3d_bevy_render`, `scene`, `picking`, `png`.
- Test pattern (`tests/effects.rs:37-60`): `App::new()` + `MinimalPlugins`, `TransformPlugin`,
  `AssetPlugin::default()`, `TimeUpdateStrategy::ManualDuration(1/60)`, `app.finish()`, prime one
  update (first delta 0). Pure math lives in `tests/math.rs` (golden 1e-4).

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S1, S3, S5, S6, S7, S8 | Audio `Tuning` constants in `src/config.rs` (engine/skid/impact volume and pitch remaps and rates, drift gate reuse, 3-gear model window/rates/shift constants, synth RPM range, gain remap, distance gate, impact synth constants) plus the engine-free formulas in `src/audio/mod.rs` (`remap`, `db_to_linear`, engine speed/throttle factors, engine volume dB/pitch targets and steps, `GearModel` + `step_gear_model` with `synth_rpm`/`synth_load`/`synth_gain_target`, skid volume/pitch targets and steps, `impact_volume_db`, `is_audible`/`distance_cutoff`), `pub mod audio;` in `src/lib.rs`, golden unit tests in `tests/math.rs` (including the 3-gear RPM curve at sampled speeds and the drift threshold) | inline | |
| T2 | S1, S2, S6, S7, S8 | Enable Bevy `bevy_audio` + `vorbis` features in `Cargo.toml`; engine synth core `src/audio/engine_synth.rs`: faithful Rust port of `EngineWorklet.js` `EngineCore` (4-cylinder firing tables, per-cylinder offsets/gains, noise/SVF rasp, sub/whine, overrun pops, ring-mod, pipe comb, tanh drive, formant bank, muffler combs, tracking lowpass, mechanical hash, DC blocker; deterministic LCG seed 22222) with `render(buffer, n, target_rpm, target_load)`, sample-rate constructor, and a `Decodable` streaming source asset (`EngineSynth`) reading shared atomic rpm/load params for Bevy audio; headless tests in `tests/synth.rs` (determinism, finite output, level bounds, response to rpm/load) | inline | |
| T3 | S1, S3, S4, S5, S6, S8 | Runtime audio state in `src/audio/mod.rs`: `AudioState` resource (`EngineAudioState` per plan: engine dB/pitch, skid dB/pitch, gear model state, synth params, listener distance, audible flag, pending impact requests, last impact count), marker components (`SampleEngineSound`, `SynthEngineSound`, `SkidSound`, `ImpactSound`), update systems giving Godot engine/skid remaps from the shared `VehicleState`/`VehicleInput`/`BodyTilt`, impact collection from `ImpactQueue` (one request per contact, `relative_speed` remap, non-vehicle events ignored), off-screen/audible distance gate from the camera listener; `VehicleAudioPlugin`; headless tests in `tests/audio.rs` | inline | |
| T4 | S1, S2, S3, S4, S8, S7 | Sample playback wiring: `AssetHandles.audio: BTreeMap<&'static str, Handle<AudioSource>>` (`AUDIO_SAMPLES`), spawn spatial engine/skid loop players parented to the vehicle model root, `SpatialListener` on the camera, engine/skid `AudioSink`/`SpatialAudioSink` sync systems from `AudioState` (volume dB → linear, speed/pitch), impact one-shot spawn from pending requests (one entity per contact, `PlaybackMode::Once` + despawn, clamped dB volume), `EngineSoundMode { Sample, Synth }` resource (Sample default, Synth mutes the sample player and drives the synth source/params/gain), `main.rs` wiring; tests in `tests/audio.rs` (headless spawn counts, mode switching, sink-less graceful behaviour) and asset smoke update | inline | |
| T5 | S1, S2, S3, S6, S7 | Procedural impact sound `src/audio/impact.rs` (JS `ImpactSound.js` parity): `fill_impact(buffer, sample_rate, seed, hardness)` with crash/crunch-resonator/rubble-crackle/low-knock/debris layers and peak normalization (0.9), 2 hardness sets × 3 seeded variations (`seed*48271+11`, LCG 1664525/1013904223), `ImpactSoundMode { Sample, Synth }` integration with the impact one-shot path; headless tests (determinism per seed, hardness sets differ, normalized peak, bounded duration) | inline | |
| T6 | S7, all | Verification sweep: `cargo fmt --check`, clippy both features, test suite both features, boundary grep, feature guards, both binary builds (with the host `PKG_CONFIG` shim), Xvfb availability check; record evidence, residuals and `Risk:` line in the Log | inline | evidence below |

## Log

L1 — (user request, verbatim):

```
follow @docs/bevy-port-plan.md do 'M7 — Audio ' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step.
```

L2 — (repository state, recon) Branch `feat/m7-audio` created from the closed M6 head `0b766cd`
(clean tree). No `audio/` module exists yet; `lib.rs` has no `audio` module; `AssetHandles` has no
audio handles; `ImpactQueue` has no consumer; `Cargo.toml` has no `bevy_audio`/`vorbis` features.
Host has ALSA headers + `alsa.pc` but no `pkg-config` binary (shim validated for `alsa-sys`); Bevy
0.20.1 audio API read from the fetched crate sources.

L3 — (T1 evidence, board `d4b88ba`, commit `f183b47`) RED: `cargo test --test math` failed to compile
with 48 errors naming the missing `starter_kit_racing::audio` module and the missing `Tuning` audio
fields. Routed the implementation to gentle-ai-worker (context backstop) over surfaces `src/audio/`,
`src/lib.rs`, `src/config.rs`, `tests/math.rs`. Implementation: 48 audio `Tuning` fields in
`src/config.rs` (Godot `vehicle.gd:149-196` remaps and JS `Audio.js`/`EngineWorklet.js`/`ImpactSound.js`
constants), engine-free formulas in `src/audio/mod.rs` (`remap`, `db_to_linear`, `engine_speed_factor`,
`engine_throttle_factor`, `engine_volume_db_target`/`_step`, `engine_pitch_target`/`_step`,
`gear_model_load`, `GearModel` + `step_gear_model`, `synth_rpm`/`synth_load`/`synth_gain_target`/
`synth_gain_step`, `skid_volume_db_target`/`_step`, `skid_pitch_target`/`_step`, `impact_volume_db`,
`is_audible`, `distance_cutoff`), `pub mod audio;` in `src/lib.rs`. GREEN: `cargo test --test math` ->
41 passed, 0 failed (30 before + 11 new audio assertion blocks across 4 tests); full `cargo test`
(avian) -> 121 passed, 0 failed; `cargo clippy --all-targets -- -D warnings` exit 0; `cargo fmt --check`
clean. Work unit `f183b47`: 4 files, +812 lines (`config.rs` +143, `audio/mod.rs` +296, `lib.rs` +1,
`tests/math.rs` +372; the board commit `d4b88ba` is separate).
Findings worth keeping: (1) the worker corrected one inconsistent test golden I wrote
(`engine_volume_db_target(-0.5, -0.5)` is `remap(0.75, 0, 1.5, -15, -5) = -10.0`, not `-11.666_667`)
instead of weakening the formula; the corrected golden is committed. (2) `GearModel.gear` is `i32`
so the `gear >= 0` downshift bound is meaningful without a clippy `unused_comparisons` warning. (3)
`skid_volume_db_target(intensity, tuning)` computes the Godot strict gate itself (`intensity >
drift_threshold`, off volume `-80 dB`); `skid_pitch_step` is a per-frame `0.1` lerp with no delta, the
one Godot audio rate the plan states without delta. (4) `distance_cutoff` (JS `Audio.js`
`distanceCutoff`) was implemented as a pure parity helper with local JS constants (`24000`, `6`, `1.9`,
`1200`, `24000`) because `Tuning` has no cutoff fields; it is not wired into the Bevy playback path
(Bevy audio has no per-sink lowpass filter API) — recorded as a residual. (5) T2 now enables the
`bevy_audio` + `vorbis` Cargo features because the `Decodable` streaming source needs `bevy::audio`;
on this host every cargo invocation must set `PKG_CONFIG=/tmp/pkgshim/pkg-config` (local shim for the
missing `pkg-config` binary, ALSA headers and `alsa.pc` are present).

L4 — (T2 evidence, commit `53a9635`, board `249daf9`) Routed to
gentle-ai-worker (context backstop) with surfaces `src/audio/engine_synth.rs`, `src/audio/mod.rs`,
`Cargo.toml`, `Cargo.lock`, `tests/synth.rs`. RED: `cargo test --test synth` exited 101 with `E0432`
unresolved imports `bevy::audio` and `starter_kit_racing::audio::engine_synth`. Implementation:
`Cargo.toml` enables Bevy `bevy_audio` + `vorbis` (28 audio crates in `Cargo.lock`); `src/audio/mod.rs`
adds `pub mod engine_synth;`; `src/audio/engine_synth.rs` (927 lines) ports `EngineWorklet.js`
`EngineCore` line-faithfully (firing tables, 4-cylinder offsets/gains, noise SVF rasp, sub/whine,
overrun pops, ring-mod, pipe comb, tanh drive, formant bank, muffler combs, tracking lowpass,
mechanical hash, DC blocker; wrapping-u32 LCG seed 22222; block-rate coefficients computed once per
`render` from the current smoothed state), plus `EngineSynthParams` atomic f32 bits and the
`EngineSynth` `Asset` + `Decodable` infinite mono 44 100 Hz streaming decoder reading params per
128-sample block; `tests/synth.rs` (223 lines) adds 6 headless tests (bit-identical determinism,
finite/bounded/audible operating points, rpm/load response, settled-block smoothing, decoder
metadata/samples, shared param bits + stream effect). GREEN (parent re-run after disk cleanup):
`PKG_CONFIG=/tmp/pkgshim/pkg-config cargo test --test synth` -> 6 passed, 0 failed; full
`PKG_CONFIG=/tmp/pkgshim/pkg-config cargo test` (avian) -> 127 passed, 0 failed (assets 2, boundaries
1, bounds 1, camera 12, controllers 12, effects 13, math 41, parity 2, physics 13, synth 6, track 12,
visuals 12); `cargo clippy --all-targets -- -D warnings` exit 0; `cargo fmt --check` clean; boundary
grep empty. Work unit: 5 files, +1468/-14 (`engine_synth.rs` +927, `tests/synth.rs` +223,
`Cargo.lock` +323/-14, `Cargo.toml` +4/-2, `mod.rs` +2).
Findings worth keeping: (1) worker hit a full host filesystem (`target/` 58 GiB across accumulated
milestone test binaries, 347 MiB free) and stopped with interaction_required; the parent removed the
three orphaned partial linker `.tmp` files from the timed-out `cargo test` (~3.9 GiB) and 14 stale
pre-audio test binaries (>100 MiB each, mtime before the 19:00 feature rebuild) inside
`target/debug/build/starter_kit_racing/` (~14 GiB) — build artifacts only, 18 GiB freed — then the
full suite linked and passed. This disk pressure is a host/CI hygiene risk to watch in M7 T6.
(2) JS computes in f64 doubles while the Rust port uses f32 throughout; tables in JS are
`Float32Array` so stored values match to f32 rounding, and the LCG is bit-identical (wrapping u32
matches JS `| 0`; logical `>> 9` matches `>>> 9`). (3) `combGain = Math.pow(combustion, 0.7)` is dead
in `EngineWorklet.js` and intentionally not ported. (4) `EngineCore::new` reads the RPM range from
`Tuning::default()`; changing Tuning after decoder construction does not alter an existing core.
(5) Every cargo invocation on this host needs `PKG_CONFIG=/tmp/pkgshim/pkg-config` now that
`alsa-sys` is in the dependency graph.

L5 — (T3 evidence, commit `f72bd6a`, board `113b971`) Routed to
gentle-ai-worker (context backstop) with surfaces `src/audio/mod.rs`, `tests/audio.rs`. RED:
`cargo test --test audio` failed to compile with `E0432` unresolved imports `AudioListener`,
`AudioState`, `ImpactRequest`, `VehicleAudioPlugin`. Implementation: `src/audio/mod.rs` +205 lines
adds `AudioListener` marker, `ImpactRequest`, the documented `AudioState` resource (plan §3.3
`EngineAudioState`: engine dB/pitch, skid dB/pitch, `GearModel`, synth gain/rpm/load, listener
distance, audible flag, `impact_requests` queue and cumulative `impact_request_count`),
`update_listener_distance` (distance to the first `AudioListener` GlobalTransform, `audible =
distance <= audio_max_distance`, no listener -> audible), `update_engine_audio` (Godot engine/skid
remaps and steps, 3-gear model and synth params from the shared `VehicleState`/`VehicleInput`/first
`BodyTilt` lean, off-screen override forcing `-80 dB` engine/skid and `synth_gain = 0.0`),
`collect_impact_sounds` (drains `ImpactQueue` via `physics::take_impacts`, keeps one request per
`ImpactEvent` whose `body` is the player `VehicleBody`, remapped `impact_volume_db`, none when
off-screen) and `VehicleAudioPlugin` registering the `Update` chain listener -> engine -> impacts.
`tests/audio.rs` new 536 lines / 6 headless tests (defaults + engine convergence, skid gate/pitch,
impact one-shots/no-repeat/non-vehicle ignored, listener/off-screen gate, 3-gear + synth curves,
shared controller-style output). GREEN: `cargo test --test audio` -> 6 passed, 0 failed; full
`cargo test` (avian) -> 133 passed, 0 failed (assets 2, audio 6, boundaries 1, bounds 1, camera 12,
controllers 12, effects 13, math 41, parity 2, physics 13, synth 6, track 12, visuals 12);
`cargo clippy --all-targets -- -D warnings` exit 0; `cargo fmt --check` clean; boundary grep empty.
Work unit: 2 files, +741 lines (`audio/mod.rs` +205, `tests/audio.rs` +536).
Findings worth keeping: (1) the four playback marker components (`SampleEngineSound`,
`SynthEngineSound`, `SkidSound`, `ImpactSound`) are intentionally deferred to T4, which owns the
playback wiring; (2) `collect_impact_sounds` appends to `AudioState.impact_requests` and never
clears it — T4 playback must drain the queue (draining/playback consumes pending requests);
(3) the off-screen gate only forces engine/skid volumes and `synth_gain` to silence while gear,
pitch and rpm keep stepping — T4 playback follows those state fields; (4) one test golden was
adjusted for an f32 gear-rpm convergence stall (`6984.996` vs `6985.0`) and now asserts the T1
`synth_rpm` formula at the settled model plus `rpm ~ 1.05` instead of a rounded absolute value.

L6 — (T4 evidence, commit `1055e17`, board `e0d6401`) Routed to
gentle-ai-worker (context backstop) with surfaces `src/audio/mod.rs`, `src/scene_assets.rs`,
`src/main.rs`, `tests/audio.rs`, `tests/assets.rs`. RED: `cargo test --test audio --test assets`
failed to compile with `E0432`/`E0599`/`E0609` naming the missing `EngineSoundMode`,
`EngineSynthHandle`, marker components, mode helpers, playback systems and `AssetHandles.audio`.
Implementation: `src/audio/mod.rs` +234 lines adds `SampleEngineSound`, `SynthEngineSound`,
`SkidSound`, `ImpactSound` markers, `EngineSoundMode { Sample (default), Synth }`,
`EngineSynthHandle { params: Arc<EngineSynthParams>, handle: Handle<EngineSynth> }`, pure mode
helpers `sample_engine_volume_db` / `sample_engine_speed` / `synth_engine_gain`,
`spawn_vehicle_audio` (spatial loop players for `engine.ogg`, `skid.ogg` and the `EngineSynth`
streaming asset; parents under the vehicle model root when given, else world origin; inserts the
handle resource), sink-sync systems `sync_sample_engine_sink` / `sync_skid_sink` / `sync_synth_sink`
(`Volume::Decibels`/`Volume::Linear`, `set_speed`, `AudioSinkPlayback`), `sync_synth_params` and
`spawn_impact_sounds` (drains `AudioState.impact_requests`, one `PlaybackMode::Despawn` spatial
entity per request at `request.point` with `Volume::Decibels(request.volume_db)`).
`src/scene_assets.rs` +18/-3 adds `AssetHandles.audio: BTreeMap<&'static str, Handle<AudioSource>>`
loaded for the four `AUDIO_SAMPLES` and the `audio()` accessor. `src/main.rs` +18/-2 adds
`add_audio_source::<EngineSynth>()`, `VehicleAudioPlugin`, `EngineSoundMode::Sample`,
`SpatialListener` + `AudioListener` on the camera, `spawn_vehicle_audio(world, &handles, model_root)`
and the playback systems in `Update` after the state systems. `tests/audio.rs` +357/-2 adds 4
tests (mode helpers; impact one-shots consumed once; parented vehicle audio + synth params;
unparented origin case) and `tests/assets.rs` +17 initializes `AudioSource` and asserts the four
audio handles. Parent after the worker's `interaction_required`: added the same 2-line
`AudioSource` init to `tests/track.rs` (`asset_physics_app`), which was outside the worker's
allowed surfaces, and fixed import order with `cargo fmt`. GREEN: `cargo test --test audio --test
assets --test track` -> audio 10, assets 2, track 12, 0 failed; full `cargo test` (avian) -> 137
passed, 0 failed (assets 2, audio 10, boundaries 1, bounds 1, camera 12, controllers 12, effects
13, math 41, parity 2, physics 13, synth 6, track 12, visuals 12); `cargo clippy --all-targets --
-D warnings` exit 0; `cargo fmt --check` clean after the parent fix; boundary grep empty. Work
unit: 6 files, +629/-11 (`audio/mod.rs` +234, `tests/audio.rs` +357/-2, `scene_assets.rs` +18/-3,
`main.rs` +18/-2, `tests/assets.rs` +17, `tests/track.rs` +2).
Findings worth keeping: (1) `AssetHandles::load` now allocates `Handle<AudioSource>`s, so every
test app calling it must initialize `Assets<AudioSource>` (Bevy panics "Cannot allocate an Asset
Handle ... AudioSource because the asset type has not been initialized"); `main.rs` gets this from
`AudioPlugin` via DefaultPlugins, `tests/assets.rs` and `tests/track.rs` init it explicitly.
(2) Bevy 0.20.1 `PlaybackMode` does not implement `PartialEq`, so the new tests match with
`matches!`; sinks are `SpatialAudioSink` (spatial settings), `AudioSink` is not used. (3)
`spawn_vehicle_audio` skips the sample/skid entity when its handle is absent, always spawns the
synth, and returns the model-root parent anchor (`None` when unparented); tests do not depend on
the return. (4) `sync_skid_sink` keeps an unused `Res<Tuning>` parameter as `_tuning` to satisfy
clippy `-D warnings`. (5) `spawn_impact_sounds` drains pending requests even when the impact handle
is absent. (6) The actual sink sync systems cannot be exercised without an audio output device on
this host; they are covered by compile + clippy and the pure mode helpers — recorded as a residual.

L7 — (T5 evidence, commit `6f91355`) The first T5 worker was still running when the human asked to
re-check its status; it was cancelled mid-task (its WIP was already on disk and logic-complete) and a
fresh gentle-ai-worker was launched over the same surfaces (`src/audio/impact.rs`, `tests/impact.rs`,
`src/audio/mod.rs`, `src/main.rs`, `tests/audio.rs`). The relaunched worker inspected the WIP against
`origin/kit-Racing-js/js/ImpactSound.js` and the board spec, fixed 4 clippy `needless_range_loop`
warnings in `src/audio/impact.rs` (index-preserving loop refactors; LCG/random draw order unchanged),
formatted the touched files and re-verified. RED was not re-observed by the relaunched worker
because the cancelled worker's WIP tests already existed on disk — recorded honestly.
Implementation: `src/audio/impact.rs` +518 lines (line-faithful `fillImpact` port: crash, tear/
crunch resonators, rubble crackle, low knock and debris layers with the JS LCG `seed * 48271 + 11`
and wrapping-u32 step, `add_noise_burst` SVF, peak normalization via `Tuning::impact_normalize_peak`;
`IMPACT_SAMPLE_RATE = 44_100`; `impact_buffer_len`, `create_impact_buffer`, `impact_set_index` strict
`< impact_hard_velocity`; `ImpactSynth` asset + finite mono `Decodable`; `spawn_impact_assets` bank
of 2 × `impact_variations` handles with deterministic variation picker; `ImpactSoundMode { Sample
(default), Synth }`). `src/audio/mod.rs` +62/-? adds `pub mod impact;` and the optional-resource
Sample/Synth branch in `spawn_impact_sounds` (Sample keeps the `impact.ogg` one-shot; Synth picks a
bank handle per request, spawns `AudioPlayer<ImpactSynth>` with the same spatial Despawn settings;
no bank -> spawn nothing; requests always drained). `src/main.rs` +7 registers
`add_audio_source::<ImpactSynth>()`, `ImpactSoundMode::Sample` and inserts the startup bank.
`tests/impact.rs` new 301 lines / 7 pure tests (determinism, length/finite, normalization 0.9 for
soft/hard, hardness-set difference, `impact_set_index` boundary 2.5, decoder contract, bank
handles + deterministic variation picking) and `tests/audio.rs` +205 lines appends the headless
mode-branch test. GREEN (worker): `cargo test --test impact --test audio` -> impact 7, audio 11,
0 failed; pre-edit full `cargo test` -> 145 passed (assets 2, audio 11, boundaries 1, bounds 1,
camera 12, controllers 12, effects 13, impact 7, math 41, parity 2, physics 13, synth 6, track 12,
visuals 12); post-edit full-suite relink failed with a linker Bus error because the host disk was
full (3.2 GiB free); `cargo clippy --all-targets -- -D warnings` exit 0 after the loop fixes;
`cargo fmt --check` exit 0; boundary grep empty. Parent cleanup on the host (build artifacts only):
removed 4 partial `.tmp` linker outputs (~5.2 GiB) and 13 superseded Dec-18 test binaries
(~17 GiB), leaving 21 GiB free, then the parent re-ran the full suite (evidence in T6 / L8). Work
unit `6f91355`: 5 files, +1077/-16 (`impact.rs` +518, `tests/impact.rs` +301, `audio/mod.rs`
+62/-?, `tests/audio.rs` +205, `main.rs` +7).
Findings worth keeping: (1) a cancelled worker's WIP can be complete enough to finish with a thin
verification pass; the relaunch inspected the port against the JS source instead of trusting it,
and fixed only clippy/fmt — no logic change. (2) `spawn_impact_sounds` keeps `Option<Res<_>>`
parameters for `ImpactSoundMode` / `ImpactSynthBank` so existing T4 tests that do not insert them
keep running with the Sample default. (3) Host disk pressure recurred with every full test link
(1.3 GiB per test binary, parallel linking): T6's verification sweep must free superseded
artifacts between feature legs and record the hygiene risk.

L8 — (T6 evidence, M7 close) Sweep run as the CI-matrix steps individually (the host filesystem
required deleting superseded test binaries between the two feature legs; `scripts/ci_matrix.sh` as
one script was not run for that reason, every command it runs was run and is recorded here) with
`PKG_CONFIG=/tmp/pkgshim/pkg-config` exported on this host. Avian (default) leg: `cargo test` -> 145
passed / 0 failed (assets 2, audio 11, boundaries 1, bounds 1, camera 12, controllers 12, effects
13, impact 7, math 41, parity 2, physics 13, synth 6, track 12, visuals 12); `cargo clippy
--all-targets -- -D warnings` exit 0; `cargo fmt --check` exit 0; boundary grep `OK: no engine crate
name outside src/physics/<backend>.rs`; `bash scripts/feature_guard.sh` -> `feature guards OK`
(zero backend and two backends both fail with their compile_error! text); `cargo build` exit 0.
Rapier leg: `cargo test --no-default-features --features rapier` -> 145 passed / 0 failed (same
suite counts); `cargo clippy --all-targets --no-default-features --features rapier -- -D warnings`
exit 0; `cargo build --no-default-features --features rapier` exit 0. Windowed check: Xvfb is
absent (`which Xvfb xvfb-run` empty; sudo requires a password), so the 30 s Xvfb boot is NOT
available in this environment — same open gap as M6, not retried/escalated. Host disk hygiene:
target/ held ~43 GiB of accumulated test binaries (1.3 GiB each); the parent deleted superseded
artifacts only (4 partial `.tmp` linker outputs, the Dec-18 duplicate set, and the 16 avian test
binaries before the Rapier leg) to complete both legs — build artifacts only, no repository files.

Slice boundary (branch `feat/m7-audio`, base = closed M6 head `0b766cd`, 12 new commits): `d4b88ba`
board, `f183b47` T1 (+812, tests +372), `772de43` T1 evidence, `53a9635` T2 (+1468/-14, tests +223
+ Cargo.lock +323/-14), `249daf9` T2 evidence, `f72bd6a` T3 (+741, tests +536), `113b971` T3
evidence, `1055e17` T4 (+629/-11, tests +374), `e0d6401` T4 evidence, `6f91355` T5 (+1077/-16,
tests +506), `2312891` T5 evidence, plus this L8 close commit. Production code about +2 000 lines
(`config.rs` +143 audio fields, `audio/mod.rs` ~800, `engine_synth.rs` 927, `impact.rs` 518,
`scene_assets.rs` +18, `main.rs` ~25 changed); tests about +2 000 lines (`tests/math.rs` +372,
`tests/synth.rs` 223, `tests/audio.rs` ~1 098, `tests/impact.rs` 301, `tests/assets.rs` +17,
`tests/track.rs` +2). Each task is one reviewable work-unit commit (~700-1500 authored lines incl
tests); the whole M7 slice is far past the ~400-line single-PR guidance, so delivery shape (chained
PRs vs feature-branch PR) stays the user's decision. No push, PR or merge performed.

Residuals, honestly recorded: (1) no audio output device on the build host: the `SpatialAudioSink`
volume/speed sync systems (`sync_sample_engine_sink`, `sync_skid_sink`, `sync_synth_sink`) and real
device playback are covered by compile + clippy + the pure mode/state helpers only — not by a live
playback test; (2) no windowed/Xvfb boot check (Xvfb unavailable, see above), same gap as M6; both
feature binaries link; (3) JS `Audio.js` distance lowpass (`distanceCutoff`) and outdoor IR reverb
(`createOutdoorIR`) are not implemented: Bevy audio exposes no per-sink lowpass/convolution filter
API; `distance_cutoff` exists as a pure parity helper only. The "no audio when off-screen"
acceptance is implemented as the max-distance gate `Tuning::audio_max_distance = 60.0` (camera far
plane) plus Bevy spatial panning/attenuation, not a frustum test; (4) `EngineSynth` computes in f32
where JS uses f64 doubles (JS firing tables are `Float32Array`; the LCG is bit-identical with
wrapping u32). `EngineCore::new` reads the RPM range from `Tuning::default()`, so changing Tuning
after decoder construction does not alter an existing core; (5) JS `playImpact` selects variations
with `Math.random()` and adds a pitch jitter/tone brightness; the port selects variations
deterministically round-robin (`ImpactSynthBank.next_variation`, L1) and sets only the Godot volume
remap (no per-hit playback-rate jitter); (6) `AudioState.impact_requests` is drained by the
`spawn_impact_sounds` playback system, which `main.rs` wires; a host app adding `VehicleAudioPlugin`
without it would accumulate requests; (7) build environment: this host has ALSA headers and
`alsa.pc` but no `pkg-config` binary, so every cargo invocation needed
`PKG_CONFIG=/tmp/pkgshim/pkg-config` (a local shim reading `alsa.pc`, outside the repo); CI hosts
with pkg-config + ALSA dev libraries are unaffected by that shim; (8) `target/` disk growth (~1.3
GiB per test binary, parallel linking) is a host/CI hygiene risk that needed artifact cleanup
between legs.

Risk: item 5 (Cargo enables Bevy's `bevy_audio` + `vorbis` features, adding `alsa-sys`, `alsa`, `cpal`, `rodio`, `lewton`, `ogg`, `dasp_sample` and other audio crates to `Cargo.lock` and requiring ALSA headers plus
a working pkg-config at build time; on this host a local `PKG_CONFIG` shim was required) and item 6
(the device-facing sink sync and playback path has no automated test without an audio device;
covered by compile, clippy and the pure state/mode helpers). Full suite green on both feature builds
(290 tests across the two legs), both binaries link.

L9 — (independent verification + native review outcome) Independent `gentle-ai-verify` over branch
`feat/m7-audio` (base `0b766cd`, head `7f6b82b`, clean tree): every S1-S8 covered, no reproduced code
blocker; observed `cargo test --test audio --test impact --test synth --test math` -> 65 passed /
0 failed (audio 11, impact 7, math 41, synth 6), `cargo fmt --check` exit 0, boundary grep empty. It
did not re-run the full avian/rapier suites, clippy, both binary builds, `scripts/feature_guard.sh`
or the windowed boot (recorded by the parent in L8; it noted those were not independently
re-observed). Advisories from the verifier: (1) `VehicleAudioPlugin` does not
`init_resource::<EngineSoundMode>()` — `main.rs` inserts it, a host adding only the plugin must
insert it before the sink-sync systems; (2) `update_listener_distance` is not ordered after
`camera::follow_vehicle`, so the listener `GlobalTransform` may lag one frame; (3) L8's "13 new
commits" was off by one (the range is 12 commits — corrected above) and the crate list named
`symphonia`, which is not in the lock (actual: `alsa`, `alsa-sys`, `cpal`, `rodio`, `lewton`, `ogg`,
`dasp_sample` — corrected above); (4) it suggested an extra strict 3-gear shift-boundary test in
`tests/math.rs` as a durable probe (not executed; T1 already pins the curve and the no-upshift-
without-load / cooldown gates). Native review outcome: `gentle_review assess` on the committed
range with `escalate` item 5 -> `risk: high`, `reviewDue: true`, `independentVerifier: true`;
`gentle_review_run` on that range returned a preflight stop `lens_context_budget_exceeded`
(lineage id `review-0bf1743417de46df`, `mutation_outcome: not_started`, no review authority
created, nothing to abandon or repair) — the ~5 400 authored lines / 16 paths candidate exceeds
the native reviewer evidence budget. Per the provider's stop-code continuation table this stop is
terminal: reduce the candidate scope (review each work-unit commit separately, e.g. `f183b47`
T1, `53a9635` T2, `f72bd6a` T3, `1055e17` T4, `6f91355` T5) or disable the review switch for this
clone (`gentle-ai review mode disable --scope clone`). Push, PR, merge and delivery shape remain
the user's decision; nothing was pushed, opened or merged.
