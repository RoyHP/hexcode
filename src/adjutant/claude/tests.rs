use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use serde_json::{Value, json};

use super::{
    super::standin::{Asked, Reply, Standin, block},
    *,
};

fn question(model: &'static str) -> Question {
    Question {
        model,
        rules: "The rules".into(),
        orders: "The orders".into(),
        about: "A mail".into(),
        schema: json!({ "type": "object" }),
        most: 1_000,
        usual: 100,
    }
}

fn claude(server: &Standin) -> Claude {
    Claude::new(&server.url, &Secret::new("sk-ant-test\n")).unwrap()
}

/// An answer as it is streamed, in pieces.
pub fn streamed(model: &str, pieces: &[&str], stop: &str, usage: (u64, u64)) -> Reply {
    let mut events = vec![
        json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant",
                "model": model, "content": [], "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": usage.0, "output_tokens": 1 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
    ];
    for piece in pieces {
        events.push(json!({ "type": "content_block_delta", "index": 0,
                            "delta": { "type": "text_delta", "text": piece } }));
    }
    events.push(json!({ "type": "content_block_stop", "index": 0 }));
    events.push(
        json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null },
                        "usage": { "input_tokens": usage.0, "output_tokens": usage.1 } }),
    );
    events.push(json!({ "type": "message_stop" }));
    let body: String = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect();
    let mut reply = Reply::new(200, body).header("content-type", "text/event-stream");
    reply.between = Some(("\n\n", Duration::from_millis(1)));
    reply
}

fn ask(server: &Standin, model: &'static str) -> (Vec<String>, Answered) {
    let mut seen = Vec::new();
    let answered = block(claude(server).ask(&question(model), |text| seen.push(text.to_owned())));
    (seen, answered)
}

#[test]
fn a_question_goes_out_as_it_should_and_the_answer_is_heard_as_it_is_written() {
    let server = Standin::new(|_| streamed(WRITER, &["{\"a\":", "1}"], "end_turn", (1_000, 100)));
    let (seen, answered) = ask(&server, WRITER);
    assert_eq!(seen, ["{\"a\":", "{\"a\":1}"]);
    assert_eq!(
        answered,
        Answered {
            text: Ok("{\"a\":1}".into()),
            cost: 3_000
        }
    );

    let asked = &server.asked()[0];
    assert!(asked.is("POST", "/v1/messages"));
    assert_eq!(asked.header("authorization"), "Bearer sk-ant-test");
    assert!(asked.header("anthropic-beta").contains(FALLBACK));
    let sent = asked.json();
    assert_eq!(
        (&sent["model"], &sent["fallbacks"]),
        (&json!(WRITER), &json!("default"))
    );
    assert_eq!(sent["output_config"]["effort"], "medium");
    assert_eq!(
        sent["output_config"]["format"],
        json!({ "type": "json_schema", "schema": { "type": "object" } })
    );
    // The rules and the orders are what is cached, and there are no tools.
    assert_eq!(
        sent["system"][0],
        json!({ "type": "text", "text": "The rules" })
    );
    assert_eq!(sent["system"][1]["text"], "The orders");
    assert_eq!(sent["system"][1]["cache_control"]["type"], "ephemeral");
    for absent in [
        "tools",
        "tool_choice",
        "temperature",
        "thinking",
        "mcp_servers",
    ] {
        assert!(sent.get(absent).is_none(), "{absent}");
    }

    let server = Standin::new(|_| streamed(SORTER, &["{}"], "end_turn", (10_000, 100)));
    assert_eq!(ask(&server, SORTER).1.cost, 1_050);
    let asked = &server.asked()[0];
    assert!(asked.json().get("fallbacks").is_none() && asked.header("anthropic-beta").is_empty());
    assert_eq!(asked.json()["output_config"]["effort"], "low");
}

#[test]
fn an_answer_that_did_not_end_well_is_none_and_is_paid_for() {
    for (stop, ended) in [
        ("refusal", Ended::Declined),
        ("max_tokens", Ended::TooLong),
        ("schema_enforcement_failed", Ended::Shapeless),
        ("tool_use", Ended::Shapeless),
        ("something_new", Ended::Shapeless),
    ] {
        let server = Standin::new(move |_| streamed(WRITER, &["{\"a\":1}"], stop, (1_000, 100)));
        let (_, answered) = ask(&server, WRITER);
        assert_eq!(
            answered,
            Answered {
                text: Err(ended),
                cost: 3_000
            },
            "{stop}"
        );
        assert!(!ended.passing() && !ended.is_general());
    }
}

#[test]
fn an_answer_that_breaks_off_is_none_and_what_there_was_is_counted() {
    // In the middle, and with an error in place of the rest.
    let server =
        Standin::new(|_| streamed(WRITER, &["{", "}"], "end_turn", (1_000, 100)).breaks_off(560));
    let (_, answered) = ask(&server, WRITER);
    assert_eq!(answered.text, Err(Ended::Lost));
    assert!(answered.cost >= 2_000);
    let server = Standin::new(|_| {
        let mut reply = streamed(WRITER, &["{"], "end_turn", (1_000, 100));
        let body = String::from_utf8(reply.body).unwrap();
        let kept: Vec<_> = body.split_inclusive("\n\n").take(3).collect();
        let error = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"dana@example.com\"}}\n\n";
        reply.body = (kept.concat() + error).into_bytes();
        reply
    });
    let (_, answered) = ask(&server, WRITER);
    assert_eq!(answered.text, Err(Ended::Lost));
    assert!(answered.cost >= 2_000);
    // Never answered at all: what was sent is counted, and what is usual to come.
    let server = Standin::new(|_| Reply::new(0, ""));
    let (_, answered) = ask(&server, WRITER);
    assert_eq!(answered.text, Err(Ended::Lost));
    assert!(answered.cost > 0);
    assert_eq!(server.asked().len(), 1);
    // Very much of it had come: that is more than usual.
    let usual = answered.cost;
    let piece = "x".repeat(1_000);
    let server = Standin::new(move |_| {
        let reply = streamed(WRITER, &[&*piece; 100], "end_turn", (1_000, 100));
        let end = reply.body.len() - 700;
        reply.breaks_off(end)
    });
    let (_, answered) = ask(&server, WRITER);
    assert_eq!(answered.text, Err(Ended::Lost));
    assert!(answered.cost > usual * 5, "{} {usual}", answered.cost);
    // Nobody there: nothing was asked, and nothing is paid.
    let port = server.port;
    drop(server);
    std::thread::sleep(Duration::from_millis(50));
    let nobody = Claude::new(&format!("http://127.0.0.1:{port}"), &Secret::new("k")).unwrap();
    let answered = block(nobody.ask(&question(WRITER), |_| ()));
    assert_eq!(answered, nothing(Ended::Offline));
}

#[test]
fn what_went_wrong_is_told_apart() {
    let error = |status: u16, kind: &str| {
        let body = json!({ "type": "error", "error": { "type": kind, "message": "about dana@example.com" } });
        let server =
            Standin::new(move |_| Reply::new(status, body.to_string()).header("retry-after", "0"));
        let answered = ask(&server, WRITER).1;
        assert_eq!(answered.cost, 0);
        answered.text.unwrap_err()
    };
    assert_eq!(error(401, "authentication_error"), Ended::Key);
    assert_eq!(error(402, "billing_error"), Ended::Money);
    assert_eq!(error(403, "permission_error"), Ended::NotAllowed);
    assert_eq!(error(404, "not_found_error"), Ended::NotAllowed);
    assert_eq!(error(400, "invalid_request_error"), Ended::Fault(400));
    assert!(matches!(error(429, "rate_limit_error"), Ended::Busy(_)));
    assert!(matches!(error(529, "overloaded_error"), Ended::Busy(_)));
    assert_eq!(error(500, "api_error"), Ended::Fault(500));
    let rubbish = Standin::new(|_| Reply::new(200, "<html>").header("content-type", "text/html"));
    assert!(ask(&rubbish, WRITER).1.text.is_err());
    let gone = Standin::new(|_| Reply::new(200, ""));
    let claude = claude(&gone);
    drop(gone);
    assert_eq!(
        block(claude.ask(&question(WRITER), |_| ())).text,
        Err(Ended::Offline)
    );
}

#[test]
fn a_key_is_tried_without_asking_a_model_anything() {
    let server = Standin::new(|asked| {
        let id = asked.path.rsplit('/').next().unwrap().to_owned();
        Reply::json(
            json!({ "type": "model", "id": id, "display_name": "x", "created_at": "2026-01-01T00:00:00Z" }),
        )
    });
    assert_eq!(block(claude(&server).hello()), Ok(()));
    assert_eq!(server.count("GET", "/v1/models/claude-"), 2);
    let server = Standin::new(|_| Reply::new(401, "{}"));
    assert_eq!(block(claude(&server).hello()), Err(Ended::Key));
    // One that cannot even be sent.
    assert!(matches!(
        Claude::new(&server.url, &Secret::new("a\nb")),
        Err(Ended::Key)
    ));
}

fn batch(status: &str) -> Value {
    json!({ "id": "msgbatch_1", "type": "message_batch", "processing_status": status,
            "request_counts": { "processing": 1, "succeeded": 0, "errored": 0, "canceled": 0, "expired": 0 },
            "created_at": "2026-12-23T00:00:00Z", "expires_at": "2026-12-24T00:00:00Z", "ended_at": null,
            "archived_at": null, "cancel_initiated_at": null, "results_url": null })
}

/// The answers of a batch, as they are fetched.
pub fn results(lines: &[Value]) -> Reply {
    let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
    Reply::new(200, body).header("content-type", "application/x-jsonl")
}

pub fn succeeded(name: &str, text: &str, stop: &str) -> Value {
    json!({ "custom_id": name, "result": { "type": "succeeded", "message": {
        "id": "msg_1", "type": "message", "role": "assistant", "model": WRITER,
        "content": [{ "type": "thinking", "thinking": "", "signature": "x" }, { "type": "text", "text": text }],
        "stop_reason": stop, "stop_sequence": null,
        "usage": { "input_tokens": 1_000, "output_tokens": 100 } } } })
}

#[test]
fn what_is_handed_in_is_fetched_when_it_is_done_and_then_deleted() {
    let looks = AtomicUsize::new(0);
    let server = Standin::new(move |asked| {
        match (asked.method.as_str(), asked.path.split('?').next().unwrap()) {
            ("POST", "/v1/messages/batches") => Reply::json(batch("in_progress")),
            ("GET", "/v1/messages/batches/msgbatch_1") => {
                Reply::json(batch(if looks.fetch_add(1, Relaxed) == 0 {
                    "in_progress"
                } else {
                    "ended"
                }))
            }
            ("GET", "/v1/messages/batches/msgbatch_1/results") => results(&[
                succeeded("q2", "{\"b\":2}", "end_turn"),
                json!({ "custom_id": "q3", "result": { "type": "expired" } }),
                json!({ "custom_id": "q4", "result": { "type": "errored", "error": { "type": "error",
                    "error": { "type": "invalid_request_error", "message": "x" } } } }),
                succeeded("q1", "{\"a\":1}", "refusal"),
            ]),
            ("DELETE", "/v1/messages/batches/msgbatch_1") => Reply::json(
                json!({ "id": "msgbatch_1", "message_batch_id": "msgbatch_1", "type": "message_batch_deleted" }),
            ),
            other => panic!("{other:?}"),
        }
    });
    let claude = claude(&server);
    let questions = [
        ("q1".to_owned(), question(WRITER)),
        ("q2".to_owned(), question(WRITER)),
    ];
    assert_eq!(block(claude.hand_in(&questions)), Ok("msgbatch_1".into()));
    let sent = server.asked()[0].json();
    let params = &sent["requests"][0]["params"];
    assert_eq!(
        (&sent["requests"][0]["custom_id"], &params["model"]),
        (&json!("q1"), &json!(WRITER))
    );
    assert_eq!(params["output_config"]["effort"], "medium");
    assert_eq!(params["system"][1]["cache_control"]["type"], "ephemeral");
    assert!(params.get("fallbacks").is_none() && params.get("tools").is_none());

    assert_eq!(block(claude.fetch("msgbatch_1")), Ok(None));
    let answers = block(claude.fetch("msgbatch_1")).unwrap().unwrap();
    let paid = |text| Answered { text, cost: 1_500 };
    assert_eq!(answers[0], ("q2".into(), paid(Ok("{\"b\":2}".into()))));
    assert_eq!(answers[1], ("q3".into(), nothing(Ended::Dropped)));
    assert_eq!(answers[2], ("q4".into(), nothing(Ended::Dropped)));
    assert_eq!(answers[3], ("q1".into(), paid(Err(Ended::Declined))));
    assert!(block(claude.delete("msgbatch_1")));
    assert_eq!(server.count("DELETE", "/v1/messages/batches/msgbatch_1"), 1);
}

#[test]
fn a_batch_is_handed_in_once_and_one_that_is_gone_is_said_to_be() {
    let server = Standin::new(|asked: &Asked| match asked.method.as_str() {
        "POST" => Reply::new(0, ""),
        _ => Reply::new(
            404,
            r#"{"type":"error","error":{"type":"not_found_error","message":"x"}}"#,
        ),
    });
    let claude = claude(&server);
    let handed = block(claude.hand_in(&[("q1".to_owned(), question(WRITER))]));
    assert_eq!(handed, Err(Ended::Lost));
    assert_eq!(server.count("POST", "/v1/messages/batches"), 1);
    assert_eq!(block(claude.fetch("msgbatch_1")), Err(Ended::Dropped));
    assert!(block(claude.delete("msgbatch_1")));
}

#[test]
fn a_batch_that_may_not_be_asked_for_now_is_there_still() {
    let server = Standin::new(|_: &Asked| {
        let error = r#"{"type":"error","error":{"type":"permission_error","message":"x"}}"#;
        Reply::new(403, error)
    });
    let claude = claude(&server);
    assert_eq!(block(claude.fetch("msgbatch_1")), Err(Ended::NotAllowed));
    assert!(!block(claude.delete("msgbatch_1")));
}

#[test]
fn a_batch_is_looked_for_by_when_it_was_made_and_how_much_is_in_it() {
    let one = |id: &str, made: &str, counts: [u64; 5]| {
        let [open, well, wrong, off, late] = counts;
        json!({ "id": id, "type": "message_batch", "processing_status": "in_progress",
                "request_counts": { "processing": open, "succeeded": well, "errored": wrong,
                                    "canceled": off, "expired": late },
                "created_at": made, "expires_at": "2030-12-24T00:00:00Z" })
    };
    let server = Standin::new(move |_: &Asked| {
        Reply::json(
            json!({ "has_more": true, "first_id": null, "last_id": null, "data": [
            one("late", "2026-12-23T12:20:00Z", [3, 0, 0, 0, 0]),
            one("second", "2026-12-23T12:05:00Z", [0, 1, 1, 0, 1]),
            one("larger", "2026-12-23T12:01:00Z", [3, 1, 0, 0, 0]),
            one("first", "2026-12-23T12:00:00Z", [3, 0, 0, 0, 0]),
            one("early", "2026-12-23T11:00:00Z", [3, 0, 0, 0, 0]),
        ] }),
        )
    });
    // (Noon on that day, by the clock of the world.)
    let noon = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_027_200);
    let quarter = Duration::from_secs(15 * 60);
    let found = block(claude(&server).look_for(noon - quarter, noon + quarter, 3));
    assert_eq!(found, Ok(vec!["first".to_owned(), "second".to_owned()]));
    // (All in one question: whoever has made hundreds since is not followed for ever.)
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn nothing_is_taken_from_the_environment_for_a_client() {
    // (What is there is not changed here, as other tests run beside this one: it is
    // enough that the address and the key are what was given.)
    static KEYS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let server = Standin::new(|asked| {
        KEYS.lock()
            .unwrap()
            .push(asked.header("authorization").to_owned());
        assert!(asked.header("x-api-key").is_empty());
        Reply::new(401, "{}")
    });
    let _ = block(claude(&server).hello());
    assert_eq!(*KEYS.lock().unwrap(), ["Bearer sk-ant-test"]);
}
