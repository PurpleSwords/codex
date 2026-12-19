use super::*;
use pretty_assertions::assert_eq;

async fn role_config(provider: &str) -> (TempDir, Config) {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    fs::create_dir_all(home.path().join("agents")).unwrap();
    let path = write_role_config(
        &home,
        "agents/worker.toml",
        &format!(
            r#"model = "deepseek-flash"
model_provider = "{provider}"
[model_providers.LocalNewAPI]
name = "ignored"
base_url = "https://ignored.invalid/v1"
wire_api = "responses"
"#
        ),
    )
    .await;
    config.agent_roles.insert(
        "worker".to_string(),
        AgentRoleConfig {
            config_file: Some(path),
            ..Default::default()
        },
    );
    let mut local = config.model_providers["ollama"].clone();
    local.base_url = Some("https://local.example/v1".to_string());
    config
        .model_providers
        .insert("LocalNewAPI".to_string(), local);
    (home, config)
}

#[tokio::test]
async fn user_role_selects_registered_provider_without_redefining_it() {
    let (_home, mut config) = role_config("LocalNewAPI").await;
    let parent = config.clone();
    apply_role_to_config(&mut config, Some("worker"))
        .await
        .unwrap();
    assert_eq!(config.model_provider_id, "LocalNewAPI");
    assert_eq!(config.model_provider, parent.model_providers["LocalNewAPI"]);
    assert_eq!(config.model_providers, parent.model_providers);
    assert_eq!(config.permissions, parent.permissions);
    assert_eq!(config.model.as_deref(), Some("deepseek-flash"));
    let projected = config
        .config_layer_stack
        .all_layers_low_to_high()
        .rfind(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .unwrap();
    assert_eq!(
        projected.config["model_provider"].as_str(),
        Some("LocalNewAPI")
    );
    assert_eq!(projected.config.get("model_providers"), None);
}

#[tokio::test]
async fn unknown_provider_rejects_the_entire_role() {
    let (_home, mut config) = role_config("unknown-provider").await;
    let parent = config.clone();
    assert!(
        apply_role_to_config(&mut config, Some("worker"))
            .await
            .is_err()
    );
    assert_eq!(config, parent);
}

#[test_case::test_case(Some("openai"), None; "pinned provider")]
#[test_case::test_case(None, Some(vec!["openai".to_string()]); "provider allowlist")]
#[tokio::test]
async fn user_role_cannot_override_managed_provider(
    pin: Option<&str>,
    allowed: Option<Vec<String>>,
) {
    let (_home, mut config) = role_config("LocalNewAPI").await;
    let layers = &config.config_layer_stack;
    let mut requirements = layers.requirements_toml().clone();
    requirements.model_provider = pin.map(str::to_owned);
    requirements.allowed_model_providers = allowed;
    config.config_layer_stack = codex_config::ConfigLayerStack::new(
        layers.all_layers_low_to_high().cloned().collect(),
        layers.requirements().clone(),
        requirements,
    )
    .unwrap();
    let parent = config.clone();
    assert!(
        apply_role_to_config(&mut config, Some("worker"))
            .await
            .is_err()
    );
    assert_eq!(config, parent);
}
