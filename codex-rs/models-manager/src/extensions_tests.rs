use super::*;
use pretty_assertions::assert_eq;
use serde_json::json;

fn model(slug: &str) -> ModelInfo {
    let mut model = crate::bundled_models_response()
        .expect("bundled catalog")
        .models
        .remove(0);
    model.slug = slug.to_string();
    model.supported_in_api = true;
    model.context_window = Some(100_000);
    model.max_context_window = Some(200_000);
    model
}

#[test]
fn overlays_only_explicit_fields_and_appends_new_models() {
    let original = model("original");
    let untouched = model("untouched");
    let added = model("custom-model");
    let extensions = Extensions::parse(&serde_json::to_vec(&json!({"models": [
        {"slug": "original", "context_window": 120_000, "supported_reasoning_levels": []}, added,
    ]})).expect("serialize extensions")).expect("parse extensions");
    let mut expected = original.clone();
    expected.context_window = Some(120_000);
    expected.supported_reasoning_levels.clear();
    assert_eq!(
        extensions
            .apply(vec![original, untouched.clone()])
            .expect("merge"),
        vec![expected, untouched, added]
    );
}

#[test]
fn routing_is_local_exact_and_rejects_malformed_provider_ids() {
    let extensions = Extensions::parse(
        br#"{"models":[
        {"slug":"custom","model_provider":"LocalNewAPI"},
        {"slug":"invalid","model_provider":" LocalNewAPI"},
        {"slug":"other","model_provider":false}
    ]}"#,
    )
    .expect("parse local bindings");
    assert_eq!(extensions.provider_for("custom"), Ok(Some("LocalNewAPI")));
    assert_eq!(extensions.provider_for("Custom"), Ok(None));
    assert!(extensions.provider_for("invalid").is_err());
    assert!(extensions.provider_for("other").is_err());
    let original = vec![model("custom"), model("invalid"), model("other")];
    assert_eq!(
        extensions.apply(original.clone()).expect("metadata"),
        original
    );
}

#[test]
fn invalid_entries_are_rejected() {
    for value in [
        json!({"models": [{"slug": "duplicate"}, {"slug": "duplicate"}]}),
        json!({"models": [{"slug": " "}]}),
        json!({"models": [{}]}),
        json!({"models": [], "unsupported": true}),
        json!({"models": vec![json!({"slug": "x"}); MAX_MODELS + 1]}),
    ] {
        assert!(Extensions::parse(&serde_json::to_vec(&value).expect("serialize")).is_err());
    }
    for value in [
        json!({"models": [{"slug": "new-model", "context_window": 100_000}]}),
        json!({"models": [{"slug": "original", "context_window": -1}]}),
        json!({"models": [{"slug": "original", "context_window": 300_000}]}),
        json!({"models": [{"slug": "original", "supported_reasoning_levels": "invalid"}]}),
    ] {
        let extensions =
            Extensions::parse(&serde_json::to_vec(&value).expect("serialize")).expect("parse");
        assert!(extensions.apply(vec![model("original")]).is_err());
    }
}

#[test]
fn invalid_file_never_partially_changes_a_snapshot() {
    let home = tempfile::tempdir().expect("temporary home");
    let path = home.path().join(FILE_NAME);
    assert!(Extensions::load(home.path()).is_none());
    std::fs::write(&path, vec![b' '; (MAX_BYTES + 1) as usize]).expect("write");
    assert!(Extensions::load(home.path()).is_none());
    std::fs::write(
        &path,
        br#"{"models":[{"slug":"original","display_name":"local"},{"slug":"incomplete"}]}"#,
    )
    .expect("write");
    let extensions = Extensions::load(home.path()).expect("parse");
    let catalog = vec![model("original")];
    assert_eq!(extensions.overlay(&catalog).as_ref(), catalog.as_slice());
}
