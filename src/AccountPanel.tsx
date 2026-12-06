import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorText } from "./api";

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

type Phase = "idle" | "verifying" | "ready" | "refreshing";

function ts(unix: number): string {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleString("zh-CN", {
    month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false,
  });
}

function statusLabel(s: string) {
  switch (s) {
    case "active": return { text: "生效中", cls: "ok" };
    case "expired": return { text: "已到期", cls: "muted" };
    case "cancelled": return { text: "已取消", cls: "muted" };
    default: return { text: s, cls: "muted" };
  }
}

export default function AccountPanel() {
  const [token, setToken] = useState("");
  const [userId, setUserId] = useState("");
  const [showToken, setShowToken] = useState(false);
  const [phase, setPhase] = useState<Phase>("idle");
  const [account, setAccount] = useState<AccountInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function load(refreshing = false) {
    setError(null);
    setPhase(refreshing ? "refreshing" : "verifying");
    try {
      const info = await invoke<AccountInfo>("get_account", { token: token.trim(), userId: userId.trim() });
      setAccount(info);
      setPhase("ready");
    } catch (e) {
      setError(errorText(e));
      setPhase("idle");
    }
  }

  const canLoad = token.trim().length > 0 && userId.trim().length > 0;
  const activeSubs = account?.subscriptions.filter(s => s.status === "active") ?? [];
  const inactiveSubs = account?.subscriptions.filter(s => s.status !== "active") ?? [];

  return (
    <section className="step account-panel">
      <h2>
        <span className="num">04</span>账户余额
        <span className="optional">可选</span>
      </h2>
      <p className="hint">
        填写「访问令牌」和「用户 ID」后，可以在这里查看钱包余额和订阅情况。
        访问令牌在 NoneLink 控制台「个人设置 → 安全设置 → 系统访问令牌」生成，
        格式为 <code>nap_…</code>，与 API Key（<code>sk-…</code>）不同。
      </p>

      <form className="account-form" onSubmit={e => { e.preventDefault(); if (canLoad && phase === "idle") load(); }}>
        <label className="field">
          <span>访问令牌</span>
          <div className="key-row">
            <input
              type={showToken ? "text" : "password"}
              value={token}
              onChange={e => { setToken(e.target.value); setAccount(null); }}
              placeholder="nap_…"
              autoComplete="off"
              spellCheck={false}
              aria-label="访问令牌"
            />
            <button type="button" className="ghost" onClick={() => setShowToken(v => !v)}>
              {showToken ? "隐藏" : "显示"}
            </button>
          </div>
        </label>
        <label className="field field--short">
          <span>用户 ID</span>
          <input
            type="text"
            value={userId}
            onChange={e => { setUserId(e.target.value); setAccount(null); }}
            placeholder="62"
            autoComplete="off"
            inputMode="numeric"
            aria-label="用户 ID"
          />
        </label>
        <button type="submit" className="primary" disabled={!canLoad || phase !== "idle"}>
          {phase === "verifying" ? "查询中…" : "查询余额"}
        </button>
      </form>

      {error && <p className="error" role="alert">{error}</p>}

      {account && (
        <div className="account-result">
          <div className="account-header">
            <span className="account-name">{account.displayName}</span>
            {account.subscriptions.length === 0 && (
              <span className="account-wallet">
                钱包余额 <strong>{account.walletDisplay}</strong>
              </span>
            )}
          </div>

          {activeSubs.map((sub, i) => (
            <SubCard key={i} sub={sub} walletDisplay={account.walletDisplay} walletFirst={account.walletFirst} />
          ))}

          {activeSubs.length === 0 && account.subscriptions.length > 0 && (
            <p className="hint">暂无生效中的订阅。</p>
          )}

          {inactiveSubs.length > 0 && (
            <details className="sub-history">
              <summary>历史订阅（{inactiveSubs.length}）</summary>
              {inactiveSubs.map((sub, i) => (
                <SubCard key={i} sub={sub} walletDisplay={account.walletDisplay} walletFirst={account.walletFirst} />
              ))}
            </details>
          )}

          <button
            type="button"
            className="link"
            disabled={phase === "refreshing"}
            onClick={() => load(true)}
          >
            {phase === "refreshing" ? "刷新中…" : "↻ 刷新"}
          </button>
        </div>
      )}
    </section>
  );
}

function SubCard({ sub, walletDisplay, walletFirst }: { sub: SubscriptionInfo; walletDisplay: string; walletFirst: boolean }) {
  const { text: stText, cls: stCls } = statusLabel(sub.status);
  const pct = sub.amountTotal > 0 ? Math.min(100, (sub.amountUsed / sub.amountTotal) * 100) : 0;
  const isActive = sub.status === "active";

  return (
    <div className={`sub-card ${isActive ? "sub-card--active" : "sub-card--inactive"}`}>
      <div className="sub-head">
        <span className="sub-name">{sub.planName}</span>
        <span className={`badge badge--${stCls}`}>{stText}</span>
      </div>

      {isActive && (
        <>
          <div className="sub-quota-row">
            <span className="sub-quota-label">{sub.resetPeriodDisplay}配额</span>
            <span className="sub-quota-value">{sub.amountDisplay}</span>
          </div>
          <div className="quota-bar" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
            <div className="quota-bar__fill" style={{ width: `${pct}%` }} />
          </div>
          <div className="sub-meta">
            <span>到期 {ts(sub.endTime)}（还剩 {sub.daysRemaining} 天）</span>
            <span>下次重置 {ts(sub.nextResetTime)}（{sub.hoursToReset} 小时后）</span>
          </div>
          {!walletFirst && (
            <p className="sub-overflow-hint">
              订阅配额用完后自动消耗钱包余额 {walletDisplay}
            </p>
          )}
        </>
      )}

      {!isActive && (
        <div className="sub-meta">
          <span>{ts(sub.startTime)} — {ts(sub.endTime)}</span>
        </div>
      )}
    </div>
  );
}
