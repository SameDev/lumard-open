use lumard_language::{tr, trf};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use crate::config::Config;
use crate::util::{new_id, now};

const MAX_MEDIA_BYTES: usize = 100 * 1024 * 1024;

pub fn generation_kind(provider: &str, model: &str) -> Option<&'static str> {
    let model = model.to_ascii_lowercase();
    match provider {
        "openai" if model.starts_with("sora-") => Some("video"),
        "openai" if model.contains("image") || model.starts_with("dall-e-") => Some("image"),
        "openai" if model.contains("tts") => Some("audio"),
        "gemini" if model.contains("omni-") || model.starts_with("veo-") => Some("video"),
        "gemini"
            if model.contains("image")
                || model.contains("nano-banana")
                || model.starts_with("imagen-") =>
        {
            Some("image")
        }
        "gemini" if model.contains("tts") => Some("audio"),
        _ => None,
    }
}

pub fn is_conversation_model(provider: &str, model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    generation_kind(provider, model).is_none()
        && ![
            "embedding",
            "embed-",
            "moderation",
            "transcribe",
            "whisper",
            "realtime",
            "native-audio",
            "audio",
            "deep-research",
            "babbage",
            "davinci",
            "instruct",
            "computer-use",
        ]
        .iter()
        .any(|part| lower.contains(part))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMedia {
    pub id: String,
    pub provider_id: String,
    pub model: String,
    pub kind: String,
    pub status: String,
    pub created_at: String,
    pub mime_type: Option<String>,
    pub error: Option<String>,
    pub session_id: Option<String>,
    #[serde(default)]
    pub source_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
}

impl GeneratedMedia {
    pub fn public_view(&self) -> Value {
        json!({ "id": self.id, "providerId": self.provider_id, "model": self.model,
            "kind": self.kind, "status": self.status, "createdAt": self.created_at,
            "mimeType": self.mime_type, "error": self.error, "sessionId": self.session_id,
            "sourceMessageId": self.source_message_id })
    }
}

#[derive(Clone)]
pub struct MediaGenerationClient {
    config: Config,
    client: Client,
}

impl MediaGenerationClient {
    pub fn new(config: &Config) -> Self {
        Self {
            config: config.clone(),
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(20))
                .timeout(Duration::from_secs(240))
                .build()
                .expect("media HTTP client"),
        }
    }

    fn root(&self) -> PathBuf {
        self.config.data_dir.join("generated-media")
    }

    fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 100
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    pub async fn load(&self, id: &str) -> Result<GeneratedMedia, String> {
        if !Self::valid_id(id) {
            return Err(tr(
                "Identificador de mídia inválido.",
                "Invalid media identifier.",
            )
            .into());
        }
        let bytes = tokio::fs::read(self.root().join(format!("{id}.json")))
            .await
            .map_err(|_| tr("Mídia não encontrada.", "Media not found."))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| tr("Registro de mídia inválido.", "Invalid media record.").into())
    }

    async fn save(&self, item: &GeneratedMedia) -> Result<(), String> {
        tokio::fs::create_dir_all(self.root()).await.map_err(|_| {
            tr(
                "Não foi possível criar a pasta de mídia.",
                "Could not create the media folder.",
            )
        })?;
        let bytes = serde_json::to_vec(item)
            .map_err(|_| tr("Falha ao serializar mídia.", "Failed to serialize media."))?;
        let temporary = self.root().join(format!("{}.{}.tmp", item.id, new_id()));
        tokio::fs::write(&temporary, bytes)
            .await
            .map_err(|_| tr("Falha ao salvar mídia.", "Failed to save media."))?;
        tokio::fs::rename(temporary, self.root().join(format!("{}.json", item.id)))
            .await
            .map_err(|_| tr("Falha ao salvar mídia.", "Failed to save media.").into())
    }

    pub async fn list(&self, session_id: Option<&str>) -> Vec<Value> {
        let Ok(mut entries) = tokio::fs::read_dir(self.root()).await else {
            return vec![];
        };
        let mut items = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(id) = name.strip_suffix(".json") {
                if let Ok(item) = self.load(id).await {
                    if session_id.is_none() || item.session_id.as_deref() == session_id {
                        items.push(item);
                    }
                }
            }
        }
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        items
            .iter()
            .take(100)
            .map(GeneratedMedia::public_view)
            .collect()
    }

    pub async fn content(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        let item = self.load(id).await?;
        if item.status != "completed" {
            return Err(tr(
                "A mídia ainda não está pronta.",
                "The media is not ready yet.",
            )
            .into());
        }
        let mime = item
            .mime_type
            .ok_or(tr("Mídia sem formato.", "Media without a format."))?;
        let bytes = tokio::fs::read(self.root().join(format!("{id}.bin")))
            .await
            .map_err(|_| tr("Arquivo não encontrado.", "File not found."))?;
        Ok((mime, bytes))
    }

    pub async fn recover_interrupted(&self) -> Result<Vec<GeneratedMedia>, String> {
        let mut recovered = Vec::new();
        let Ok(mut entries) = tokio::fs::read_dir(self.root()).await else {
            return Ok(recovered);
        };
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|_| tr("Falha ao ler mídias.", "Failed to read media."))?
        {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            let Ok(mut item) = self.load(id).await else {
                continue;
            };
            if item.status == "pending" && item.remote_id.is_none() {
                item.status = "failed".into();
                item.error = Some(tr("A geração foi interrompida antes de salvar o resultado. O pedido não foi reenviado automaticamente.", "The generation was interrupted before saving the result. The request was not sent again automatically.").into());
                self.save(&item).await?;
                recovered.push(item);
            }
        }
        Ok(recovered)
    }

    fn request(
        &self,
        provider: &str,
        method: reqwest::Method,
        path: &str,
    ) -> Result<reqwest::RequestBuilder, String> {
        let (base, key) = match provider {
            "openai" => (&self.config.openai_base_url, &self.config.openai_api_key),
            "gemini" => (&self.config.gemini_base_url, &self.config.gemini_api_key),
            _ => return Err(tr("Provedor de mídia inválido.", "Invalid media provider.").into()),
        };
        if key.trim().is_empty() {
            return Err(tr(
                "Configure a chave de API deste provedor.",
                "Set the API key of this provider.",
            )
            .into());
        }
        let request = self
            .client
            .request(method, format!("{}{}", base.trim_end_matches('/'), path));
        Ok(if provider == "openai" {
            request.bearer_auth(key)
        } else {
            request.header("x-goog-api-key", key)
        })
    }

    async fn download(&self, provider: &str, path: &str) -> Result<Vec<u8>, String> {
        let mut response = self
            .request(provider, reqwest::Method::GET, path)?
            .send()
            .await
            .map_err(|_| tr("Falha ao baixar mídia.", "Failed to download media."))?;
        let authenticated_origin = response.url().origin();
        for _ in 0..3 {
            if !response.status().is_redirection() {
                return Self::bytes(response).await;
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|h| h.to_str().ok())
                .ok_or(tr(
                    "Redirecionamento de mídia inválido.",
                    "Invalid media redirect.",
                ))?;
            let url = response
                .url()
                .join(location)
                .map_err(|_| tr("Endereço de mídia inválido.", "Invalid media address."))?;
            let same_origin = url.origin() == response.url().origin();
            let host = url.host_str().unwrap_or_default();
            let trusted_storage = host == "storage.googleapis.com"
                || host.ends_with(".googleusercontent.com")
                || host.ends_with(".blob.core.windows.net")
                || host.ends_with(".oaiusercontent.com")
                || host == "cdn.openai.com";
            if !same_origin && (url.scheme() != "https" || !trusted_storage) {
                return Err(tr(
                    "O provedor redirecionou a mídia para um endereço não permitido.",
                    "The provider redirected the media to an address that is not allowed.",
                )
                .into());
            }
            let attach_credentials = url.origin() == authenticated_origin;
            let mut request = self.client.get(url);
            if attach_credentials {
                request = if provider == "openai" {
                    request.bearer_auth(&self.config.openai_api_key)
                } else {
                    request.header("x-goog-api-key", &self.config.gemini_api_key)
                };
            }
            response = request
                .send()
                .await
                .map_err(|_| tr("Falha ao baixar mídia.", "Failed to download media."))?;
        }
        Err(tr(
            "Redirecionamentos demais ao baixar mídia.",
            "Too many redirects while downloading media.",
        )
        .into())
    }

    async fn bytes(response: reqwest::Response) -> Result<Vec<u8>, String> {
        if !response.status().is_success() {
            return Err(trf!("O provedor recusou a geração (HTTP {}). Verifique acesso ao modelo, saldo e limites na conta.", "The provider refused the generation (HTTP {}). Check model access, balance and limits of the account.", response.status()));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_MEDIA_BYTES as u64)
        {
            return Err(tr(
                "Mídia excede o limite de 100 MB.",
                "Media is over the 100 MB limit.",
            )
            .into());
        }
        let mut response = response;
        let mut data = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| tr("Falha ao receber mídia.", "Failed to receive media."))?
        {
            if data.len() + chunk.len() > MAX_MEDIA_BYTES {
                return Err(tr(
                    "Mídia excede o limite de 100 MB.",
                    "Media is over the 100 MB limit.",
                )
                .into());
            }
            data.extend_from_slice(&chunk);
        }
        Ok(data)
    }

    async fn json(request: reqwest::RequestBuilder) -> Result<Value, String> {
        if let Some(request) = request.try_clone().and_then(|r| r.build().ok()) {
            tracing::info!(
                host = request.url().host_str().unwrap_or_default(),
                path = request.url().path(),
                "enviando solicitação de mídia"
            );
        }
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                tr(
                    "O provedor de mídia excedeu o tempo limite. O pedido não foi reenviado.",
                    "The media provider went over the time limit. The request was not sent again.",
                )
            } else if error.is_connect() {
                tr(
                    "Não foi possível conectar ao provedor de mídia.",
                    "Could not connect to the media provider.",
                )
            } else {
                tr(
                    "Falha ao enviar a solicitação ao provedor de mídia.",
                    "Failed to send the request to the media provider.",
                )
            }
        })?;
        tracing::info!(
            status = response.status().as_u16(),
            request_id = response
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default(),
            "resposta do provedor de mídia"
        );
        let data = Self::bytes(response).await?;
        serde_json::from_slice(&data).map_err(|_| {
            tr(
                "Resposta inválida do provedor de mídia.",
                "Invalid answer from the media provider.",
            )
            .into()
        })
    }

    async fn finish(
        &self,
        item: &mut GeneratedMedia,
        mime: &str,
        data: Vec<u8>,
    ) -> Result<(), String> {
        let valid = match mime {
            "image/png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => data.starts_with(b"\xff\xd8\xff"),
            "image/webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
            "audio/wav" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE"),
            "video/mp4" => data.get(4..8) == Some(b"ftyp"),
            _ => false,
        };
        if !valid || data.len() > MAX_MEDIA_BYTES {
            return Err(tr(
                "O provedor retornou um arquivo de mídia inválido.",
                "The provider returned an invalid media file.",
            )
            .into());
        }
        let path = self.root().join(format!("{}.bin", item.id));
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .await
            .map_err(|_| {
                tr(
                    "Falha ao salvar arquivo de mídia.",
                    "Failed to save the media file.",
                )
            })?;
        file.write_all(&data).await.map_err(|_| {
            tr(
                "Falha ao salvar arquivo de mídia.",
                "Failed to save the media file.",
            )
        })?;
        item.mime_type = Some(mime.to_string());
        item.status = "completed".into();
        self.save(item).await
    }

    pub async fn generate(
        &self,
        provider: &str,
        model: &str,
        prompt: &str,
        voice: Option<&str>,
        session_id: Option<String>,
        source_message_id: Option<String>,
    ) -> Result<GeneratedMedia, String> {
        let kind = generation_kind(provider, model).ok_or(tr(
            "Este modelo não é de geração de mídia.",
            "This model is not a media generation model.",
        ))?;
        if prompt.trim().is_empty()
            || prompt.chars().count() > 4000
            || model.len() > 160
            || !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return Err(tr(
                "Modelo ou descrição de mídia inválidos (máximo 4000 caracteres).",
                "Invalid media model or description (4000 characters at most).",
            )
            .into());
        }
        if provider == "gemini" && model.starts_with("veo-") {
            return Err(tr("A API Gemini encerrou o Veo Preview. Selecione um modelo Gemini Omni disponível no catálogo.", "The Gemini API shut down Veo Preview. Pick a Gemini Omni model available in the catalog.").into());
        }
        let mut item = GeneratedMedia {
            id: new_id(),
            provider_id: provider.into(),
            model: model.into(),
            kind: kind.into(),
            status: "pending".into(),
            created_at: now(),
            mime_type: None,
            error: None,
            session_id,
            source_message_id,
            remote_id: None,
        };
        self.save(&item).await?;
        let result = tokio::time::timeout(
            Duration::from_secs(240),
            self.generate_inner(&mut item, prompt, voice),
        )
        .await
        .unwrap_or_else(|_| {
            Err(tr("A geração excedeu 4 minutos sem resultado. O pedido não foi reenviado.", "The generation went over 4 minutes without a result. The request was not sent again.").into())
        });
        if let Err(error) = result {
            item.status = "failed".into();
            item.error = Some(error);
            self.save(&item).await?;
        }
        Ok(item)
    }

    async fn generate_inner(
        &self,
        item: &mut GeneratedMedia,
        prompt: &str,
        voice: Option<&str>,
    ) -> Result<(), String> {
        const POST: reqwest::Method = reqwest::Method::POST;
        if item.provider_id == "openai" {
            match item.kind.as_str() {
                "audio" => {
                    let response = self.request("openai", POST, "/audio/speech")?.json(&json!({"model": item.model, "input": prompt, "voice": voice.unwrap_or("alloy"), "response_format": "wav"})).send().await.map_err(|_| tr("Falha na síntese de voz.", "Speech synthesis failed."))?;
                    self.finish(item, "audio/wav", Self::bytes(response).await?)
                        .await
                }
                "video" => {
                    let payload = Self::json(self.request("openai", POST, "/videos")?.json(&json!({"model": item.model, "prompt": prompt, "seconds": "4", "size": "1280x720"}))).await?;
                    item.remote_id = Some(
                        payload
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|id| {
                                Self::valid_id(id)
                                    || id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            })
                            .ok_or(tr(
                                "Resposta de vídeo sem identificador.",
                                "Video answer without an identifier.",
                            ))?
                            .into(),
                    );
                    self.save(item).await
                }
                _ => {
                    let mut body =
                        json!({"model": item.model, "prompt": prompt, "n": 1, "size": "1024x1024"});
                    if item.model.starts_with("dall-e-") {
                        body["response_format"] = json!("b64_json");
                    }
                    let payload = Self::json(
                        self.request("openai", POST, "/images/generations")?
                            .json(&body),
                    )
                    .await?;
                    let encoded = payload
                        .pointer("/data/0/b64_json")
                        .and_then(Value::as_str)
                        .ok_or(
                            tr("Resposta sem imagem; a geração pode ter sido bloqueada pelo provedor.", "Answer without an image; the generation may have been blocked by the provider."),
                        )?;
                    self.finish(item, "image/png", decode(encoded)?).await
                }
            }
        } else if item.model.starts_with("imagen-") {
            let payload = Self::json(
                self.request(
                    "gemini",
                    POST,
                    &format!("/v1beta/models/{}:predict", item.model),
                )?
                .json(
                    &json!({"instances": [{"prompt": prompt}], "parameters": {"sampleCount": 1}}),
                ),
            )
            .await?;
            let prediction = payload
                .pointer("/predictions/0")
                .ok_or(tr("Resposta sem imagem.", "Answer without an image."))?;
            self.finish(
                item,
                prediction
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png"),
                decode(
                    prediction
                        .get("bytesBase64Encoded")
                        .and_then(Value::as_str)
                        .ok_or(tr("Resposta sem imagem.", "Answer without an image."))?,
                )?,
            )
            .await
        } else if item.kind == "video"
            || item.model.contains("nano-banana")
            || item.model.starts_with("gemini-3.8-")
        {
            let mut body = json!({"model": item.model, "input": prompt, "response_format": {"type": item.kind}});
            if item.kind == "audio" {
                body["generation_config"] =
                    json!({"speech_config": [{"voice": voice.unwrap_or("Kore")}]});
            }
            let payload = Self::json(
                self.request("gemini", POST, "/v1beta/interactions")?
                    .json(&body),
            )
            .await?;
            let output = interaction_output(&payload, &item.kind).ok_or(tr(
                "O provedor não retornou a mídia solicitada.",
                "The provider did not return the requested media.",
            ))?;
            if let Some(data) = output.get("data").and_then(Value::as_str) {
                let default_mime = match item.kind.as_str() {
                    "video" => "video/mp4",
                    "audio" => "audio/wav",
                    _ => "image/png",
                };
                return self
                    .finish(
                        item,
                        output
                            .get("mime_type")
                            .and_then(Value::as_str)
                            .unwrap_or(default_mime),
                        decode(data)?,
                    )
                    .await;
            }
            if item.kind == "video" {
                let uri = output.get("uri").and_then(Value::as_str).ok_or(tr(
                    "Resposta sem arquivo de vídeo.",
                    "Answer without a video file.",
                ))?;
                item.remote_id = Some(gemini_file_name(uri)?);
                return self.save(item).await;
            }
            Err(tr("Resposta sem dados de mídia.", "Answer without media data.").into())
        } else {
            let config = if item.kind == "audio" {
                json!({"responseModalities": ["AUDIO"], "speechConfig": {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": voice.unwrap_or("Kore")}}}})
            } else {
                json!({"responseModalities": ["TEXT", "IMAGE"]})
            };
            let payload = Self::json(self.request("gemini", POST, &format!("/v1beta/models/{}:generateContent", item.model))?.json(&json!({"contents": [{"parts": [{"text": prompt}]}], "generationConfig": config}))).await?;
            let parts = payload
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
                .ok_or(tr(
                    "Resposta sem mídia; verifique o bloqueio de segurança do provedor.",
                    "Answer without media; check the provider's safety block.",
                ))?;
            let inline = parts
                .iter()
                .find_map(|p| p.get("inlineData").or_else(|| p.get("inline_data")))
                .ok_or(tr("Resposta sem mídia.", "Answer without media."))?;
            let mime = inline
                .get("mimeType")
                .or_else(|| inline.get("mime_type"))
                .and_then(Value::as_str)
                .ok_or(tr(
                    "Resposta sem formato de mídia.",
                    "Answer without a media format.",
                ))?;
            let mut data = decode(inline.get("data").and_then(Value::as_str).ok_or(tr(
                "Resposta sem dados de mídia.",
                "Answer without media data.",
            ))?)?;
            let mime = if item.kind == "audio"
                && (mime.starts_with("audio/L16") || mime.starts_with("audio/pcm"))
            {
                data = pcm_wav(&data)?;
                "audio/wav"
            } else {
                mime
            };
            self.finish(item, mime, data).await
        }
    }

    pub async fn refresh(&self, id: &str) -> Result<GeneratedMedia, String> {
        let mut item = self.load(id).await?;
        if item.status != "pending" {
            return Ok(item);
        }
        let remote = item.remote_id.as_deref().ok_or(tr("A geração foi interrompida antes de receber o identificador. Não será reenviada automaticamente.", "The generation was interrupted before getting an identifier. It will not be sent again automatically."))?;
        if item.provider_id == "openai" {
            let payload = Self::json(self.request(
                "openai",
                reqwest::Method::GET,
                &format!("/videos/{}", encode_segment(remote)),
            )?)
            .await?;
            match payload.get("status").and_then(Value::as_str) {
                Some("completed") => {
                    let data = self
                        .download(
                            "openai",
                            &format!("/videos/{}/content", encode_segment(remote)),
                        )
                        .await?;
                    self.finish(&mut item, "video/mp4", data).await?;
                }
                Some("failed" | "expired") => {
                    item.status = "failed".into();
                    item.error = Some(
                        tr(
                            "O provedor não concluiu o vídeo.",
                            "The provider did not finish the video.",
                        )
                        .into(),
                    );
                    self.save(&item).await?;
                }
                _ => (),
            }
        } else {
            let name = gemini_file_name(remote)?;
            let payload = Self::json(self.request(
                "gemini",
                reqwest::Method::GET,
                &format!("/v1beta/{name}"),
            )?)
            .await?;
            let state = payload
                .get("state")
                .or_else(|| payload.pointer("/file/state"))
                .and_then(Value::as_str);
            match state {
                Some("ACTIVE") => {
                    let data = self
                        .download("gemini", &format!("/v1beta/{name}:download?alt=media"))
                        .await?;
                    self.finish(&mut item, "video/mp4", data).await?;
                }
                Some("FAILED") => {
                    item.status = "failed".into();
                    item.error = Some(
                        tr(
                            "O provedor não concluiu o vídeo.",
                            "The provider did not finish the video.",
                        )
                        .into(),
                    );
                    self.save(&item).await?;
                }
                _ => (),
            }
        }
        Ok(item)
    }
}

fn encode_segment(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn decode(value: &str) -> Result<Vec<u8>, String> {
    if value.len() > MAX_MEDIA_BYTES * 4 / 3 + 4 {
        return Err(tr(
            "Mídia excede o limite de 100 MB.",
            "Media is over the 100 MB limit.",
        )
        .into());
    }
    base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|_| tr("Dados de mídia inválidos.", "Invalid media data.").into())
}
fn gemini_file_name(uri: &str) -> Result<String, String> {
    let name = uri
        .strip_prefix("https://generativelanguage.googleapis.com/v1beta/")
        .unwrap_or(uri);
    let id = name.strip_prefix("files/").ok_or(tr(
        "Identificador de vídeo inválido.",
        "Invalid video identifier.",
    ))?;
    if id.is_empty()
        || id.len() > 160
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(tr(
            "Identificador de vídeo inválido.",
            "Invalid video identifier.",
        )
        .into());
    }
    Ok(format!("files/{id}"))
}
fn interaction_output<'a>(payload: &'a Value, kind: &str) -> Option<&'a Value> {
    payload.get(format!("output_{kind}")).or_else(|| {
        payload
            .get("steps")?
            .as_array()?
            .iter()
            .rev()
            .filter(|step| step.get("type").and_then(Value::as_str) == Some("model_output"))
            .find_map(|step| {
                step.get("content")?
                    .as_array()?
                    .iter()
                    .rev()
                    .find(|part| part.get("type").and_then(Value::as_str) == Some(kind))
            })
    })
}
fn pcm_wav(pcm: &[u8]) -> Result<Vec<u8>, String> {
    if !pcm.len().is_multiple_of(2) || pcm.len() > MAX_MEDIA_BYTES - 44 {
        return Err(tr("Áudio PCM inválido.", "Invalid PCM audio.").into());
    }
    let len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(pcm.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(len + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&24000u32.to_le_bytes());
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&len.to_le_bytes());
    wav.extend_from_slice(pcm);
    Ok(wav)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::{Path, State},
        routing::post,
        Json, Router,
    };
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<(String, Value)>>>;
    async fn fake(
        State(calls): State<Calls>,
        Path(path): Path<String>,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        calls.lock().unwrap().push((path.clone(), body.clone()));
        if body["prompt"] == "slow" {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let data = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nmock");
        if body["generationConfig"]["responseModalities"][0] == "AUDIO" {
            let audio = base64::engine::general_purpose::STANDARD.encode([1, 2, 3, 4]);
            return Json(
                json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"audio/L16;codec=pcm;rate=24000", "data":audio}}]}}]}),
            );
        }
        if body["response_format"]["type"] == "audio" {
            let audio = base64::engine::general_purpose::STANDARD.encode(pcm_wav(&[1, 2]).unwrap());
            return Json(
                json!({"steps":[{"type":"model_output","content":[{"type":"audio", "mime_type":"audio/wav", "data":audio}]}]}),
            );
        }
        Json(match path.as_str() {
            "images/generations" => json!({"data":[{"b64_json":data}]}),
            "videos" => json!({"id":"video_test", "status":"queued"}),
            "v1beta/interactions" if body["response_format"]["type"] == "video" => {
                json!({"steps":[{"type":"model_output","content":[{"type":"video", "uri":"files/test-video"}]}]})
            }
            "v1beta/interactions" => {
                json!({"steps":[{"type":"model_output","content":[{"type":"image", "mime_type":"image/png", "data":data}]}]})
            }
            _ if path.ends_with(":predict") => {
                json!({"predictions":[{"mimeType":"image/png", "bytesBase64Encoded":data}]})
            }
            _ => {
                json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"image/png", "data":data}}]}}]})
            }
        })
    }
    async fn status(Path(path): Path<String>) -> axum::response::Response {
        use axum::response::IntoResponse;
        if path.ends_with("/content") || path.contains(":download") {
            return (
                [("content-type", "video/mp4")],
                b"\0\0\0\x18ftypisom".to_vec(),
            )
                .into_response();
        }
        Json(if path.starts_with("videos/") {
            json!({"status":"completed"})
        } else {
            json!({"state":"ACTIVE"})
        })
        .into_response()
    }
    async fn setup() -> (
        MediaGenerationClient,
        Calls,
        tempfile::TempDir,
        tokio::task::JoinHandle<()>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .route(
                "/audio/speech",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["response_format"], "wav");
                    assert_eq!(body["voice"], "alloy");
                    (
                        [("content-type", "audio/wav")],
                        pcm_wav(&[1, 2, 3, 4]).unwrap(),
                    )
                }),
            )
            .route("/*path", post(fake).get(status))
            .with_state(calls.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            data_dir: dir.path().into(),
            openai_base_url: format!("http://{address}"),
            gemini_base_url: format!("http://{address}"),
            openai_api_key: "fake".into(),
            gemini_api_key: "fake".into(),
            ..Config::test_default()
        };
        (MediaGenerationClient::new(&config), calls, dir, handle)
    }
    #[tokio::test]
    async fn interrupted_generation_is_recovered_without_replaying_requests() {
        let (client, calls, _dir, server) = setup().await;
        let video = client
            .generate("openai", "sora-2", "video", None, None, None)
            .await
            .unwrap();
        let cloned = client.clone();
        let generation = tokio::spawn(async move {
            cloned
                .generate(
                    "openai",
                    "gpt-image-1",
                    "slow",
                    None,
                    Some("s".into()),
                    Some("m".into()),
                )
                .await
        });
        tokio::time::timeout(Duration::from_secs(2), async {
            while calls.lock().unwrap().len() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        generation.abort();
        let _ = generation.await;
        let recovered = client.recover_interrupted().await.unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].source_message_id.as_deref(), Some("m"));
        assert_eq!(
            client.load(&recovered[0].id).await.unwrap().status,
            "failed"
        );
        assert_eq!(client.load(&video.id).await.unwrap().status, "pending");
        assert_eq!(calls.lock().unwrap().len(), 2);
        assert!(client.recover_interrupted().await.unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn provider_timeout_is_persisted_and_never_retried() {
        let (mut client, calls, _dir, server) = setup().await;
        client.client = Client::builder()
            .timeout(Duration::from_millis(60))
            .build()
            .unwrap();
        let item = client
            .generate(
                "openai",
                "gpt-image-1",
                "slow",
                None,
                None,
                Some("m".into()),
            )
            .await
            .unwrap();
        assert_eq!(item.status, "failed");
        assert!(item.error.as_deref().unwrap().contains("tempo limite"));
        assert_eq!(client.load(&item.id).await.unwrap().status, "failed");
        assert_eq!(calls.lock().unwrap().len(), 1);
        server.abort();
    }

    #[test]
    fn purposes_keep_specialized_models_out_of_chat() {
        assert!(!is_conversation_model("openai", "chatgpt-image-latest"));
        assert!(!is_conversation_model("openai", "davinci-002"));
        assert!(!is_conversation_model("gemini", "gemini-embedding-001"));
        assert!(!is_conversation_model("gemini", "gemini-3.8-flash-tts"));
        assert!(is_conversation_model("openai", "gpt-5.4-mini"));
        assert!(is_conversation_model("ollama", "qwen3-coder-cpu:latest"));
        assert_eq!(
            generation_kind("gemini", "gemini-nano-banana-2.1"),
            Some("image")
        );
        assert_eq!(
            generation_kind("gemini", "gemini-omni-1.1-flash"),
            Some("video")
        );
    }
    #[test]
    fn rejects_external_paths_and_wraps_pcm_as_playable_wav() {
        assert!(gemini_file_name("https://evil.test/files/test").is_err());
        assert!(gemini_file_name("files/../../secret").is_err());
        assert_eq!(
            gemini_file_name("files/test-video").unwrap(),
            "files/test-video"
        );
        assert!(decode("!invalid!").is_err());
        assert!(pcm_wav(&[1]).is_err());
        let wav = pcm_wav(&[1, 2, 3, 4]).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[44..], &[1, 2, 3, 4]);
    }
    #[tokio::test]
    async fn routes_image_models_to_their_own_apis_and_persists_results() {
        let (client, calls, _dir, server) = setup().await;
        for (provider, model, path) in [
            ("openai", "gpt-image-1", "images/generations"),
            ("openai", "dall-e-3", "images/generations"),
            (
                "gemini",
                "gemini-2.5-flash-image",
                "v1beta/models/gemini-2.5-flash-image:generateContent",
            ),
            (
                "gemini",
                "imagen-4.0-generate-001",
                "v1beta/models/imagen-4.0-generate-001:predict",
            ),
            ("gemini", "gemini-nano-banana-2.1", "v1beta/interactions"),
        ] {
            let item = client
                .generate(
                    provider,
                    model,
                    "Uma árvore",
                    None,
                    Some("session-a".into()),
                    Some("message-a".into()),
                )
                .await
                .unwrap();
            assert_eq!(item.status, "completed", "{:?}", item.error);
            assert_eq!(calls.lock().unwrap().last().unwrap().0, path);
            assert_eq!(client.content(&item.id).await.unwrap().0, "image/png");
            assert!(client.content("../auth.token").await.is_err());
            assert_eq!(client.load(&item.id).await.unwrap().model, model);
        }
        assert_eq!(client.list(Some("session-a")).await.len(), 5);
        assert!(client.list(Some("session-b")).await.is_empty());
        assert_eq!(calls.lock().unwrap()[1].1["response_format"], "b64_json");
        server.abort();
    }
    #[tokio::test]
    async fn video_jobs_survive_client_recreation_without_resubmitting() {
        let (client, calls, _dir, server) = setup().await;
        for (provider, model) in [("openai", "sora-2"), ("gemini", "gemini-omni-1.1-flash")] {
            let item = client
                .generate(provider, model, "Uma árvore ao vento", None, None, None)
                .await
                .unwrap();
            assert_eq!(item.status, "pending");
            let recreated = MediaGenerationClient::new(&client.config);
            let finished = recreated.refresh(&item.id).await.unwrap();
            assert_eq!(finished.status, "completed");
            assert_eq!(recreated.content(&item.id).await.unwrap().0, "video/mp4");
            assert_eq!(
                recreated.refresh(&item.id).await.unwrap().status,
                "completed"
            );
        }
        assert_eq!(calls.lock().unwrap().len(), 2);
        server.abort();
    }
    #[tokio::test]
    async fn provider_errors_are_persisted_without_leaking_secrets_or_auto_retry() {
        let (mut client, calls, _dir, server) = setup().await;
        client.config.openai_api_key.clear();
        let item = client
            .generate("openai", "gpt-image-1", "Árvore", None, None, None)
            .await
            .unwrap();
        assert_eq!(item.status, "failed");
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!(client.load(&item.id).await.unwrap().status, "failed");
        assert!(client
            .generate("openai", "gpt-4o", "Árvore", None, None, None)
            .await
            .is_err());
        assert!(client
            .generate(
                "gemini",
                "veo-3.1-generate-preview",
                "Árvore",
                None,
                None,
                None
            )
            .await
            .is_err());
        server.abort();
    }
    #[tokio::test]
    async fn audio_generation_returns_playable_wav_for_both_gemini_protocols_and_openai() {
        let (client, _calls, _dir, server) = setup().await;
        for (provider, model) in [
            ("openai", "gpt-4o-mini-tts"),
            ("gemini", "gemini-2.5-flash-preview-tts"),
            ("gemini", "gemini-3.8-flash-tts"),
        ] {
            let item = client
                .generate(provider, model, "Bom dia, Ana.", None, None, None)
                .await
                .unwrap();
            assert_eq!(item.status, "completed", "{:?}", item.error);
            let (mime, audio) = client.content(&item.id).await.unwrap();
            assert_eq!(mime, "audio/wav");
            assert_eq!(&audio[8..12], b"WAVE");
        }
        server.abort();
    }
}
