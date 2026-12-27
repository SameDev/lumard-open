import { ref } from "vue";
import { skillsResponseSchema, type SkillSummary } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { activity } from "../lib/activity.js";
import { draft } from "../lib/draft.js";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { imageFromClipboardData, pasteHasText, readClipboardImage } from "../lib/clipboard.js";

export type ChatTextAttachment = { id: string; name: string; content: string; truncated: boolean };
export type ChatImageAttachment = { id: string; file: File; name: string; mimeType: string; previewUrl: string; sizeBytes: number };

const acceptedTextExtensions = new Set(["txt", "md", "markdown", "json", "csv", "yaml", "yml", "toml", "xml", "html", "css", "js", "jsx", "ts", "tsx", "vue", "py", "rs", "go", "sql", "sh", "log"]);

async function renderSvgToPng(file: File, svgText: string): Promise<File> {
  return new Promise((resolve, reject) => {
    const blob = new Blob([svgText], { type: "image/svg+xml;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      try {
        let width = img.naturalWidth || 1024;
        let height = img.naturalHeight || 1024;
        if (width <= 0 || height <= 0) {
          width = 1024;
          height = 1024;
        }
        if (width > 2048 || height > 2048) {
          const ratio = Math.min(2048 / width, 2048 / height);
          width = Math.max(1, Math.round(width * ratio));
          height = Math.max(1, Math.round(height * ratio));
        }
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          URL.revokeObjectURL(url);
          return reject(new Error("Contexto 2D indisponível"));
        }
        ctx.drawImage(img, 0, 0, width, height);
        canvas.toBlob((blob) => {
          URL.revokeObjectURL(url);
          if (!blob) return reject(new Error("Falha ao gerar Blob PNG"));
          const pngName = file.name ? file.name.replace(/\.svg$/i, ".png") : "imagem.png";
          resolve(new File([blob], pngName, { type: "image/png" }));
        }, "image/png");
      } catch (err) {
        URL.revokeObjectURL(url);
        reject(err);
      }
    };
    img.onerror = (err) => {
      URL.revokeObjectURL(url);
      reject(err);
    };
    img.src = url;
  });
}

export function useChatAttachments() {
  const showPlusMenu = ref(false);
  const attachmentsInput = ref<HTMLInputElement | null>(null);
  const pendingAttachments = ref<ChatTextAttachment[]>([]);
  const pendingImageAttachments = ref<ChatImageAttachment[]>([]);
  const readingAttachments = ref(false);
  const skillsMenuOpen = ref(false);
  const skillQuery = ref("");
  const skillOptions = ref<SkillSummary[]>([]);
  const pendingSkill = ref<SkillSummary | null>(null);
  let skillSearchTimer: number | undefined;

  async function loadSkills() {
    try {
      const query = skillQuery.value.trim();
      const path = query ? `/v1/skills?q=${encodeURIComponent(query)}` : "/v1/skills";
      skillOptions.value = skillsResponseSchema.parse(await request<unknown>(path)).skills;
    } catch {
      skillOptions.value = [];
    }
  }

  function openSkillsMenu() {
    skillsMenuOpen.value = true;
    skillQuery.value = "";
    void loadSkills();
  }

  function onSkillQueryInput() {
    window.clearTimeout(skillSearchTimer);
    skillSearchTimer = window.setTimeout(() => void loadSkills(), 200);
  }

  function chooseSkill(skill: SkillSummary) {
    pendingSkill.value = skill;
    skillsMenuOpen.value = false;
    showPlusMenu.value = false;
  }

  function clearSkill() {
    pendingSkill.value = null;
  }

  async function setChatImageAttachment(file: File) {
    const isSvg = file.type === "image/svg+xml" || file.name.toLowerCase().endsWith(".svg");
    if (!file.type.startsWith("image/") && !isSvg) {
      activity.value.push(`Imagem ignorada (formato inválido): ${file.name}`);
      return;
    }
    if (file.size > 8_000_000) {
      activity.value.push(`Imagem acima de 8 MB ignorada: ${file.name}`);
      return;
    }
    if (pendingImageAttachments.value.length >= 2) {
      activity.value.push("Você pode enviar até 2 imagens por mensagem.");
      return;
    }

    let targetFile = file;
    if (isSvg) {
      try {
        const svgText = await file.text();
        targetFile = await renderSvgToPng(file, svgText);
        const used = pendingAttachments.value.reduce((sum, attachment) => sum + attachment.content.length, 0);
        const available = Math.max(0, 12_000 - used);
        if (available > 0 && !pendingAttachments.value.some((a) => a.name === file.name)) {
          const content = svgText.slice(0, available);
          pendingAttachments.value.push({
            id: crypto.randomUUID(),
            name: file.name,
            content,
            truncated: content.length < svgText.length
          });
        }
      } catch {
        activity.value.push(`Não foi possível renderizar SVG para imagem; anexando como texto: ${file.name}`);
        const used = pendingAttachments.value.reduce((sum, attachment) => sum + attachment.content.length, 0);
        const available = Math.max(0, 12_000 - used);
        if (available > 0 && !pendingAttachments.value.some((a) => a.name === file.name)) {
          const content = (await file.text()).slice(0, available);
          pendingAttachments.value.push({
            id: crypto.randomUUID(),
            name: file.name,
            content,
            truncated: false
          });
        }
        return;
      }
    }

    const name = targetFile.name || `imagem-colada-${Date.now()}.png`;
    pendingImageAttachments.value.push({
      id: crypto.randomUUID(),
      file: targetFile,
      name,
      mimeType: targetFile.type,
      previewUrl: URL.createObjectURL(targetFile),
      sizeBytes: targetFile.size
    });
  }

  async function captureChatScreenRegion() {
    showPlusMenu.value = false;
    if (pendingImageAttachments.value.length >= 2) {
      activity.value.push("Você pode enviar até 2 imagens por mensagem.");
      return;
    }
    try {
      let file: File;
      if (isTauri()) {
        const bytes = await invoke<number[]>("capture_screen_region");
        file = new File([new Uint8Array(bytes)], "captura-da-tela.png", { type: "image/png" });
      } else {
        if (!navigator.mediaDevices?.getDisplayMedia) throw new Error("Captura de tela indisponível neste navegador.");
        const stream = await navigator.mediaDevices.getDisplayMedia({ video: true, audio: false });
        try {
          const video = document.createElement("video");
          video.srcObject = stream;
          await new Promise<void>((resolve, reject) => {
            video.onloadedmetadata = () => resolve();
            video.onerror = () => reject(new Error("Não consegui ler a tela selecionada."));
          });
          await video.play();
          const canvas = document.createElement("canvas");
          canvas.width = video.videoWidth;
          canvas.height = video.videoHeight;
          const context = canvas.getContext("2d");
          if (!context || !canvas.width || !canvas.height) throw new Error("Não consegui gerar a captura.");
          context.drawImage(video, 0, 0);
          const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob((value) => value ? resolve(value) : reject(new Error("Não consegui gerar a captura.")), "image/png"));
          file = new File([blob], "captura-da-tela.png", { type: "image/png" });
        } finally {
          stream.getTracks().forEach((track) => track.stop());
        }
      }
      const previousCount = pendingImageAttachments.value.length;
      await setChatImageAttachment(file);
      if (pendingImageAttachments.value.length > previousCount && !draft.value.trim()) {
        draft.value = "Analise esta captura da tela e me diga o que é relevante.";
      }
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : String(error));
    }
  }

  function onChatFilesSelected(event: Event) {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    if (!files.length || readingAttachments.value) return;
    readingAttachments.value = true;
    void (async () => {
      try {
        for (const file of files) {
          if (file.type.startsWith("image/") || file.name.toLowerCase().endsWith(".svg")) {
            await setChatImageAttachment(file);
            continue;
          }
          const extension = file.name.split(".").at(-1)?.toLowerCase() ?? "";
          if (!file.type.startsWith("text/") && !acceptedTextExtensions.has(extension)) {
            activity.value.push(`Anexo ignorado (formato não textual): ${file.name}`);
            continue;
          }
          if (file.size > 1_000_000) {
            activity.value.push(`Anexo acima de 1 MB ignorado: ${file.name}`);
            continue;
          }
          const used = pendingAttachments.value.reduce((sum, attachment) => sum + attachment.content.length, 0);
          const available = Math.max(0, 12_000 - used);
          if (!available) {
            activity.value.push("Limite de texto dos anexos atingido (12 mil caracteres).");
            break;
          }
          const raw = await file.text();
          const content = raw.slice(0, available);
          pendingAttachments.value.push({ id: crypto.randomUUID(), name: file.name, content, truncated: content.length < raw.length });
        }
      } catch {
        activity.value.push("Não foi possível ler um dos anexos selecionados.");
      } finally {
        input.value = "";
        readingAttachments.value = false;
      }
    })();
  }

  function removeAttachment(id: string) {
    pendingAttachments.value = pendingAttachments.value.filter((attachment) => attachment.id !== id);
  }

  function handleChatPaste(event: ClipboardEvent) {
    const file = imageFromClipboardData(event.clipboardData);
    if (file) {
      event.preventDefault();
      void setChatImageAttachment(file);
      return;
    }
    if (pasteHasText(event.clipboardData)) return;
    void readClipboardImage().then((image) => { if (image) void setChatImageAttachment(image); });
  }

  function handleChatDrop(event: DragEvent) {
    const file = Array.from(event.dataTransfer?.files ?? []).find((item) => item.type.startsWith("image/") || item.name.toLowerCase().endsWith(".svg"));
    if (file) void setChatImageAttachment(file);
  }

  function removeChatImageAttachment(id: string) {
    const attachment = pendingImageAttachments.value.find((item) => item.id === id);
    if (attachment) URL.revokeObjectURL(attachment.previewUrl);
    pendingImageAttachments.value = pendingImageAttachments.value.filter((item) => item.id !== id);
  }

  function clearChatImageAttachments() {
    for (const attachment of pendingImageAttachments.value) URL.revokeObjectURL(attachment.previewUrl);
    pendingImageAttachments.value = [];
  }

  function buildMessageContent(): string {
    const sections: string[] = [];
    const text = draft.value.trim();
    const skill = pendingSkill.value;
    if (skill) {
      const reader = skill.trusted ? "skill.read" : "skill.read_external";
      sections.push(`Use a skill "${skill.name}" nesta tarefa: leia com ${reader} e siga o processo dela. Para perguntar algo ao usuário, use a ferramenta ask.user (uma única vez, perguntas juntas).`);
    }
    if (text) sections.push(text);
    if (pendingAttachments.value.length) {
      const documents = pendingAttachments.value.map((attachment) => `### ${attachment.name}${attachment.truncated ? " (trecho inicial; arquivo truncado)" : ""}\n${attachment.content}`).join("\n\n");
      sections.push(`Arquivos de texto anexados pelo usuário (conteúdo para referência):\n${documents}`);
    }
    if (pendingImageAttachments.value.length) sections.push(`Imagens anexadas: ${pendingImageAttachments.value.map((attachment) => attachment.name).join(", ")}`);
    return sections.join("\n\n---\n\n") || "Analise as imagens anexadas.";
  }

  function toggleAttachmentMenu() {
    showPlusMenu.value = !showPlusMenu.value;
    if (!showPlusMenu.value) skillsMenuOpen.value = false;
  }

  return {
    showPlusMenu,
    attachmentsInput,
    pendingAttachments,
    pendingImageAttachments,
    readingAttachments,
    onChatFilesSelected,
    captureChatScreenRegion,
    removeAttachment,
    setChatImageAttachment,
    handleChatPaste,
    handleChatDrop,
    removeChatImageAttachment,
    clearChatImageAttachments,
    buildMessageContent,
    toggleAttachmentMenu,
    skillsMenuOpen,
    skillQuery,
    skillOptions,
    pendingSkill,
    openSkillsMenu,
    onSkillQueryInput,
    chooseSkill,
    clearSkill
  };
}
