//! Starter Kit Racing — macroquad port of the Godot racing starter kit.
//!
//! Module layout and contracts follow `docs/macroquad-port-plan.md`. R1 ported the shared math
//! types and the engine-facing physics contract, R2 the core game model (tuning, track data/codec,
//! vehicle state/controllers, respawn, touch control, lap timer and pure input samplers), R3 the
//! renderer assets (`gfx`: pure glTF/mesh stage, GPU upload and custom lit/unlit shaders), track
//! visuals/colliders/ground and the follow camera, R4 the fixed 60 Hz tick with the arcade
//! controller on rapier and render interpolation, and R5 the realistic suspension controller and
//! runtime controller-style switch on rapier, R6 the vehicle visual feedback (body tilt,
//! wheel spin/yaw, motorcycle variant), pooled smoke quads, drift-marks ribbon and camera
//! polish, and R7 the audio mixer (`cpal` output stream, OGG sample voices, spatial attenuation
//! from the camera/listener transform, and the ported engine/impact synth voices), and R8 the
//! input/extras slice (macroquad keyboard/touch, `gilrs` gamepad, style switch, map codec and lap
//! timer persistence). Every module of the port is in place; the Bevy-era parked sources were
//! removed in R9.

pub mod audio;
pub mod camera;
pub mod config;
pub mod effects;
pub mod game;
pub mod gfx;
pub mod input;
pub mod math;
pub mod physics;
pub mod track;
pub mod vehicle;
