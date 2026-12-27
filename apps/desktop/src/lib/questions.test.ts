import { describe, expect, it } from "vitest";
import { formatAnswers, isAnswered, splitQuestions } from "./questions.js";

const block = (json: string) => `Antes preciso saber:\n\n\`\`\`lumard-perguntas\n${json}\n\`\`\`\n`;
const valid = JSON.stringify({ questions: [{ question: "Escopo?", options: [{ label: "Amplo" }, { label: "Só segurança", description: "mais curto" }] }] });

describe("splitQuestions", () => {
  it("separates the text from a valid block", () => {
    const { text, questions } = splitQuestions(block(valid));
    expect(text).toBe("Antes preciso saber:");
    expect(questions?.[0]?.multiSelect).toBe(false);
    expect(questions?.[0]?.options).toHaveLength(2);
  });

  it("keeps the content untouched without a block", () => {
    expect(splitQuestions("oi")).toEqual({ text: "oi", questions: null });
  });

  it("hides a half-streamed block and ignores an invalid one", () => {
    expect(splitQuestions("Pergunta\n```lumard-perguntas\n{\"questi")).toEqual({ text: "Pergunta", questions: null });
    expect(splitQuestions(block(JSON.stringify({ questions: [{ question: "x", options: [{ label: "só uma" }] }] }))).questions).toBeNull();
  });
});

describe("answers", () => {
  const questions = splitQuestions(block(valid)).questions!;

  it("formats picked options and free text", () => {
    expect(formatAnswers(questions, [{ picked: ["Amplo"], other: "e testes" }])).toBe("Respostas:\n1. Escopo? → Amplo; e testes");
  });

  it("needs every question answered", () => {
    expect(isAnswered(questions, [{ picked: [], other: " " }])).toBe(false);
    expect(isAnswered(questions, [{ picked: [], other: "outro" }])).toBe(true);
  });
});
