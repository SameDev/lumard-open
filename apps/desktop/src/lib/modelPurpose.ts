export function modelPurpose(model: string): { label: string; detail: string } {
  const name = model.toLowerCase();
  const purpose = (label: string, detail = "Finalidade estimada pelo nome do modelo; a disponibilidade depende do provedor.") => ({ label, detail });
  if (/embedding|embed-|bge-|nomic-embed/.test(name)) return purpose("Embeddings", "Busca semântica e vetores; não responde a conversas.");
  if (/moderation/.test(name)) return purpose("Moderação", "Classificação de conteúdo; não responde a conversas.");
  if (/image|imagen|dall-e|nano-banana/.test(name)) return purpose("Imagem", "Geração de imagem pela descrição enviada; o envio inicia a geração e pode gerar cobrança.");
  if (/sora|veo|omni-/.test(name)) return purpose("Vídeo", "Geração de vídeo; o envio inicia a geração e pode gerar cobrança. O resultado aparece junto do pedido no chat.");
  if (/transcribe|whisper/.test(name)) return purpose("Transcrição", "Converte áudio em texto; não é um modelo de conversa.");
  if (/tts|speech|supertonic|kokoro/.test(name)) return purpose("Voz", "Síntese de fala a partir do texto enviado; o envio inicia a geração e pode gerar cobrança.");
  if (/realtime|live-|native-audio|audio/.test(name)) return purpose("Áudio", "Entrada ou saída de áudio; exige uma integração específica.");
  if (/babbage|davinci|gpt-3\.5-turbo-instruct/.test(name)) return purpose("Texto legado", "Completa texto pela API legada; não é um modelo de chat. Davinci não gera imagens.");
  if (/deep-research/.test(name)) return purpose("Pesquisa", "Pesquisa aprofundada; pode exigir ferramentas e API específicas.");
  if (/codex|coder|codegemma|starcoder|deepseek-coder/.test(name)) return purpose("Código");
  if (/reason|thinking|qwq|deepseek-r1|^o[134](?:-|$)/.test(name)) return purpose("Raciocínio");
  if (/gpt|chat|gemini|gemma|claude|llama|qwen|mistral|deepseek|phi/.test(name)) return purpose("Chat");
  return purpose("Não informada", "O catálogo não informa a finalidade deste modelo.");
}

export function modelSelectable(model: string): boolean {
  return !["Embeddings", "Moderação", "Texto legado", "Transcrição", "Áudio", "Pesquisa"].includes(modelPurpose(model).label);
}
