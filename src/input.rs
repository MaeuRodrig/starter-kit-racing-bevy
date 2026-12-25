//! Devices to `VehicleInput`: no vehicle or physics knowledge.
//!
//! Keyboard, gamepad and touch mappings with JS `Controls.js` parity (plan milestone M8).

use std::f32::consts::FRAC_1_SQRT_2;

use bevy::prelude::*;

use crate::vehicle::VehicleInput;

/// Analog stick deadzone for the keyboard (plan §3.1).
pub const DEADZONE: f32 = 0.5;
/// JS `Controls.js` gamepad left-stick threshold: `Math.abs(stickX) > 0.15`.
pub const GAMEPAD_STICK_THRESHOLD: f32 = 0.15;
/// JS `Controls.js` gamepad trigger threshold: `rt > 0.1 || lt > 0.1`.
pub const GAMEPAD_TRIGGER_THRESHOLD: f32 = 0.1;
/// JS `Controls.js` touch joystick range in pixels: `steerRange = 40`.
pub const TOUCH_STEER_RANGE: f32 = 40.0;
/// JS `Controls.js` touch joystick deadzone: `mag > 0.15`.
pub const TOUCH_DEADZONE: f32 = 0.15;

/// Applies the radial deadzone: values below `deadzone` become zero, the rest pass through.
pub fn apply_deadzone(value: f32, deadzone: f32) -> f32 {
    if value.abs() < deadzone { 0.0 } else { value }
}

/// Pure keyboard sampler: arrows or WASD, ±1 axes reduced through the keyboard deadzone.
pub fn keyboard_input(keys: &ButtonInput<KeyCode>) -> VehicleInput {
    let steer = axis(
        keys,
        &[KeyCode::ArrowRight, KeyCode::KeyD],
        &[KeyCode::ArrowLeft, KeyCode::KeyA],
    );
    let throttle = axis(
        keys,
        &[KeyCode::ArrowUp, KeyCode::KeyW],
        &[KeyCode::ArrowDown, KeyCode::KeyS],
    );
    VehicleInput {
        throttle: apply_deadzone(throttle, DEADZONE),
        steer: apply_deadzone(steer, DEADZONE),
    }
}

/// Samples the keyboard into `VehicleInput`: arrows or WASD.
pub fn sample_keyboard(keys: Res<ButtonInput<KeyCode>>, mut input: ResMut<VehicleInput>) {
    *input = keyboard_input(&keys);
}

/// Pure gamepad sampler mirroring JS `Controls.js`: stick `axes[0]`, triggers `buttons[7]`
/// (right) and `buttons[6]` (left). Inactive axes yield zero.
pub fn gamepad_input(stick_x: f32, right_trigger: f32, left_trigger: f32) -> VehicleInput {
    let steer = if stick_x.abs() > GAMEPAD_STICK_THRESHOLD {
        stick_x
    } else {
        0.0
    };
    let throttle =
        if right_trigger > GAMEPAD_TRIGGER_THRESHOLD || left_trigger > GAMEPAD_TRIGGER_THRESHOLD {
            right_trigger - left_trigger
        } else {
            0.0
        };
    VehicleInput { throttle, steer }
}

/// Samples the first gamepad (lowest `Entity`, JS first non-null pad) into `VehicleInput`.
///
/// JS overwrite semantics: only axes that pass their threshold overwrite the current input, so
/// keyboard values remain on axes the pad does not drive. No gamepad leaves the input unchanged.
pub fn sample_gamepad(gamepads: Query<(Entity, &Gamepad)>, mut input: ResMut<VehicleInput>) {
    let Some((_, pad)) = gamepads.iter().min_by_key(|(entity, _)| entity.index_u32()) else {
        return;
    };

    let stick_x = pad.get(GamepadAxis::LeftStickX).unwrap_or(0.0);
    if stick_x.abs() > GAMEPAD_STICK_THRESHOLD {
        input.steer = stick_x;
    }

    let right_trigger = pad.get(GamepadButton::RightTrigger2).unwrap_or(0.0);
    let left_trigger = pad.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
    if right_trigger > GAMEPAD_TRIGGER_THRESHOLD || left_trigger > GAMEPAD_TRIGGER_THRESHOLD {
        input.throttle = right_trigger - left_trigger;
    }
}

/// JS `Controls.js` touch joystick state: one captured pointer, range 40 px, clamped to unit.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct TouchStick {
    /// Captured pointer id (`None` when not active).
    pub pointer_id: Option<u64>,
    /// Pointer position where the drag started.
    pub origin: Vec2,
    /// Normalised drag direction in screen space, clamped to unit length.
    pub dir: Vec2,
}

impl TouchStick {
    /// Captures `pointer_id` at `position`, ignoring the press while another pointer is captured
    /// (JS `if (steerPointerId !== null) return`).
    pub fn begin(&mut self, pointer_id: u64, position: Vec2) {
        if self.pointer_id.is_some() {
            return;
        }
        self.pointer_id = Some(pointer_id);
        self.origin = position;
        self.dir = Vec2::ZERO;
    }

    /// Updates the captured pointer's direction; returns `false` for a non-captured pointer.
    pub fn drag(&mut self, pointer_id: u64, position: Vec2) -> bool {
        if self.pointer_id != Some(pointer_id) {
            return false;
        }
        let mut dx = (position.x - self.origin.x) / TOUCH_STEER_RANGE;
        let mut dy = (position.y - self.origin.y) / TOUCH_STEER_RANGE;
        let magnitude = (dx * dx + dy * dy).sqrt();
        if magnitude > 1.0 {
            dx /= magnitude;
            dy /= magnitude;
        }
        self.dir = Vec2::new(dx, dy);
        true
    }

    /// Releases the captured pointer and zeroes the direction; returns `false` for other ids.
    pub fn end(&mut self, pointer_id: u64) -> bool {
        if self.pointer_id != Some(pointer_id) {
            return false;
        }
        self.pointer_id = None;
        self.dir = Vec2::ZERO;
        true
    }

    /// Whether a touch pointer is currently captured.
    pub fn active(&self) -> bool {
        self.pointer_id.is_some()
    }

    /// Maps the screen drag to a world direction (camera is a 45-degree azimuth), or `None`
    /// while inactive or inside the 0.15 deadzone (JS `Controls.js` touch branch).
    pub fn world_direction(&self) -> Option<Vec2> {
        if !self.active() {
            return None;
        }
        let jx = self.dir.x;
        let jy = self.dir.y;
        let magnitude = (jx * jx + jy * jy).sqrt();
        if magnitude > TOUCH_DEADZONE {
            Some(Vec2::new(
                (jx + jy) * FRAC_1_SQRT_2 / magnitude,
                (-jx + jy) * FRAC_1_SQRT_2 / magnitude,
            ))
        } else {
            None
        }
    }
}

/// Bevy system: updates the captured touch joystick from `Touches`, following the JS
/// pointerdown/pointermove/pointerup/cancel state machine.
///
/// If a pointer is captured, drag it from its current pressed position or end it when it is no
/// longer pressed; otherwise capture the lowest-id pressed touch.
pub fn update_touch_stick(touches: Res<Touches>, mut stick: ResMut<TouchStick>) {
    if let Some(id) = stick.pointer_id {
        if let Some(touch) = touches.get_pressed(id) {
            let position = touch.position();
            stick.drag(id, position);
        } else {
            stick.end(id);
        }
        return;
    }

    let next = touches
        .iter()
        .min_by_key(|touch| touch.id())
        .map(|touch| (touch.id(), touch.position()));
    if let Some((id, position)) = next {
        stick.begin(id, position);
    }
}

fn axis(keys: &ButtonInput<KeyCode>, positive: &[KeyCode], negative: &[KeyCode]) -> f32 {
    let up = positive.iter().any(|key| keys.pressed(*key));
    let down = negative.iter().any(|key| keys.pressed(*key));
    f32::from(up) - f32::from(down)
}
