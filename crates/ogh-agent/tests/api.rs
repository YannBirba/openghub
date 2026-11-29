//! Request/response tests of every handler through the in-process handle,
//! against the simulated G502 HERO (no hardware).

use std::time::Duration;

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_protocol::{Broadcast, Request, Response, ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";

async fn agent() -> AgentHandle {
    Agent::start(AgentConfig::simulated()).await.unwrap()
}

fn ok(r: &Response) -> Value {
    assert_eq!(
        r.code(),
        ResultCode::Success,
        "{} {}: {:?}",
        r.verb,
        r.path,
        r.result
    );
    r.payload
        .as_ref()
        .map(|p| p.to_value())
        .unwrap_or(Value::Null)
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    ok(&a.get(path).await)
}

async fn set(a: &AgentHandle, path: &str, payload: Value) -> Value {
    ok(&a.send(Verb::Set, path, &payload).await)
}

async fn next(sub: &mut ogh_agent::Subscription) -> Broadcast {
    tokio::time::timeout(Duration::from_secs(5), sub.recv())
        .await
        .expect("broadcast expected")
        .expect("bus open")
}

/// 8-bit colour of a `{"rgba": {...}}` colour (G HUB device-state form).
fn rgb(c: &Value) -> [u8; 3] {
    let ch = |k: &str| (c["rgba"][k].as_f64().unwrap() * 255.0).round() as u8;
    [ch("red"), ch("green"), ch("blue")]
}

fn sim_dpi(a: &AgentHandle) -> u16 {
    a.sim_handle(DEV).expect("simulated device").lock().dpi
}

#[tokio::test]
async fn devices_list_and_known() {
    let a = agent().await;
    let v = get(&a, "/devices/list").await;
    assert_eq!(
        v["@type"],
        "type.googleapis.com/logi.protocol.devices.Device.Info.List"
    );
    let d = &v["deviceInfos"][0];
    assert_eq!(d["id"], DEV);
    assert_eq!(d["deviceModel"], "g502_hero");
    assert_eq!(d["slotPrefix"], "g502hero");
    assert_eq!(d["state"], "ACTIVE");
    assert_eq!(
        d["onboardMode"], false,
        "agent drives the device in host mode"
    );
    assert!(d["deviceSignature"]
        .as_str()
        .unwrap()
        .starts_with("MOUSE.g502_hero.0."));
    let k = get(&a, "/devices/list/known").await;
    assert_eq!(k["knownList"][0]["modelId"], "g502_hero");
    assert_eq!(k["knownList"][0]["reportedToAnalytics"], false);
}

#[tokio::test]
async fn first_run_creates_desktop_profile() {
    let a = agent().await;
    let apps = get(&a, "/applications").await;
    assert_eq!(apps["applications"][0]["name"], "APPLICATION_NAME_DESKTOP");
    let app_id = apps["applications"][0]["applicationId"].clone();
    let profiles = get(&a, "/profiles").await;
    let p = &profiles["profiles"][0];
    assert_eq!(p["name"], "PROFILE_NAME_DEFAULT");
    assert_eq!(
        p["id"], app_id,
        "default profile shares the application UUID"
    );
    assert_eq!(p["activeForApplication"], true);
    let active = get(&a, "/profile/active").await;
    assert_eq!(
        active["@type"],
        "type.googleapis.com/logi.protocol.profiles.ProfileId"
    );
    assert_eq!(active["id"], app_id);
}

#[tokio::test]
async fn mouse_info_matches_capture() {
    let a = agent().await;
    let v = get(&a, &format!("/mouse/{DEV}/info")).await;
    assert_eq!(
        v,
        json!({"@type": "type.googleapis.com/logi.protocol.mouse.Info",
               "reportRates": {"rates": [1000, 500, 250, 125], "wirelessRates": []},
               "dpiInfo": {"range": {"min": 100, "max": 25600, "steps": 50, "maxLevels": 0},
                           "defaultDpi": 1000},
               "isBunnyHoppingSupported": false})
    );
}

#[tokio::test]
async fn error_codes() {
    let a = agent().await;
    let r = a.get("/unified_profiles/activities").await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    assert_eq!(
        r.result.unwrap().what,
        "message path '/unified_profiles/activities' not found."
    );
    // Verb not handled by an existing route (observed wording).
    let r = a.get("/cards/updated").await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(
        r.result.unwrap().what,
        "no handler for 'GET /cards/updated'."
    );
    // Payload-carrying routes check the payload first.
    let r = a.get("/profile").await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(r.result.unwrap().what, "Wrong payload format!");
    // GET /cards needs a filter payload, like the live agent.
    let r = a.get("/cards").await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(r.result.unwrap().what, "Wrong payload format!");
    // Malformed payload.
    let r = a
        .send(Verb::Set, "/profile/active", &json!({"id": 3}))
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    // Unknown entities.
    let r = a
        .send(Verb::Set, "/profile/active", &json!({"id": "nope"}))
        .await;
    assert_eq!(r.code(), ResultCode::NotFound);
    // Unknown device / unsupported feature.
    assert_eq!(
        a.get("/mouse/dev99999999/info").await.code(),
        ResultCode::NoSuchPath
    );
    // Device gone.
    assert!(a.detach_device(DEV).is_some());
    assert_eq!(
        a.get(&format!("/mouse/{DEV}/info")).await.code(),
        ResultCode::NotConnected
    );
    assert_eq!(
        a.get(&format!("/lighting/{DEV}/state")).await.code(),
        ResultCode::NotConnected
    );
    assert!(a.subscribe("/nope").is_err());
}

#[tokio::test]
async fn device_state_broadcasts_on_detach_and_attach() {
    let a = agent().await;
    let mut sub = a.subscribe("/devices/state/changed").unwrap();
    a.detach_device(DEV).unwrap();
    let b = next(&mut sub).await;
    let v = b.payload.unwrap().to_value();
    assert_eq!(
        v["@type"],
        "type.googleapis.com/logi.protocol.devices.Device.Info"
    );
    assert_eq!(
        (v["id"].as_str(), v["state"].as_str()),
        (Some(DEV), Some("ABSENT"))
    );
    assert!(get(&a, "/devices/list").await["deviceInfos"]
        .as_array()
        .unwrap()
        .is_empty());
    let info = a.attach_simulated_g502().await.unwrap();
    assert_eq!(info.id, DEV, "a returning device gets its id back");
    assert_eq!(info.state, "ACTIVE");
    // F-HOM-02: initializing while its profile is applied, then active.
    let v = next(&mut sub).await.payload.unwrap().to_value();
    assert_eq!(v["state"], "INITIALIZING");
    let v = next(&mut sub).await.payload.unwrap().to_value();
    assert_eq!(v["state"], "ACTIVE");
}

async fn create_game(a: &AgentHandle) -> (String, String) {
    let app = set(
        a,
        "/application",
        json!({"name": "Some Game", "userPaths": ["C:\\Games\\Some\\game.exe"]}),
    )
    .await;
    let app_id = app["applicationId"].as_str().unwrap().to_owned();
    let profiles = get(a, "/profiles").await;
    let profile = profiles["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["applicationId"] == app_id.as_str())
        .expect("default profile of the new application")
        .clone();
    assert_eq!(profile["id"], app_id.as_str());
    let card = set(
        a,
        "/card",
        json!({"name": "fast", "attribute": "MOUSE_SETTINGS",
               "mouseSettings": {"reportRate": {"value": 500},
                                 "dpiTable": {"levels": [1600, 3200], "defaultDpi": 3200,
                                              "shiftDpi": 1600, "activeDpi": 3200}}}),
    )
    .await;
    let card_id = card["id"].as_str().unwrap().to_owned();
    let p = set(
        a,
        "/assignment",
        json!({"profileId": app_id, "slotId": "g502hero_mouse_settings", "cardId": card_id}),
    )
    .await;
    assert_eq!(p["assignments"][0]["cardId"], card_id.as_str());
    (app_id, card_id)
}

#[tokio::test]
async fn profile_switch_applies_dpi_to_device() {
    let a = agent().await;
    // Nothing assigned on the desktop profile: the device keeps its own
    // state at attach (non-destructive start).
    let initial = sim_dpi(&a);
    assert_ne!(initial, 2400);
    let lighting_before = a.sim_handle(DEV).unwrap().lock().zones.clone();
    assert_eq!(a.reapply(DEV).await.unwrap(), ogh_agent::Applied::default());
    assert_eq!(a.sim_handle(DEV).unwrap().lock().zones, lighting_before);
    let desktop = get(&a, "/profile/active").await["id"].clone();
    let (game, _) = create_game(&a).await;
    let mut active = a.subscribe("/profile/active").unwrap();

    a.set_foreground_executable(Some(r"c:/games/some/GAME.exe"))
        .await;
    let b = next(&mut active).await;
    assert_eq!(b.payload.unwrap().fields["id"], game.as_str());
    assert_eq!(sim_dpi(&a), 3200);
    assert_eq!(a.sim_handle(DEV).unwrap().lock().report_period_ms, 2);
    assert_eq!(get(&a, &format!("/mouse/{DEV}/dpi")).await["value"], 3200);

    // Unknown executable → desktop fallback: the DPI written for the game
    // is reset to the factory default card (active 2400 DPI).
    a.set_foreground_executable(Some(r"C:\Windows\explorer.exe"))
        .await;
    assert_eq!(
        next(&mut active).await.payload.unwrap().fields["id"],
        desktop
    );
    assert_eq!(sim_dpi(&a), 2400);

    // Manual activation, then a persistent (locked) profile wins.
    set(&a, "/profile/active", json!({"id": game})).await;
    assert_eq!(sim_dpi(&a), 3200);
    set(&a, "/profile/persistent", json!({"id": desktop})).await;
    assert_eq!(get(&a, "/profile/active").await["id"], desktop);
    assert_eq!(sim_dpi(&a), 2400);
    ok(&a
        .send(Verb::Remove, "/profile/persistent", &json!({}))
        .await);
    assert_eq!(get(&a, "/profile/persistent").await["id"], "");
}

#[tokio::test]
async fn persistent_features_override_profile() {
    let a = agent().await;
    let (_, _) = create_game(&a).await;
    let slow = set(
        &a,
        "/card",
        json!({"attribute": "MOUSE_SETTINGS",
               "mouseSettings": {"reportRate": {"value": 1000},
                                 "dpiTable": {"levels": [800], "defaultDpi": 800,
                                              "shiftDpi": 800, "activeDpi": 800}}}),
    )
    .await;
    let mut sub = a.subscribe("/profiles/persistent_features").unwrap();
    let pf = set(
        &a,
        "/profiles/persistent_features",
        json!({"features": [{"type": "MOUSE_SETTINGS", "configuringSlots": ["g502hero_mouse_settings"],
                              "devicePrefix": "g502hero"}],
               "assignments": [{"slotId": "g502hero_mouse_settings", "cardId": slow["id"]}]}),
    )
    .await;
    assert_eq!(pf["features"].as_array().unwrap().len(), 1);
    next(&mut sub).await;
    assert_eq!(sim_dpi(&a), 800);
    a.set_foreground_executable(Some(r"C:\Games\Some\game.exe"))
        .await;
    assert_eq!(
        sim_dpi(&a),
        800,
        "locked mouse settings survive the profile switch"
    );
    let pf = ok(&a
        .send(
            Verb::Remove,
            "/profiles/persistent_features",
            &json!({"features": [{"type": "MOUSE_SETTINGS", "devicePrefix": "g502hero"}]}),
        )
        .await);
    assert!(pf["features"].as_array().unwrap().is_empty());
    assert!(pf["assignments"].as_array().unwrap().is_empty());
    assert_eq!(sim_dpi(&a), 3200);
}

/// Assigning a card to a slot locked by a persistent feature (the way G HUB
/// stores "same DPI in every profile") changes the persistent assignment,
/// which the device uses; the profile is left alone.
#[tokio::test]
async fn assignment_to_a_locked_slot_updates_the_persistent_card() {
    let a = agent().await;
    let card = |dpi: u32| {
        json!({"attribute": "MOUSE_SETTINGS",
               "mouseSettings": {"reportRate": {"value": 1000},
                                 "dpiTable": {"levels": [dpi], "defaultDpi": dpi,
                                              "shiftDpi": dpi, "activeDpi": dpi}}})
    };
    let first = set(&a, "/card", card(800)).await;
    set(
        &a,
        "/profiles/persistent_features",
        json!({"features": [{"type": "MOUSE_SETTINGS", "configuringSlots": ["g502hero_mouse_settings"],
                              "devicePrefix": "g502hero"}],
               "assignments": [{"slotId": "g502hero_mouse_settings", "cardId": first["id"]}]}),
    )
    .await;
    assert_eq!(sim_dpi(&a), 800);
    let second = set(&a, "/card", card(1600)).await;
    let active = get(&a, "/profile/active").await["id"].as_str().unwrap().to_owned();
    let profile = set(
        &a,
        "/assignment",
        json!({"profileId": active, "slotId": "g502hero_mouse_settings", "cardId": second["id"]}),
    )
    .await;
    assert!(
        profile["assignments"].as_array().unwrap().iter().all(|x| x["slotId"] != "g502hero_mouse_settings"),
        "the profile is not written: {profile}"
    );
    let pf = get(&a, "/profiles/persistent_features").await;
    let assigned = pf["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["slotId"] == "g502hero_mouse_settings")
        .unwrap()["cardId"]
        .clone();
    assert_eq!(assigned, second["id"]);
    assert_eq!(sim_dpi(&a), 1600, "the device follows the new persistent card");
}

/// F-PRO-07: a disabled application does not switch profiles; enabled
/// again, it does. The desktop application cannot be disabled.
#[tokio::test]
async fn disabled_application_does_not_switch_profiles() {
    let a = agent().await;
    let desktop = get(&a, "/profile/active").await["id"].clone();
    let (game, _) = create_game(&a).await;
    let app = set(&a, "/application/disable", json!({"applicationId": game, "isDisabled": true})).await;
    assert_eq!(app["isDisabled"], true);
    a.set_foreground_executable(Some(r"c:/games/some/GAME.exe")).await;
    assert_eq!(get(&a, "/profile/active").await["id"], desktop, "disabled: stays on desktop");
    set(&a, "/application/disable", json!({"applicationId": game, "isDisabled": false})).await;
    a.set_foreground_executable(Some(r"C:\Windows\explorer.exe")).await;
    a.set_foreground_executable(Some(r"c:/games/some/GAME.exe")).await;
    assert_eq!(get(&a, "/profile/active").await["id"], game.as_str(), "enabled: switches");
    let apps = get(&a, "/applications").await;
    let desk_id = apps["applications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "APPLICATION_NAME_DESKTOP")
        .map(|x| x["applicationId"].as_str().unwrap().to_owned())
        .expect("desktop application");
    let r = a
        .send(Verb::Set, "/application/disable", &json!({"applicationId": desk_id, "isDisabled": true}))
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    let r = a
        .send(Verb::Set, "/application/disable", &json!({"applicationId": "nope", "isDisabled": true}))
        .await;
    assert_eq!(r.code(), ResultCode::NotFound);
}

/// F-CAM-14 / F-DEV-10: a webcam change is kept in a card of the camera
/// instance's slot; a read-only card there is replaced by an editable copy.
#[tokio::test]
async fn webcam_changes_are_kept_in_per_instance_cards() {
    let a = agent().await;
    let sig = "CAMERA.streamcam.1.ABCD0001";
    a.record_camera_setting(sig, "brightness", 140, None);
    a.record_camera_setting(sig, "whiteBalance", 4000, Some(true));
    a.record_camera_setting(sig, "zoom", 150, None);
    a.record_camera_setting(sig, "backlightCompensation", 1, None); // no card holds it
    let pf = get(&a, "/profiles/persistent_features").await;
    let slot_card = |attr: &str| {
        pf["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["slotId"] == format!("{sig}:{attr}"))
            .map(|x| x["cardId"].as_str().unwrap().to_string())
    };
    let image = slot_card("IMAGE_SETTINGS").expect("image slot assigned");
    let crop = slot_card("CROP_SETTINGS").expect("crop slot assigned");
    let r = a.send(Verb::Get, "/cards", &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let cards = r.payload.unwrap().to_value();
    let card = |id: &str| {
        cards["cards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .cloned()
            .expect("card stored")
    };
    let image = card(&image);
    assert_eq!(image["name"], "WEBCAM_IMAGE_MANUAL_ADJUSTMENT");
    assert_eq!(image["deviceSignature"], "CAMERA.streamcam");
    assert_eq!(image["imageSettings"]["brightness"], json!({"value": 140, "mode": "MANUAL"}));
    assert_eq!(image["imageSettings"]["whiteBalance"], json!({"value": 4000, "mode": "AUTO"}));
    assert_eq!(card(&crop)["cropSettings"]["zoom"], json!({"value": 150, "mode": "MANUAL"}));
    // A second change edits the same card (no new card per change).
    a.record_camera_setting(sig, "contrast", 90, None);
    let pf2 = get(&a, "/profiles/persistent_features").await;
    assert_eq!(pf2["assignments"], pf["assignments"]);
    // Removing a card frees the persistent slot that used it.
    let r = a.send(Verb::Remove, "/card", &json!({"id": crop})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let pf3 = get(&a, "/profiles/persistent_features").await;
    assert!(!pf3["assignments"].as_array().unwrap().iter().any(|x| x["cardId"] == crop.as_str()));
}

/// F-CAM-12: G HUB's broadcast mode route (`Webcam.BroadcastMode`, empty
/// when off as the StreamCam answered) and show mode settings, kept per
/// camera; other devices answer NO_SUCH_PATH as in G HUB.
#[tokio::test]
async fn webcam_broadcast_and_show_mode() {
    let a = agent().await;
    let cam = a.add_test_camera(0x0893, "ABCD0001");
    let path = format!("/uvc/{cam}/global/settings");
    let off = get(&a, &path).await;
    assert_eq!(off.get("value"), None, "false is left out: {off}");
    let mut sub = a.subscribe(&path).expect("broadcast mode is subscribable");
    let on = set(&a, &path, json!({"value": true})).await;
    assert_eq!(on["value"], true);
    assert_eq!(next(&mut sub).await.path, path);
    assert_eq!(get(&a, &path).await["value"], true);
    set(&a, &path, json!({"value": false})).await;
    assert_eq!(get(&a, &path).await.get("value"), None);
    assert_eq!(a.get(&format!("/uvc/{DEV}/global/settings")).await.code(), ResultCode::NoSuchPath);

    let show = format!("/uvc/{cam}/showmode/settings");
    let v = set(&a, &show, json!({"zoom": {"value": 150, "mode": "MANUAL"}, "orientation": true, "other": 1})).await;
    assert_eq!(
        (v["deviceId"].as_str(), v["zoom"]["value"].as_i64(), v["orientation"].as_bool()),
        (Some(cam.as_str()), Some(150), Some(true))
    );
    assert_eq!(v.get("other"), None, "only ShowModeSettings members");
    assert_eq!(get(&a, &show).await["zoom"]["value"], 150);
    assert!(a.subscribe("/uvc/showmode/notification").is_ok());
}

/// F-CAM-08, F-CAM-09, F-CAM-11: what a camera model does not have is
/// refused (the StreamCam cannot switch its microphone off; an unknown
/// model has no audio mode nor orientation); field of view and audio mode
/// changes land in the camera's cards like the other settings (F-CAM-14).
#[tokio::test]
async fn webcam_extension_settings() {
    let a = agent().await;
    let streamcam = a.add_test_camera(0x0893, "ABCD0002");
    let other = a.add_test_camera(0x0001, "ABCD0003");
    let r = a.get(&format!("/uvc/{streamcam}/microphone/enable")).await;
    assert_eq!(r.code(), ResultCode::NotSupported);
    for path in [format!("/uvc/{other}/microphone/settings"), format!("/webcam/{other}/orientation")] {
        assert_eq!(a.get(&path).await.code(), ResultCode::NotSupported, "{path}");
    }
    let bad = json!({"webcamMicrophoneSettings": {"audioMode": "SURROUND"}});
    let r = a.send(Verb::Set, &format!("/uvc/{streamcam}/microphone/settings"), &bad).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);

    let sig = "CAMERA.brio.0.ABCD0004";
    a.record_camera_setting(sig, "fov", 78, None);
    a.record_camera_setting(sig, "audioMode", 1, None);
    let pf = get(&a, "/profiles/persistent_features").await;
    let cards = ok(&a.send(Verb::Get, "/cards", &json!({})).await);
    let card = |attr: &str| {
        let id = pf["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["slotId"] == format!("{sig}:{attr}"))
            .map(|x| x["cardId"].clone())
            .expect("slot assigned");
        cards["cards"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().expect("card stored")
    };
    assert_eq!(card("CROP_SETTINGS")["cropSettings"]["fov"], 78);
    let mic = card("WEBCAM_MICROPHONE_SETTINGS");
    assert_eq!(mic["webcamMicrophoneSettings"]["audioMode"], "MONO");
    assert_eq!(mic["name"], "WEBCAM_MICROPHONE_MANUAL_ADJUSTMENT");
}

/// F-CAM-13: G HUB's filters are served as its cards; with one in the
/// camera's `VIDEO_SETTINGS` slot, changes of the controls it sets edit a
/// "CUSTOM" copy of it; taken off, they go back to the image card.
#[tokio::test]
async fn webcam_video_filters() {
    let a = agent().await;
    let cards = ok(&a.send(Verb::Get, "/cards", &json!({})).await);
    let filters: Vec<&str> = cards["cards"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["attribute"] == "VIDEO_SETTINGS")
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(filters, ["BLACK_AND_WHITE", "CARTOON", "SICKNESS", "ZOMBIE"]);
    let bw = "6fc5b9d8-957b-430f-0000-2b020a2fd6fa";
    let one = ok(&a.send(Verb::Get, "/cards", &json!({"ids": [bw]})).await);
    assert_eq!(one["cards"][0]["videoSettings"]["saturation"]["value"], 0);

    let sig = "CAMERA.streamcam.1.ABCD0005";
    let slot = format!("{sig}:VIDEO_SETTINGS");
    set(&a, "/profiles/persistent_features", json!({"assignments": [{"slotId": slot, "cardId": bw}]})).await;
    a.record_camera_setting(sig, "saturation", 30, None);
    a.record_camera_setting(sig, "zoom", 120, None); // not a filter control
    let pf = get(&a, "/profiles/persistent_features").await;
    let slot_card = |pf: &serde_json::Value, slot: &str| {
        pf["assignments"].as_array().unwrap().iter().find(|x| x["slotId"] == slot).map(|x| x["cardId"].clone())
    };
    let custom = slot_card(&pf, &slot).expect("filter slot");
    assert_ne!(custom, bw, "the built-in filter is copied");
    let cards = ok(&a.send(Verb::Get, "/cards", &json!({"ids": [custom]})).await);
    let card = &cards["cards"][0];
    assert_eq!((card["name"].as_str(), card["readOnly"].as_bool()), (Some("CUSTOM"), Some(false)), "{card}");
    assert_eq!(card["videoSettings"]["saturation"]["value"], 30);
    assert_eq!(card["videoSettings"]["contrast"]["value"], 128, "the rest of the filter is kept");
    assert!(slot_card(&pf, &format!("{sig}:CROP_SETTINGS")).is_some());
    assert!(slot_card(&pf, &format!("{sig}:IMAGE_SETTINGS")).is_none());

    // No filter: back to the image card.
    let r = a.send(Verb::Remove, "/profiles/persistent_features", &json!({"assignments": [{"slotId": slot}]})).await;
    assert_eq!(r.code(), ResultCode::Success);
    a.record_camera_setting(sig, "saturation", 90, None);
    let pf = get(&a, "/profiles/persistent_features").await;
    assert!(slot_card(&pf, &slot).is_none());
    assert!(slot_card(&pf, &format!("{sig}:IMAGE_SETTINGS")).is_some());
}

/// F-CAM-18: tint, vibrance and the compensations are kept in G HUB's
/// cards as plain numbers. F-CAM-16: a webcam firmware update is refused.
#[tokio::test]
async fn webcam_pro_settings_and_firmware() {
    let a = agent().await;
    let sig = "CAMERA.webcam_0944.0.ABCD0006";
    a.record_camera_setting(sig, "tint", 60, None);
    a.record_camera_setting(sig, "exposureCompensation", 140, None);
    let pf = get(&a, "/profiles/persistent_features").await;
    let cards = ok(&a.send(Verb::Get, "/cards", &json!({})).await);
    let card = |attr: &str| {
        let id = pf["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["slotId"] == format!("{sig}:{attr}"))
            .map(|x| x["cardId"].clone())
            .expect("slot assigned");
        cards["cards"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().expect("card stored")
    };
    assert_eq!(card("IMAGE_SETTINGS")["imageSettings"]["tint"], 60);
    assert_eq!(card("EXPOSURE_SETTINGS")["exposureSettings"]["exposureCompensation"], 140);

    let cam = a.add_test_camera(0x0944, "ABCD0006");
    let r = a.send(Verb::Set, "/dfu/start", &json!({"entityIds": [cam]})).await;
    assert_eq!(r.code(), ResultCode::NotSupported);
    let r = a.send(Verb::Set, "/dfu/start", &json!({"entityIds": [DEV]})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
}

/// Quit (tray menu): the UI is told to close before the agent stops.
#[tokio::test]
async fn quit_tells_the_ui_then_stops() {
    let a = agent().await;
    let mut sub = a.subscribe("/agent/quit").expect("/agent/quit is subscribable");
    a.request_quit();
    let b = next(&mut sub).await;
    assert_eq!(b.path, "/agent/quit");
    tokio::time::timeout(Duration::from_secs(2), a.quit_requested())
        .await
        .expect("the agent stops after the broadcast");
}

#[tokio::test]
async fn profiles_crud() {
    let a = agent().await;
    let desktop = get(&a, "/profile/active").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut updates = a.subscribe("/profiles/update").unwrap();
    let p = set(
        &a,
        "/profile",
        json!({"name": "Work", "applicationId": desktop}),
    )
    .await;
    assert_eq!(
        p["@type"],
        "type.googleapis.com/logi.protocol.profiles.Profile"
    );
    let id = p["id"].as_str().unwrap().to_owned();
    assert_eq!(p["activeForApplication"], false);
    next(&mut updates).await;
    let long = "x".repeat(65);
    let r = a
        .send(
            Verb::Set,
            "/profile",
            &json!({"name": long, "applicationId": desktop}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    let r = a
        .send(
            Verb::Set,
            "/profile",
            &json!({"name": "x", "applicationId": "nope"}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::NotFound);
    // Activate, then remove: the application falls back to its other profile.
    set(&a, "/profile/active", json!({"id": id})).await;
    assert_eq!(get(&a, "/profile/active").await["id"], id.as_str());
    ok(&a.send(Verb::Remove, "/profile", &json!({"id": id})).await);
    assert_eq!(get(&a, "/profile/active").await["id"], desktop.as_str());
    // The last profile of an application stays.
    let r = a
        .send(Verb::Remove, "/profile", &json!({"id": desktop}))
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
}

#[tokio::test]
async fn applications_crud() {
    let a = agent().await;
    let mut sub = a.subscribe("/applications").unwrap();
    let app = set(&a, "/application", json!({"name": "Game"})).await;
    let id = app["applicationId"].as_str().unwrap().to_owned();
    let b = next(&mut sub).await.payload.unwrap().to_value();
    assert_eq!(b["applications"].as_array().unwrap().len(), 2);
    assert_eq!(
        a.send(Verb::Set, "/application", &json!({"name": ""}))
            .await
            .code(),
        ResultCode::InvalidArg
    );
    let apps = ok(&a
        .send(Verb::Remove, "/application", &json!({"applicationId": id}))
        .await);
    assert_eq!(apps["applications"].as_array().unwrap().len(), 1);
    let desktop = apps["applications"][0]["applicationId"].clone();
    assert_eq!(
        a.send(
            Verb::Remove,
            "/application",
            &json!({"applicationId": desktop})
        )
        .await
        .code(),
        ResultCode::InvalidArg
    );
    assert_eq!(
        get(&a, "/profiles").await["profiles"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn cards_and_assignments() {
    let a = agent().await;
    let all = ok(&a
        .request(Request::new("1", Verb::Get, "/cards").with_payload(Default::default()))
        .await);
    assert_eq!(
        all["@type"],
        "type.googleapis.com/logi.protocol.cards.Card.FilteredCollection"
    );
    let cards = all["cards"].as_array().unwrap();
    assert!(cards
        .iter()
        .any(|c| c["id"] == "9b85425b-8c71-4b15-808c-1204c08b0000"));
    assert!(cards.iter().any(|c| c["name"] == "PRIMARY_CLICK"));
    // Keystroke built-ins are synthesized on demand.
    let f10 = ok(&a
        .send(
            Verb::Get,
            "/cards",
            &json!({"ids": ["0f82f693-5b78-4cf5-867e-014300000000"]}),
        )
        .await);
    assert_eq!(f10["cards"][0]["macro"]["keystroke"]["code"], 67);
    // Filter by attribute.
    let mouse = ok(&a
        .send(Verb::Get, "/cards", &json!({"attribute": "MOUSE_SETTINGS"}))
        .await);
    assert!(mouse["cards"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["attribute"] == "MOUSE_SETTINGS"));

    let mut updated = a.subscribe("/cards/updated").unwrap();
    let mac = set(
        &a,
        "/card",
        json!({"name": "copy", "attribute": "MACRO_PLAYBACK",
               "macro": {"type": "KEYSTROKE", "keystroke": {"code": 6, "modifiers": [224]}}}),
    )
    .await;
    let id = mac["id"].as_str().unwrap().to_owned();
    assert_eq!(
        next(&mut updated).await.payload.unwrap().fields["cards"][0]["id"],
        id.as_str()
    );
    // Invalid cards.
    let six = json!({"attribute": "MOUSE_SETTINGS", "mouseSettings": {"dpiTable":
        {"levels": [400, 800, 1600, 2400, 3200, 6400], "defaultDpi": 400, "shiftDpi": 400, "activeDpi": 400}}});
    assert_eq!(
        a.send(Verb::Set, "/card", &six).await.code(),
        ResultCode::InvalidArg
    );
    let builtin = json!({"id": "0f82f693-5b78-4cf5-867e-020100000000", "attribute": "MACRO_PLAYBACK",
                         "macro": {"type": "MOUSE", "mouse": {"action": "BUTTON", "hidUsage": 2}}});
    assert_eq!(
        a.send(Verb::Set, "/card", &builtin).await.code(),
        ResultCode::InvalidArg
    );
    assert_eq!(
        a.send(Verb::Set, "/card", &json!({"attribute": "MOUSE_SETTINGS"}))
            .await
            .code(),
        ResultCode::InvalidArg
    );
    // Assign / unassign on the active profile (empty profileId).
    let p = set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": id}),
    )
    .await;
    assert!(p["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["cardId"] == id.as_str()));
    let r = a
        .send(
            Verb::Set,
            "/assignment",
            &json!({"slotId": "g502hero_g4_m1", "cardId": "nope"}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::NotFound);
    let p = set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": ""}),
    )
    .await;
    assert!(p["assignments"].as_array().unwrap().is_empty());
    // Built-in cards can be assigned.
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1",
                                  "cardId": "0f82f693-5b78-4cf5-867e-010601000000"}),
    )
    .await;
    // Removing a card unassigns it everywhere (extension).
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g5_m1", "cardId": id}),
    )
    .await;
    ok(&a.send(Verb::Remove, "/card", &json!({"id": id})).await);
    let profiles = get(&a, "/profiles").await;
    assert!(!profiles.to_string().contains(&id));
}

#[tokio::test]
async fn configuration_round_trip() {
    let a = agent().await;
    let c = get(&a, "/configuration").await;
    assert_eq!(
        c["@type"],
        "type.googleapis.com/logi.protocol.application.Configuration"
    );
    // Default: the OS display language (fr-FR on a French desktop).
    assert_eq!(c["language"], ogh_agent::system_language());
    assert_eq!(c["homeLayout"], "grid");
    let mut sub = a.subscribe("/configuration").unwrap();
    let c = set(
        &a,
        "/configuration",
        json!({"language": "fr-FR", "countryOrRegion": "FR"}),
    )
    .await;
    assert_eq!(
        (c["language"].as_str(), c["countryOrRegion"].as_str()),
        (Some("fr-FR"), Some("FR"))
    );
    assert_eq!(
        next(&mut sub).await.payload.unwrap().fields["language"],
        "fr-FR"
    );
    assert_eq!(
        a.send(Verb::Set, "/configuration", &json!({"autolaunch": "yes"}))
            .await
            .code(),
        ResultCode::InvalidArg
    );
}

#[tokio::test]
async fn lighting_state_and_palettes() {
    let a = agent().await;
    let path = format!("/lighting/{DEV}/state");
    let st = get(&a, &path).await;
    assert_eq!(
        st["@type"],
        "type.googleapis.com/logi.protocol.lighting_support.Slots"
    );
    assert!(st["infoMap"]["ZONE_PRIMARY"].is_object());
    let st = set(
        &a,
        &path,
        json!({"effects": [{"id": "FIXED", "zoneType": "ZONE_PRIMARY",
                            "fixedParams": {"color": {"hex": "#00d0ff"}}}]}),
    )
    .await;
    assert_eq!(
        rgb(&st["infoMap"]["ZONE_PRIMARY"]["zoneColor"]),
        [0, 0xd0, 0xff]
    );
    let st = set(
        &a,
        &path,
        json!({"infoMap": {"ZONE_BRANDING": {"zoneColor": {"hex": "#ff0000"}}}}),
    )
    .await;
    assert_eq!(
        rgb(&st["infoMap"]["ZONE_BRANDING"]["zoneColor"]),
        [0xff, 0, 0]
    );
    let bad = json!({"effects": [{"id": "FIXED", "zoneType": "ZONE_NOPE"}]});
    assert_eq!(
        a.send(Verb::Set, &path, &bad).await.code(),
        ResultCode::InvalidArg
    );

    for name in ["gsignature", "vibrant", "pastel", "mono"] {
        let p = get(&a, &format!("/lighting/palette/{name}")).await;
        assert!(!p["colors"].as_array().unwrap().is_empty(), "{name}");
    }
    assert!(get(&a, "/lighting/palette/custom").await["colors"]
        .as_array()
        .unwrap()
        .is_empty());
    let mut sub = a.subscribe("/lighting/palette/custom").unwrap();
    set(
        &a,
        "/lighting/palette/custom",
        json!({"colors": [{"hex": "#123456"}]}),
    )
    .await;
    next(&mut sub).await;
    assert_eq!(
        get(&a, "/lighting/palette/custom").await["colors"][0]["hex"],
        "#123456"
    );

    assert_eq!(
        get(&a, "/lighting/turn_off_for_inactivity").await["enabled"],
        false
    );
    let e = set(
        &a,
        "/lighting/turn_off_for_inactivity",
        json!({"enabled": true}),
    )
    .await;
    assert_eq!(e["@type"], "type.googleapis.com/logi.protocol.util.Enable");
    assert_eq!(
        get(&a, "/lighting/turn_off_for_inactivity").await["enabled"],
        true
    );
}

#[tokio::test]
async fn profile_lighting_card_is_applied() {
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#112233"}}},
            {"id": "OFF", "zoneType": "ZONE_BRANDING"}]}}),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]}),
    )
    .await;
    let applied = a.reapply(DEV).await.unwrap();
    assert_eq!(applied.zones, 2);
    let st = get(&a, &format!("/lighting/{DEV}/state")).await;
    assert_eq!(
        rgb(&st["infoMap"]["ZONE_PRIMARY"]["zoneColor"]),
        [0x11, 0x22, 0x33]
    );
    assert_eq!(rgb(&st["infoMap"]["ZONE_BRANDING"]["zoneColor"]), [0, 0, 0]);
}

#[tokio::test]
async fn onboard_profiles() {
    let a = agent().await;
    let dir = get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await;
    assert_eq!(
        dir["@type"],
        "type.googleapis.com/logi.protocol.onboard_profiles.ProfileDirectory"
    );
    let entries = dir["directoryEntries"].as_array().unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0]["onboardSlotId"], "PROFILE_1");
    assert_eq!(
        entries[0]["mouseSettings"]["dpiTable"]["levels"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let path = format!("/onboard_profiles/{DEV}/active_profile");
    assert_eq!(get(&a, &path).await["onboardSlotId"], "PROFILE_1");
    assert_eq!(
        set(&a, &path, json!({"onboardSlotId": "PROFILE_2"})).await["onboardSlotId"],
        "PROFILE_2"
    );
    assert_eq!(
        a.send(Verb::Set, &path, &json!({"onboardSlotId": "X"}))
            .await
            .code(),
        ResultCode::InvalidArg
    );

    let mode = format!("/onboard_profiles/{DEV}/onboard_mode");
    assert_eq!(get(&a, &mode).await["onboardMode"], false);
    let mut sub = a.subscribe(&mode).unwrap();
    set(&a, &mode, json!({"onboardMode": true})).await;
    assert_eq!(
        next(&mut sub).await.payload.unwrap().fields["onboardMode"],
        true
    );
    assert_eq!(a.sim_handle(DEV).unwrap().lock().onboard_mode, 1);
    assert_eq!(
        get(&a, "/devices/list").await["deviceInfos"][0]["onboardMode"],
        true
    );
    // In onboard mode the profile is not pushed.
    assert_eq!(a.reapply(DEV).await.unwrap(), ogh_agent::Applied::default());
    set(&a, &mode, json!({"enabled": false})).await;
    assert_eq!(a.sim_handle(DEV).unwrap().lock().onboard_mode, 2);
}

#[tokio::test]
async fn misc_static_paths() {
    let a = agent().await;
    assert_eq!(get(&a, "/updates/status").await["state"], "NO_UPDATES");
    assert_eq!(
        get(&a, "/feature_flags").await,
        json!({"@type": "type.googleapis.com/logi.protocol.application.FeatureFlags"})
    );
    // SUBSCRIBE through request() validates the path only.
    let r = a
        .request(Request::new("9", Verb::Subscribe, "/profile/active"))
        .await;
    assert_eq!((r.code(), r.msg_id.as_str()), (ResultCode::Success, "9"));
    assert_eq!(
        a.request(Request::new("9", Verb::Subscribe, "/devices/list"))
            .await
            .code(),
        ResultCode::NoSuchPath
    );
    // Direct DPI (extension) with snapping.
    let d = set(&a, &format!("/mouse/{DEV}/dpi"), json!({"value": 1234})).await;
    assert_eq!(d["value"], 1250);
    assert_eq!(sim_dpi(&a), 1250);
}

#[tokio::test]
async fn settings_persist_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || AgentConfig {
        store: StoreLocation::File(dir.path().join("settings.db")),
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg()).await.unwrap();
    set(&a, "/application", json!({"name": "Persisted"})).await;
    set(&a, "/configuration", json!({"language": "de-DE"})).await;
    a.shutdown().await;
    drop(a);
    let b = Agent::start(cfg()).await.unwrap();
    let apps = get(&b, "/applications").await;
    assert!(apps.to_string().contains("Persisted"));
    assert_eq!(get(&b, "/configuration").await["language"], "de-DE");
    assert_eq!(
        get(&b, "/profiles").await["profiles"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    b.shutdown().await;
}

/// F-ASG-24 and F-MAC-12: command category colours (SET
/// `/application/category_color`) and a macro's colour are kept across a
/// restart.
#[tokio::test]
async fn category_and_macro_colors_persist() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || AgentConfig {
        store: StoreLocation::File(dir.path().join("settings.db")),
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg()).await.unwrap();
    let (game, _) = create_game(&a).await;
    let path = "/application/category_color";
    set(&a, path, json!({"applicationId": game, "categoryName": "Combat", "color": {"hex": "#FF0000"}})).await;
    set(&a, path, json!({"applicationId": game, "categoryName": "Build", "color": {"hex": "#00ff00"}})).await;
    let app = set(&a, path, json!({"applicationId": game, "categoryName": "Build", "color": null})).await;
    assert_eq!(app["categoryColors"], json!([{"tag": "Combat", "hex": "#ff0000"}]));
    for bad in [
        json!({"applicationId": game, "categoryName": "Combat", "color": {"hex": "red"}}),
        json!({"applicationId": game, "categoryName": " ", "color": null}),
    ] {
        assert_eq!(a.send(Verb::Set, path, &bad).await.code(), ResultCode::InvalidArg);
    }
    let r = a.send(Verb::Set, path, &json!({"applicationId": "nope", "categoryName": "x"})).await;
    assert_eq!(r.code(), ResultCode::NotFound);
    let card = json!({
        "id": "6d61630a-0000-4000-8000-0000000000c0",
        "name": "Coloured",
        "attribute": "MACRO_PLAYBACK",
        "applicationId": game,
        "macro": {"type": "SEQUENCE", "name": "Coloured", "color": {"hex": "#00a9e0"}, "sequence": {}},
    });
    set(&a, "/card", card).await;
    a.shutdown().await;
    drop(a);

    let b = Agent::start(cfg()).await.unwrap();
    let apps = get(&b, "/applications").await;
    let app = apps["applications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["applicationId"] == game.as_str())
        .expect("game kept")
        .clone();
    assert_eq!(app["categoryColors"], json!([{"tag": "Combat", "hex": "#ff0000"}]));
    let cards = ok(&b.send(Verb::Get, "/cards", &json!({})).await).to_string();
    assert!(cards.contains("\"#00a9e0\""), "macro colour kept: {cards}");
    b.shutdown().await;
}

#[test]
fn background_agent_for_non_tokio_hosts() {
    let a = Agent::start_in_background(AgentConfig::simulated()).unwrap();
    let r = a.request_blocking(Request::new("1", Verb::Get, "/devices/list"));
    assert_eq!(r.code(), ResultCode::Success);
    assert_eq!(r.msg_id, "1");
}

/// F-DEV-03: the UI's last menu per model is kept in the configuration
/// (Open G HUB member `activeDeviceMenu`, merged with later changes).
#[tokio::test]
async fn configuration_keeps_ui_members() {
    let a = agent().await;
    let menus = json!({"g502_hero": "LIGHTING", "streamcam": "CAMERA"});
    let r = a.send(Verb::Set, "/configuration", &json!({"activeDeviceMenu": menus})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let r = a.send(Verb::Set, "/configuration", &json!({"homeLayout": "list"})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let c = get(&a, "/configuration").await;
    assert_eq!(c["activeDeviceMenu"], menus);
    assert_eq!(c["homeLayout"], "list");
}

/// F-DEV-09: `/devices/<id>/persistent_data` keeps G HUB's per-device
/// members (`{name: {value}}`), merges each SET, broadcasts it, and finds
/// them again when the device comes back (kept by device signature).
#[tokio::test]
async fn device_persistent_data_is_merged_broadcast_and_kept() {
    let a = agent().await;
    let path = format!("/devices/{DEV}/persistent_data");
    let mut sub = a.subscribe(&path).unwrap();
    let r = a.send(Verb::Set, &path, &json!({"fkcOnboardingShown": {"value": true}})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let b = next(&mut sub).await.payload.unwrap().to_value();
    assert_eq!(b["fkcOnboardingShown"]["value"], true);
    let r = a.send(Verb::Set, &path, &json!({"preferredImage": {"value": "white"}})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let d = get(&a, &path).await;
    assert_eq!(d["fkcOnboardingShown"]["value"], true, "merged, not replaced");
    assert_eq!(d["preferredImage"]["value"], "white");

    a.detach_device(DEV).unwrap();
    a.attach_simulated_g502().await.unwrap();
    let d = get(&a, &path).await;
    assert_eq!(d["preferredImage"]["value"], "white", "kept across reconnection");
    // Unknown device: the agent's convention for per-device paths.
    let r = a.send(Verb::Get, "/devices/nope/persistent_data", &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
}

/// F-PRO-04: "scan now" adds the games of a Steam library with a default
/// profile each, broadcasts the applications, and a second scan adds nothing.
#[tokio::test]
async fn applications_scan_adds_installed_games_once() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("steamapps")).unwrap();
    std::fs::write(
        root.path().join("steamapps/appmanifest_1145360.acf"),
        "\"AppState\"\n{\n\"appid\"\t\"1145360\"\n\"name\"\t\"Hades\"\n\"installdir\"\t\"Hades\"\n}",
    )
    .unwrap();
    let cfg = AgentConfig {
        scan_roots: Some(ogh_agent::app_scan::ScanRoots { steam: vec![root.path().into()], ..Default::default() }),
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg).await.unwrap();
    let before = get(&a, "/applications").await["applications"].as_array().unwrap().len();
    let mut sub = a.subscribe("/applications").unwrap();
    let r = a.send(Verb::Set, "/applications/scan", &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let apps = next(&mut sub).await.payload.unwrap().to_value();
    let hades = apps["applications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "Hades")
        .expect("Hades added")
        .clone();
    assert_eq!(hades["isInstalled"], true);
    assert!(hades["applicationFolder"].as_str().unwrap().ends_with("Hades"));
    let profiles = get(&a, "/profiles").await;
    assert!(profiles["profiles"].as_array().unwrap().iter().any(|p| p["applicationId"] == hades["applicationId"]));

    let r = a.send(Verb::Set, "/applications/scan", &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let after = get(&a, "/applications").await["applications"].as_array().unwrap().len();
    assert_eq!(after, before + 1, "a second scan adds nothing");
}

/// F-ASG-15: a wheel up / down slot refuses what G HUB refuses (a DPI
/// action, a macro) and takes a key or a wheel action.
#[tokio::test]
async fn scroll_slots_refuse_dpi_and_macros() {
    const DPI_UP: &str = "0f82f693-5b78-4cf5-867e-040100000000";
    const WHEEL_UP: &str = "0f82f693-5b78-4cf5-867e-040900000000";
    const KEY_A: &str = "0f82f693-5b78-4cf5-867e-010400000000";
    let a = agent().await;
    let slot = "g502hero_scroll_up_m1";
    let r = a.send(Verb::Set, "/assignment", &json!({"slotId": slot, "cardId": DPI_UP})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    for ok in [KEY_A, WHEEL_UP] {
        let r = a.send(Verb::Set, "/assignment", &json!({"slotId": slot, "cardId": ok})).await;
        assert_eq!(r.code(), ResultCode::Success, "{ok}");
    }
    // Any card elsewhere.
    let r = a.send(Verb::Set, "/assignment", &json!({"slotId": "g502hero_g4_m1", "cardId": DPI_UP})).await;
    assert_eq!(r.code(), ResultCode::Success);
}

/// F-MAC-17: the agent marks a macro onboardable like G HUB: a played-once
/// sequence of keys, clicks and delays is, a repeat-while-held one or one
/// with a text step is not (whatever the client sent).
#[tokio::test]
async fn macros_are_marked_onboardable_by_the_agent() {
    let a = agent().await;
    let key = |usage: &str, down: bool| json!({"keyboard": {"hidUsage": usage, "isDown": down}});
    let card = |id: &str, seq: Value| {
        json!({"id": id, "name": id, "attribute": "MACRO_PLAYBACK",
               "macro": {"type": "SEQUENCE", "name": id, "onboardable": true, "sequence": seq}})
    };
    let simple = set(&a, "/card", card("m-simple", json!({"useSimpleActions": true, "simpleSequence": {"components": [
        key("4", true), {"delay": {"durationMs": 20}}, key("4", false),
        {"mouseMacro": {"action": "BUTTON", "hidUsage": 1}, "type": "MOUSE"}]}}))).await;
    assert_eq!(simple["macro"]["onboardable"], true);
    let repeat = set(&a, "/card", card("m-repeat", json!({"useRepeatActions": true, "heldSequence": {"components": [
        key("4", true), key("4", false)]}}))).await;
    assert_ne!(repeat["macro"]["onboardable"], true);
    let text = set(&a, "/card", card("m-text", json!({"useSimpleActions": true, "simpleSequence": {"components": [
        {"textBlock": {"text": "gg"}}]}}))).await;
    assert_ne!(text["macro"]["onboardable"], true);
}

/// F-DPI-08/09: "DPI always on" drives the G502's DPI LEDs (0x1300 NV
/// config, simulated as read on the real mouse): off by default, as G HUB
/// answers (`util.Enable` without `enabled`).
#[tokio::test]
async fn dpi_always_on_drives_the_dpi_leds() {
    let a = agent().await;
    let list = get(&a, "/devices/list").await;
    let g502 = list["deviceInfos"].as_array().unwrap().iter().find(|d| d["id"] == DEV).unwrap();
    assert_eq!(g502["capabilities"]["dpiLighting"], true, "the UI shows the switch from this");
    let path = format!("/mouse/{DEV}/dpi_always_on");
    assert_eq!(get(&a, &path).await.get("enabled"), None);
    assert_eq!(set(&a, &path, json!({"enabled": true})).await["enabled"], true);
    assert_eq!(get(&a, &path).await["enabled"], true);
    assert_eq!(set(&a, &path, json!({"enabled": false})).await.get("enabled"), None);
    assert_eq!(get(&a, &path).await.get("enabled"), None);
}

/// F-TRY-05: after the system resumes, the active profile is applied again
/// (the mouse may have come back with its firmware state).
#[tokio::test]
async fn resume_applies_the_profile_again() {
    let a = agent().await;
    let (game, _) = create_game(&a).await;
    set(&a, "/profile/active", json!({"id": game})).await;
    assert_eq!(sim_dpi(&a), 3200);
    // Asleep: the mouse lost its state.
    a.sim_handle(DEV).unwrap().lock().dpi = 800;
    a.resumed();
    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    while sim_dpi(&a) != 3200 {
        assert!(std::time::Instant::now() < deadline, "profile not applied again after resume");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// F-LUA-05: `GET /script/documentation {language}` answers the path of
/// the Lua API documentation, written next to the settings.
#[tokio::test]
async fn script_documentation_is_served_as_a_local_file() {
    let dir = tempfile::tempdir().unwrap();
    let a = Agent::start(AgentConfig {
        store: StoreLocation::File(dir.path().join("settings.db")),
        ..AgentConfig::simulated()
    })
    .await
    .unwrap();
    let r = ok(&a.send(Verb::Get, "/script/documentation", &json!({"language": "fr_FR"})).await);
    let path = std::path::PathBuf::from(r["localPath"].as_str().unwrap());
    // macOS: the temp dir is reached through /var → /private/var.
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    assert_eq!(canon(&path), canon(&dir.path().join("docs").join("lua-api.md")));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("OnEvent"), "{text}");
    // Asked again: same file.
    let again = ok(&a.send(Verb::Get, "/script/documentation", &json!({})).await);
    assert_eq!(again["localPath"], r["localPath"]);
    a.shutdown().await;
}

/// F-UPD-04: the notes of the running version are unread until marked
/// so, then stay read across restarts.
#[tokio::test]
async fn release_notes_are_shown_until_seen() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || AgentConfig {
        store: StoreLocation::File(dir.path().join("settings.db")),
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg()).await.unwrap();
    let notes = get(&a, "/resources/release_notes").await;
    assert_eq!(notes["seen"], false);
    assert_eq!(notes["version"], env!("CARGO_PKG_VERSION"));
    assert!(notes["content"].as_str().unwrap().starts_with("- "), "{notes}");
    // No `seen`: refused.
    let r = a.send(Verb::Set, "/resources/release_notes", &json!({})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);
    assert_eq!(set(&a, "/resources/release_notes", json!({"seen": true})).await["seen"], true);
    a.shutdown().await;
    drop(a);
    let b = Agent::start(cfg()).await.unwrap();
    assert_eq!(get(&b, "/resources/release_notes").await["seen"], true);
    b.shutdown().await;
}

/// F-BAT-08: `/devices/<id>/donotdisturb_state` is a headset's state
/// (`isDonotdisturbEnabled`); the simulated mouse has none: `NO_SUCH_PATH`,
/// and an unknown device is refused as usual.
#[tokio::test]
async fn do_not_disturb_is_not_a_mouse_state() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    for verb in [Verb::Get, Verb::Set] {
        let r = a.send(verb, "/devices/dev00000000/donotdisturb_state", &json!({"isDonotdisturbEnabled": true})).await;
        assert_eq!(r.code(), ResultCode::NoSuchPath, "{:?}", r.result);
    }
    let r = a.send(Verb::Get, "/devices/nope/donotdisturb_state", &json!({})).await;
    assert_ne!(r.code(), ResultCode::Success, "{:?}", r.result);
    a.shutdown().await;
}

/// F-INT-07: no integration runs in Open G HUB: the active instances and
/// the states answer G HUB's empty messages; `states` without payload is
/// G HUB's `INVALID_ARG` (corpus).
#[tokio::test]
async fn integration_instances_and_states_are_empty() {
    let a = agent().await;
    let v = get(&a, "/api/v1/integrations/active/instances").await;
    assert_eq!(v, json!({"@type": "type.googleapis.com/logi.protocol.integrations.ActiveIntegrations"}));
    let r = a.get("/api/v1/integrations/states").await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(r.result.unwrap().what, "Wrong payload format!");
    let r = a.send(Verb::Get, "/api/v1/integrations/states", &json!({"guids": ["3776b8da1238dc5"]})).await;
    assert_eq!(
        ok(&r),
        json!({"@type": "type.googleapis.com/logi.protocol.integrations.IntegrationStates"})
    );
}

/// F-PRO-18: every unified-profiles path of G HUB's renderer answers
/// `NO_SUCH_PATH` with G HUB's wording, whatever the verb (corpus
/// `get__unified_profiles__*`, G HUB 2025.3).
#[tokio::test]
async fn unified_profiles_answer_no_such_path() {
    let a = agent().await;
    for path in ogh_agent::UNIFIED_PROFILES_PATHS {
        for verb in [Verb::Get, Verb::Set, Verb::Remove, Verb::Subscribe] {
            let r = a.send(verb.clone(), path, &json!({"activityId": "x"})).await;
            assert_eq!(r.code(), ResultCode::NoSuchPath, "{verb} {path}");
            assert_eq!(r.result.unwrap().what, format!("message path '{path}' not found."));
        }
        assert!(!ogh_agent::is_subscribable(path));
    }
    a.shutdown().await;
}

/// F-PRO-20: `/iprofile/<id>/imported_profile` is subscribe-only, like
/// G HUB's renderer uses it, and only for a device with the
/// `iprofileDatasyncSupport` capability: the G502 (without it) and an
/// unknown device answer `NO_SUCH_PATH`.
#[tokio::test]
async fn iprofile_needs_data_sync() {
    let a = agent().await;
    assert!(ogh_agent::is_subscribable("/iprofile/%(id)s/imported_profile"));
    let path = format!("/iprofile/{DEV}/imported_profile");
    let r = a.request(Request::new("1", Verb::Subscribe, &path)).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.request(Request::new("2", Verb::Subscribe, "/iprofile/dev99999999/imported_profile")).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.get(&path).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "subscribe only");
    a.shutdown().await;
}

/// F-CRA-01: a restarted agent reports the crash once, until the UI has
/// acknowledged it; a normal start reports nothing.
#[tokio::test]
async fn crash_report_until_acknowledged() {
    let plain = ogh_agent::Agent::start(ogh_agent::AgentConfig::simulated()).await.unwrap();
    let r = plain.get("/agent/crash").await;
    assert_eq!(r.code(), ogh_protocol::ResultCode::Success);
    assert_eq!(r.payload.unwrap().to_value()["referenceId"], serde_json::Value::Null);
    plain.shutdown().await;

    let a = ogh_agent::Agent::start(ogh_agent::AgentConfig {
        crash_times: vec![1_764_000_000, 1_764_000_100],
        ..ogh_agent::AgentConfig::simulated()
    })
    .await
    .unwrap();
    let v = a.get("/agent/crash").await.payload.unwrap().to_value();
    assert_eq!(v["referenceId"], "A-69248164");
    assert_eq!((v["time"].as_u64(), v["count"].as_u64()), (Some(1_764_000_100), Some(2)));
    // Read again: still there (a second UI window would show it too).
    assert_eq!(a.get("/agent/crash").await.payload.unwrap().to_value()["referenceId"], "A-69248164");
    let r = a.send(ogh_protocol::Verb::Set, "/agent/crash", &serde_json::json!({})).await;
    assert_eq!(r.code(), ogh_protocol::ResultCode::Success);
    assert_eq!(a.get("/agent/crash").await.payload.unwrap().to_value()["referenceId"], serde_json::Value::Null);
    a.shutdown().await;
}

/// F-UPD-01/02: a release feed (here a file) is read, the newest stable
/// release newer than this build is offered, with its notes; a test build
/// is not an installed copy, so it cannot install it (`NOT_SUPPORTED`).
/// The channel and the periodic check are settings.
#[tokio::test]
async fn updates_from_the_release_feed() {
    let dir = tempfile::tempdir().unwrap();
    let pkg = if cfg!(windows) { "OpenGHUB-setup.exe" } else { "OpenGHUB-linux-x86_64.tar.gz" };
    let feed = dir.path().join("releases.json");
    std::fs::write(
        &feed,
        json!([
            {"tag_name": "v99.0.0-beta.1", "prerelease": true, "body": "beta", "assets": []},
            {"tag_name": "v98.1.0", "body": "Nouveautés", "assets": [
                {"name": pkg, "browser_download_url": "file:///nonexistent"},
                {"name": "SHA256SUMS", "browser_download_url": "file:///nonexistent"}]},
            {"tag_name": "v0.0.1", "assets": []}
        ])
        .to_string(),
    )
    .unwrap();
    let a = Agent::start(AgentConfig {
        update_feed: Some(format!("file://{}", feed.display())),
        ..AgentConfig::simulated()
    })
    .await
    .unwrap();
    assert_eq!(get(&a, "/updates/status").await["state"], "NO_UPDATES");
    let s = set(&a, "/updates/check_now", json!({})).await;
    assert_eq!(s["version"], "98.1.0");
    assert_eq!(s["notes"], "Nouveautés");
    assert_eq!(s["currentVersion"], env!("CARGO_PKG_VERSION"));
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        assert_eq!(s["state"], "NOT_SUPPORTED", "a test build is not an installed copy: {s}");
    }
    assert_eq!(get(&a, "/updates/channel").await["name"], "stable");
    set(&a, "/updates/channel", json!({"name": "beta"})).await;
    assert_eq!(set(&a, "/updates/check_now", json!({})).await["version"], "99.0.0-beta.1");
    let p = get(&a, "/updates/periodic_check").await;
    assert_eq!((p["checkPeriodically"].clone(), p["intervalInSeconds"].clone()), (json!(true), json!(86400)));
    let none = a.send(Verb::Set, "/updates/install", &json!({})).await;
    assert!(!none.code().is_success(), "nothing downloaded");
}
