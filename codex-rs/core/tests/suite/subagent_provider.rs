use anyhow::Context;
use anyhow::Result;
use codex_core::config::AgentRoleConfig;
use codex_core::config::Config;
use codex_features::Feature;
use codex_protocol::ThreadId;
use codex_protocol::protocol::EventMsg;
use core_test_support::responses::ev_assistant_message;
use core_test_support::responses::ev_completed;
use core_test_support::responses::ev_function_call_with_namespace;
use core_test_support::responses::ev_response_created;
use core_test_support::responses::mount_sse_once;
use core_test_support::responses::mount_sse_sequence;
use core_test_support::responses::sse;
use core_test_support::responses::start_mock_server;
use core_test_support::test_codex::test_codex;
use core_test_support::wait_for_event;
use pretty_assertions::assert_eq;
use serde_json::json;
use std::time::Duration;
use test_case::test_case;
use tokio::time::timeout;

#[test_case("multi_agent_v1", None; "v1")]
#[test_case("collaboration", None; "v2")]
#[test_case("collaboration", Some("openai"); "cold_resume_after_role_switches_to_parent")]
#[test_case("collaboration", Some("missing-service"); "cold_resume_after_role_names_unknown_provider")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn child_uses_role_provider_without_redirecting_parent(
    namespace: &str,
    changed_provider: Option<&str>,
) -> Result<()> {
    let parent_server = start_mock_server().await;
    let child_server = start_mock_server().await;
    let spawn_args = if namespace == "collaboration" {
        json!({"message": "check the child service", "task_name": "worker", "agent_type": "custom", "fork_turns": "none"})
    } else {
        json!({"message": "check the child service", "agent_type": "custom"})
    };
    let parent_requests = mount_sse_sequence(
        &parent_server,
        vec![
            sse(vec![
                ev_response_created("parent-spawn"),
                ev_function_call_with_namespace(
                    "spawn-child",
                    namespace,
                    "spawn_agent",
                    &spawn_args.to_string(),
                ),
                ev_completed("parent-spawn"),
            ]),
            sse(vec![
                ev_assistant_message("parent-answer", "Delegated."),
                ev_completed("parent-done"),
            ]),
        ],
    )
    .await;
    let child_requests = mount_sse_once(
        &child_server,
        sse(vec![
            ev_assistant_message("child-answer", "Child service reached."),
            ev_completed("child-done"),
        ]),
    )
    .await;
    let child_url = format!("{}/v1", child_server.uri());
    let provider_toml = format!(
        r#"
name = "child service"
base_url = "{child_url}"
wire_api = "responses"
requires_openai_auth = false
[http_headers]
x-role-provider = "child"
"#
    );
    let use_v2 = namespace == "collaboration";
    let parent_model = if use_v2 { "gpt-5.6-terra" } else { "gpt-5.2" };
    let configure = move |config: &mut Config| {
        config
            .features
            .enable(Feature::Collab)
            .expect("enable multi-agent");
        if use_v2 {
            config
                .features
                .enable(Feature::MultiAgentV2)
                .expect("enable v2");
        } else {
            config
                .features
                .disable(Feature::MultiAgentV2)
                .expect("disable v2");
        }
        config.model = Some(parent_model.to_string());
        let provider = toml::from_str(&provider_toml).expect("test provider");
        config
            .model_providers
            .insert("child-service".to_string(), provider);
        let roles = config.codex_home.join("agents");
        std::fs::create_dir_all(&roles).expect("create role directory");
        let role_path = roles.join("custom.toml");
        let role_config = r#"name = "custom"
description = "Test worker"
developer_instructions = "Do the assigned work."
model = "gpt-5.6-sol"
model_provider = "child-service"
"#;
        std::fs::write(&role_path, role_config).expect("write role config");
        config.agent_roles.insert(
            "custom".to_string(),
            AgentRoleConfig {
                description: None,
                config_file: Some(role_path.to_path_buf()),
                nickname_candidates: None,
            },
        );
    };
    let test = test_codex()
        .with_config(configure.clone())
        .build_with_auto_env(&parent_server)
        .await?;
    let parent_provider = test.codex.config().await.model_provider.clone();
    test.submit_text_turn("Delegate the check to the custom agent.")
        .await?;
    let child_request = timeout(
        Duration::from_secs(10),
        child_requests.wait_for_request(/*index*/ 0),
    )
    .await
    .context("child did not reach its own provider")?;
    let body = child_request.body_json();
    let child_id = ThreadId::from_string(
        body["client_metadata"]["thread_id"]
            .as_str()
            .context("child thread id")?,
    )?;
    let child = test.thread_manager.get_thread(child_id).await?;
    wait_for_event(&child, |event| matches!(event, EventMsg::TurnComplete(_))).await;
    assert_eq!(body["model"], json!("gpt-5.6-sol"));
    assert_eq!(
        child_request.header("x-role-provider").as_deref(),
        Some("child")
    );
    assert_eq!(child_request.header("authorization"), None);
    assert_eq!(
        child.config().await.model_provider.base_url.as_deref(),
        Some(child_url.as_str())
    );
    assert_eq!(test.codex.config().await.model_provider, parent_provider);
    assert_eq!(
        child.config().await.permissions,
        test.codex.config().await.permissions
    );
    assert_eq!(
        parent_requests
            .requests()
            .iter()
            .map(|request| request.body_json()["model"].clone())
            .collect::<Vec<_>>(),
        vec![json!(parent_model); 2]
    );
    child.flush_rollout().await?;
    test.codex.flush_rollout().await?;
    child.shutdown_and_wait().await?;
    assert_eq!(child_requests.requests().len(), 1);
    let Some(changed_provider) = changed_provider else {
        return Ok(());
    };
    drop(child);
    let resumed = test_codex()
        .with_config(configure)
        .restart_with_auto_env(&parent_server, &test)
        .await?;
    assert!(resumed.thread_manager.get_thread(child_id).await.is_err());
    std::fs::write(
        resumed.config.codex_home.join("agents/custom.toml"),
        format!(
            r#"model = "gpt-5.6-sol"
model_provider = "{changed_provider}"
developer_instructions = "Updated worker instructions."
"#
        ),
    )?;
    let followup = mount_sse_once(
        &child_server,
        sse(vec![
            ev_response_created("followup"),
            ev_assistant_message("child-followup", "Done."),
            ev_completed("followup"),
        ]),
    )
    .await;
    let root = mount_sse_sequence(
        &parent_server,
        vec![
            sse(vec![
                ev_response_created("resume"),
                ev_function_call_with_namespace(
                    "continue-child",
                    namespace,
                    "followup_task",
                    r#"{"target":"worker","message":"check again"}"#,
                ),
                ev_completed("resume"),
            ]),
            sse(vec![
                ev_response_created("resumed"),
                ev_assistant_message("parent-followup", "Sent."),
                ev_completed("resumed"),
            ]),
        ],
    )
    .await;
    resumed.submit_text_turn("Continue the worker.").await?;
    let request = timeout(
        Duration::from_secs(10),
        followup.wait_for_request(/*index*/ 0),
    )
    .await
    .context("cold worker did not reach the saved provider")?;
    let worker = resumed.thread_manager.get_thread(child_id).await?;
    wait_for_event(&worker, |event| matches!(event, EventMsg::TurnComplete(_))).await;
    assert_eq!(
        request.body_json()["client_metadata"]["thread_id"],
        json!(child_id)
    );
    assert!(request.body_contains_text("check again"));
    assert_eq!(request.header("x-role-provider").as_deref(), Some("child"));
    assert_eq!(request.header("authorization"), None);
    let restored = worker.config().await;
    assert_eq!(restored.model_provider_id, "child-service");
    assert_eq!(
        restored.model_provider.base_url.as_deref(),
        Some(child_url.as_str())
    );
    assert_eq!(
        restored
            .config_layer_stack
            .all_layers_low_to_high()
            .rev()
            .find_map(|layer| layer.config.get("model_provider")?.as_str()),
        Some("child-service")
    );
    assert_eq!(resumed.codex.config().await.model_provider, parent_provider);
    assert_eq!(root.requests().len(), 2);
    worker.shutdown_and_wait().await?;
    Ok(())
}
