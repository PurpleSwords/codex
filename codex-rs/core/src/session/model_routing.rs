use super::Session;
use super::session::SessionConfiguration;
use super::turn_context::TurnContext;
use crate::client::ModelClient;
use codex_model_provider::RemoteCompactionSupport;
use codex_models_manager::ModelOrigin;
use codex_protocol::models::ContentItem;
use codex_protocol::models::ResponseItem;
use codex_protocol::openai_models::InputModality;
use codex_protocol::protocol::EventMsg;
use codex_protocol::protocol::ThreadSource;
use codex_protocol::protocol::WarningEvent;
use std::sync::Arc;

pub(super) struct RouteError(pub(super) String);

impl Session {
    pub(super) fn select_turn_provider(
        &self,
        configuration: &mut SessionConfiguration,
    ) -> Result<(), String> {
        if configuration.session_source.is_non_root_agent()
            || !matches!(configuration.thread_source, None | Some(ThreadSource::User))
        {
            return Ok(());
        }
        let slug = configuration.step_settings.collaboration_mode.model();
        let Some(id) = self.services.models_manager.local_model_provider(slug)? else {
            return Ok(());
        };
        let default = &configuration.original_config_do_not_use;
        if id == default.model_provider_id {
            return Ok(());
        }
        let layers = &default.config_layer_stack;
        if default.guardian_model_provider.is_some()
            || layers
                .required_model_provider()
                .is_some_and(|required| required != id)
            || layers.requirements_toml().check_model_provider(id).is_err()
        {
            return Err(format!(
                "Model provider `{id}` is not permitted for `{slug}`"
            ));
        }
        let info = default
            .model_providers
            .get(id)
            .ok_or_else(|| format!("Model provider `{id}` for `{slug}` is not configured"))?;
        if info.requires_openai_auth || info.base_url.is_none() {
            return Err(format!(
                "Model provider `{id}` must have its own endpoint and credentials"
            ));
        }
        let provider =
            codex_model_provider::create_model_provider(info.clone(), /*auth_manager*/ None);
        if !matches!(
            provider.capabilities().remote_compaction,
            RemoteCompactionSupport::Unsupported
        ) {
            return Err(format!(
                "Model provider `{id}` requires provider-specific compaction"
            ));
        }
        let mut config = default.as_ref().clone();
        config.model_provider = info.clone();
        config.model_provider_id = id.to_owned();
        configuration.original_config_do_not_use = Arc::new(config);
        configuration.provider = provider;
        Ok(())
    }

    pub(crate) fn turn_model_client(&self, turn: &TurnContext) -> ModelClient {
        turn.extension_data.get::<ModelClient>().map_or_else(
            || self.services.model_client.clone(),
            |client| client.as_ref().clone(),
        )
    }

    pub(crate) async fn check_turn_route(&self, turn: &TurnContext) -> Result<(), String> {
        if let Some(error) = turn.extension_data.get::<RouteError>() {
            return Err(error.0.clone());
        }
        if turn.session_source.is_non_root_agent() {
            return Ok(());
        }
        let previous = self.previous_turn_settings().await;
        let previous_id = previous.as_ref().and_then(|settings| {
            self.services
                .models_manager
                .local_model_provider(&settings.model)
                .ok()
                .flatten()
        });
        let alternate = turn.extension_data.get::<ModelClient>().is_some();
        let id = &turn.config.model_provider_id;
        if !alternate && previous_id.is_none() {
            return Ok(());
        }
        if alternate && turn.model_info().origin == ModelOrigin::Synthetic {
            return Err(format!(
                "Missing catalog metadata for model `{}` on provider `{id}`",
                turn.model_info().slug
            ));
        }
        if previous_id == Some(id.as_str()) {
            return Ok(());
        }
        let history = self.clone_history().await;
        let modalities = &turn.model_info().input_modalities;
        if history.raw_items().any(|item| match item {
            ResponseItem::Message {
                encrypted_content,
                content,
                ..
            } => {
                encrypted_content.is_some()
                    || content.iter().any(|part| match part {
                        ContentItem::InputImage { image, .. } => {
                            !modalities.contains(&InputModality::Image)
                                || matches!(
                                    image,
                                    codex_protocol::models::ImageReference::File { .. }
                                )
                        }
                        ContentItem::InputAudio { audio } => {
                            !modalities.contains(&InputModality::Audio)
                                || matches!(
                                    audio,
                                    codex_protocol::models::AudioReference::File { .. }
                                )
                        }
                        ContentItem::InputText { .. } | ContentItem::OutputText { .. } => false,
                    })
            }
            ResponseItem::Compaction { .. }
            | ResponseItem::ContextCompaction {
                encrypted_content: Some(_),
                ..
            }
            | ResponseItem::Reasoning {
                encrypted_content: Some(_),
                ..
            }
            | ResponseItem::FunctionCall {
                encrypted_function_args: Some(_),
                ..
            } => true,
            ResponseItem::AgentMessage { content, .. } => content.iter().any(|part| {
                matches!(
                    part,
                    codex_protocol::models::AgentMessageInputContent::EncryptedContent { .. }
                )
            }),
            _ => false,
        }) || matches!((history.estimate_token_count(turn), turn.model_context_window()), (Some(used), Some(limit)) if used >= limit)
        {
            return Err(format!(
                "Conversation history is incompatible with provider `{id}`. Start a new thread instead."
            ));
        }
        self.send_event(turn, EventMsg::Warning(WarningEvent {
            message: format!("Switching to model provider `{id}`. Requests include this conversation's history, instructions, tool results and supported attachments."),
        })).await;
        Ok(())
    }
}
