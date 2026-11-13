//! Parses envelopes captured from the live G HUB agent.

use ogh_protocol::{Response, ResultCode, ServerMessage, TypeUrl, Verb};

const RESPONSES: &str = include_str!("fixtures/responses.json");

#[test]
fn captured_responses_parse_and_round_trip() {
    let raw: Vec<serde_json::Value> = serde_json::from_str(RESPONSES).unwrap();
    assert!(raw.len() >= 5);
    for v in raw {
        let resp: Response = serde_json::from_value(v.clone()).unwrap();
        let back = serde_json::to_value(&resp).unwrap();
        assert_eq!(back, v, "round trip of {}", resp.path);
    }
}

#[test]
fn captured_codes_and_types() {
    let raw: Vec<Response> = serde_json::from_str(RESPONSES).unwrap();
    let greeting = &raw[0];
    assert!(matches!(
        ServerMessage::from(greeting.clone()),
        ServerMessage::Options(_)
    ));
    let nsp = raw
        .iter()
        .find(|r| r.code() == ResultCode::NoSuchPath)
        .unwrap();
    assert!(nsp.payload.is_none());
    assert_eq!(
        nsp.result.as_ref().unwrap().what,
        format!("message path '{}' not found.", nsp.path)
    );
    let active = raw.iter().find(|r| r.path == "/profile/active").unwrap();
    assert_eq!(active.verb, Verb::Get);
    let payload = active.payload.as_ref().unwrap();
    assert_eq!(
        payload.parsed_type(),
        Some(TypeUrl::logi("profiles", "ProfileId"))
    );
    assert!(raw.iter().any(|r| r.code() == ResultCode::InvalidArg));
}
