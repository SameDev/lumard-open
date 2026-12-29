import { t } from "../i18n/index.js";
type PurposeKind = "embeddings" | "moderation" | "image" | "video" | "transcription" | "voice" | "audio" | "legacy" | "research" | "code" | "reasoning" | "chat" | "unknown";

export function modelPurpose(model: string): { kind: PurposeKind; label: string; detail: string } {
  const name = model.toLowerCase();
  const purpose = (kind: PurposeKind, detail = t("purpose.estimated")) => ({ kind, label: t(`purpose.${kind}`), detail });
  if (/embedding|embed-|bge-|nomic-embed/.test(name)) return purpose("embeddings", t("purpose.embeddingsDetail"));
  if (/moderation/.test(name)) return purpose("moderation", t("purpose.moderationDetail"));
  if (/image|imagen|dall-e|nano-banana/.test(name)) return purpose("image", t("purpose.imageDetail"));
  if (/sora|veo|omni-/.test(name)) return purpose("video", t("purpose.videoDetail"));
  if (/transcribe|whisper/.test(name)) return purpose("transcription", t("purpose.transcriptionDetail"));
  if (/tts|speech|supertonic|kokoro/.test(name)) return purpose("voice", t("purpose.voiceDetail"));
  if (/realtime|live-|native-audio|audio/.test(name)) return purpose("audio", t("purpose.audioDetail"));
  if (/babbage|davinci|gpt-3\.5-turbo-instruct/.test(name)) return purpose("legacy", t("purpose.legacyDetail"));
  if (/deep-research/.test(name)) return purpose("research", t("purpose.researchDetail"));
  if (/codex|coder|codegemma|starcoder|deepseek-coder/.test(name)) return purpose("code");
  if (/reason|thinking|qwq|deepseek-r1|^o[134](?:-|$)/.test(name)) return purpose("reasoning");
  if (/gpt|chat|gemini|gemma|claude|llama|qwen|mistral|deepseek|phi/.test(name)) return purpose("chat");
  return purpose("unknown", t("purpose.unknownDetail"));
}

export function modelSelectable(model: string): boolean {
  return !["embeddings", "moderation", "legacy", "transcription", "audio", "research"].includes(modelPurpose(model).kind);
}
