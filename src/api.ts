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

export interface Wallet {
  quota: number;
  display: string;
  /** token：Key 开了「允许查询用户额度」；billing：OpenAI 兼容账单接口推算 */
  source: "token" | "billing";
}

export interface KeyUsage {
  name: string;
  keyHint: string;
  unlimited: boolean;
  grantedDisplay: string;
  usedDisplay: string;
  availableDisplay: string;
  usedPercent: number;
  /** 0 表示永不过期 */
  expiresAt: number;
  expired: boolean;
  exhausted: boolean;
  daysLeft: number | null;
  modelLimits: string[];
  wallet: Wallet | null;
}

export interface SubscriptionInfo {
  planName: string;
  status: string;
  amountTotal: number;
  amountUsed: number;
  amountRemaining: number;
  amountDisplay: string;
  startTime: number;
  endTime: number;
  daysRemaining: number;
  lastResetTime: number;
  nextResetTime: number;
  hoursToReset: number;
  resetPeriodDisplay: string;
}

export interface AccountInfo {
  displayName: string;
  walletQuota: number;
  walletUsed: number;
  walletDisplay: string;
  subscriptions: SubscriptionInfo[];
  walletFirst: boolean;
}

export interface SavedCreds {
  userId: string;
  tokenHint: string;
}

export const api = {
  status: () => invoke<Status>("get_status"),
  fetchModels: (key: string) => invoke<ModelInfo[]>("fetch_models", { key }),
  apply: (request: { key: string; codex: boolean; claude: boolean; codexModel: string | null }) =>
    invoke<ApplyResult>("apply", { request }),
  refresh: () => invoke<ApplyResult>("refresh"),
  restore: (target: "codex" | "claude") => invoke<string>("restore", { target }),
  /** key 为空时用已接入工具配置里的 Key */
  keyUsage: (key: string | null) => invoke<KeyUsage>("key_usage", { key }),
  /** 两个都给就用给的（成功后记住），都不给就用记住的 */
  account: (token: string | null, userId: string | null) => invoke<AccountInfo>("get_account", { token, userId }),
  savedAccount: () => invoke<SavedCreds | null>("saved_account"),
  forgetAccount: () => invoke<void>("forget_account"),
};

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
