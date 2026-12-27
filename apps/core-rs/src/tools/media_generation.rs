use crate::llm::LlmRouter;
use crate::media_generation::MediaGenerationClient;
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome};
use async_trait::async_trait;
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
        "Gera uma imagem, fala (TTS) ou vídeo pela API OpenAI/Gemini e salva localmente. Escolha um modelo do catálogo real (llm.list_models). Envia apenas o prompt fornecido ao provedor e pode gerar cobrança; exige GO. Retorna id/status, nunca confunda pending com concluído. Use media.get_result para consultar vídeos pendentes. Não funciona no modo Privado."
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
                "Selecione um modelo do catálogo do provedor configurado.",
                "Modelo indisponível",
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
                "Falha ao gerar mídia",
            ),
            Ok(item) => ToolOutcome::ok(
                item.public_view(),
                if item.status == "completed" {
                    "Mídia gerada e salva localmente."
                } else {
                    "Vídeo solicitado; ainda em processamento. Consulte media.get_result com o id retornado."
                },
            ),
            Err(error) => {
                ToolOutcome::err("MEDIA_GENERATION_FAILED", error, "Falha ao gerar mídia")
            }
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
        "Consulta uma geração de mídia pelo id local e baixa o resultado de um vídeo concluído. Não inicia outra geração nem reenvia o prompt."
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
            Ok(item) => ToolOutcome::ok(item.public_view(), format!("Geração: {}", item.status)),
            Err(error) => {
                ToolOutcome::err("MEDIA_RESULT_FAILED", error, "Falha ao consultar mídia")
            }
        }
    }
}
