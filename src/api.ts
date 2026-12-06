// 与 Rust 后端（src-tauri/src/lib.rs）对应的调用和类型。
import { invoke } from "@tauri-apps/api/core";

export type Target = "codex" | "claude" | "other";

export interface ModelInfo {
  id: string;
  target: Target;
}

export interface CodexStatus {
  home: string;
  configured: boolean;
  model: string | null;
  catalogModels: number;
  keyHint: string | null;
  cliPath: string | null;
  appInstalled: boolean;
  credentialStore: string | null;
}

export interface ClaudeStatus {
  settingsPath: string;
  configured: boolean;
  keyHint: string | null;
  aliases: Record<string, string>;
  cliPath: string | null;
}

export interface Status {
  baseUrl: string;
  codex: CodexStatus;
  claude: ClaudeStatus;
}

export interface CodexApplyReport {
  configPath: string;
  model: string;
  models: string[];
  backupDir: string;
  templateSource: string;
}

export interface ClaudeApplyReport {
  settingsPath: string;
  aliases: Record<string, string>;
  models: string[];
  backupDir: string;
}

export interface ApplyResult {
  codex: CodexApplyReport | null;
  claude: ClaudeApplyReport | null;
  codexError: string | null;
  claudeError: string | null;
}

export const api = {
  status: () => invoke<Status>("get_status"),
  fetchModels: (key: string) => invoke<ModelInfo[]>("fetch_models", { key }),
  apply: (request: { key: string; codex: boolean; claude: boolean; codexModel: string | null }) =>
    invoke<ApplyResult>("apply", { request }),
  refresh: () => invoke<ApplyResult>("refresh"),
  restore: (target: "codex" | "claude") => invoke<string>("restore", { target }),
};

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
