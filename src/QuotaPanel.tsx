import { useEffect, useState } from "react";
import { api, errorText, type AccountInfo, type KeyUsage, type SavedCreds, type SubscriptionInfo } from "./api";

/**
 * 额度面板，并排两张卡：
 * - 左「可用额度」（钱）：生效中的订阅 → 账户余额 → Key 自身限额 → 提示怎么查
 * - 右「Key 有效期」（时间）：倒计时为主，按剩余时间变色；限额是卡底一行小字，兼容不限额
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

  const now = useNow(30_000);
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

      {usage && (
        <div className="quota-grid">
          <Hero hero={hero} wallet={hero.kind === "sub" ? wallet : null} />
          <KeyCard usage={usage} now={now} quotaBar={hero.kind !== "key"} />
        </div>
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
  | { kind: "sub"; sub: SubscriptionInfo }
  | { kind: "wallet"; display: string; note: string }
  | { kind: "key"; usage: KeyUsage }
  | { kind: "unknown" };

function pickHero(
  usage: KeyUsage | null,
  activeSubs: SubscriptionInfo[],
  wallet: { display: string; note: string } | null,
): HeroData {
  if (activeSubs.length > 0) {
    // 多个订阅时先展示最早到期的
    const sub = [...activeSubs].sort((a, b) => (a.endTime || Infinity) - (b.endTime || Infinity))[0];
    return { kind: "sub", sub };
  }
  if (wallet) return { kind: "wallet", ...wallet };
  if (usage && !usage.unlimited) return { kind: "key", usage };
  return { kind: "unknown" };
}

function Hero({ hero, wallet }: { hero: HeroData; wallet: { display: string } | null }) {
  switch (hero.kind) {
    case "sub": {
      const s = hero.sub;
      const pct = s.amountTotal > 0 ? (s.amountUsed / s.amountTotal) * 100 : 0;
      const [remaining, total] = s.amountDisplay.split(" / ");
      return (
        <div className="card hero">
          <p className="card-label">
            可用额度 · 订阅 {s.planName}
          </p>
          <p className="card-value">
            {remaining}
            {total && <span className="card-total"> / {total}</span>}
          </p>
          <Bar percent={pct} />
          <p className="card-meta">
            {s.nextResetTime > 0 && <span>{s.resetPeriodDisplay}重置：{shortDate(s.nextResetTime)}（{relHours(s.hoursToReset)}）</span>}
            {s.endTime > 0 && <span>订阅到期：{fullDate(s.endTime)}（还剩 {s.daysRemaining} 天）</span>}
            {wallet && <span>账户余额：{wallet.display}</span>}
          </p>
        </div>
      );
    }
    case "wallet":
      return (
        <div className="card hero">
          <p className="card-label">可用额度 · 账户余额</p>
          <p className="card-value">{hero.display}</p>
          <p className="card-meta">
            <span>没有生效中的订阅，按余额扣费。</span>
          </p>
        </div>
      );
    case "key":
      return (
        <div className="card hero">
          <p className="card-label">可用额度 · 这把 Key 的限额</p>
          <p className="card-value">{hero.usage.availableDisplay}</p>
          <Bar percent={hero.usage.usedPercent} />
          <p className="card-meta">
            <span>
              已用 {hero.usage.usedDisplay} / 共 {hero.usage.grantedDisplay}
            </span>
          </p>
        </div>
      );
    case "unknown":
      return (
        <div className="card hero hero--quiet">
          <p className="card-label">可用额度</p>
          <p className="card-value card-value--small">按账户扣费</p>
          <p className="card-meta">
            <span>用 Key 查不到余额：在控制台给这把 Key 开启「允许查询用户额度」，或在下方填写访问令牌查看订阅与余额。</span>
          </p>
        </div>
      );
  }
}

/** Key 有效期卡：倒计时为主，限额是底部一行。 */
function KeyCard({ usage, now, quotaBar }: { usage: KeyUsage; now: number; quotaBar: boolean }) {
  const left = usage.expiresAt > 0 ? usage.expiresAt * 1000 - now : null;
  const tone = left === null ? "ok" : left <= 0 ? "bad" : left < DAY ? "bad" : left < 7 * DAY ? "soon" : "ok";
  return (
    <div className={`card key-card key-card--${tone}`}>
      <p className="card-label">
        Key 有效期 · <code>{usage.keyHint}</code>
        {usage.name && <span> · {usage.name}</span>}
      </p>
      {left === null ? (
        <>
          <p className="card-value">长期有效</p>
          <p className="card-meta">
            <span>未设置到期时间</span>
          </p>
        </>
      ) : left <= 0 ? (
        <>
          <p className="card-value">已过期</p>
          <p className="card-meta">
            <span>
              {dateTime(usage.expiresAt)} 到期，已过 {countdown(-left)}；请到控制台续期或换一把 Key
            </span>
          </p>
        </>
      ) : (
        <>
          <p className="card-value">
            <span className="card-prefix">还剩 </span>
            {countdown(left)}
          </p>
          <p className="card-meta">
            <span>{dateTime(usage.expiresAt)} 到期</span>
          </p>
        </>
      )}
      <div className={`key-quota ${usage.exhausted ? "bad" : ""}`}>
        <span className="muted">额度</span>
        {usage.unlimited ? (
          <span>
            不限额 <span className="muted">· 已用 {usage.usedDisplay}</span>
          </span>
        ) : (
          <span>
            {usage.exhausted ? "已用完" : `剩 ${usage.availableDisplay}`}
            <span className="muted"> / 共 {usage.grantedDisplay}</span>
          </span>
        )}
      </div>
      {!usage.unlimited && quotaBar && <Bar percent={usage.usedPercent} thin />}
      {usage.modelLimits.length > 0 && (
        <div className="key-quota" title={usage.modelLimits.join("\n")}>
          <span className="muted">模型</span>
          <span>限 {usage.modelLimits.length} 个</span>
        </div>
      )}
    </div>
  );
}

const DAY = 86_400_000;

/** 毫秒 → 「5 天 14 小时」「14 小时 32 分」「8 分钟」 */
function countdown(ms: number) {
  const mins = Math.floor(ms / 60_000);
  const days = Math.floor(mins / 1440);
  const hours = Math.floor((mins % 1440) / 60);
  const m = mins % 60;
  if (days > 0) return hours > 0 ? `${days} 天 ${hours} 小时` : `${days} 天`;
  if (hours > 0) return `${hours} 小时 ${m} 分`;
  return `${Math.max(1, m)} 分钟`;
}

function useNow(intervalMs: number) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}

function Bar({ percent, thin }: { percent: number; thin?: boolean }) {
  const pct = Math.max(0, Math.min(100, percent));
  return (
    <div className={`bar ${thin ? "bar--thin" : ""}`} role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100} aria-label="已用比例">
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

/** 「12月13日 周日 08:00」，不是今年时带年份 */
function dateTime(unix: number) {
  const d = new Date(unix * 1000);
  const year = d.getFullYear() === new Date().getFullYear() ? "" : `${d.getFullYear()}年`;
  const week = "日一二三四五六"[d.getDay()];
  const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  return `${year}${d.getMonth() + 1}月${d.getDate()}日 周${week} ${hm}`;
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
