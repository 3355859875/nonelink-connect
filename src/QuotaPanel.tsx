import { useEffect, useState } from "react";
import { api, errorText, type AccountInfo, type KeyUsage, type SavedCreds, type SubscriptionInfo } from "./api";

/**
 * 额度面板。主数字按优先级挑一个：
 * 1. Key 过期 / 额度用完 → 提示
 * 2. Key 有限额 → Key 剩余额度
 * 3. Key 无限额 → 生效中的订阅（需要访问令牌）
 * 4. 没有订阅 → 账户余额
 * 已到期的订阅默认收起。
 */
export default function QuotaPanel(props: {
  /** 刚验证、还没写入的 Key；为空时后端用已接入工具里的 Key */
  pendingKey: string | null;
  /** 变化时重新查询 */
  reloadSignal: number;
}) {
  const [usage, setUsage] = useState<KeyUsage | null>(null);
  const [usageError, setUsageError] = useState<string | null>(null);
  const [account, setAccount] = useState<AccountInfo | null>(null);
  const [accountError, setAccountError] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedCreds | null>(null);
  const [loading, setLoading] = useState(false);
  const [formOpen, setFormOpen] = useState(false);
  const [loadedAt, setLoadedAt] = useState<Date | null>(null);

  async function load() {
    setLoading(true);
    setUsageError(null);
    setAccountError(null);
    const keyTask = api
      .keyUsage(props.pendingKey)
      .then(setUsage)
      .catch((e) => {
        setUsage(null);
        setUsageError(errorText(e));
      });
    const accountTask = api
      .savedAccount()
      .then(async (creds) => {
        setSaved(creds);
        if (!creds) {
          setAccount(null);
          return;
        }
        try {
          setAccount(await api.account(null, null));
        } catch (e) {
          setAccount(null);
          setAccountError(errorText(e));
        }
      })
      .catch(() => setSaved(null));
    await Promise.all([keyTask, accountTask]);
    setLoadedAt(new Date());
    setLoading(false);
  }

  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.pendingKey, props.reloadSignal]);

  const now = Date.now();
  const subs = account?.subscriptions ?? [];
  const activeSubs = subs.filter((s) => isActive(s, now));
  const pastSubs = subs.filter((s) => !isActive(s, now));
  const wallet = account
    ? { display: account.walletDisplay, note: "账户钱包" }
    : usage?.wallet
      ? { display: usage.wallet.display, note: usage.wallet.source === "token" ? "账户钱包" : "账户钱包（账单接口推算）" }
      : null;

  const hero = pickHero(usage, activeSubs, wallet);
  const heroSub = hero.kind === "sub" ? hero.sub : null;
  const otherActiveSubs = activeSubs.filter((s) => s !== heroSub);

  return (
    <section className="quota" aria-label="额度">
      <div className="quota-head">
        <h2>额度</h2>
        <span className="quota-stamp">
          {loading ? "查询中…" : loadedAt ? `更新于 ${loadedAt.toLocaleTimeString("zh-CN", { hour12: false })}` : ""}
        </span>
        <button type="button" className="link" disabled={loading} onClick={load}>
          ↻ 刷新
        </button>
      </div>

      {usageError && !usage && <p className="error" role="alert">{usageError}</p>}

      {usage && <Hero hero={hero} />}

      {usage && (
        <dl className="key-facts">
          <div>
            <dt>Key</dt>
            <dd>
              <code>{usage.keyHint}</code>
              {usage.name && <span className="muted"> · {usage.name}</span>}
            </dd>
          </div>
          <div>
            <dt>额度</dt>
            <dd>
              {usage.unlimited ? "不限额" : `共 ${usage.grantedDisplay}`}
              <span className="muted"> · 已用 {usage.usedDisplay}</span>
            </dd>
          </div>
          <div>
            <dt>到期</dt>
            <dd className={usage.expired ? "bad" : ""}>
              {usage.expiresAt === 0
                ? "永不过期"
                : `${fullDate(usage.expiresAt)}${usage.expired ? "（已过期）" : `（还剩 ${usage.daysLeft} 天）`}`}
            </dd>
          </div>
          {usage.modelLimits.length > 0 && (
            <div>
              <dt>模型</dt>
              <dd title={usage.modelLimits.join("\n")}>限 {usage.modelLimits.length} 个模型</dd>
            </div>
          )}
          {wallet && hero.kind !== "wallet" && (
            <div>
              <dt>余额</dt>
              <dd>
                {wallet.display}
                <span className="muted"> · {wallet.note}</span>
              </dd>
            </div>
          )}
        </dl>
      )}

      {otherActiveSubs.map((sub, i) => (
        <SubCard key={i} sub={sub} />
      ))}

      {pastSubs.length > 0 && (
        <details className="past-subs">
          <summary>已到期的订阅（{pastSubs.length}）</summary>
          {pastSubs.map((sub, i) => (
            <SubCard key={i} sub={sub} />
          ))}
        </details>
      )}

      <SubscriptionSettings
        saved={saved}
        error={accountError}
        open={formOpen}
        setOpen={setFormOpen}
        onSaved={(info, creds) => {
          setAccount(info);
          setSaved(creds);
          setAccountError(null);
          setFormOpen(false);
        }}
        onForget={async () => {
          await api.forgetAccount().catch(() => undefined);
          setSaved(null);
          setAccount(null);
          setAccountError(null);
        }}
      />
    </section>
  );
}

type HeroData =
  | { kind: "bad"; title: string; detail: string }
  | { kind: "key"; usage: KeyUsage }
  | { kind: "sub"; sub: SubscriptionInfo }
  | { kind: "wallet"; display: string; note: string }
  | { kind: "unlimited" };

function pickHero(
  usage: KeyUsage | null,
  activeSubs: SubscriptionInfo[],
  wallet: { display: string; note: string } | null,
): HeroData {
  if (usage?.expired) return { kind: "bad", title: "Key 已过期", detail: `${fullDate(usage.expiresAt)} 到期，请到控制台续期或换一把 Key。` };
  if (usage?.exhausted) return { kind: "bad", title: "Key 额度已用完", detail: `共 ${usage.grantedDisplay}，请到控制台调整这把 Key 的额度。` };
  if (usage && !usage.unlimited) return { kind: "key", usage };
  if (activeSubs.length > 0) {
    // 多个订阅时先展示最早到期的
    const sub = [...activeSubs].sort((a, b) => (a.endTime || Infinity) - (b.endTime || Infinity))[0];
    return { kind: "sub", sub };
  }
  if (wallet) return { kind: "wallet", ...wallet };
  return { kind: "unlimited" };
}

function Hero({ hero }: { hero: HeroData }) {
  switch (hero.kind) {
    case "bad":
      return (
        <div className="hero hero--bad">
          <p className="hero-label">注意</p>
          <p className="hero-value">{hero.title}</p>
          <p className="hero-meta">{hero.detail}</p>
        </div>
      );
    case "key":
      return (
        <div className="hero">
          <p className="hero-label">Key 剩余额度</p>
          <p className="hero-value">{hero.usage.availableDisplay}</p>
          <Bar percent={hero.usage.usedPercent} />
          <p className="hero-meta">
            已用 {hero.usage.usedDisplay} / 共 {hero.usage.grantedDisplay}
          </p>
        </div>
      );
    case "sub": {
      const s = hero.sub;
      const pct = s.amountTotal > 0 ? (s.amountUsed / s.amountTotal) * 100 : 0;
      const [remaining, total] = s.amountDisplay.split(" / ");
      return (
        <div className="hero">
          <p className="hero-label">
            订阅 · {s.planName} · {s.resetPeriodDisplay}剩余
          </p>
          <p className="hero-value">
            {remaining}
            {total && <span className="hero-total"> / {total}</span>}
          </p>
          <Bar percent={pct} />
          <p className="hero-meta">
            {s.nextResetTime > 0 && <span>{shortDate(s.nextResetTime)} 重置（{relHours(s.hoursToReset)}）</span>}
            {s.endTime > 0 && <span>{fullDate(s.endTime)} 到期（还剩 {s.daysRemaining} 天）</span>}
          </p>
        </div>
      );
    }
    case "wallet":
      return (
        <div className="hero">
          <p className="hero-label">账户余额</p>
          <p className="hero-value">{hero.display}</p>
          <p className="hero-meta">Key 不限额，按账户余额扣费。</p>
        </div>
      );
    case "unlimited":
      return (
        <div className="hero hero--quiet">
          <p className="hero-label">Key 不限额</p>
          <p className="hero-value">按账户扣费</p>
          <p className="hero-meta">
            用 Key 查不到账户余额。可以在控制台给这把 Key 开启「允许查询用户额度」，或在下方填写访问令牌查看订阅与余额。
          </p>
        </div>
      );
  }
}

function Bar({ percent }: { percent: number }) {
  const pct = Math.max(0, Math.min(100, percent));
  return (
    <div className="bar" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100} aria-label="已用比例">
      <div className={`bar-fill ${pct >= 90 ? "bar-fill--hot" : ""}`} style={{ width: `${pct}%` }} />
    </div>
  );
}

function SubCard({ sub }: { sub: SubscriptionInfo }) {
  const active = isActive(sub, Date.now());
  const pct = sub.amountTotal > 0 ? (sub.amountUsed / sub.amountTotal) * 100 : 0;
  return (
    <div className={`sub-card ${active ? "" : "past"}`}>
      <div className="sub-head">
        <span className="sub-name">{sub.planName}</span>
        <span className={`badge ${active ? "badge--on" : ""}`}>{active ? "生效中" : statusText(sub.status)}</span>
      </div>
      {active ? (
        <>
          <div className="sub-row">
            <span className="muted">{sub.resetPeriodDisplay}剩余</span>
            <span className="mono">{sub.amountDisplay}</span>
          </div>
          <Bar percent={pct} />
          <p className="sub-meta">
            {fullDate(sub.endTime)} 到期 · {shortDate(sub.nextResetTime)} 重置
          </p>
        </>
      ) : (
        <p className="sub-meta">
          {fullDate(sub.startTime)} — {fullDate(sub.endTime)}
        </p>
      )}
    </div>
  );
}

function SubscriptionSettings(props: {
  saved: SavedCreds | null;
  error: string | null;
  open: boolean;
  setOpen: (v: boolean) => void;
  onSaved: (info: AccountInfo, creds: SavedCreds) => void;
  onForget: () => void;
}) {
  const [token, setToken] = useState("");
  const [userId, setUserId] = useState(props.saved?.userId ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (props.saved) setUserId(props.saved.userId);
  }, [props.saved]);

  async function submit() {
    setBusy(true);
    setError(null);
    try {
      const info = await api.account(token.trim(), userId.trim());
      const creds = await api.savedAccount();
      setToken("");
      props.onSaved(info, creds ?? { userId: userId.trim(), tokenHint: "" });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="sub-settings">
      {!props.open && (
        <p className="sub-settings-line">
          {props.saved ? (
            <>
              <span>
                订阅查询：用户 {props.saved.userId} · <code>{props.saved.tokenHint}</code>
              </span>
              <button type="button" className="link" onClick={() => props.setOpen(true)}>
                更换
              </button>
              <button type="button" className="link" onClick={props.onForget}>
                移除
              </button>
            </>
          ) : (
            <button type="button" className="link" onClick={() => props.setOpen(true)}>
              查看订阅额度？填写访问令牌 ▸
            </button>
          )}
        </p>
      )}
      {props.error && !props.open && <p className="error">订阅查询失败：{props.error}</p>}
      {props.open && (
        <form
          className="sub-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (token.trim() && userId.trim() && !busy) submit();
          }}
        >
          <p className="hint">
            订阅信息只能用「访问令牌」查：控制台「个人设置 → 安全设置 → 系统访问令牌」生成（<code>nap_…</code>，不是 API Key），用户 ID
            在同一页。只保存在本机。
          </p>
          <div className="sub-form-row">
            <input
              type="password"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder="访问令牌 nap_…"
              autoComplete="off"
              spellCheck={false}
              aria-label="访问令牌"
            />
            <input
              type="text"
              className="uid"
              value={userId}
              onChange={(e) => setUserId(e.target.value)}
              placeholder="用户 ID"
              inputMode="numeric"
              autoComplete="off"
              aria-label="用户 ID"
            />
          </div>
          <div className="sub-form-row">
            <button type="submit" className="primary" disabled={!token.trim() || !userId.trim() || busy}>
              {busy ? "查询中…" : "保存并查询"}
            </button>
            <button type="button" className="ghost" onClick={() => props.setOpen(false)}>
              取消
            </button>
          </div>
          {error && <p className="error" role="alert">{error}</p>}
        </form>
      )}
    </div>
  );
}

function isActive(s: SubscriptionInfo, now: number) {
  return s.status === "active" && (s.endTime === 0 || s.endTime * 1000 > now);
}

function statusText(s: string) {
  return { expired: "已到期", cancelled: "已取消", active: "已到期" }[s] ?? s;
}

function fullDate(unix: number) {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleDateString("zh-CN", { year: "numeric", month: "numeric", day: "numeric" });
}

function shortDate(unix: number) {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleString("zh-CN", {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

function relHours(h: number) {
  if (h < 1) return "不到 1 小时后";
  if (h < 48) return `${h} 小时后`;
  return `${Math.floor(h / 24)} 天后`;
}
