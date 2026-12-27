//! Pure input samplers: devices to `VehicleInput`; no vehicle or physics knowledge.
//!
//! Keyboard, gamepad and touch mappings with JS `Controls.js` parity. The pure functions hold the
//! mapping logic so every table is testable headlessly; the windowed loop uses thin macroquad
//! (`is_key_down`/`is_key_pressed`, `touches`) and `gilrs` adapters ([`sample_keyboard`],
//! [`sample_touches`], [`style_switch_pressed`] and [`GamepadInput`]) once per frame or fixed
//! tick.

use std::f32::consts::FRAC_1_SQRT_2;

use gilrs::{Axis, Button, Gilrs};
use macroquad::input::{KeyCode, is_key_down, is_key_pressed};

use crate::math::Vec2;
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

/// Engine-free keyboard key abstraction preserving the legacy mapping tables.
///
/// R8 maps the macroquad key codes onto these keys before calling [`keyboard_input`]; [`Key::Tab`]
/// drives the runtime controller-style toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    W,
    A,
    S,
    D,
    Tab,
}

/// Applies the radial deadzone: values below `deadzone` become zero, the rest pass through.
pub fn apply_deadzone(value: f32, deadzone: f32) -> f32 {
    if value.abs() < deadzone { 0.0 } else { value }
}

/// Samples the macroquad keyboard into a [`VehicleInput`] for the fixed tick (arrows or WASD).
pub fn sample_keyboard() -> VehicleInput {
    keyboard_input(|key| is_key_down(macroquad_key(key)))
}

/// Pure keyboard style-switch sampler: the runtime toggle is edge-triggered Tab.
pub fn keyboard_style_switch(pressed: impl Fn(Key) -> bool) -> bool {
    pressed(Key::Tab)
}

/// Samples the windowed runtime controller-style toggle (Tab) for the current frame.
pub fn style_switch_pressed() -> bool {
    is_key_pressed(macroquad_key(Key::Tab))
}

/// Maps the engine-free [`Key`] onto the macroquad key code the windowed loop polls.
fn macroquad_key(key: Key) -> KeyCode {
    match key {
        Key::ArrowUp => KeyCode::Up,
        Key::ArrowDown => KeyCode::Down,
        Key::ArrowLeft => KeyCode::Left,
        Key::ArrowRight => KeyCode::Right,
        Key::W => KeyCode::W,
        Key::A => KeyCode::A,
        Key::S => KeyCode::S,
        Key::D => KeyCode::D,
        Key::Tab => KeyCode::Tab,
    }
}

/// Pure keyboard sampler: arrows or WASD, ±1 axes reduced through the keyboard deadzone.
///
/// `pressed` reports whether a key is currently down; [`sample_keyboard`] supplies the
/// macroquad-backed predicate for the windowed loop.
pub fn keyboard_input(pressed: impl Fn(Key) -> bool) -> VehicleInput {
    let steer = axis(
        &pressed,
        &[Key::ArrowRight, Key::D],
        &[Key::ArrowLeft, Key::A],
    );
    let throttle = axis(&pressed, &[Key::ArrowUp, Key::W], &[Key::ArrowDown, Key::S]);
    VehicleInput {
        throttle: apply_deadzone(throttle, DEADZONE),
        steer: apply_deadzone(steer, DEADZONE),
    }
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

/// Control mapped from one `gilrs` axis or button (the JS `Controls.js` element table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadControl {
    /// Left stick X (`axes[0]`): steering.
    Steer,
    /// Right trigger (`buttons[7]`): forward throttle.
    RightTrigger,
    /// Left trigger (`buttons[6]`): brake/reverse.
    LeftTrigger,
    /// Start: toggles the runtime controller style without a restart.
    StyleSwitch,
}

/// Maps a `gilrs` axis to the control it drives; unmapped axes return `None`.
pub fn gilrs_axis_control(axis: Axis) -> Option<GamepadControl> {
    match axis {
        Axis::LeftStickX => Some(GamepadControl::Steer),
        _ => None,
    }
}

/// Maps a `gilrs` button to the control it drives; unmapped buttons return `None`.
pub fn gilrs_button_control(button: Button) -> Option<GamepadControl> {
    match button {
        Button::RightTrigger2 => Some(GamepadControl::RightTrigger),
        Button::LeftTrigger2 => Some(GamepadControl::LeftTrigger),
        Button::Start => Some(GamepadControl::StyleSwitch),
        _ => None,
    }
}

/// Device-free raw pad state before the JS `Controls.js` thresholds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GamepadPad {
    /// Left-stick X, range -1..=1.
    pub stick_x: f32,
    /// Right-trigger value, range 0..=1.
    pub right_trigger: f32,
    /// Left-trigger value, range 0..=1.
    pub left_trigger: f32,
    /// Start button held state (edge-detected separately).
    pub style_switch: bool,
}

impl GamepadPad {
    /// Folds a `gilrs` axis value into the raw pad; returns `false` for an unmapped axis.
    pub fn apply_gilrs_axis(&mut self, axis: Axis, value: f32) -> bool {
        match gilrs_axis_control(axis) {
            Some(GamepadControl::Steer) => {
                self.stick_x = value;
                true
            }
            _ => false,
        }
    }

    /// Folds a `gilrs` button value (pressed = 1.0, released = 0.0) into the raw pad; returns
    /// `false` for an unmapped button.
    pub fn apply_gilrs_button(&mut self, button: Button, value: f32) -> bool {
        match gilrs_button_control(button) {
            Some(GamepadControl::RightTrigger) => {
                self.right_trigger = value;
                true
            }
            Some(GamepadControl::LeftTrigger) => {
                self.left_trigger = value;
                true
            }
            Some(GamepadControl::StyleSwitch) => {
                self.style_switch = value > 0.5;
                true
            }
            _ => false,
        }
    }
}

/// Folds the lowest-index connected pad into `previous`, preserving keyboard values on axes the
/// pad does not drive (JS first non-null pad, overwrite active axes only). `pads` must be ordered
/// by ascending pad id; no pad leaves `previous` unchanged.
pub fn fold_gamepad(previous: VehicleInput, pads: &[GamepadPad]) -> VehicleInput {
    let Some(pad) = pads.first() else {
        return previous;
    };
    let mut input = previous;
    if pad.stick_x.abs() > GAMEPAD_STICK_THRESHOLD {
        input.steer = pad.stick_x;
    }
    if pad.right_trigger > GAMEPAD_TRIGGER_THRESHOLD || pad.left_trigger > GAMEPAD_TRIGGER_THRESHOLD
    {
        input.throttle = pad.right_trigger - pad.left_trigger;
    }
    input
}

/// Rising-edge detector for the style-switch button (pressed once, not every held frame).
pub fn style_switch_edge(previous: bool, current: bool) -> bool {
    current && !previous
}

/// Windowed `gilrs` gamepad adapter: drains events once per frame, rebuilds connected-pad raw
/// snapshots in ascending pad-id order and latches the one-frame style-switch edge. A missing or
/// failed `gilrs` init uses [`GamepadInput::disabled`] and yields no gamepad input.
pub struct GamepadInput {
    gilrs: Option<Gilrs>,
    pads: Vec<(usize, GamepadPad)>,
    style_switch_pending: bool,
}

impl GamepadInput {
    /// Opens `gilrs`; a missing/failed init is returned as a readable error so the caller can log
    /// it and keep running with [`GamepadInput::disabled`].
    pub fn open() -> Result<Self, String> {
        Gilrs::new()
            .map(|gilrs| Self {
                gilrs: Some(gilrs),
                pads: Vec::new(),
                style_switch_pending: false,
            })
            .map_err(|error| error.to_string())
    }

    /// Disabled adapter: no device polling, no pads, no style-switch requests.
    pub fn disabled() -> Self {
        Self {
            gilrs: None,
            pads: Vec::new(),
            style_switch_pending: false,
        }
    }

    /// Polls `gilrs` once per frame: drains its events and folds the connected gamepads' cached
    /// state through the `gilrs` mapping tables into raw pad snapshots.
    pub fn poll(&mut self) {
        let Some(gilrs) = self.gilrs.as_mut() else {
            return;
        };
        while gilrs.next_event().is_some() {}

        let mut next = Vec::new();
        for (id, gamepad) in gilrs.gamepads() {
            let id = usize::from(id);
            let mut pad = GamepadPad::default();
            pad.apply_gilrs_axis(Axis::LeftStickX, gamepad.value(Axis::LeftStickX));
            pad.apply_gilrs_button(
                Button::RightTrigger2,
                gamepad
                    .button_data(Button::RightTrigger2)
                    .map_or(0.0, |data| data.value()),
            );
            pad.apply_gilrs_button(
                Button::LeftTrigger2,
                gamepad
                    .button_data(Button::LeftTrigger2)
                    .map_or(0.0, |data| data.value()),
            );
            let held = gamepad.is_pressed(Button::Start);
            pad.apply_gilrs_button(Button::Start, if held { 1.0 } else { 0.0 });
            next.push((id, pad));
        }
        next.sort_by_key(|(id, _)| *id);

        for (id, pad) in &next {
            let was_held = self
                .pads
                .iter()
                .find(|(old_id, _)| old_id == id)
                .is_some_and(|(_, old)| old.style_switch);
            if style_switch_edge(was_held, pad.style_switch) {
                self.style_switch_pending = true;
            }
        }
        self.pads = next;
    }

    /// Connected pad snapshots ordered by ascending pad id.
    pub fn pads(&self) -> Vec<GamepadPad> {
        self.pads.iter().map(|(_, pad)| *pad).collect()
    }

    /// Consumes the one-frame style-switch request latched by a Start edge.
    pub fn take_style_switch(&mut self) -> bool {
        std::mem::take(&mut self.style_switch_pending)
    }
}

/// JS `Controls.js` touch joystick state: one captured pointer, range 40 px, clamped to unit.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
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

/// Engine-free touch phase mirroring macroquad's `TouchPhase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Stationary,
    Moved,
    Ended,
    Cancelled,
}

impl TouchPhase {
    /// Whether the pointer is still pressed (started, stationary or moved).
    pub fn is_active(self) -> bool {
        !matches!(self, Self::Ended | Self::Cancelled)
    }
}

/// Engine-free touch point sampled from macroquad `touches()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPoint {
    pub id: u64,
    pub phase: TouchPhase,
    pub position: Vec2,
}

/// Pure touch-stick update following the legacy pointerdown/pointermove/pointerup/cancel state
/// machine: a captured pointer drags while still pressed and ends when released; with no capture
/// the lowest-id pressed touch begins the stick.
pub fn update_touch_stick(stick: &mut TouchStick, touches: &[TouchPoint]) {
    if let Some(id) = stick.pointer_id {
        if let Some(touch) = touches
            .iter()
            .find(|touch| touch.id == id && touch.phase.is_active())
        {
            stick.drag(id, touch.position);
        } else {
            stick.end(id);
        }
        return;
    }

    let next = touches
        .iter()
        .filter(|touch| touch.phase.is_active())
        .min_by_key(|touch| touch.id);
    if let Some(touch) = next {
        stick.begin(touch.id, touch.position);
    }
}

/// Two-finger touch gesture for the runtime controller-style toggle: true on the frame a new
/// touch starts while another touch is active. The lowest-id pointer still drives the steering
/// stick, so the otherwise ignored second finger carries the style switch.
pub fn touch_style_switch(touches: &[TouchPoint]) -> bool {
    let active = touches
        .iter()
        .filter(|touch| touch.phase.is_active())
        .count();
    let started = touches
        .iter()
        .filter(|touch| touch.phase == TouchPhase::Started)
        .count();
    active >= 2 && started > 0
}

/// Windowed touch adapter: samples macroquad `touches()` once per frame into the pure
/// [`update_touch_stick`] state machine and returns the touch style-switch edge.
pub fn sample_touches(stick: &mut TouchStick) -> bool {
    let touches: Vec<TouchPoint> = macroquad::input::touches()
        .into_iter()
        .map(|touch| TouchPoint {
            id: touch.id,
            phase: match touch.phase {
                macroquad::input::TouchPhase::Started => TouchPhase::Started,
                macroquad::input::TouchPhase::Stationary => TouchPhase::Stationary,
                macroquad::input::TouchPhase::Moved => TouchPhase::Moved,
                macroquad::input::TouchPhase::Ended => TouchPhase::Ended,
                macroquad::input::TouchPhase::Cancelled => TouchPhase::Cancelled,
            },
            position: Vec2::new(touch.position.x, touch.position.y),
        })
        .collect();
    update_touch_stick(stick, &touches);
    touch_style_switch(&touches)
}

fn axis(pressed: &impl Fn(Key) -> bool, positive: &[Key], negative: &[Key]) -> f32 {
    let up = positive.iter().any(|key| pressed(*key));
    let down = negative.iter().any(|key| pressed(*key));
    f32::from(up) - f32::from(down)
}
