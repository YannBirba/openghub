//! Macro playback against the recording synthesiser (timing tolerant).

use std::thread::sleep;
use std::time::{Duration, Instant};

use ogh_input::{
    ConsumerKey, InputError, InputEvent, MacroPlayer, MouseButton, PlaybackTiming, RecordingSynth,
    WheelAxis,
};
use ogh_model::macros::{MediaMacro, SequenceBlock};
use ogh_model::{Macro, MacroType, MouseAction, Sequence, SequenceComponent};

const KEY_A: u16 = 0x04;
const KEY_C: u16 = 0x06;
const LCTRL: u16 = 0xE0;

fn player() -> (MacroPlayer, RecordingSynth) {
    let rec = RecordingSynth::new();
    let timing = PlaybackTiming {
        click_hold: Duration::from_millis(1),
        min_repeat_interval: Duration::from_millis(5),
    };
    (MacroPlayer::with_timing(rec.clone(), timing), rec)
}

fn tap(usage: u16) -> Vec<SequenceComponent> {
    vec![
        SequenceComponent::key(usage, true, ""),
        SequenceComponent::key(usage, false, ""),
    ]
}

fn block(components: Vec<SequenceComponent>, interruptible: bool) -> SequenceBlock {
    SequenceBlock {
        components,
        interruptible,
    }
}

fn down(u: u16) -> InputEvent {
    InputEvent::key(u, true)
}

fn up(u: u16) -> InputEvent {
    InputEvent::key(u, false)
}

fn count(events: &[InputEvent], e: InputEvent) -> usize {
    events.iter().filter(|x| **x == e).count()
}

#[test]
fn keystroke_is_held_while_trigger_is_held() {
    let (p, rec) = player();
    let ctrl_c = Macro::keystroke(u32::from(KEY_C), vec![u32::from(LCTRL)]);
    p.press("g4", &ctrl_c).unwrap();
    assert_eq!(rec.events(), vec![down(LCTRL), down(KEY_C)]);
    assert!(p.is_active("g4"));
    p.release("g4").unwrap();
    assert_eq!(
        rec.events(),
        vec![down(LCTRL), down(KEY_C), up(KEY_C), up(LCTRL)]
    );
    assert!(!p.is_active("g4"));
    // Releasing an idle trigger is harmless.
    p.release("g4").unwrap();
    rec.clear();
    p.play_once(&ctrl_c).unwrap();
    assert_eq!(
        rec.events(),
        vec![down(LCTRL), down(KEY_C), up(KEY_C), up(LCTRL)]
    );
}

#[test]
fn missed_release_is_repaired_on_next_press() {
    let (p, rec) = player();
    let a = Macro::keystroke(u32::from(KEY_A), vec![]);
    p.press("g1", &a).unwrap();
    p.press("g1", &a).unwrap();
    assert_eq!(rec.events(), vec![down(KEY_A), up(KEY_A), down(KEY_A)]);
}

#[test]
fn mouse_and_media_macros() {
    let (p, rec) = player();
    p.press("b", &Macro::mouse(MouseAction::Button, 4)).unwrap();
    p.release("b").unwrap();
    p.press("w", &Macro::mouse(MouseAction::WheelUp, 0))
        .unwrap();
    p.release("w").unwrap();
    p.play_once(&Macro::mouse(MouseAction::WheelLeft, 0))
        .unwrap();
    let mut media = Macro {
        macro_type: MacroType::Media,
        ..Default::default()
    };
    media.media = Some(MediaMacro {
        usage: "PLAY_PAUSE".into(),
    });
    p.press("m", &media).unwrap();
    p.release("m").unwrap();
    assert_eq!(
        rec.events(),
        vec![
            InputEvent::button(MouseButton::Back, true),
            InputEvent::button(MouseButton::Back, false),
            InputEvent::Wheel {
                axis: WheelAxis::Vertical,
                clicks: 1
            },
            InputEvent::Wheel {
                axis: WheelAxis::Horizontal,
                clicks: -1
            },
            InputEvent::Consumer {
                key: ConsumerKey::PlayPause,
                down: true
            },
            InputEvent::Consumer {
                key: ConsumerKey::PlayPause,
                down: false
            },
        ]
    );
    rec.clear();
    p.play_once(&Macro::mouse(MouseAction::ButtonDoubleClick, 1))
        .unwrap();
    assert_eq!(rec.events().len(), 4);
}

#[test]
fn device_actions_are_not_played() {
    let (p, rec) = player();
    assert!(matches!(
        p.press("g6", &Macro::mouse(MouseAction::DpiShift, 0)),
        Err(InputError::Unsupported(_))
    ));
    let gshift = Macro {
        device: Some(ogh_model::macros::SimpleAction {
            action: "G_SHIFT".into(),
        }),
        ..Default::default()
    };
    assert!(matches!(
        p.play_once(&gshift),
        Err(InputError::Unsupported(_))
    ));
    assert!(matches!(
        p.press("x", &Macro::mouse(MouseAction::Button, 9)),
        Err(InputError::Unsupported(_))
    ));
    assert!(rec.events().is_empty());
}

#[test]
fn simple_sequence_respects_recorded_delays() {
    let (p, rec) = player();
    let mut comps = tap(KEY_A);
    comps.push(SequenceComponent::delay_ms(60));
    comps.extend(tap(KEY_C));
    let seq = Sequence {
        simple_sequence: block(comps, false),
        use_simple_actions: true,
        default_delay: 50,
        ..Default::default()
    };
    let start = Instant::now();
    p.press("g5", &Macro::sequence(seq)).unwrap();
    p.release("g5").unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    let rec_events = rec.recorded();
    let events: Vec<_> = rec_events.iter().map(|r| r.event).collect();
    assert_eq!(events, vec![down(KEY_A), up(KEY_A), down(KEY_C), up(KEY_C)]);
    let gap = rec_events[2].at - rec_events[1].at;
    assert!(gap >= Duration::from_millis(55), "gap {gap:?}");
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(!p.is_active("g5"));
}

#[test]
fn standard_delay_replaces_recorded_ones() {
    let (p, rec) = player();
    let mut comps = tap(KEY_A);
    comps.insert(1, SequenceComponent::delay_ms(500));
    let seq = Sequence {
        simple_sequence: block(comps, false),
        use_default_delay: true,
        default_delay: 0, // → 50 ms
        ..Default::default()
    };
    p.play_once(&Macro::sequence(seq)).unwrap();
    let r = rec.recorded();
    assert_eq!(r.len(), 2);
    let gap = r[1].at - r[0].at;
    assert!(
        gap >= Duration::from_millis(45) && gap < Duration::from_millis(400),
        "gap {gap:?}"
    );
}

#[test]
fn recorded_fixture_sequence_plays() {
    // é, right click, & (as captured from a user card).
    let m: Macro = serde_json::from_str(
        r#"{"type":"SEQUENCE","sequence":{"simpleSequence":{"components":[
            {"keyboard":{"hidUsage":"31","isDown":true,"displayName":"é"}},
            {"delay":{"durationMs":0}},
            {"keyboard":{"hidUsage":"31","isDown":false,"displayName":"é"}},
            {"mouseMacro":{"action":"BUTTON","hidUsage":2},"type":"MOUSE","name":"SECONDARY_CLICK"},
            {"delay":{"durationMs":15}},
            {"keyboard":{"hidUsage":"30","isDown":true}},
            {"delay":{}},
            {"keyboard":{"hidUsage":"30"}}],"interruptible":false},
            "useSimpleActions":true,"defaultDelay":50}}"#,
    )
    .unwrap();
    let (p, rec) = player();
    p.play_once(&m).unwrap();
    assert_eq!(
        rec.events(),
        vec![
            down(31),
            up(31),
            InputEvent::button(MouseButton::Right, true),
            InputEvent::button(MouseButton::Right, false),
            down(30),
            up(30),
        ]
    );
}

#[test]
fn repeat_mode_loops_while_held() {
    let (p, rec) = player();
    let mut held = tap(KEY_A);
    held.push(SequenceComponent::delay_ms(10));
    let seq = Sequence {
        press_sequence: block(tap(LCTRL), false),
        held_sequence: block(held, false),
        release_sequence: block(tap(KEY_C), false),
        use_repeat_actions: true,
        ..Default::default()
    };
    p.press("g7", &Macro::sequence(seq)).unwrap();
    // Long enough for 3 loops on a slow CI machine (macOS timers are
    // coarser): each loop is a tap plus 10 ms.
    sleep(Duration::from_millis(400));
    let during = rec.events();
    assert!(!during.contains(&down(KEY_C)), "release block ran early");
    p.release("g7").unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    let events = rec.events();
    assert_eq!(&events[..2], &[down(LCTRL), up(LCTRL)]);
    assert!(count(&events, down(KEY_A)) >= 3, "{events:?}");
    assert_eq!(count(&events, down(KEY_A)), count(&events, up(KEY_A)));
    assert_eq!(&events[events.len() - 2..], &[down(KEY_C), up(KEY_C)]);
}

#[test]
fn repeat_without_delays_does_not_spin() {
    let (p, rec) = player();
    let seq = Sequence {
        held_sequence: block(tap(KEY_A), false),
        use_repeat_actions: true,
        ..Default::default()
    };
    p.press("g8", &Macro::sequence(seq)).unwrap();
    sleep(Duration::from_millis(60));
    p.release("g8").unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    // 5 ms minimum interval → at most ~13 iterations in 60 ms.
    let n = count(&rec.events(), down(KEY_A));
    assert!((1..=20).contains(&n), "{n} iterations");
}

fn long_held(interruptible: bool) -> Macro {
    let comps = vec![
        SequenceComponent::key(KEY_A, true, ""),
        SequenceComponent::delay_ms(400),
        SequenceComponent::key(KEY_A, false, ""),
    ];
    Macro::sequence(Sequence {
        held_sequence: block(comps, interruptible),
        use_repeat_actions: true,
        ..Default::default()
    })
}

#[test]
fn interruptible_block_stops_on_release_and_unsticks_keys() {
    let (p, rec) = player();
    p.press("g9", &long_held(true)).unwrap();
    sleep(Duration::from_millis(30));
    let t = Instant::now();
    p.release("g9").unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    assert!(
        t.elapsed() < Duration::from_millis(300),
        "{:?}",
        t.elapsed()
    );
    assert_eq!(rec.events(), vec![down(KEY_A), up(KEY_A)]);
}

#[test]
fn non_interruptible_block_finishes() {
    let (p, rec) = player();
    // Measured from the press: the 400 ms block runs to its end whatever
    // the moment of the release (a slow CI machine oversleeps the 30 ms).
    let t = Instant::now();
    p.press("g9", &long_held(false)).unwrap();
    sleep(Duration::from_millis(30));
    p.release("g9").unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    assert!(
        t.elapsed() >= Duration::from_millis(400),
        "{:?}",
        t.elapsed()
    );
    assert_eq!(rec.events(), vec![down(KEY_A), up(KEY_A)]);
}

#[test]
fn toggle_mode_starts_and_stops() {
    let (p, rec) = player();
    let mut comps = tap(KEY_A);
    comps.push(SequenceComponent::delay_ms(10));
    let m = Macro::sequence(Sequence {
        toggle_sequence: block(comps, true),
        use_toggle_actions: true,
        ..Default::default()
    });
    p.press("g10", &m).unwrap();
    p.release("g10").unwrap();
    // Two loops at least, on a slow CI machine too.
    sleep(Duration::from_millis(250));
    assert!(p.is_active("g10"));
    p.press("g10", &m).unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    let events = rec.events();
    let n = count(&events, down(KEY_A));
    assert!(n >= 2, "{events:?}");
    assert_eq!(n, count(&events, up(KEY_A)));
    rec.clear();
    sleep(Duration::from_millis(30));
    assert!(rec.events().is_empty());
}

#[test]
fn interruptible_simple_sequence_restarts() {
    let (p, rec) = player();
    let comps = vec![
        SequenceComponent::key(KEY_A, true, ""),
        SequenceComponent::delay_ms(300),
        SequenceComponent::key(KEY_A, false, ""),
    ];
    let m = Macro::sequence(Sequence {
        simple_sequence: block(comps, true),
        use_simple_actions: true,
        ..Default::default()
    });
    p.press("g11", &m).unwrap();
    // The first run is inside its delay (A down) before the second press.
    let t0 = std::time::Instant::now();
    while rec.events().is_empty() && t0.elapsed() < Duration::from_secs(5) {
        sleep(Duration::from_millis(1));
    }
    p.press("g11", &m).unwrap();
    assert!(p.wait_idle(Duration::from_secs(5)));
    // First run aborted (A released), second ran fully.
    assert_eq!(
        rec.events(),
        vec![down(KEY_A), up(KEY_A), down(KEY_A), up(KEY_A)]
    );
}

#[test]
fn stop_all_aborts_everything() {
    let (p, rec) = player();
    p.press("hold", &Macro::keystroke(u32::from(KEY_C), vec![]))
        .unwrap();
    p.press("seq", &long_held(false)).unwrap();
    sleep(Duration::from_millis(20));
    let t = Instant::now();
    p.stop_all();
    assert!(t.elapsed() < Duration::from_millis(300));
    let events = rec.events();
    assert_eq!(count(&events, down(KEY_A)), count(&events, up(KEY_A)));
    assert_eq!(count(&events, down(KEY_C)), count(&events, up(KEY_C)));
    assert!(!p.is_active("hold") && !p.is_active("seq"));
}

/// Text, shortcut, media and launch steps of G HUB's macro editor
/// (`textBlock`, `keystroke`, `media`, `app` components).
#[test]
fn text_system_and_launch_steps() {
    use std::sync::{Arc, Mutex};

    use ogh_model::macros::{AppLaunch, Keystroke, TextBlock};

    let rec = RecordingSynth::new();
    let launched = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = launched.clone();
    let p = MacroPlayer::new(rec.clone()).with_launcher(Arc::new(move |app: &AppLaunch| {
        log.lock().unwrap().push(app.executable_path.clone());
        Ok(())
    }));
    let comps = vec![
        SequenceComponent { text_block: Some(TextBlock { text: "aé😀".into() }), ..Default::default() },
        SequenceComponent {
            keystroke: Some(Keystroke { code: u32::from(KEY_C), modifiers: vec![u32::from(LCTRL)], ..Default::default() }),
            component_type: MacroType::Keystroke,
            name: "SYSTEM_WINDOWS_COPY".into(),
            ..Default::default()
        },
        SequenceComponent {
            media: Some(MediaMacro { usage: "PLAY_PAUSE".into() }),
            component_type: MacroType::Media,
            ..Default::default()
        },
        SequenceComponent {
            app: Some(AppLaunch { executable_path: "/usr/bin/true".into(), argument_list: vec![] }),
            ..Default::default()
        },
    ];
    let seq = Sequence { simple_sequence: block(comps, false), use_simple_actions: true, ..Default::default() };
    p.play_once(&Macro::sequence(seq)).unwrap();
    let ch = |ch, down| InputEvent::Char { ch, down };
    assert_eq!(
        rec.events(),
        vec![
            ch('a', true),
            ch('a', false),
            ch('é', true),
            ch('é', false),
            ch('😀', true),
            ch('😀', false),
            down(LCTRL),
            down(KEY_C),
            up(KEY_C),
            up(LCTRL),
            InputEvent::Consumer { key: ConsumerKey::PlayPause, down: true },
            InputEvent::Consumer { key: ConsumerKey::PlayPause, down: false },
        ]
    );
    assert_eq!(*launched.lock().unwrap(), ["/usr/bin/true"]);
    // The stored form is G HUB's.
    let json = serde_json::to_value(Macro::sequence(Sequence {
        simple_sequence: block(
            vec![SequenceComponent { text_block: Some(TextBlock { text: "gg".into() }), ..Default::default() }],
            false,
        ),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(json["sequence"]["simpleSequence"]["components"][0]["textBlock"]["text"], "gg");
}

/// G HUB editor mouse components: `mouse.button` transitions and one
/// `mouse.wheel` component per notch (6 vertical, 7 horizontal).
#[test]
fn editor_mouse_buttons_and_wheel_notches() {
    use ogh_model::macros::{ButtonEvent, MouseEvent, WheelEvent};

    let (p, rec) = player();
    let mouse = |button: Option<ButtonEvent>, wheel: Option<WheelEvent>| SequenceComponent {
        mouse: Some(MouseEvent { button, wheel }),
        ..Default::default()
    };
    let comps = vec![
        mouse(Some(ButtonEvent { is_down: true, hid_usage: 2 }), None),
        mouse(Some(ButtonEvent { is_down: false, hid_usage: 2 }), None),
        mouse(None, Some(WheelEvent { is_positive: false, hid_usage: 6 })),
        mouse(None, Some(WheelEvent { is_positive: false, hid_usage: 6 })),
        mouse(None, Some(WheelEvent { is_positive: true, hid_usage: 7 })),
    ];
    let seq = Sequence { simple_sequence: block(comps, false), use_simple_actions: true, ..Default::default() };
    p.play_once(&Macro::sequence(seq)).unwrap();
    let wheel = |axis, clicks| InputEvent::Wheel { axis, clicks };
    assert_eq!(
        rec.events(),
        vec![
            InputEvent::button(MouseButton::Right, true),
            InputEvent::button(MouseButton::Right, false),
            wheel(WheelAxis::Vertical, -1),
            wheel(WheelAxis::Vertical, -1),
            wheel(WheelAxis::Horizontal, 1),
        ]
    );
}

/// F-MAC-09: a lighting step applies its saved effect through the agent's
/// hook, in sequence order; G HUB's kept steps (preset, voice effect,
/// sample, integration action) and plain lighting actions are skipped.
#[test]
fn lighting_effect_and_kept_steps() {
    use std::sync::{Arc, Mutex};

    let rec = RecordingSynth::new();
    let applied = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = applied.clone();
    let p = MacroPlayer::new(rec.clone()).with_effects(Arc::new(move |id: &str| {
        log.lock().unwrap().push(id.to_owned());
        Ok(())
    }));
    let kept: SequenceComponent = serde_json::from_value(serde_json::json!(
        {"type": "AUDIO_SETTINGS", "name": "Robot", "audioSettings": {"type": "EFFECT", "cardId": "c"}}
    ))
    .unwrap();
    let sample: SequenceComponent = serde_json::from_value(serde_json::json!(
        {"type": "AUDIO_SAMPLE", "name": "Airhorn", "audioSample": {"category": "PRESET_LOGI_G"}}
    ))
    .unwrap();
    let cycle: SequenceComponent = serde_json::from_value(serde_json::json!(
        {"type": "LIGHTING", "name": "x", "lighting": {"action": "CYCLE_FIRMWARE_BRIGHTNESS"}}
    ))
    .unwrap();
    let mut comps = tap(KEY_A);
    comps.extend([SequenceComponent::lighting_effect("fx-1", "Fire"), kept, sample, cycle]);
    comps.extend(tap(KEY_C));
    comps.push(SequenceComponent::lighting_effect("fx-2", "Ice"));
    let seq = Sequence { simple_sequence: block(comps, false), use_simple_actions: true, ..Default::default() };
    p.play_once(&Macro::sequence(seq)).unwrap();
    assert_eq!(*applied.lock().unwrap(), vec!["fx-1".to_owned(), "fx-2".to_owned()]);
    assert_eq!(rec.events(), vec![down(KEY_A), up(KEY_A), down(KEY_C), up(KEY_C)]);
}
