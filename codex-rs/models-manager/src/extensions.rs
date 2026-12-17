use codex_protocol::openai_models::ModelInfo;
use serde::Deserialize;
use serde_json::Map;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

const FILE_NAME: &str = "models.extend.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_MODELS: usize = 256;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Extensions {
    #[serde(skip)]
    warned: AtomicBool,
    models: Vec<Map<String, Value>>,
}

impl Extensions {
    pub(crate) fn provider_for(&self, slug: &str) -> Result<Option<&str>, String> {
        self.models
            .iter()
            .find(|entry| entry["slug"] == slug)
            .and_then(|entry| entry.get("model_provider"))
            .map(|value| {
                value
                    .as_str()
                    .filter(|id| {
                        !id.is_empty() && id.trim() == *id && !id.contains(char::is_control)
                    })
                    .ok_or_else(|| format!("invalid model_provider for `{slug}` in {FILE_NAME}"))
            })
            .transpose()
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let extensions: Self = serde_json::from_slice(bytes).map_err(|err| err.to_string())?;
        if extensions.models.len() > MAX_MODELS {
            return Err(format!("at most {MAX_MODELS} model entries are allowed"));
        }
        let mut slugs = HashSet::new();
        for entry in &extensions.models {
            let slug = entry
                .get("slug")
                .and_then(Value::as_str)
                .filter(|slug| !slug.trim().is_empty() && slug.trim() == *slug)
                .ok_or("each entry needs a non-empty slug without surrounding whitespace")?;
            if !slugs.insert(slug) {
                return Err(format!("duplicate model slug `{slug}`"));
            }
        }
        Ok(extensions)
    }

    fn apply(&self, mut models: Vec<ModelInfo>) -> Result<Vec<ModelInfo>, String> {
        for entry in &self.models {
            let slug = entry["slug"].as_str().ok_or("invalid slug")?;
            let index = models.iter().position(|model| model.slug == slug);
            let mut value = match index {
                Some(index) => {
                    serde_json::to_value(&models[index]).map_err(|err| err.to_string())?
                }
                None => Value::Object(Map::new()),
            };
            let object = value.as_object_mut().ok_or("invalid model object")?;
            object.extend(entry.clone());
            object.remove("model_provider");
            let model: ModelInfo = serde_json::from_value(value)
                .map_err(|err| format!("invalid metadata for `{slug}`: {err}"))?;
            if index.is_none()
                && (model.context_window.is_none() || !entry.contains_key("input_modalities"))
            {
                return Err(format!(
                    "new model `{slug}` must declare context_window and input_modalities"
                ));
            }
            if model.context_window.is_some_and(|size| size <= 0)
                || model.max_context_window.is_some_and(|size| size <= 0)
                || model.auto_compact_token_limit.is_some_and(|size| size <= 0)
                || !(1..=100).contains(&model.effective_context_window_percent)
                || matches!((model.context_window, model.max_context_window), (Some(window), Some(max)) if window > max)
            {
                return Err(format!("invalid context limits for `{slug}`"));
            }
            match index {
                Some(index) => models[index] = model,
                None => models.push(model),
            }
        }
        Ok(models)
    }

    pub(crate) fn load(home: &Path) -> Option<Self> {
        if home.as_os_str().is_empty() {
            return None;
        }
        let path = home.join(FILE_NAME);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(err) => {
                tracing::warn!(path = %path.display(), "cannot read model extensions: {err}");
                return None;
            }
        };
        let mut bytes = Vec::new();
        if let Err(err) = file.take(MAX_BYTES + 1).read_to_end(&mut bytes) {
            tracing::warn!(path = %path.display(), "cannot read model extensions: {err}");
            return None;
        }
        if bytes.len() as u64 > MAX_BYTES {
            tracing::warn!(path = %path.display(), "ignoring model extensions larger than {MAX_BYTES} bytes");
            return None;
        }
        match Self::parse(&bytes) {
            Ok(extensions) => Some(extensions),
            Err(err) => {
                tracing::warn!(path = %path.display(), "ignoring model extensions: {err}");
                None
            }
        }
    }

    pub(crate) fn overlay<'a>(&self, models: &'a [ModelInfo]) -> Cow<'a, [ModelInfo]> {
        match self.apply(models.to_vec()) {
            Ok(merged) => Cow::Owned(merged),
            Err(err) => {
                if !self.warned.swap(true, Ordering::Relaxed) {
                    tracing::warn!("ignoring {FILE_NAME}: {err}");
                }
                Cow::Borrowed(models)
            }
        }
    }
}

#[cfg(test)]
#[path = "extensions_tests.rs"]
mod tests;
