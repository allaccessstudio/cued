/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** "store" for the Microsoft Store build; anything else = direct download. */
  readonly VITE_CUED_CHANNEL?: string;
  readonly VITE_CUED_UPDATER?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
