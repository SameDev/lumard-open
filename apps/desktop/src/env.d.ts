/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_LUMARD_CORE_URL?: string;
  readonly VITE_LUMARD_TOKEN?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
