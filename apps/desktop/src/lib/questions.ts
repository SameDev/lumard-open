import { t } from "../i18n/index.js";
import { chatQuestionBlockSchema, type ChatQuestion } from "@lumard/contracts";

const blockPattern = /```lumard-perguntas[ \t]*\r?\n([\s\S]*?)(?:```|$)/;

export type QuestionAnswer = { picked: string[]; other: string };

export function splitQuestions(content: string): { text: string; questions: ChatQuestion[] | null } {
  const match = blockPattern.exec(content);
  if (!match) return { text: content, questions: null };
  const text = (content.slice(0, match.index) + content.slice(match.index + match[0].length)).trim();
  try {
    const parsed = chatQuestionBlockSchema.safeParse(JSON.parse(match[1] ?? ""));
    return { text, questions: parsed.success ? parsed.data.questions : null };
  } catch {
    return { text, questions: null };
  }
}

export function formatAnswers(questions: ChatQuestion[], answers: QuestionAnswer[]): string {
  const lines = questions.map((question, index) => {
    const answer = answers[index];
    const parts = [...(answer?.picked ?? [])];
    const other = answer?.other.trim();
    if (other) parts.push(other);
    return `${index + 1}. ${question.question} → ${parts.length ? parts.join("; ") : t("wire.noAnswer")}`;
  });
  return `${t("wire.answers")}\n${lines.join("\n")}`;
}

export function isAnswered(questions: ChatQuestion[], answers: QuestionAnswer[]): boolean {
  return questions.every((_, index) => (answers[index]?.picked.length ?? 0) > 0 || Boolean(answers[index]?.other.trim()));
}
