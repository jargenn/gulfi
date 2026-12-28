/// <reference types="svelte" />
/// <reference types="vite-plus/client" />

interface ImportMetaEnv {
  readonly VITE_API_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare const __SV_AGENTATION_WORKSPACE_ROOT__: string;
