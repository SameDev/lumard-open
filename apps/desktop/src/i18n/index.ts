import { computed, readonly, ref, watchEffect } from "vue";
import { createI18n } from "vue-i18n";
import { uiLanguageSchema, type UiLanguage } from "@lumard/contracts";
import { en } from "./en.js";
import { ptBR } from "./pt-BR.js";

type Source = typeof ptBR;
/** Portuguese is the reference: a key missing in another language fails the typecheck. */
export type Messages = { [Section in keyof Source]: { [Key in keyof Source[Section]]: string } };
export type MessageKey = { [Section in keyof Source]: `${Section}.${keyof Source[Section] & string}` }[keyof Source];

const cacheKey = "lumard.language";
/** What a fresh install speaks until the Core answers; the Core has the same default. */
const firstRunLanguage: UiLanguage = "en";
const language = ref<UiLanguage>("pt-BR");
const i18n = createI18n({ legacy: false, locale: "pt-BR", fallbackLocale: "pt-BR", messages: { en, "pt-BR": ptBR } });

watchEffect(() => { i18n.global.locale.value = language.value; }, { flush: "sync" });

/** Locale for `Intl` formatters. Times stay in 24 hours in every language: the columns are sized for them. */
export const intlLocale = computed(() => (language.value === "en" ? "en-US-u-hc-h23" : "pt-BR"));

export const speechLocale = computed(() => (language.value === "en" ? "en-US" : "pt-BR"));

export function t(key: MessageKey, params: Record<string, unknown> = {}): string {
  return i18n.global.t(key, params);
}

function apply(next: UiLanguage) {
  language.value = next;
  if (typeof document !== "undefined") document.documentElement.lang = next;
}

function readCache(value: string | null) {
  const cached = uiLanguageSchema.safeParse(value);
  if (cached.success) apply(cached.data);
}

/** The Core owns the preference; the cache only avoids a flash and reaches the other windows. */
export function startLanguage() {
  window.addEventListener("storage", (event) => { if (event.key === cacheKey) readCache(event.newValue); });
  readCache(localStorage.getItem(cacheKey) ?? firstRunLanguage);
}

export function useLanguage() {
  function setLanguage(next: UiLanguage) {
    localStorage.setItem(cacheKey, next);
    apply(next);
  }
  return { language: readonly(language), setLanguage };
}
