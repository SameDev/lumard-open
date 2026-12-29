import { t } from "../i18n/index.js";
export function fileToDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => typeof reader.result === "string" ? resolve(reader.result) : reject(new Error(t("attachments.prepareFailed")));
    reader.onerror = () => reject(new Error(t("attachments.fileFailed")));
    reader.readAsDataURL(file);
  });
}
