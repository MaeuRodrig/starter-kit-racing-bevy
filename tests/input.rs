//! Input mapping tests for plan milestone M8 (S1, S3, S7).
//!
//! Covers the action-reachability table (throttle, brake/reverse and both steering directions
//! from keyboard, gamepad and touch), the JS `Controls.js` thresholds, the touch joystick state
//! machine and 45-degree world-space rotation, and `Vehicle.js` touch auto-gas.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2};
use std::time::Duration;

use bevy::input::touch::{TouchPhase, touch_screen_input_system};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use starter_kit_racing::game::lap_timer::{LapTimer, update_lap_timer};
use starter_kit_racing::input::{
    DEADZONE, GAMEPAD_STICK_THRESHOLD, GAMEPAD_TRIGGER_THRESHOLD, TOUCH_DEADZONE,
    TOUCH_STEER_RANGE, TouchStick, gamepad_input, keyboard_input, sample_gamepad, sample_keyboard,
    update_touch_stick,
};
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::touch::{apply_touch_auto_gas, touch_control};
use starter_kit_racing::vehicle::{VehicleBody, VehicleInput, VehicleState};

const TOLERANCE: f32 = 1e-4;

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

fn keyboard(keys: &[KeyCode]) -> VehicleInput {
    let mut input = ButtonInput::<KeyCode>::default();
    for key in keys {
        input.press(*key);
    }
    keyboard_input(&input)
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

fn gamepad_with(stick_x: f32, right_trigger: f32, left_trigger: f32) -> Gamepad {
    let mut pad = Gamepad::default();
    let _ = pad.analog_mut().set(GamepadAxis::LeftStickX, stick_x);
    let _ = pad
        .analog_mut()
        .set(GamepadButton::RightTrigger2, right_trigger);
    let _ = pad
        .analog_mut()
        .set(GamepadButton::LeftTrigger2, left_trigger);
    pad
}

fn send_touch(app: &mut App, window: Entity, id: u64, phase: TouchPhase, position: Vec2) {
    let _ = app.world_mut().write_message(TouchInput {
        phase,
        position,
        window,
        force: None,
        id,
    });
}

fn run_touch_auto_gas(
    initial: VehicleInput,
    stick: TouchStick,
    heading: Option<f32>,
) -> VehicleInput {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(initial);
    app.insert_resource(stick);
    app.add_systems(Update, apply_touch_auto_gas);
    if let Some(heading) = heading {
        app.world_mut().spawn(VehicleState {
            heading,
            ..default()
        });
    }
    app.finish();
    app.update();
    *app.world().resource::<VehicleInput>()
}

#[test]
fn every_action_is_reachable_from_keyboard_gamepad_and_touch() {
    // Keyboard: WASD and arrow equivalents reach all four actions.
    for key in [KeyCode::KeyW, KeyCode::ArrowUp] {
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
    for key in [KeyCode::KeyS, KeyCode::ArrowDown] {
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
    for key in [KeyCode::KeyA, KeyCode::ArrowLeft] {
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
    for key in [KeyCode::KeyD, KeyCode::ArrowRight] {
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

    // Gamepad: JS axes[0] stick and buttons[7]/[6] (Bevy RightTrigger2/LeftTrigger2).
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
}

#[test]
fn keyboard_input_preserves_axis_combination_and_deadzone() {
    assert_eq!(DEADZONE, 0.5);
    assert_eq!(keyboard(&[]), VehicleInput::default());
    assert_eq!(
        keyboard(&[KeyCode::KeyW, KeyCode::KeyD]),
        VehicleInput {
            throttle: 1.0,
            steer: 1.0
        }
    );
    assert_eq!(
        keyboard(&[KeyCode::KeyS, KeyCode::KeyA]),
        VehicleInput {
            throttle: -1.0,
            steer: -1.0
        }
    );
    assert_eq!(
        keyboard(&[KeyCode::KeyW, KeyCode::ArrowUp]),
        VehicleInput {
            throttle: 1.0,
            steer: 0.0
        },
        "WASD and arrows in the same direction do not double"
    );
    assert_eq!(
        keyboard(&[KeyCode::KeyW, KeyCode::KeyS]),
        VehicleInput::default(),
        "opposing keys cancel to zero"
    );
}

#[test]
fn sample_keyboard_system_keeps_the_keyboard_mapping_and_deadzone() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.init_resource::<ButtonInput<KeyCode>>();
    app.insert_resource(VehicleInput {
        throttle: 0.5,
        steer: 0.5,
    });
    app.add_systems(Update, sample_keyboard);
    app.finish();

    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput::default(),
        "no keys clears the previous input"
    );

    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyD);
        keys.press(KeyCode::ArrowDown);
    }
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: -1.0,
            steer: 1.0
        }
    );

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowLeft);
        keys.press(KeyCode::KeyW);
    }
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 1.0,
            steer: -1.0
        }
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
fn sample_gamepad_system_reads_the_lowest_entity_and_overwrites_active_axes_only() {
    // No gamepad entity: input is left untouched.
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(VehicleInput {
        throttle: 0.3,
        steer: -0.4,
    });
    app.add_systems(Update, sample_gamepad);
    app.finish();
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 0.3,
            steer: -0.4
        },
        "no gamepad leaves the input unchanged"
    );

    // Two gamepads: the lowest Entity (first non-null pad in JS) is sampled.
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(VehicleInput {
        throttle: 0.5,
        steer: 0.1,
    });
    app.add_systems(Update, sample_gamepad);
    app.finish();
    let first = app.world_mut().spawn(gamepad_with(0.25, 0.0, 0.0)).id();
    let second = app.world_mut().spawn(gamepad_with(-0.75, 1.0, 0.0)).id();
    assert!(
        first.index_u32() < second.index_u32(),
        "spawn order gives the first pad the lowest Entity index: first={first}, second={second}"
    );
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 0.5,
            steer: 0.25
        },
        "only the lowest Entity gamepad's active stick overwrites steer; its inactive triggers keep throttle"
    );

    // One pad: only axes that pass their threshold overwrite the previous input.
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(VehicleInput {
        throttle: 0.25,
        steer: 0.6,
    });
    app.add_systems(Update, sample_gamepad);
    app.finish();
    let pad = app.world_mut().spawn(gamepad_with(0.0, 1.0, 0.0)).id();
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 1.0,
            steer: 0.6
        },
        "active right trigger overwrites throttle and inactive stick keeps steer"
    );

    {
        let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).expect("gamepad");
        let _ = gamepad.analog_mut().set(GamepadAxis::LeftStickX, -0.4);
        let _ = gamepad.analog_mut().set(GamepadButton::RightTrigger2, 0.0);
    }
    {
        let mut input = app.world_mut().resource_mut::<VehicleInput>();
        input.throttle = 0.3;
        input.steer = 0.9;
    }
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 0.3,
            steer: -0.4
        },
        "active stick overwrites steer and released triggers keep throttle"
    );

    {
        let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).expect("gamepad");
        let _ = gamepad.analog_mut().set(GamepadAxis::LeftStickX, 0.15);
        let _ = gamepad.analog_mut().set(GamepadButton::RightTrigger2, 0.1);
    }
    {
        let mut input = app.world_mut().resource_mut::<VehicleInput>();
        input.throttle = 0.42;
        input.steer = -0.77;
    }
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: 0.42,
            steer: -0.77
        },
        "values exactly at the stick and trigger thresholds are ignored"
    );

    {
        let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).expect("gamepad");
        let _ = gamepad.analog_mut().set(GamepadAxis::LeftStickX, 0.0);
        let _ = gamepad.analog_mut().set(GamepadButton::RightTrigger2, 0.25);
        let _ = gamepad.analog_mut().set(GamepadButton::LeftTrigger2, 0.75);
    }
    app.update();
    assert_eq!(
        *app.world().resource::<VehicleInput>(),
        VehicleInput {
            throttle: -0.5,
            steer: -0.77
        },
        "throttle is rt - lt when a trigger is active, steer stays"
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
fn apply_touch_auto_gas_system_overrides_only_with_an_active_world_direction() {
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
fn update_touch_stick_system_captures_the_lowest_pressed_touch_drags_and_releases() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_message::<TouchInput>();
    app.init_resource::<Touches>();
    app.init_resource::<TouchStick>();
    app.add_systems(PreUpdate, touch_screen_input_system);
    app.add_systems(Update, update_touch_stick);
    app.finish();
    let window = app.world_mut().spawn_empty().id();

    // Two pressed touches: the lowest id is captured deterministically (JS first pointerdown).
    send_touch(
        &mut app,
        window,
        5,
        TouchPhase::Started,
        Vec2::new(100.0, 100.0),
    );
    send_touch(
        &mut app,
        window,
        2,
        TouchPhase::Started,
        Vec2::new(40.0, 50.0),
    );
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, Some(2));
        assert_eq!(stick.origin, Vec2::new(40.0, 50.0));
        assert_eq!(stick.dir, Vec2::ZERO);
        assert!(stick.active());
    }

    // Drag the captured pointer: 10 px right scales to 10 / 40.
    send_touch(
        &mut app,
        window,
        2,
        TouchPhase::Moved,
        Vec2::new(50.0, 50.0),
    );
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, Some(2));
        assert_eq!(stick.dir, Vec2::new(0.25, 0.0));
    }

    // A lower-id press and a drag of another pressed pointer do not steal/replace the capture.
    send_touch(
        &mut app,
        window,
        1,
        TouchPhase::Started,
        Vec2::new(10.0, 20.0),
    );
    send_touch(
        &mut app,
        window,
        5,
        TouchPhase::Moved,
        Vec2::new(200.0, 200.0),
    );
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, Some(2));
        assert_eq!(stick.origin, Vec2::new(40.0, 50.0));
        assert_eq!(stick.dir, Vec2::new(0.25, 0.0));
    }

    // Releasing the captured pointer ends the stick for that frame.
    send_touch(
        &mut app,
        window,
        2,
        TouchPhase::Ended,
        Vec2::new(50.0, 50.0),
    );
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, None);
        assert_eq!(stick.dir, Vec2::ZERO);
        assert!(!stick.active());
    }

    // With no capture the next update begins the lowest still-pressed id (1, not 5).
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, Some(1));
        assert_eq!(stick.origin, Vec2::new(10.0, 20.0));
        assert_eq!(stick.dir, Vec2::ZERO);
    }

    // A canceled touch also releases the capture.
    send_touch(
        &mut app,
        window,
        1,
        TouchPhase::Canceled,
        Vec2::new(10.0, 20.0),
    );
    app.update();
    {
        let stick = app.world().resource::<TouchStick>();
        assert_eq!(stick.pointer_id, None);
        assert_eq!(stick.dir, Vec2::ZERO);
        assert!(!stick.active());
    }
}

#[test]
fn update_lap_timer_treats_an_active_touch_as_input() {
    let storage_dir = std::env::temp_dir().join(format!(
        "starter_kit_racing_input_lap_timer_{}",
        std::process::id()
    ));
    let timer = LapTimer::new(&TRACK_CELLS, "input-test", &storage_dir);

    let mut stick = TouchStick::default();
    stick.begin(1, Vec2::ZERO);

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )));
    app.insert_resource(VehicleInput::default());
    app.insert_resource(stick);
    app.insert_resource(timer);
    app.add_systems(Update, update_lap_timer);
    app.finish();
    app.update();
    app.world_mut()
        .spawn((VehicleBody, Transform::from_xyz(-10.0, 0.5, -10.0)));
    app.update();

    let timer = app.world().resource::<LapTimer>();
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
