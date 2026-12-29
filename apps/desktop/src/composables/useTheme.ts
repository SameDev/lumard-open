import { computed, readonly, ref } from "vue";
import { uiThemeSchema, type UiTheme } from "@lumard/contracts";

const cacheKey = "lumard.theme";
const theme = ref<UiTheme>("system");
const systemDark = ref(false);
const resolvedTheme = computed<"light" | "dark">(() => (theme.value === "system" ? (systemDark.value ? "dark" : "light") : theme.value));

function apply() {
  document.documentElement.dataset.theme = `lumard-${resolvedTheme.value}`;
}

function readCache(value: string | null) {
  const cached = uiThemeSchema.safeParse(value);
  if (cached.success) theme.value = cached.data;
  apply();
}

/** The Core owns the preference; the cache only avoids a flash and reaches the other windows. */
export function startTheme() {
  const system = window.matchMedia("(prefers-color-scheme: dark)");
  systemDark.value = system.matches;
  system.addEventListener("change", (event) => { systemDark.value = event.matches; apply(); });
  window.addEventListener("storage", (event) => { if (event.key === cacheKey) readCache(event.newValue); });
  readCache(localStorage.getItem(cacheKey));
}

export function useTheme() {
  function setTheme(next: UiTheme) {
    theme.value = next;
    localStorage.setItem(cacheKey, next);
    apply();
  }
  return { theme: readonly(theme), resolvedTheme, setTheme };
}
