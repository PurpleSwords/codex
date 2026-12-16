use super::*;
use pretty_assertions::assert_eq;

#[tokio::test]
async fn local_metadata_survives_refresh_without_entering_the_cache() {
    let home = tempdir().unwrap();
    let path = home.path().join("models.extend.json");
    let first = remote_model("gateway", "First", /*priority*/ 1);
    let second = remote_model("gateway", "Second", /*priority*/ 2);
    let mut added = remote_model("added", "Added", /*priority*/ 3);
    added.context_window = Some(120_000);
    std::fs::write(
        &path,
        serde_json::to_vec(&json!({"models": [
            {"slug":"gateway", "display_name":"Local"}, added
        ]}))
        .unwrap(),
    )
    .unwrap();
    let endpoint = TestModelsEndpoint::new(vec![vec![first.clone()], vec![second.clone()]]);
    let manager = OpenAiModelsManager::new(
        home.path().to_path_buf(),
        endpoint.clone(),
        /*auth_manager*/ None,
    )
    .with_provider_catalog();
    for mut expected in [first, second.clone()] {
        expected.display_name = "Local".to_owned();
        let catalog = manager
            .raw_model_catalog(RefreshStrategy::Online, DEFAULT_HTTP_CLIENT_FACTORY)
            .await;
        assert_eq!(catalog.models, vec![expected, added.clone()]);
        assert_eq!(manager.try_get_remote_models().unwrap(), catalog.models);
        let selected = manager
            .get_model_info("added", &ModelsManagerConfig::default())
            .await;
        assert_eq!(selected.context_window, Some(120_000));
        assert_eq!(selected.origin, ModelOrigin::ExplicitConfig);
    }
    std::fs::remove_file(path).unwrap();
    let restarted = OpenAiModelsManager::new(
        home.path().to_path_buf(),
        endpoint,
        /*auth_manager*/ None,
    )
    .with_provider_catalog();
    let catalog = restarted
        .raw_model_catalog(RefreshStrategy::Offline, DEFAULT_HTTP_CLIENT_FACTORY)
        .await;
    assert_eq!(catalog.models, vec![second]);
}

#[tokio::test]
async fn explicit_catalog_uses_local_metadata_only_with_disk_settings() {
    let home = tempdir().unwrap();
    std::fs::write(
        home.path().join("models.extend.json"),
        br#"{"models":[{"slug":"custom","display_name":"Local"}]}"#,
    )
    .unwrap();
    let catalog = ModelsResponse {
        models: vec![remote_model("custom", "Original", /*priority*/ 1)],
    };
    let local = static_manager_for_tests(catalog.clone())
        .with_local_extensions(&ModelCatalogSettings::disk(home.path().to_path_buf()));
    let hosted = static_manager_for_tests(catalog.clone())
        .with_local_extensions(&ModelCatalogSettings::default());
    assert_eq!(hosted.get_remote_models().await, catalog.models);
    assert_eq!(
        local
            .get_model_info("custom", &ModelsManagerConfig::default())
            .await
            .display_name,
        "Local"
    );
}
