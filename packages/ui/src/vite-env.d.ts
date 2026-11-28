/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly DWH_E2E?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
