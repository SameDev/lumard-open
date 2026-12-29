import { t } from "../i18n/index.js";
import { computed, ref } from "vue";

export const coreUrl = import.meta.env.VITE_LUMARD_CORE_URL ?? "http://127.0.0.1:7341";

export const token = ref(import.meta.env.VITE_LUMARD_TOKEN ?? "");

export const headers = computed(() => ({ ...(token.value ? { authorization: `Bearer ${token.value}` } : {}) }));

export function errorMessage(body: unknown, fallback: string): string {
  if (typeof body === "object" && body !== null && "message" in body && typeof body.message === "string") return body.message;
  return fallback;
}

export async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${coreUrl}${url}`, { ...init, headers: { ...headers.value, ...(init?.body !== undefined ? { "content-type": "application/json" } : {}), ...(init?.headers ?? {}) } });
  const body: unknown = await response.json().catch(() => null);
  if (!response.ok) throw new Error(errorMessage(body, t("common.requestFailed", { url })));
  return body as T;
}
