use anyhow::Result;
use codex_core::TurnInputRequest;
use codex_protocol::protocol::EventMsg;
use codex_protocol::protocol::ThreadSettingsOverrides;
use codex_protocol::user_input::UserInput;
use core_test_support::responses;
use core_test_support::responses::ev_assistant_message;
use core_test_support::responses::ev_completed;
use core_test_support::responses::ev_response_created;
use core_test_support::responses::sse;
use core_test_support::test_codex::test_codex;
use core_test_support::wait_for_event;
use pretty_assertions::assert_eq;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn switches_provider_and_back_without_changing_thread() -> Result<()> {
    let primary = responses::start_mock_server().await;
    let secondary = responses::start_mock_server().await;
    let reply = |id: &str| {
        sse(vec![
            ev_response_created(id),
            ev_assistant_message(id, id),
            ev_completed(id),
        ])
    };
    let original =
        responses::mount_sse_sequence(&primary, vec![reply("first-reply"), reply("last-reply")])
            .await;
    let routed = responses::mount_sse_sequence(
        &secondary,
        vec![reply("other-reply"), reply("resumed-reply")],
    )
    .await;
    let home = Arc::new(tempfile::tempdir()?);
    std::fs::write(
        home.path().join("models.extend.json"),
        json!({"models":[
            {"slug":"gpt-5.5", "model_provider":"LocalNewAPI"},
            {"slug":"gpt-5.4", "model_provider":"missing"}
        ]})
        .to_string(),
    )?;
    let url = secondary.uri();
    let configure = move |config: &mut codex_core::config::Config| {
        let provider = serde_json::from_value(json!({"name":"Gateway", "base_url":url, "experimental_bearer_token":"secondary-token"})).expect("provider");
        config
            .model_providers
            .insert("LocalNewAPI".into(), provider);
    };
    let mut builder = test_codex()
        .with_home(home)
        .with_model("gpt-5.3-codex")
        .with_config(configure.clone());
    let mut test = builder.build_with_auto_env(&primary).await?;
    for (index, model) in [
        "gpt-5.3-codex",
        "gpt-5.5",
        "gpt-5.5",
        "gpt-5.3-codex",
        "gpt-5.4",
    ]
    .into_iter()
    .enumerate()
    {
        if index == 2 {
            test = test_codex()
                .with_config(configure.clone())
                .restart_with_auto_env(&primary, &test)
                .await?;
        }
        test.codex
            .start_or_steer_turn(
                TurnInputRequest::user_input(vec![UserInput::Text {
                    text: format!("request for {model}"),
                    text_elements: Vec::new(),
                }])
                .with_thread_settings(ThreadSettingsOverrides {
                    model: Some(model.into()),
                    ..Default::default()
                }),
            )
            .await?;
        let event = wait_for_event(&test.codex, |event| {
            matches!(event, EventMsg::TurnComplete(_) | EventMsg::Error(_))
        })
        .await;
        if model == "gpt-5.4" {
            assert!(
                matches!(event, EventMsg::Error(ref error) if error.message.contains("missing")),
                "{event:?}"
            );
        } else {
            assert!(matches!(event, EventMsg::TurnComplete(_)), "{event:?}");
        }
    }
    let main = original.requests();
    assert_eq!(main.len(), 2);
    let secondary_requests = routed.requests();
    assert_eq!(secondary_requests.len(), 2);
    let other = &secondary_requests[0];
    assert_eq!(other.body_json()["model"], "gpt-5.5");
    assert_eq!(
        other.header("authorization").as_deref(),
        Some("Bearer secondary-token")
    );
    assert_ne!(
        other.header("authorization"),
        main[0].header("authorization")
    );
    assert_eq!(
        main[0].header("authorization"),
        main[1].header("authorization")
    );
    assert!(
        other.body_json()["input"]
            .to_string()
            .contains("first-reply")
    );
    assert!(
        main[1].body_json()["input"]
            .to_string()
            .contains("other-reply")
    );
    let window = main[0]
        .header("x-codex-window-id")
        .expect("original window");
    let (thread, _) = window.rsplit_once(':').expect("window generation");
    for request in main.iter().chain(secondary_requests.iter()) {
        let window = request.header("x-codex-window-id").expect("window");
        assert_eq!(window.rsplit_once(':').expect("generation").0, thread);
    }
    assert!(
        main[1].body_json()["input"]
            .to_string()
            .contains("resumed-reply")
    );
    Ok(())
}
