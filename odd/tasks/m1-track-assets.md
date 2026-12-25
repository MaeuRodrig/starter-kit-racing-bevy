# M1 — Track + assets (starter_kit_racing)

Feature: second vertical slice of the Bevy port plan (`docs/bevy-port-plan.md` §5 M1). Copies the Godot
asset set into `assets/`, loads GLB scenes, spawns the default 16-cell track (JS `TRACK_CELLS`) with
static cuboid colliders per cell kind, places the 3 static NPC trucks, keeps the 60×60 ground plane,
and measures the truck chassis/wheel bounds for §4.2. No driving-behaviour changes (that is M2).

## Specs

S1 — Assets inventory (plan §2, verbatim):

> Assets inventory (copy from Godot): **13 GLB** (track-straight/corner/bump/finish/tents, 4 trucks,
> motorcycle, decoration-empty/forest/tents), 2 reference FBX (collision), `models/Textures/colormap.png`,
> `sprites/smoke.png`, 4 OGG (`engine`, `engine-motorcycle`, `impact`, `skid`).

> Vehicle GLBs are imported with `root_scale = 0.5`; the JS loader and `CLAUDE.md` confirm the same
> convention. Track/decor scale is 1.0.

S2 — Track layout (plan §5 M1, §4.1 "Track cell" row, verbatim):

> spawn the default 16-cell track (JS `TRACK_CELLS` as the first layout)

| Track cell | 9.99 m, GridMap scale .75, y −0.5 | `CELL_SIZE` 9.99, walls x ±4.75 half .25, corner arcs 8 outer / 3 inner, r_outer `2*CELL_HALF − .25` | `track/cells.rs` + `colliders.rs` |

Source data (`origin/kit-Racing-js/js/Track.js`, verbatim):

```js
export const ORIENT_DEG = { 0: 0, 10: 180, 16: 90, 22: 270 };

export const CELL_RAW = 9.99;
export const GRID_SCALE = 0.75;

export const TRACK_CELLS = [
	[ -3, -3, 'track-corner',   16 ],
	[ -2, -3, 'track-straight', 22 ],
	[ -1, -3, 'track-straight', 22 ],
	[  0, -3, 'track-corner',    0 ],
	[ -3, -2, 'track-straight',  0 ],
	[  0, -2, 'track-straight',  0 ],
	[ -3, -1, 'track-corner',   10 ],
	[ -2, -1, 'track-corner',    0 ],
	[  0, -1, 'track-straight',  0 ],
	[ -2,  0, 'track-straight', 10 ],
	[  0,  0, 'track-finish',    0 ],
	[ -2,  1, 'track-straight', 10 ],
	[  0,  1, 'track-straight',  0 ],
	[ -2,  2, 'track-corner',   10 ],
	[ -1,  2, 'track-straight', 16 ],
	[  0,  2, 'track-corner',   22 ],
];
```

```js
export function placePiece( models, key, gx, gz, orient ) {
	const src = models[ key ];
	if ( ! src ) return null;
	const piece = src.clone();
	piece.position.set( ( gx + 0.5 ) * CELL_RAW, 0.5, ( gz + 0.5 ) * CELL_RAW );
	const deg = ORIENT_DEG[ orient ] ?? 0;
	piece.rotation.y = THREE.MathUtils.degToRad( deg );
	return piece;
}
```

```js
	trackGroup.position.y = -0.5;
	...
	trackGroup.scale.setScalar( 0.75 );
```

S3 — Static cuboid colliders from cell kind (plan §5 M1, §3.1, verbatim):

> with static cuboid colliders from cell kind

> `colliders.rs`           Cell kind -> collider recipe; calls `physics::spawn_track_collider`

Collider recipe (`origin/kit-Racing-js/js/Physics.js` `buildWallColliders`, verbatim):

```js
	const S = GRID_SCALE;
	const CELL_HALF = CELL_RAW / 2;
	const WALL_HALF_THICK = 0.25;
	const WALL_X = 4.75;
	const WALL_HALF_H = 1.5;
	const wallY = ( 0.5 + WALL_HALF_H ) * S - 0.5;
	const hThick = WALL_HALF_THICK * S;
	const hHeight = WALL_HALF_H * S;
	const hLen = CELL_HALF * S;
	const ARC_SPAN = - Math.PI / 2;
	const ARC_CENTER_X = - CELL_HALF;
	const ARC_CENTER_Z = CELL_HALF;
	const OUTER_R = 2 * CELL_HALF - WALL_HALF_THICK;
	const OUTER_SEG = 8;
	const OUTER_SEG_HALF_LEN = ( OUTER_R * ( Math.PI / 2 ) / OUTER_SEG / 2 ) * S;
	const INNER_R = WALL_HALF_THICK;
	const INNER_SEG = 3;
	const INNER_SEG_HALF_LEN = ( INNER_R * ( Math.PI / 2 ) / INNER_SEG / 2 ) * S;
```

```js
		if ( key === 'track-bump' ) continue;
		const cx = ( gx + 0.5 ) * CELL_RAW * S;
		const cz = ( gz + 0.5 ) * CELL_RAW * S;
		const deg = ORIENT_DEG[ orient ] ?? 0;
		const rad = deg * Math.PI / 180;
		const cr = Math.cos( rad ), sr = Math.sin( rad );
		if ( key === 'track-straight' || key === 'track-finish' ) {
			for ( const side of [ - 1, 1 ] ) {
				const lx = side * WALL_X;
				const wx = cx + ( lx * cr ) * S;
				const wz = cz + ( - lx * sr ) * S;
				const halfExtents = [ hThick, hHeight, hLen ];
				const position = [ wx, wallY, wz ];
				const quaternion = [ 0, Math.sin( rad / 2 ), 0, Math.cos( rad / 2 ) ];
				...friction: 0.0, restitution: 0.1
		} else if ( key === 'track-corner' ) {
			const wcx = cx + ( ARC_CENTER_X * cr + ARC_CENTER_Z * sr ) * S;
			const wcz = cz + ( - ARC_CENTER_X * sr + ARC_CENTER_Z * cr ) * S;
			const arcStart = - rad;
			addArcWall( wcx, wcz, arcStart, OUTER_R, OUTER_SEG, OUTER_SEG_HALF_LEN );
			addArcWall( wcx, wcz, arcStart, INNER_R, INNER_SEG, INNER_SEG_HALF_LEN );
		}
```

```js
			const aMid = arcStart + ( ( i + 0.5 ) / numSeg ) * ARC_SPAN;
			const halfExtents = [ hThick, hHeight, segHalfLen ];
			const position = [ wcx + radius * Math.cos( aMid ) * S, wallY, wcz + radius * Math.sin( aMid ) * S ];
			const quaternion = [ 0, Math.sin( - aMid / 2 ), 0, Math.cos( - aMid / 2 ) ];
			...friction: 0.0, restitution: 0.1
```

Note (plan §2): "JS `TRACK_CELLS` skips `track-bump`. Treat track cell types as data (`TrackCellKind`)
and support bump as optional."

S4 — NPC trucks (plan §5 M1, §2, verbatim):

> NPC trucks placed

> 3 static NPC trucks

> 3 NPC trucks present

Source (`origin/kit-Racing-js/js/Track.js`, verbatim):

```js
const NPC_TRUCKS = [
	[ 'vehicle-truck-green',  -3.51, -0.01,  12.70,  98.0 ],
	[ 'vehicle-truck-purple', -23.78, -0.14, -13.56,   0.0 ],
	[ 'vehicle-truck-red',    -1.36, -0.15, -23.80, 155.9 ],
];
```

```js
			npc.position.set( x, y, z );
			npc.rotation.y = THREE.MathUtils.degToRad( rotDeg + 180 );
```

S5 — Ground plane (plan §5 M1, Godot `scenes/main.tscn`, verbatim):

> ground plane 60×60

> StaticBody3D with BoxShape3D `size=Vector3(60,0,60)`

S6 — GLB loader and shared colormap atlas (plan §5 M1, §7, verbatim):

> GLB loader

> track renders with texturing (`colormap.png` shared atlas)

| GLB vehicles load at wrong scale or texture (colormap atlas; `root_scale 0.5`) | Medium | Verify in M1; replicate JS `Loader.js` shared-texture substitution as asset hook |

`origin/kit-Racing-js/js/Loader.js` (verbatim): every GLB's image uri is `Textures/colormap.png`
(asset evidence), and the JS loader substitutes one shared texture for that uri. Bevy's glTF loader
resolves a relative image uri against the glb's folder, so copying the Godot layout
(`assets/models/*.glb` + `assets/models/Textures/colormap.png`) yields one shared atlas with no
substitution hook needed.

S7 — Chassis/wheel measurement for §4.2 (plan §5 M1, §4.2 rows, verbatim):

> measure chassis/wheel bounds for §4.2

| Chassis collider | `Cuboid` fitted to truck body GLB bounds (root scale 0.5) | measure in M1; arcade uses the sphere |
| Wheels | 4, at GLB `wheel-front-left/right`, `wheel-back-left/right` mount points | model convention (`vehicle.gd:5-40`) |
| Wheel radius | measure from GLB wheel bounds (≈ 0.35 m working value) | ray length depends on it |

S8 — Acceptance (plan §5 M1, verbatim):

> **Acceptance**: track renders with texturing (`colormap.png` shared atlas), vehicle collides with walls and does not escape, 3 NPC trucks present.

S9 — Module layout and seam rules for the files M1 creates (plan §3.1, §3.0, verbatim):

> `track/`
>   `mod.rs`                 Grid spawn driver
>   `cells.rs`               `TrackCellKind` + default `TRACK_CELLS` layout - pure data
>   `colliders.rs`           Cell kind -> collider recipe; calls `physics::spawn_track_collider`
>   `decor.rs`               Decorations + 3 static NPC trucks
> `scene_assets.rs`          GLB/OGG/PNG handles, colormap fix; no gameplay logic

> Boundary rule: a crate name may appear **only** in `src/physics/<backend>.rs` (CI check in §6).

> `#[derive(Component)] struct TrackCollider;`

## Tasks

| ID | Spec | Task | Route | Commit |
|---|---|---|---|---|
| T1 | S1, S6, S9 | Copy Godot assets into `assets/` (Godot layout); `src/scene_assets.rs` (`AssetHandles`, model table, atlas paths) + asset inventory/load smoke test (test-first) | inline | 0ab0077 (+ b3b243f fmt) |
| T2 | S2, S9 | `src/track/cells.rs`: `TrackCellKind`, `TrackOrient`, `TrackCell`, default `TRACK_CELLS` layout + world placement; tests (test-first) | inline | 40418ae |
| T3 | S3, S9 | Contract `set_body_rotation`; `src/track/colliders.rs`: cell-kind collider recipe (`StaticBoxSpec`) + `spawn_track_colliders`; recipe tests + headless spawn test (test-first) | inline | 40418ae |
| T4 | S2, S4, S5, S6, S9 | `src/track/mod.rs` + `src/track/decor.rs`: GLB cell visuals, 3 static NPC trucks, track spawn driver; `src/main.rs` wiring (spawn at (3.5, 0, 5), ground stays 60×60); headless test (test-first) | inline | 40418ae |
| T5 | S7 | Measure chassis/wheel bounds from `vehicle-truck-yellow.glb` (× 0.5) into `Tuning` §4.2 fields with provenance; test pinning Tuning to the GLB bounds (test-first) | inline | 4dc657a |
| T6 | S8 | Headless acceptance: vehicle hits and cannot pass a track wall (no escape), 3 NPC trucks present, 16 cells / colliders spawned, atlas+models load; plus verification sweep (`cargo test`, feature guards, boundaries, clippy, fmt) | inline | 40418ae (acceptance test) |

## Log

L1 — (user request, verbatim) "follow @docs/bevy-port-plan.md do 'M1 — Track + assets' divide it in tasks
when finish each task report results, your findings and next step.
when finish all report results, your findings and next step."

L2 — (source evidence, explorer + local reads) Asset inventory and layout: `origin/kit-Racing-godot/`
holds `models/*.glb` (13), `models/Textures/colormap.png`, `sprites/smoke.png`, `audio/{engine,
engine-motorcycle,impact,skid}.ogg`, `models/collision-track-{corner,straight}.fbx`. Every GLB lists its
only image uri as `Textures/colormap.png` with material `colormap`; vehicle GLBs declare
`nodes/root_scale = 0.5` in `.import`, track/decor `1.0`. GLB structure: track/decor = 1 mesh, 1 node;
vehicles = 6 nodes (`body`, `underside`, `wheel-front-left/right`, `wheel-back-left/right`), motorcycle =
`motorcycle`, `wheel-back`, `wheel-front`, `body`, `fork`. Track cell meshes are ~10×10 units
(`track-straight` ±5 x/z), so `CELL_RAW` 9.99 × `GRID_SCALE` 0.75 places cells at
`((gx + 0.5) * 7.4925, 0.5 * 0.75 - 0.5 = -0.125, (gz + 0.5) * 7.4925)` with piece yaw `ORIENT_DEG`.

L3 — (Bevy 0.20.1 API findings, crate sources under `/opt/rs/cargo/registry/src`) GLB scene handles:
`AssetServer::load(GltfAssetLabel::Scene(0).from_asset(path)) -> Handle<WorldAsset>` (bevy_gltf 0.20.1
`label.rs`); `SceneRoot` was renamed to `WorldAssetRoot(pub Handle<WorldAsset>)` (bevy_world_serialization
`components.rs`, in `bevy::prelude`). Headless asset loading needs `GltfPlugin` + `WorldSerializationPlugin`
+ `ImagePlugin` alongside `AssetPlugin`. Avian 0.8 exposes `Rotation(pub Quat)` next to `Position` in
`avian3d::prelude`, so the contract gains `set_body_rotation` (sibling of M0's `set_body_position`) for
rotated static walls; the recipe stays plain data.

L4 — (measured truck bounds, M1 T5 input) `vehicle-truck-yellow.glb` raw (root scale 1.0) node bounds:
`body` min (-0.75, 0.40, -1.40) max (0.75, 1.55, 1.40); `wheel-front-left` min (0.40, 0.0, 0.557) max
(0.70, 0.60, 1.157); `wheel-back-left` min (0.40, 0.0, -0.957) max (0.70, 0.60, -0.357). × 0.5 root
scale: chassis centre y 0.4875, half extents (0.375, 0.2875, 0.70); wheel radius 0.15; front mount
(0.275, 0.15, 0.4285), back mount (0.275, 0.15, -0.3285). The §4.2 working value 0.35 m was a guess;
the measured value is 0.15 m.

L5 — (T1 evidence and findings) `assets/` now mirrors the Godot layout: `models/*.glb` (13) +
`models/Textures/colormap.png` + `models/collision-track-{straight,corner}.fbx`, `sprites/smoke.png`,
`audio/*.ogg` (4). `tests/assets.rs` RED first (`cannot find scene_assets`, `LoadState` has no
`PartialEq` → `matches!`), then GREEN after `src/scene_assets.rs`. Headless glTF loading findings: the
glTF loader allocates `Mesh` and `StandardMaterial` assets, so the headless asset app needs
`MeshPlugin` plus `app.init_asset::<StandardMaterial>()` on top of `AssetPlugin`, `ImagePlugin`,
`GltfPlugin` and `WorldSerializationPlugin`; without them the IO task pool panics with "Cannot
allocate an Asset Handle of type 'bevy_mesh::mesh::Mesh'". `AssetServer::load_state` returns
`LoadState` without `PartialEq`, so tests compare with `matches!`.

L6 — (T2/T3 evidence, M1) `tests/track.rs` RED first (`cannot find track in starter_kit_racing`), then
GREEN for 8 tests: `default_layout_matches_the_js_track_cells_table`,
`cell_kinds_and_orientations_keep_the_source_conventions` (9 straight / 6 corner / 0 bump / 1 finish),
`cell_world_placement_uses_gridmap_scale_and_offset`, `straight_and_finish_cells_emit_two_side_walls`,
`corner_cell_emits_eight_outer_and_three_inner_arc_segments` (golden numbers from python replay of
`buildWallColliders`), `bump_cell_emits_no_colliders`, `default_layout_emits_86_collider_specs`,
`spawn_track_colliders_places_every_wall_box_in_the_world` (86 `TrackCollider` entities; contract
ray probe hits the finish wall top at y = 2.125 = `wallY` 1.0 + half height 1.125). Contract gained
`set_body_rotation(world, body, Quat)` (Avian `Rotation`), sibling of M0's `set_body_position`;
static wall boxes now get position + yaw through it.

L7 — (scope decision, M1 T4) `track/decor.rs` places the 3 static NPC trucks now; the JS `DECO_CELLS`
instance grid (forest/tents/empty, ~180 cells) is deferred and recorded as a gap: the M1 acceptance
criterion needs the 3 trucks only, the `decoration-*`/`track-tents` GLBs are already copied and loaded
by `scene_assets`, and adding ~180 rows of decorative placement would inflate the review slice for a
criterion M1 does not state. Wiring it later is data plus one spawn function.

L8 — (T1 worker finding, durable) Headless image loading in Bevy 0.20.1: `bevy_image`'s
`ImagePlugin::build` only *preregisters* `ImageLoader` (`preregister_asset_loader`, reserving the
png/jpg/... extensions and leaving a pending loader entry that keeps matching loads in
`LoadState::Loading` forever); the real `ImageLoader::new(supported_compressed_formats)` is
registered in `TexturePlugin::finish` inside `RenderPlugin`, which a headless `MinimalPlugins` test
app never adds. `GltfPlugin::finish` registers `GltfLoader` itself, so GLB scene handles reached
`Loaded` while direct `Image` loads stalled. Fix (test-only, `tests/assets.rs`):
`register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE))` in the headless asset app,
mirroring Bevy's non-render fallback. Production code is unaffected (`src/main.rs` uses
`DefaultPlugins`, so `TexturePlugin::finish` registers the loader). Result: all 13 GLB scene handles,
the 512×512 colormap atlas and the 256×256 smoke sprite load and decode to non-empty images.
Residual gap: per-material texture presence inside the glTF materials is not asserted at the
`StandardMaterial` level (the atlas and sprite image pipeline are).

L9 — (T4/T5 evidence) `tests/track.rs` and `tests/bounds.rs` RED first (unresolved
`track::decor`/`TrackCellVisual`/`TrackSpawn`/`spawn_track*`, missing `Tuning` fields), then GREEN:
`tests/track.rs` 11 passed (`spawn_track_visuals_place_each_cell_with_gridmap_scale_and_yaw`,
`three_static_npc_trucks_are_placed_from_the_js_table`,
`spawn_track_builds_16_cell_visuals_86_colliders_and_3_npc_trucks`, plus the 8 T2/T3 tests) and
`tests/bounds.rs` 1 passed. `tests/bounds.rs` re-reads the shipped GLB (small JSON reader over the
glTF JSON chunk) and pins `Tuning` to the measured bounds × 0.5: chassis half extents
(0.375, 0.2875, 0.70), chassis centre y 0.4875, wheel radius 0.15, front mount (0.275, 0.15, 0.4285),
back mount (0.275, 0.15, -0.3285). `src/main.rs` now loads `AssetHandles` at startup, inserts them as
a resource, calls `track::spawn_track` and places the vehicle at `track::VEHICLE_SPAWN` (3.5, 0.5, 5).

L10 — (T6 acceptance evidence) `vehicle_hits_a_track_wall_and_does_not_escape` runs on the real Avian
backend: 60×60 ground + all 86 default-track wall boxes are spawned, the arcade sphere starts at the
centre of TRACK_CELLS[9] (Straight, grid (-2, 0), orientation 180°, walls centred x −7.67625 /
−14.80125, inner face x −7.86375) with heading π/2 (drive axis toward +X) and full throttle, and after
600 fixed frames it rests against the near wall (x within the radius-0.5 contact window, never past the
inner face, never past the far wall), stays on the ground plane and logs an `ImpactEvent` for the
vehicle at the wall. Track: 12 tests; `cargo test` totals 32 passed, 0 failed (assets 2, boundaries 1,
bounds 1, math 10, physics 6, track 12).

L11 — (slice boundary and remaining gap, M1 close) Work units on `feat/m1-track-assets`: `52eaa16`
docs (feature board), `0ab0077` T1 assets + `scene_assets.rs` + asset tests, `40418ae` T2–T4 + the
acceptance test (cells, colliders, `set_body_rotation`, decor, track spawn driver, `main.rs` wiring),
`4dc657a` T5 measured `Tuning` fields + GLB-pinned bounds test, `b3b243f` rustfmt on the asset test.
2093 authored changed lines across those 5 commits (14 files, of which `tests/track.rs` 690,
`tests/bounds.rs` 283, `tests/assets.rs` 177 are tests and ~635 lines are production code), plus the
1.5 MB binary asset set under `assets/` (17 copied files). That is past the ~400-line review slice:
slice boundary recorded here; publishing shape (one branch PR with per-milestone review slices) is the
human's decision. Verification sweep: `cargo fmt --check` clean, `cargo clippy --all-targets --
-D warnings` clean (after rounding golden floats and using `FRAC_1_SQRT_2`), `cargo test` 32 passed,
`scripts/feature_guard.sh` OK (zero backends / two backends both fail with the contract messages),
boundary grep clean, `xvfb-run timeout 20 cargo run` created the window on Vulkan llvmpipe, 20 s alive
with 0 panics. Residual gaps: (1) no machine-verified visual proof that the textured track renders
correctly (no screenshot capture wired; boot + asset decode + material presence in the glTF load are
asserted instead) — a manual play check is still pending; (2) per-material texture presence inside
glTF materials is not asserted at the `StandardMaterial` level; (3) `DECO_CELLS` decoration instances
are deferred (see L7).
