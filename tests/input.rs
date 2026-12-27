//! Input mapping tests for plan milestone M8 (S1, S3, S7), ported to the R2 pure samplers.
//!
//! Covers the action-reachability table (throttle, brake/reverse, both steering directions and
//! the style switch from keyboard, gamepad and touch, plus touch auto-gas and automatic respawn),
//! the JS `Controls.js` thresholds, the `gilrs` gamepad mapping table and fold, the touch pointer
//! state machine and 45-degree world-space rotation, `Vehicle.js` touch auto-gas and the lap
//! timer's touch-as-input rule.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2};
use std::fs;
use std::path::{Path, PathBuf};

use gilrs::{Axis, Button};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::Game;
use starter_kit_racing::game::lap_timer::{LapTimer, update_lap_timer};
use starter_kit_racing::input::{
    DEADZONE, GAMEPAD_STICK_THRESHOLD, GAMEPAD_TRIGGER_THRESHOLD, GamepadControl, GamepadInput,
    GamepadPad, Key, TOUCH_DEADZONE, TOUCH_STEER_RANGE, TouchPhase, TouchPoint, TouchStick,
    fold_gamepad, gamepad_input, gilrs_axis_control, gilrs_button_control, keyboard_input,
    keyboard_style_switch, style_switch_edge, touch_style_switch, update_touch_stick,
};
use starter_kit_racing::math::{Vec2, Vec3};
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::touch::{apply_touch_auto_gas, touch_auto_gas, touch_control};
use starter_kit_racing::vehicle::{VehicleInput, VehicleState};

const TOLERANCE: f32 = 1e-4;

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_input_{}_{label}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the unique temp directory is created");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= TOLERANCE,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_vec2_close(actual: Vec2, expected: Vec2, what: &str) {
    assert_close(actual.x, expected.x, &format!("{what}.x"));
    assert_close(actual.y, expected.y, &format!("{what}.y"));
}

fn assert_input_close(actual: VehicleInput, expected: VehicleInput, what: &str) {
    assert_close(
        actual.throttle,
        expected.throttle,
        &format!("{what}.throttle"),
    );
    assert_close(actual.steer, expected.steer, &format!("{what}.steer"));
}

fn keyboard(keys: &[Key]) -> VehicleInput {
    keyboard_input(|key| keys.contains(&key))
}

fn stick_with_drag(drag: Vec2) -> TouchStick {
    let mut stick = TouchStick::default();
    stick.begin(1, Vec2::new(100.0, 100.0));
    assert!(stick.drag(1, Vec2::new(100.0, 100.0) + drag));
    stick
}

fn touch_world_dir(drag: Vec2) -> Vec2 {
    stick_with_drag(drag)
        .world_direction()
        .expect("drag is outside the touch deadzone")
}

fn touch_with_drag(drag: Vec2) -> VehicleInput {
    touch_control(Vec3::new(0.0, 0.0, 1.0), touch_world_dir(drag))
}

fn run_touch_auto_gas(
    initial: VehicleInput,
    stick: TouchStick,
    heading: Option<f32>,
) -> VehicleInput {
    let mut input = initial;
    let state = heading.map(|heading| VehicleState {
        heading,
        ..VehicleState::default()
    });
    touch_auto_gas(&mut input, &stick, state.as_ref());
    input
}

#[test]
fn every_action_is_reachable_from_keyboard_gamepad_and_touch() {
    // Keyboard: WASD and arrow equivalents reach all four actions.
    for key in [Key::W, Key::ArrowUp] {
        let input = keyboard(&[key]);
        assert_eq!(
            input,
            VehicleInput {
                throttle: 1.0,
                steer: 0.0
            },
            "{key:?} reaches throttle forward"
        );
    }
    for key in [Key::S, Key::ArrowDown] {
        let input = keyboard(&[key]);
        assert_eq!(
            input,
            VehicleInput {
                throttle: -1.0,
                steer: 0.0
            },
            "{key:?} reaches brake/reverse"
        );
    }
    for key in [Key::A, Key::ArrowLeft] {
        let input = keyboard(&[key]);
        assert_eq!(
            input,
            VehicleInput {
                throttle: 0.0,
                steer: -1.0
            },
            "{key:?} reaches steer left"
        );
    }
    for key in [Key::D, Key::ArrowRight] {
        let input = keyboard(&[key]);
        assert_eq!(
            input,
            VehicleInput {
                throttle: 0.0,
                steer: 1.0
            },
            "{key:?} reaches steer right"
        );
    }

    // Gamepad: JS axes[0] stick and buttons[7]/[6].
    assert_eq!(
        gamepad_input(0.0, 1.0, 0.0),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        },
        "right trigger reaches throttle forward"
    );
    assert_eq!(
        gamepad_input(0.0, 0.0, 1.0),
        VehicleInput {
            throttle: -1.0,
            steer: 0.0
        },
        "left trigger reaches brake/reverse"
    );
    assert_eq!(
        gamepad_input(-1.0, 0.0, 0.0),
        VehicleInput {
            throttle: 0.0,
            steer: -1.0
        },
        "left stick reaches steer left"
    );
    assert_eq!(
        gamepad_input(1.0, 0.0, 0.0),
        VehicleInput {
            throttle: 0.0,
            steer: 1.0
        },
        "right stick reaches steer right"
    );

    // Touch: drag -> 45-degree rotated world direction -> relative control (heading 0, forward +Z).
    let forward = touch_world_dir(Vec2::new(-20.0, 20.0));
    assert_vec2_close(forward, Vec2::new(0.0, 1.0), "touch forward world dir");
    assert_input_close(
        touch_control(Vec3::new(0.0, 0.0, 1.0), forward),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0,
        },
        "touch forward reaches throttle",
    );

    let behind = touch_world_dir(Vec2::new(20.0, -20.0));
    assert_vec2_close(behind, Vec2::new(0.0, -1.0), "touch behind world dir");
    assert_input_close(
        touch_with_drag(Vec2::new(20.0, -20.0)),
        VehicleInput {
            throttle: -1.0,
            steer: 0.0,
        },
        "touch behind reaches brake/reverse",
    );

    let left = touch_world_dir(Vec2::new(-20.0, -20.0));
    assert_vec2_close(left, Vec2::new(-1.0, 0.0), "touch left world dir");
    assert_input_close(
        touch_with_drag(Vec2::new(-20.0, -20.0)),
        VehicleInput {
            throttle: 1.0,
            steer: -1.0,
        },
        "touch left reaches steer left with auto-gas",
    );

    let right = touch_world_dir(Vec2::new(20.0, 20.0));
    assert_vec2_close(right, Vec2::new(1.0, 0.0), "touch right world dir");
    assert_input_close(
        touch_with_drag(Vec2::new(20.0, 20.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0,
        },
        "touch right reaches steer right with auto-gas",
    );

    // Style switch: keyboard Tab, gamepad Start and a second touch finger.
    assert!(
        keyboard_style_switch(|key| key == Key::Tab),
        "keyboard Tab reaches the style switch"
    );
    let mut pad = GamepadPad::default();
    assert!(
        pad.apply_gilrs_button(Button::Start, 1.0),
        "gamepad Start maps to the style switch"
    );
    assert!(pad.style_switch, "gamepad Start sets the pad style flag");
    assert_eq!(
        gilrs_button_control(Button::Start),
        Some(GamepadControl::StyleSwitch)
    );
    assert!(
        style_switch_edge(false, pad.style_switch),
        "gamepad Start is a one-frame rising edge"
    );
    assert!(
        touch_style_switch(&[
            TouchPoint {
                id: 1,
                phase: TouchPhase::Stationary,
                position: Vec2::new(10.0, 10.0),
            },
            TouchPoint {
                id: 2,
                phase: TouchPhase::Started,
                position: Vec2::new(20.0, 20.0),
            },
        ]),
        "a second touch finger reaches the style switch"
    );

    // Touch auto-gas: the touch stick alone reaches full throttle without keyboard/gamepad.
    let mut auto_gas = VehicleInput {
        throttle: -0.5,
        steer: -0.5,
    };
    touch_auto_gas(
        &mut auto_gas,
        &stick_with_drag(Vec2::new(-20.0, 20.0)),
        Some(&VehicleState::default()),
    );
    assert_input_close(
        auto_gas,
        VehicleInput {
            throttle: 1.0,
            steer: 0.0,
        },
        "touch auto-gas reaches throttle from touch",
    );

    // Exhaustive action table for this crate's `VehicleInput`: throttle forward, brake/reverse,
    // steer left, steer right, style switch and touch auto-gas are all mapped above. `VehicleInput`
    // has no handbrake field, and respawn is not an input action: `vehicle::respawn` triggers
    // automatically when the body falls below `tuning.respawn_below_y`.
}

#[test]
fn keyboard_input_preserves_axis_combination_and_deadzone() {
    assert_eq!(DEADZONE, 0.5);
    assert_eq!(keyboard(&[]), VehicleInput::default());
    assert_eq!(
        keyboard(&[Key::W, Key::D]),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        }
    );
    assert_eq!(
        keyboard(&[Key::S, Key::A]),
        VehicleInput {
            throttle: -1.0,
            steer: -1.0
        }
    );
    assert_eq!(
        keyboard(&[Key::W, Key::ArrowUp]),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        },
        "WASD and arrows in the same direction do not double"
    );
    assert_eq!(
        keyboard(&[Key::W, Key::S]),
        VehicleInput::default(),
        "opposing keys cancel to zero"
    );

    // Direct equivalent of the former keyboard-system test: no keys clears the previous input,
    // and mixed sets map both axes through the same table.
    assert_eq!(
        keyboard(&[]),
        VehicleInput::default(),
        "no keys clears the previous input"
    );
    assert_eq!(
        keyboard(&[Key::D, Key::ArrowDown]),
        VehicleInput {
            throttle: -1.0,
            steer: 1.0
        }
    );
    assert_eq!(
        keyboard(&[Key::ArrowLeft, Key::W]),
        VehicleInput {
            throttle: 1.0,
            steer: -1.0
        }
    );
    assert_eq!(
        keyboard(&[Key::Tab]),
        VehicleInput::default(),
        "Tab toggles the style only and never drives the vehicle"
    );
    assert!(
        keyboard_style_switch(|key| key == Key::Tab),
        "Tab reaches the style switch"
    );
    assert!(
        !keyboard_style_switch(|key| key == Key::W),
        "W does not trigger the style switch"
    );
}

#[test]
fn gamepad_input_uses_the_controls_js_thresholds_and_raw_values() {
    assert_eq!(GAMEPAD_STICK_THRESHOLD, 0.15);
    assert_eq!(GAMEPAD_TRIGGER_THRESHOLD, 0.1);

    // Stick: |x| <= 0.15 is ignored, > 0.15 passes the raw value (no rescale).
    assert_eq!(gamepad_input(0.15, 0.0, 0.0).steer, 0.0);
    assert_eq!(gamepad_input(-0.15, 0.0, 0.0).steer, 0.0);
    assert_eq!(gamepad_input(0.0, 0.0, 0.0), VehicleInput::default());
    assert_eq!(gamepad_input(0.1501, 0.0, 0.0).steer, 0.1501);
    assert_eq!(gamepad_input(-0.1501, 0.0, 0.0).steer, -0.1501);
    assert_eq!(gamepad_input(0.75, 0.0, 0.0).steer, 0.75);

    // Triggers: gate is rt > 0.1 || lt > 0.1 (exactly 0.1 is ignored); throttle = rt - lt.
    assert_eq!(gamepad_input(0.0, 0.1, 0.0).throttle, 0.0);
    assert_eq!(gamepad_input(0.0, 0.0, 0.1).throttle, 0.0);
    assert_eq!(gamepad_input(0.0, 0.1, 0.1).throttle, 0.0);
    assert_eq!(
        gamepad_input(0.0, 0.09, 0.05).throttle,
        0.0,
        "nonzero rt - lt is still gated off below both thresholds"
    );
    assert_eq!(gamepad_input(0.0, 0.05, 0.09).throttle, 0.0);
    assert_eq!(gamepad_input(0.0, 0.1001, 0.0).throttle, 0.1001);
    assert_eq!(gamepad_input(0.0, 0.0, 0.1001).throttle, -0.1001);
    assert_eq!(gamepad_input(0.0, 0.75, 0.25).throttle, 0.5);
    assert_eq!(gamepad_input(0.0, 1.0, 0.0).throttle, 1.0);
    assert_eq!(gamepad_input(0.0, 0.0, 1.0).throttle, -1.0);
    assert_eq!(
        gamepad_input(0.5, 1.0, 0.25),
        VehicleInput {
            throttle: 0.75,
            steer: 0.5
        }
    );
}

#[test]
fn gilrs_gamepad_mapping_table_feeds_the_pure_fold() {
    // Axis table: only the left-stick X drives steering (`axes[0]`).
    assert_eq!(
        gilrs_axis_control(Axis::LeftStickX),
        Some(GamepadControl::Steer)
    );
    for axis in [
        Axis::LeftStickY,
        Axis::LeftZ,
        Axis::RightStickX,
        Axis::RightStickY,
        Axis::RightZ,
        Axis::DPadX,
        Axis::DPadY,
        Axis::Unknown,
    ] {
        assert_eq!(gilrs_axis_control(axis), None, "{axis:?} is unmapped");
    }

    // Button table: `buttons[7]` right trigger, `buttons[6]` left trigger, Start style switch.
    assert_eq!(
        gilrs_button_control(Button::RightTrigger2),
        Some(GamepadControl::RightTrigger)
    );
    assert_eq!(
        gilrs_button_control(Button::LeftTrigger2),
        Some(GamepadControl::LeftTrigger)
    );
    assert_eq!(
        gilrs_button_control(Button::Start),
        Some(GamepadControl::StyleSwitch)
    );
    for button in [
        Button::South,
        Button::East,
        Button::North,
        Button::West,
        Button::C,
        Button::Z,
        Button::LeftTrigger,
        Button::RightTrigger,
        Button::Select,
        Button::Mode,
        Button::LeftThumb,
        Button::RightThumb,
        Button::DPadUp,
        Button::DPadDown,
        Button::DPadLeft,
        Button::DPadRight,
        Button::Unknown,
    ] {
        assert_eq!(gilrs_button_control(button), None, "{button:?} is unmapped");
    }

    // gilrs values -> raw pad -> fold -> VehicleInput.
    let mut pad = GamepadPad::default();
    assert!(pad.apply_gilrs_axis(Axis::LeftStickX, 0.75));
    assert!(!pad.apply_gilrs_axis(Axis::LeftStickY, 0.9));
    assert!(pad.apply_gilrs_button(Button::RightTrigger2, 1.0));
    assert!(pad.apply_gilrs_button(Button::LeftTrigger2, 0.25));
    assert!(pad.apply_gilrs_button(Button::Start, 1.0));
    assert!(!pad.apply_gilrs_button(Button::South, 1.0));
    assert_eq!(
        pad,
        GamepadPad {
            stick_x: 0.75,
            right_trigger: 1.0,
            left_trigger: 0.25,
            style_switch: true,
        }
    );
    assert_eq!(
        fold_gamepad(VehicleInput::default(), &[pad]),
        VehicleInput {
            throttle: 0.75,
            steer: 0.75
        }
    );

    // Full reverse left stick + left trigger mapping.
    let mut pad = GamepadPad::default();
    assert!(pad.apply_gilrs_axis(Axis::LeftStickX, -1.0));
    assert!(pad.apply_gilrs_button(Button::LeftTrigger2, 1.0));
    assert!(pad.apply_gilrs_button(Button::Start, 0.0));
    assert_eq!(
        fold_gamepad(VehicleInput::default(), &[pad]),
        VehicleInput {
            throttle: -1.0,
            steer: -1.0
        }
    );

    // Start is an edge, not a held repeat.
    assert!(style_switch_edge(false, true));
    assert!(!style_switch_edge(true, true));
    assert!(!style_switch_edge(true, false));
    assert!(!style_switch_edge(false, false));
}

#[test]
fn fold_gamepad_samples_the_lowest_pad_and_overwrites_active_axes_only() {
    // No gamepad leaves the previous input untouched.
    let unchanged = VehicleInput {
        throttle: 0.3,
        steer: -0.4,
    };
    assert_eq!(
        fold_gamepad(unchanged, &[]),
        unchanged,
        "no gamepad leaves the input unchanged"
    );

    // Two pads: the first (lowest id) is sampled; its active stick overwrites steer while its
    // inactive triggers keep throttle.
    let first = GamepadPad {
        stick_x: 0.25,
        ..GamepadPad::default()
    };
    let second = GamepadPad {
        stick_x: -0.75,
        right_trigger: 1.0,
        ..GamepadPad::default()
    };
    assert_eq!(
        fold_gamepad(
            VehicleInput {
                throttle: 0.5,
                steer: 0.1,
            },
            &[first, second],
        ),
        VehicleInput {
            throttle: 0.5,
            steer: 0.25,
        },
        "only the lowest pad's active stick overwrites steer; its inactive triggers keep throttle"
    );

    // One pad: only axes that pass their threshold overwrite previous input.
    let pad = GamepadPad {
        right_trigger: 1.0,
        ..GamepadPad::default()
    };
    assert_eq!(
        fold_gamepad(
            VehicleInput {
                throttle: 0.25,
                steer: 0.6,
            },
            &[pad],
        ),
        VehicleInput {
            throttle: 1.0,
            steer: 0.6,
        },
        "active right trigger overwrites throttle and inactive stick keeps steer"
    );

    let pad = GamepadPad {
        stick_x: -0.4,
        ..GamepadPad::default()
    };
    assert_eq!(
        fold_gamepad(
            VehicleInput {
                throttle: 0.3,
                steer: 0.9,
            },
            &[pad],
        ),
        VehicleInput {
            throttle: 0.3,
            steer: -0.4,
        },
        "active stick overwrites steer and released triggers keep throttle"
    );

    let boundary = GamepadPad {
        stick_x: 0.15,
        right_trigger: 0.1,
        ..GamepadPad::default()
    };
    let previous = VehicleInput {
        throttle: 0.42,
        steer: -0.77,
    };
    assert_eq!(
        fold_gamepad(previous, &[boundary]),
        previous,
        "values exactly at the stick and trigger thresholds are ignored"
    );

    let pad = GamepadPad {
        right_trigger: 0.25,
        left_trigger: 0.75,
        ..GamepadPad::default()
    };
    assert_eq!(
        fold_gamepad(
            VehicleInput {
                throttle: 0.3,
                steer: -0.77,
            },
            &[pad],
        ),
        VehicleInput {
            throttle: -0.5,
            steer: -0.77,
        },
        "throttle is rt - lt when a trigger is active, steer stays"
    );
}

#[test]
fn disabled_gamepad_adapter_degrades_to_no_gamepad_input() {
    let mut gamepad = GamepadInput::disabled();
    gamepad.poll();
    assert!(
        gamepad.pads().is_empty(),
        "disabled adapter exposes no pads"
    );
    assert!(
        !gamepad.take_style_switch(),
        "disabled adapter never requests a style switch"
    );
    let previous = VehicleInput {
        throttle: 0.4,
        steer: -0.3,
    };
    assert_eq!(
        fold_gamepad(previous, &gamepad.pads()),
        previous,
        "missing/failed gilrs init leaves keyboard input unchanged"
    );
}

#[test]
fn touch_stick_state_machine_matches_controls_js_begin_drag_clamp_end() {
    assert_eq!(TOUCH_STEER_RANGE, 40.0);
    assert_eq!(TOUCH_DEADZONE, 0.15);

    let mut stick = TouchStick::default();
    assert_eq!(stick.pointer_id, None);
    assert_eq!(stick.origin, Vec2::ZERO);
    assert_eq!(stick.dir, Vec2::ZERO);
    assert!(!stick.active());
    assert_eq!(stick.world_direction(), None);
    assert!(
        !stick.drag(1, Vec2::new(10.0, 10.0)),
        "an inactive stick has no captured pointer"
    );
    assert!(!stick.end(1), "an inactive stick cannot end a pointer");

    stick.begin(7, Vec2::new(100.0, 120.0));
    assert!(stick.active());
    assert_eq!(stick.pointer_id, Some(7));
    assert_eq!(stick.origin, Vec2::new(100.0, 120.0));
    assert_eq!(stick.dir, Vec2::ZERO, "begin zeroes the direction");
    assert_eq!(
        stick.world_direction(),
        None,
        "a fresh touch is inside the deadzone"
    );

    // A second pointer is ignored while one is captured (JS pointerdown guard).
    stick.begin(8, Vec2::new(1.0, 2.0));
    assert_eq!(stick.pointer_id, Some(7));
    assert_eq!(stick.origin, Vec2::new(100.0, 120.0));

    // Drag within range scales by 1 / steerRange (40 px).
    assert!(stick.drag(7, Vec2::new(110.0, 120.0)));
    assert_eq!(stick.dir, Vec2::new(0.25, 0.0));
    assert!(stick.drag(7, Vec2::new(100.0, 100.0)));
    assert_eq!(stick.dir, Vec2::new(0.0, -0.5));

    // Other pointers cannot drag or release the captured touch.
    assert!(!stick.drag(8, Vec2::new(200.0, 200.0)));
    assert_eq!(stick.dir, Vec2::new(0.0, -0.5));
    assert!(!stick.end(8));
    assert_eq!(stick.pointer_id, Some(7));
    assert!(stick.active());
    stick.begin(8, Vec2::new(5.0, 5.0));
    assert_eq!(stick.pointer_id, Some(7));
    assert_eq!(stick.dir, Vec2::new(0.0, -0.5));

    // Magnitude > 1 is normalised to unit length.
    assert!(stick.drag(7, Vec2::new(180.0, 120.0)));
    assert_eq!(stick.dir, Vec2::new(1.0, 0.0));
    assert!(stick.drag(7, Vec2::new(140.0, 160.0)));
    assert_vec2_close(
        stick.dir,
        Vec2::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        "unit diagonal after clamp",
    );

    // End only the captured pointer and zero the direction.
    assert!(stick.end(7));
    assert_eq!(stick.pointer_id, None);
    assert_eq!(stick.dir, Vec2::ZERO);
    assert!(!stick.active());
    assert_eq!(
        stick.origin,
        Vec2::new(100.0, 120.0),
        "end leaves the last origin untouched"
    );
    assert!(!stick.end(7));
}

#[test]
fn touch_world_direction_applies_the_deadzone_and_camera_azimuth_rotation() {
    // Inactive stick always yields no world direction.
    let inactive = TouchStick {
        pointer_id: None,
        origin: Vec2::ZERO,
        dir: Vec2::new(1.0, 0.0),
    };
    assert_eq!(inactive.world_direction(), None);

    // Deadzone is strictly > 0.15: 6 px / 40 = 0.15 ignored, 8 px = 0.2 accepted.
    let mut edge = TouchStick::default();
    edge.begin(1, Vec2::new(50.0, 50.0));
    assert!(edge.drag(1, Vec2::new(56.0, 50.0)));
    assert_eq!(edge.dir.x, 0.15, "6 px is the exact deadzone edge");
    assert_eq!(edge.dir.y, 0.0);
    assert_eq!(edge.world_direction(), None, "exactly 0.15 is ignored");
    assert!(edge.drag(1, Vec2::new(54.0, 50.0)));
    assert_eq!(edge.world_direction(), None, "0.1 magnitude is ignored");
    assert!(edge.drag(1, Vec2::new(58.0, 50.0)));
    let outside = edge
        .world_direction()
        .expect("0.2 magnitude is outside the deadzone");
    assert_vec2_close(
        outside,
        Vec2::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
        "rightwards drag after 45-degree rotation",
    );

    // Golden 45-degree azimuth rotation: screen drags map to rotated world directions.
    for (drag, expected, label) in [
        (
            Vec2::new(10.0, 0.0),
            Vec2::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
            "right 10 px",
        ),
        (
            Vec2::new(0.0, 10.0),
            Vec2::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
            "down 10 px",
        ),
        (
            Vec2::new(-10.0, 0.0),
            Vec2::new(-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
            "left 10 px",
        ),
        (
            Vec2::new(0.0, -10.0),
            Vec2::new(-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
            "up 10 px",
        ),
    ] {
        let world = touch_world_dir(drag);
        assert_vec2_close(world, expected, label);
        assert_close(world.length(), 1.0, &format!("{label} unit length"));
    }
}

#[test]
fn touch_control_steers_relative_to_forward_and_auto_gases() {
    let forward = Vec3::new(0.0, 0.0, 1.0);
    assert_eq!(
        touch_control(forward, Vec2::new(0.0, 1.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        },
        "forward world direction gives auto-gas"
    );
    assert_eq!(
        touch_control(forward, Vec2::new(0.0, -1.0)),
        VehicleInput {
            throttle: -1.0,
            steer: 0.0
        },
        "rear world direction gives reverse/brake"
    );
    assert_eq!(
        touch_control(forward, Vec2::new(-1.0, 0.0)),
        VehicleInput {
            throttle: 1.0,
            steer: -1.0
        },
        "world left gives steer -1 in the forward hemisphere"
    );
    assert_eq!(
        touch_control(forward, Vec2::new(1.0, 0.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        },
        "world right gives steer +1 in the forward hemisphere"
    );
    assert_eq!(
        touch_control(forward, Vec2::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2)),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        },
        "steer is clamped to 1 after the cross product"
    );

    // Forward uses the horizontal component and falls back to +Z when horizontal is zero.
    assert_eq!(
        touch_control(Vec3::ZERO, Vec2::new(1.0, 0.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        }
    );
    assert_eq!(
        touch_control(Vec3::new(0.0, 5.0, 0.0), Vec2::new(0.0, 1.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        }
    );
    assert_eq!(
        touch_control(Vec3::new(0.0, 7.0, 3.0), Vec2::new(1.0, 0.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        },
        "vertical forward offset is stripped before normalising"
    );

    // A rotated forward (+X) steers relative to that heading.
    let forward_x = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(
        touch_control(forward_x, Vec2::new(1.0, 0.0)),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        }
    );
    assert_eq!(
        touch_control(forward_x, Vec2::new(-1.0, 0.0)),
        VehicleInput {
            throttle: -1.0,
            steer: 0.0
        }
    );
    assert_eq!(
        touch_control(forward_x, Vec2::new(0.0, 1.0)),
        VehicleInput {
            throttle: 1.0,
            steer: -1.0
        }
    );
}

#[test]
fn touch_auto_gas_overrides_only_with_an_active_world_direction() {
    let keyboard_like = VehicleInput {
        throttle: -0.75,
        steer: 0.25,
    };

    // Active stick overrides the whole input (not just one axis).
    let forward = run_touch_auto_gas(
        keyboard_like,
        stick_with_drag(Vec2::new(-20.0, 20.0)),
        Some(0.0),
    );
    assert_input_close(
        forward,
        VehicleInput {
            throttle: 1.0,
            steer: 0.0,
        },
        "active forward touch overrides previous input",
    );

    // Rear hemisphere gives -1 throttle (brake/reverse reachable from touch).
    let rear = run_touch_auto_gas(
        VehicleInput {
            throttle: 1.0,
            steer: -0.5,
        },
        stick_with_drag(Vec2::new(20.0, -20.0)),
        Some(0.0),
    );
    assert_input_close(
        rear,
        VehicleInput {
            throttle: -1.0,
            steer: 0.0,
        },
        "rear hemisphere auto-gas is -1",
    );

    // Rightward world direction gives steer +1 with auto-gas, overriding steer -1.
    let right = run_touch_auto_gas(
        VehicleInput {
            throttle: -1.0,
            steer: -1.0,
        },
        stick_with_drag(Vec2::new(20.0, 20.0)),
        Some(0.0),
    );
    assert_input_close(
        right,
        VehicleInput {
            throttle: 1.0,
            steer: 1.0,
        },
        "active right touch overrides both axes",
    );

    // Inactive stick leaves keyboard/gamepad input untouched.
    let unchanged = VehicleInput {
        throttle: 0.7,
        steer: -0.2,
    };
    assert_eq!(
        run_touch_auto_gas(unchanged, TouchStick::default(), Some(0.0)),
        unchanged,
        "inactive touch leaves input untouched"
    );

    // Active but inside the deadzone leaves input untouched.
    let mut inside = TouchStick::default();
    inside.begin(1, Vec2::new(100.0, 100.0));
    assert!(inside.drag(1, Vec2::new(104.0, 100.0)));
    assert_eq!(
        run_touch_auto_gas(unchanged, inside, Some(0.0)),
        unchanged,
        "touch inside the deadzone leaves input untouched"
    );

    // Active stick without a VehicleState leaves input untouched.
    assert_eq!(
        run_touch_auto_gas(unchanged, stick_with_drag(Vec2::new(-20.0, 20.0)), None),
        unchanged,
        "no vehicle state leaves input untouched"
    );

    // Heading rotates the forward hemisphere: at +90 degrees forward is +X, so world -X is rear.
    let rotated = run_touch_auto_gas(
        VehicleInput {
            throttle: 1.0,
            steer: 0.5,
        },
        stick_with_drag(Vec2::new(-20.0, -20.0)),
        Some(FRAC_PI_2),
    );
    assert_input_close(
        rotated,
        VehicleInput {
            throttle: -1.0,
            steer: 0.0,
        },
        "world -X is behind a +90-degree heading",
    );
}

#[test]
fn update_touch_stick_captures_the_lowest_pressed_touch_drags_and_releases() {
    let point = |id, phase, x, y| TouchPoint {
        id,
        phase,
        position: Vec2::new(x, y),
    };
    let mut stick = TouchStick::default();

    // Two pressed touches: the lowest id is captured deterministically (JS first pointerdown).
    update_touch_stick(
        &mut stick,
        &[
            point(5, TouchPhase::Started, 100.0, 100.0),
            point(2, TouchPhase::Started, 40.0, 50.0),
        ],
    );
    assert_eq!(stick.pointer_id, Some(2));
    assert_eq!(stick.origin, Vec2::new(40.0, 50.0));
    assert_eq!(stick.dir, Vec2::ZERO);
    assert!(stick.active());

    // Drag the captured pointer: 10 px right scales to 10 / 40.
    update_touch_stick(
        &mut stick,
        &[
            point(5, TouchPhase::Stationary, 100.0, 100.0),
            point(2, TouchPhase::Moved, 50.0, 50.0),
        ],
    );
    assert_eq!(stick.pointer_id, Some(2));
    assert_eq!(stick.dir, Vec2::new(0.25, 0.0));

    // A lower-id press and a drag of another pressed pointer do not steal/replace the capture.
    update_touch_stick(
        &mut stick,
        &[
            point(1, TouchPhase::Started, 10.0, 20.0),
            point(2, TouchPhase::Stationary, 50.0, 50.0),
            point(5, TouchPhase::Moved, 200.0, 200.0),
        ],
    );
    assert_eq!(stick.pointer_id, Some(2));
    assert_eq!(stick.origin, Vec2::new(40.0, 50.0));
    assert_eq!(stick.dir, Vec2::new(0.25, 0.0));

    // Releasing the captured pointer ends the stick for that frame.
    update_touch_stick(
        &mut stick,
        &[
            point(1, TouchPhase::Stationary, 10.0, 20.0),
            point(2, TouchPhase::Ended, 50.0, 50.0),
            point(5, TouchPhase::Stationary, 200.0, 200.0),
        ],
    );
    assert_eq!(stick.pointer_id, None);
    assert_eq!(stick.dir, Vec2::ZERO);
    assert!(!stick.active());

    // With no capture the next update begins the lowest still-pressed id (1, not 5).
    update_touch_stick(
        &mut stick,
        &[
            point(1, TouchPhase::Stationary, 10.0, 20.0),
            point(5, TouchPhase::Stationary, 200.0, 200.0),
        ],
    );
    assert_eq!(stick.pointer_id, Some(1));
    assert_eq!(stick.origin, Vec2::new(10.0, 20.0));
    assert_eq!(stick.dir, Vec2::ZERO);

    // A canceled touch also releases the capture; an ended touch cannot start a new capture.
    update_touch_stick(
        &mut stick,
        &[
            point(1, TouchPhase::Cancelled, 10.0, 20.0),
            point(5, TouchPhase::Stationary, 200.0, 200.0),
        ],
    );
    assert_eq!(stick.pointer_id, None);
    assert_eq!(stick.dir, Vec2::ZERO);
    assert!(!stick.active());

    update_touch_stick(&mut stick, &[point(9, TouchPhase::Ended, 1.0, 1.0)]);
    assert_eq!(stick.pointer_id, None);
    assert!(!stick.active());
}

#[test]
fn touch_style_switch_requires_a_second_active_touch_to_start() {
    let point = |id, phase, x, y| TouchPoint {
        id,
        phase,
        position: Vec2::new(x, y),
    };

    assert!(
        !touch_style_switch(&[point(1, TouchPhase::Started, 10.0, 10.0)]),
        "a single touch drives steering, not the style switch"
    );
    assert!(!touch_style_switch(&[point(
        1,
        TouchPhase::Stationary,
        10.0,
        10.0
    )]));
    assert!(
        touch_style_switch(&[
            point(1, TouchPhase::Stationary, 10.0, 10.0),
            point(2, TouchPhase::Started, 20.0, 20.0),
        ]),
        "a second finger starting triggers the style switch"
    );
    assert!(
        touch_style_switch(&[
            point(1, TouchPhase::Started, 10.0, 10.0),
            point(2, TouchPhase::Started, 20.0, 20.0),
        ]),
        "two fingers starting together trigger the style switch"
    );
    assert!(
        !touch_style_switch(&[
            point(1, TouchPhase::Stationary, 10.0, 10.0),
            point(2, TouchPhase::Stationary, 20.0, 20.0),
        ]),
        "held second fingers do not repeat the toggle"
    );
    assert!(!touch_style_switch(&[
        point(1, TouchPhase::Stationary, 10.0, 10.0),
        point(2, TouchPhase::Ended, 20.0, 20.0),
    ]));

    // The second finger does not steal the steering capture from the first pointer.
    let mut stick = TouchStick::default();
    update_touch_stick(&mut stick, &[point(1, TouchPhase::Started, 10.0, 10.0)]);
    update_touch_stick(
        &mut stick,
        &[
            point(1, TouchPhase::Stationary, 10.0, 10.0),
            point(2, TouchPhase::Started, 20.0, 20.0),
        ],
    );
    assert_eq!(stick.pointer_id, Some(1));
}

#[test]
fn apply_touch_auto_gas_reads_the_game_stick_state_and_input() {
    let dir = TempDir::new("auto_gas");
    let timer = LapTimer::new(&TRACK_CELLS, "input-test", dir.path());
    let mut game = Game::with_lap_timer(Tuning::default(), timer);
    game.input = VehicleInput {
        throttle: -0.75,
        steer: 0.25,
    };

    // Inactive stick leaves the input untouched.
    apply_touch_auto_gas(&mut game);
    assert_eq!(
        game.input,
        VehicleInput {
            throttle: -0.75,
            steer: 0.25,
        }
    );

    // Active stick overrides the whole input using the game's vehicle heading.
    game.touch_stick = stick_with_drag(Vec2::new(-20.0, 20.0));
    apply_touch_auto_gas(&mut game);
    assert_input_close(
        game.input,
        VehicleInput {
            throttle: 1.0,
            steer: 0.0,
        },
        "game touch auto-gas forwards",
    );
}

#[test]
fn update_lap_timer_treats_an_active_touch_as_input() {
    let dir = TempDir::new("lap_timer");
    let timer = LapTimer::new(&TRACK_CELLS, "input-test", dir.path());
    let mut game = Game::with_lap_timer(Tuning::default(), timer);
    game.touch_stick.begin(1, Vec2::ZERO);

    update_lap_timer(&mut game, 1.0 / 60.0);

    let timer = &game.lap_timer;
    assert!(
        timer.running,
        "touch.active() starts the lap timer even with zero VehicleInput axes"
    );
    assert_close(
        timer.current_lap_time,
        1.0 / 60.0,
        "first fixed frame accumulates",
    );
}
