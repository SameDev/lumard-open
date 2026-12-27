import { ref } from "vue";
import type { ToolDescriptor } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";

export function useCapabilities() {
  const capabilities = ref<ToolDescriptor[]>([]);

  async function loadCapabilities() {
    try {
      capabilities.value = await request<ToolDescriptor[]>("/v1/tools");
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : "Não foi possível carregar capacidades.";
    }
  }

  return { capabilities, loadCapabilities };
}
