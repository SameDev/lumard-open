use crate::llm::LlmRouter;
use crate::media_generation::MediaGenerationClient;
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome};
use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct GenerateMediaTool {
    pub client: MediaGenerationClient,
    pub llm: Arc<LlmRouter>,
}
#[async_trait]
impl LumardTool for GenerateMediaTool {
    fn name(&self) -> &'static str {
        "media.generate"
    }
    fn description(&self) -> &'static str {
        tr("Gera uma imagem, fala (TTS) ou vídeo pela API OpenAI/Gemini e salva localmente. Escolha um modelo do catálogo real (llm.list_models). Envia apenas o prompt fornecido ao provedor e pode gerar cobrança; exige GO. Retorna id/status, nunca confunda pending com concluído. Use media.get_result para consultar vídeos pendentes. Não funciona no modo Privado.", "Generates an image, speech (TTS) or video through the OpenAI/Gemini API and saves it locally. Pick a model from the real catalog (llm.list_models). Sends only the given prompt to the provider and may be charged; requires GO. Returns id/status, never confuse pending with completed. Use media.get_result to check pending videos. Does not work in Private mode.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        260_000
    }
    fn parameters(&self) -> Value {
        json!({"type":"object", "properties": {
            "providerId": {"type":"string", "enum":["openai","gemini"]},
            "model": {"type":"string", "minLength":1, "maxLength":160},
            "prompt": {"type":"string", "minLength":1, "maxLength":4000},
            "voice": {"type":"string", "maxLength":80},
            "sessionId": {"type":"string"},
            "sourceMessageId": {"type":"string"}
        }, "required":["providerId","model","prompt"], "additionalProperties":false})
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let provider = input["providerId"].as_str().unwrap_or_default();
        let model = input["model"].as_str().unwrap_or_default();
        let available = self
            .llm
            .list()
            .iter()
            .any(|p| p.id == provider && p.configured && p.models.iter().any(|m| m == model));
        if !available {
            return ToolOutcome::err(
                "MEDIA_MODEL_UNAVAILABLE",
                tr(
                    "Selecione um modelo do catálogo do provedor configurado.",
                    "Pick a model from the configured provider's catalog.",
                ),
                tr("Modelo indisponível", "Model unavailable"),
            );
        }
        match self
            .client
            .generate(
                provider,
                model,
                input["prompt"].as_str().unwrap_or_default(),
                input["voice"].as_str(),
                input["sessionId"].as_str().map(str::to_string),
                input["sourceMessageId"].as_str().map(str::to_string),
            )
            .await
        {
            Ok(item) if item.status == "failed" => ToolOutcome::err(
                "MEDIA_GENERATION_FAILED",
                item.error.unwrap_or_default(),
                tr("Falha ao gerar mídia", "Failed to generate media"),
            ),
            Ok(item) => ToolOutcome::ok(
                item.public_view(),
                if item.status == "completed" {
                    tr(
                        "Mídia gerada e salva localmente.",
                        "Media generated and saved locally.",
                    )
                } else {
                    tr("Vídeo solicitado; ainda em processamento. Consulte media.get_result com o id retornado.", "Video requested; still processing. Check media.get_result with the returned id.")
                },
            ),
            Err(error) => ToolOutcome::err(
                "MEDIA_GENERATION_FAILED",
                error,
                tr("Falha ao gerar mídia", "Failed to generate media"),
            ),
        }
    }
}

pub struct GetMediaResultTool {
    pub client: MediaGenerationClient,
}
#[async_trait]
impl LumardTool for GetMediaResultTool {
    fn name(&self) -> &'static str {
        "media.get_result"
    }
    fn description(&self) -> &'static str {
        tr("Consulta uma geração de mídia pelo id local e baixa o resultado de um vídeo concluído. Não inicia outra geração nem reenvia o prompt.", "Checks a media generation by local id and downloads the result of a finished video. Does not start another generation nor resend the prompt.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        260_000
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"id":{"type":"string","maxLength":100}},"required":["id"],"additionalProperties":false})
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        match self
            .client
            .refresh(input["id"].as_str().unwrap_or_default())
            .await
        {
            Ok(item) => ToolOutcome::ok(
                item.public_view(),
                trf!("Geração: {}", "Generation: {}", item.status),
            ),
            Err(error) => ToolOutcome::err(
                "MEDIA_RESULT_FAILED",
                error,
                tr("Falha ao consultar mídia", "Failed to check media"),
            ),
        }
    }
}
