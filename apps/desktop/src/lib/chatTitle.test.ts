import { afterEach, describe, expect, it, vi } from "vitest";
import { useLanguage } from "../i18n/index.js";
import { chatTitle, untitledChat } from "./chatTitle.js";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => undefined });
const { setLanguage } = useLanguage();

describe("chatTitle", () => {
  afterEach(() => { setLanguage("pt-BR"); });

  it("keeps the title the Core looks for and translates only what is shown", () => {
    setLanguage("en");
    expect(untitledChat).toBe("Nova conversa");
    expect(chatTitle(untitledChat)).toBe("New chat");
    expect(chatTitle("Deploy")).toBe("Deploy");
  });
});
