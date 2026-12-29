import { t } from "../i18n/index.js";
import { reactive } from "vue";

export interface ConfirmOptions {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

interface ConfirmState extends Required<ConfirmOptions> {
  open: boolean;
  resolve: ((value: boolean) => void) | null;
}

export const confirmState = reactive<ConfirmState>({
  open: false,
  title: "",
  message: "",
  confirmLabel: "",
  cancelLabel: "",
  danger: false,
  resolve: null
});

export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    confirmState.resolve?.(false);
    confirmState.title = options.title;
    confirmState.message = options.message;
    confirmState.confirmLabel = options.confirmLabel ?? t("common.confirm");
    confirmState.cancelLabel = options.cancelLabel ?? t("common.cancel");
    confirmState.danger = options.danger ?? false;
    confirmState.resolve = resolve;
    confirmState.open = true;
  });
}

export function resolveConfirm(value: boolean) {
  confirmState.resolve?.(value);
  confirmState.resolve = null;
  confirmState.open = false;
}
