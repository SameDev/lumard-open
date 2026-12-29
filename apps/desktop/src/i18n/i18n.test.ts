import { afterEach, describe, expect, it, vi } from "vitest";
import { en } from "./en.js";
import { intlLocale, t, useLanguage } from "./index.js";
import { ptBR } from "./pt-BR.js";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => undefined });
const { setLanguage } = useLanguage();

const flatten = (messages: Record<string, Record<string, string>>) =>
  new Map(Object.entries(messages).flatMap(([section, keys]) => Object.entries(keys).map(([key, text]) => [`${section}.${key}`, text] as const)));
const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

describe("i18n", () => {
  afterEach(() => { setLanguage("pt-BR"); });

  it("starts in Portuguese and switches at once", () => {
    expect(t("common.close")).toBe("Fechar");
    expect(intlLocale.value).toBe("pt-BR");
    setLanguage("en");
    expect(t("common.close")).toBe("Close");
    expect(new Intl.DateTimeFormat(intlLocale.value, { hour: "2-digit", minute: "2-digit" }).format(new Date(2026, 0, 1, 18, 5))).toBe("18:05");
  });

  it("fills placeholders", () => {
    setLanguage("en");
    expect(t("common.removeNamed", { name: "a@b.png" })).toBe("Remove a@b.png");
  });

  it("has the same keys and placeholders in both languages", () => {
    const portuguese = flatten(ptBR);
    const english = flatten(en);
    expect([...english.keys()].sort()).toEqual([...portuguese.keys()].sort());
    const different = [...portuguese].filter(([key, text]) => placeholders(text).join() !== placeholders(english.get(key) ?? "").join()).map(([key]) => key);
    expect(different).toEqual([]);
  });

  it("leaves no accented Portuguese in the English catalog", () => {
    const allowed = /Éle|café/g;
    expect([...flatten(en)].filter(([, text]) => /[ãõçáàéíóúâêô]/i.test(text.replace(allowed, "")))).toEqual([]);
  });
});
