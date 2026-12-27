//! Real macroquad shell: loads the parsed model library and GPU assets, builds the track
//! (16 cell visuals, 86 colliders, 3 NPC trucks, 60×60 ground) and the game, then runs the fixed
//! 60 Hz tick (R4) with interpolation for the follow camera and `draw_mesh` rendering.

use macroquad::prelude::*;
use starter_kit_racing::audio::output::AudioOutput;
use starter_kit_racing::camera;
use starter_kit_racing::config::Tuning;
use starter_kit_racing::effects::{self, smoke};
use starter_kit_racing::game::{self, Game};
use starter_kit_racing::gfx::assets::{ModelLibrary, assets_dir};
use starter_kit_racing::gfx::gpu::{self, Assets};
use starter_kit_racing::gfx::mesh::{
    DRAW_CALL_INDEX_CAPACITY, DRAW_CALL_VERTEX_CAPACITY, ground_plane_mesh,
};
use starter_kit_racing::gfx::shader;
use starter_kit_racing::input;
use starter_kit_racing::math::Transform;
use starter_kit_racing::track;
use starter_kit_racing::vehicle::ControllerStyle;
use starter_kit_racing::vehicle::controller;
use starter_kit_racing::vehicle::touch;
use starter_kit_racing::vehicle::visuals;

fn window_conf() -> Conf {
    Conf {
        window_title: "Starter Kit Racing".to_owned(),
        window_width: 1280,
        window_height: 720,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    // Pin macroquad's per-draw-call geometry capacity to the same constants the mesh chunker
    // targets, so no `draw_mesh` call ever reaches the clamp threshold and drops triangles.
    macroquad::window::gl_set_drawcall_buffer_capacity(
        DRAW_CALL_VERTEX_CAPACITY,
        DRAW_CALL_INDEX_CAPACITY,
    );
    let assets_root = assets_dir();
    let library = match ModelLibrary::load(&assets_root) {
        Ok(library) => library,
        Err(error) => {
            eprintln!("model parse failed: {error}");
            return;
        }
    };

    let mut game = Game::new(Tuning::default());
    track::spawn_ground_plane(&mut game);
    track::setup_track(&mut game, &library);
    let variant = game.visual.variant;
    if let Some(model) = library.model(variant.model_name()) {
        let tuning = game.tuning;
        visuals::attach_model_nodes(&mut game.visual, model, &tuning);
    }

    let assets = match Assets::load(&assets_root, &library) {
        Ok(assets) => assets,
        Err(error) => {
            eprintln!("GPU asset upload failed: {error}");
            return;
        }
    };
    let ground_data = ground_plane_mesh(track::GROUND_HALF_EXTENTS, [0.5, 0.5, 0.5, 1.0]);
    let ground_chunks = match gpu::upload_mesh_chunks(&ground_data, None) {
        Ok(chunks) => chunks,
        Err(error) => {
            eprintln!("ground mesh upload failed: {error}");
            return;
        }
    };
    let ground_transform = Transform::from_xyz(
        0.0,
        track::GROUND_SURFACE_Y - track::GROUND_HALF_EXTENTS.y,
        0.0,
    );

    if let Err(error) = game.audio.load_samples(&assets_root) {
        eprintln!("audio sample load failed: {error}");
    }
    let _audio_output = match AudioOutput::open(game.audio.clone()) {
        Ok(output) => Some(output),
        Err(error) => {
            eprintln!("audio output unavailable: {error}");
            None
        }
    };

    let mut gamepad = match input::GamepadInput::open() {
        Ok(gamepad) => gamepad,
        Err(error) => {
            eprintln!("gamepad unavailable: {error}");
            input::GamepadInput::disabled()
        }
    };

    let fixed_dt = game.fixed_dt();
    let mut accumulator = 0.0_f32;
    let mut ribbon_chunks: Vec<macroquad::models::Mesh> = Vec::new();
    loop {
        // Once-per-frame devices: gilrs events/state, macroquad touches and edge style switch.
        gamepad.poll();
        let gamepad_style_switch = gamepad.take_style_switch();
        let touch_style_switch = input::sample_touches(&mut game.touch_stick);
        // Runtime controller-style switch: Tab, gamepad Start or a two-finger touch.
        if input::style_switch_pressed() || gamepad_style_switch || touch_style_switch {
            let next = match game.controller_style {
                ControllerStyle::Arcade => ControllerStyle::Suspension,
                ControllerStyle::Suspension => ControllerStyle::Arcade,
            };
            controller::switch_controller_style(&mut game, next);
        }
        let frame_dt = get_frame_time().min(0.1);
        accumulator += frame_dt;
        while accumulator >= fixed_dt {
            // Per-tick input sample (L1 rule): keyboard, then active gamepad axes overwrite only
            // the axes they drive; touch auto-gas overwrites when the stick has a direction.
            let keyboard = input::sample_keyboard();
            let pads = gamepad.pads();
            game.input = input::fold_gamepad(keyboard, &pads);
            touch::apply_touch_auto_gas(&mut game);
            // Controller drive → physics step → impacts → respawn → lap timer inside
            // `game::fixed_tick`.
            let impacts = game::fixed_tick(&mut game);
            game.audio.on_impacts(&impacts, game.body);
            accumulator -= fixed_dt;
        }
        let alpha = accumulator / fixed_dt;
        let render_tf = game.render_transform(alpha);
        visuals::update(&mut game, frame_dt);
        effects::update(&mut game, &render_tf, frame_dt);
        let vehicle_root = game.visual.root_transform(render_tf);
        camera::follow(
            &mut game.camera,
            render_tf.translation,
            game.vehicle_state.speed,
            frame_dt,
            &game.tuning,
        );
        let camera_transform = camera::rig_transform(&game.camera, &game.tuning);
        let lean = game.visual.body_lean();
        game.audio.mix_update(
            &camera_transform,
            &render_tf,
            &game.vehicle_state,
            &game.input,
            lean,
            frame_dt,
        );

        if game.effects.drift_marks.take_dirty() {
            let ribbon_mesh = game.effects.drift_marks.mesh_data();
            ribbon_chunks = if ribbon_mesh.positions.is_empty() {
                Vec::new()
            } else {
                match gpu::upload_mesh_chunks(&ribbon_mesh, None) {
                    Ok(chunks) => chunks,
                    Err(error) => {
                        eprintln!("drift ribbon upload failed: {error}");
                        Vec::new()
                    }
                }
            };
        }
        let smoke_chunks = smoke::smoke_quad_mesh(&game.effects.smoke, camera_transform.rotation)
            .map(
                |mesh| match gpu::upload_mesh_chunks(&mesh, Some(assets.smoke.clone())) {
                    Ok(chunks) => chunks,
                    Err(error) => {
                        eprintln!("smoke mesh upload failed: {error}");
                        Vec::new()
                    }
                },
            );

        clear_background(shader::background_color());
        set_camera(&camera::camera_3d(&game.camera, &game.tuning));
        gl_use_material(&assets.materials.lit);
        assets.materials.apply_lighting();
        gpu::draw_mesh_chunks(&ground_chunks, &ground_transform);
        for visual in &game.track.visuals {
            assets.draw_model(visual.model, &visual.transform);
        }
        for truck in &game.npc_trucks {
            assets.draw_model(truck.model, &truck.transform);
        }
        assets.draw_model_with_overrides(
            game.visual.variant.model_name(),
            &vehicle_root,
            &game.visual.node_overrides(),
        );
        gl_use_material(&assets.materials.unlit);
        if !ribbon_chunks.is_empty() {
            gpu::draw_mesh_chunks(&ribbon_chunks, &Transform::IDENTITY);
        }
        if let Some(chunks) = &smoke_chunks {
            gpu::draw_mesh_chunks(chunks, &Transform::IDENTITY);
        }
        gl_use_default_material();
        set_default_camera();

        next_frame().await
    }
}
