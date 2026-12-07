import { useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getVersion } from "@tauri-apps/api/app";
import { api, errorText, type ApplyResult, type ModelInfo, type Status } from "./api";
import QuotaPanel from "./QuotaPanel";
import UpdateBanner from "./UpdateBanner";
import logo from "./assets/logo-mark.png";
import "./App.css";

type Busy = null | "verify" | "apply" | "refresh" | "restore-codex" | "restore-claude";

export default function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [key, setKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [models, setModels] = useState<ModelInfo[] | null>(null);
  const [useCodex, setUseCodex] = useState(true);
  const [useClaude, setUseClaude] = useState(true);
  const [codexModel, setCodexModel] = useState<string>("");
  const [busy, setBusy] = useState<Busy>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ApplyResult | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // 接入设置（01–03）是否展开：已接入时默认收起
  const [setupOpen, setSetupOpen] = useState(false);
  const [appliedKey, setAppliedKey] = useState<string | null>(null);
  const [reloadSignal, setReloadSignal] = useState(0);
  const [version, setVersion] = useState("");

  const codexModels = useMemo(() => models?.filter((m) => m.target === "codex") ?? [], [models]);
  const claudeModels = useMemo(() => models?.filter((m) => m.target === "claude") ?? [], [models]);
  const otherModels = useMemo(() => models?.filter((m) => m.target === "other") ?? [], [models]);

  async function loadStatus(): Promise<Status | null> {
    try {
      const next = await api.status();
      setStatus(next);
      return next;
    } catch (e) {
      setError(errorText(e));
      return null;
    }
  }

  // 启动：读状态；已接入的工具自动同步一次最新模型列表。
  useEffect(() => {
    getVersion().then(setVersion).catch(() => undefined);
    (async () => {
      const current = await api.status().catch((e) => {
        setError(errorText(e));
        return null;
      });
      setStatus(current);
      setSetupOpen(!isConfigured(current));
      if (current && (current.codex.configured || current.claude.configured)) {
        setBusy("refresh");
        try {
          const refreshed = await api.refresh();
          const problems = [refreshed.codexError, refreshed.claudeError].filter(Boolean);
          setNotice(
            problems.length
              ? `自动同步模型列表时出了问题：${problems.join("；")}`
              : `已从 NoneLink 同步最新模型列表（${new Date().toLocaleTimeString("zh-CN", { hour12: false })}）`,
          );
          await loadStatus();
        } catch (e) {
          setNotice(`自动同步模型列表失败：${errorText(e)}`);
        } finally {
          setBusy(null);
        }
      }
    })();
  }, []);

  async function verify() {
    setError(null);
    setResult(null);
    setModels(null);
    setBusy("verify");
    try {
      const list = await api.fetchModels(key);
      setModels(list);
      const codexList = list.filter((m) => m.target === "codex");
      setUseCodex(codexList.length > 0);
      setUseClaude(list.some((m) => m.target === "claude"));
      const current = status?.codex.model;
      setCodexModel(codexList.some((m) => m.id === current) ? current! : codexList[0]?.id ?? "");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function apply() {
    setError(null);
    setResult(null);
    setBusy("apply");
    try {
      const res = await api.apply({
        key,
        codex: useCodex,
        claude: useClaude,
        codexModel: useCodex && codexModel ? codexModel : null,
      });
      setResult(res);
      await loadStatus();
      if (res.codex || res.claude) {
        // 写入成功：收起接入设置，额度面板改用已写入的 Key
        setAppliedKey(key.trim());
        setSetupOpen(false);
        setReloadSignal((n) => n + 1);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function restore(target: "codex" | "claude") {
    const name = target === "codex" ? "Codex" : "Claude Code";
    setError(null);
    setBusy(target === "codex" ? "restore-codex" : "restore-claude");
    try {
      const backup = await api.restore(target);
      const next = await loadStatus();
      setResult(null);
      setReloadSignal((n) => n + 1);
      if (!isConfigured(next)) setSetupOpen(true);
      setNotice(`${name} 已恢复。恢复前的配置备份在 ${backup}`);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  const canApply = !!models && (useCodex || useClaude) && busy === null;
  const consoleUrl = `${status?.baseUrl ?? "https://nonelink.top"}/console/token`;
  const configured = isConfigured(status);
  const typedKey = key.trim();
  // 刚验证、还没写入的 Key 直接拿来查额度；否则用已接入工具里的 Key
  const pendingKey = models && typedKey && typedKey !== appliedKey ? typedKey : null;
  const showQuota = configured || !!pendingKey;

  return (
    <main className="page">
      <header className="masthead">
        <img src={logo} alt="" className="mark" />
        <div className="masthead-text">
          <h1>NoneLink</h1>
          <p className="lede">填一把 Key，Codex 与 Claude Code 即刻接入。</p>
        </div>
        <ul className="pills" aria-label="接入状态">
          <li className={status?.codex.configured ? "on" : ""}>Codex</li>
          <li className={status?.claude.configured ? "on" : ""}>Claude Code</li>
        </ul>
      </header>

      <UpdateBanner />
      {busy === "refresh" && <p className="notice">正在从 NoneLink 同步最新模型列表…</p>}
      {notice && busy !== "refresh" && <p className="notice">{notice}</p>}
      {status?.codex.credentialStore && status.codex.credentialStore !== "file" && (
        <p className="warn">
          Codex 配置了 <code>cli_auth_credentials_store = "{status.codex.credentialStore}"</code>，登录信息可能存在系统钥匙串里。
          NoneLink 的 Key 写在供应商配置里，一般不受影响；如果 App 仍提示登录，请把它改回 <code>file</code>。
        </p>
      )}

      {showQuota && <QuotaPanel pendingKey={pendingKey} reloadSignal={reloadSignal} />}

      {result && <ResultPanel result={result} />}

      <section className={`setup ${setupOpen ? "open" : ""}`}>
        <button
          type="button"
          className="setup-toggle"
          aria-expanded={setupOpen}
          onClick={() => setSetupOpen((v) => !v)}
        >
          <span className="setup-title">接入设置</span>
          <span className="setup-summary">{setupSummary(status)}</span>
          <span className="setup-chev" aria-hidden>
            {setupOpen ? "收起 ▴" : "更换 Key / 模型 ▾"}
          </span>
        </button>

        {setupOpen && (
          <div className="setup-body">
            <div className="tools">
              <ToolCard
                name="Codex"
                sub="CLI 与桌面 App 共用"
                configured={!!status?.codex.configured}
                lines={
                  status?.codex.configured
                    ? [
                        `Key ${status.codex.keyHint ?? "—"}`,
                        `默认模型 ${status.codex.model ?? "—"} · 共 ${status.codex.catalogModels} 个模型`,
                      ]
                    : [detectCodex(status)]
                }
                busy={busy === "restore-codex"}
                onRestore={() => restore("codex")}
                disabled={busy !== null}
              />
              <ToolCard
                name="Claude Code"
                sub="命令行"
                configured={!!status?.claude.configured}
                lines={
                  status?.claude.configured
                    ? [`Key ${status.claude.keyHint ?? "—"}`, aliasLine(status.claude.aliases)]
                    : [status?.claude.cliPath ? "已检测到 claude 命令" : "未检测到 claude 命令（不影响写入配置）"]
                }
                busy={busy === "restore-claude"}
                onRestore={() => restore("claude")}
                disabled={busy !== null}
              />
            </div>

            <div className="step">
              <h2>
                <span className="num">01</span>填写 Key
              </h2>
              <p className="hint">
                在 NoneLink 控制台的「令牌」页面创建一把 Key。
                <button type="button" className="link" onClick={() => openUrl(consoleUrl)}>
                  打开控制台 ↗
                </button>
              </p>
              <form
                className="key-row"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (key.trim() && busy === null) verify();
                }}
              >
                <input
                  type={showKey ? "text" : "password"}
                  value={key}
                  onChange={(e) => {
                    setKey(e.target.value);
                    setModels(null);
                    setResult(null);
                  }}
                  placeholder="sk-…"
                  autoComplete="off"
                  spellCheck={false}
                  aria-label="NoneLink Key"
                />
                <button type="button" className="ghost" onClick={() => setShowKey((v) => !v)}>
                  {showKey ? "隐藏" : "显示"}
                </button>
                <button type="submit" className="primary" disabled={!key.trim() || busy !== null}>
                  {busy === "verify" ? "验证中…" : "验证并获取模型"}
                </button>
              </form>
            </div>

            {models && (
              <div className="step">
                <h2>
                  <span className="num">02</span>这把 Key 可用的模型
                </h2>
                <ModelGroup title="Codex" items={codexModels} />
                <ModelGroup title="Claude Code" items={claudeModels} />
                {otherModels.length > 0 && <ModelGroup title="其他（不写入）" items={otherModels} muted />}
              </div>
            )}

            {models && (
              <div className="step">
                <h2>
                  <span className="num">03</span>写入配置
                </h2>
                <label className={`check ${codexModels.length === 0 ? "off" : ""}`}>
                  <input
                    type="checkbox"
                    checked={useCodex}
                    disabled={codexModels.length === 0}
                    onChange={(e) => setUseCodex(e.target.checked)}
                  />
                  <span>
                    Codex
                    {codexModels.length === 0 && <em>这把 Key 没有 GPT 系列模型</em>}
                  </span>
                </label>
                {useCodex && codexModels.length > 0 && (
                  <label className="select-row">
                    默认模型
                    <select value={codexModel} onChange={(e) => setCodexModel(e.target.value)}>
                      {codexModels.map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.id}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
                <label className={`check ${claudeModels.length === 0 ? "off" : ""}`}>
                  <input
                    type="checkbox"
                    checked={useClaude}
                    disabled={claudeModels.length === 0}
                    onChange={(e) => setUseClaude(e.target.checked)}
                  />
                  <span>
                    Claude Code
                    {claudeModels.length === 0 && <em>这把 Key 没有 Claude 系列模型</em>}
                  </span>
                </label>
                <p className="hint">写入前会自动备份原配置，随时可以在上方「恢复原配置」。</p>
                <button type="button" className="primary wide" disabled={!canApply} onClick={apply}>
                  {busy === "apply" ? "写入中…" : "写入配置"}
                </button>
              </div>
            )}
          </div>
        )}
      </section>

      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}

      <footer className="foot">
        <span>{status?.baseUrl ?? ""}</span>
        <span>{version ? `v${version}` : ""}</span>
      </footer>
    </main>
  );
}

function isConfigured(status: Status | null): boolean {
  return !!status && (status.codex.configured || status.claude.configured);
}

function setupSummary(status: Status | null): string {
  if (!isConfigured(status)) return "填 Key → 选模型 → 写入";
  const parts: string[] = [];
  const hint = status!.codex.keyHint ?? status!.claude.keyHint;
  if (hint) parts.push(`Key ${hint}`);
  if (status!.codex.configured) parts.push(`Codex ${status!.codex.model ?? ""}`.trim());
  if (status!.claude.configured) parts.push("Claude Code");
  return parts.join(" · ");
}

function detectCodex(status: Status | null): string {
  if (!status) return "";
  const found = [status.codex.appInstalled && "桌面 App", status.codex.cliPath && "CLI"].filter(Boolean);
  return found.length ? `已检测到 ${found.join("、")}` : "未检测到 Codex（不影响写入配置）";
}

function aliasLine(aliases: Record<string, string>): string {
  const order = ["opus", "sonnet", "haiku", "fable"];
  const entries = Object.entries(aliases).sort(([a], [b]) => order.indexOf(a) - order.indexOf(b));
  if (!entries.length) return "模型从 NoneLink 实时获取";
  return entries.map(([alias, model]) => `${alias} → ${model}`).join(" · ");
}

function ToolCard(props: {
  name: string;
  sub: string;
  configured: boolean;
  lines: string[];
  busy: boolean;
  disabled: boolean;
  onRestore: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  return (
    <article className={`tool ${props.configured ? "on" : ""}`}>
      <div className="tool-head">
        <h3>{props.name}</h3>
        <span className="badge">{props.configured ? "已接入" : "未接入"}</span>
      </div>
      <p className="tool-sub">{props.sub}</p>
      {props.lines.map((line) => (
        <p key={line} className="tool-line">
          {line}
        </p>
      ))}
      {props.configured && !confirming && (
        <button type="button" className="link" disabled={props.disabled} onClick={() => setConfirming(true)}>
          {props.busy ? "恢复中…" : "恢复原配置"}
        </button>
      )}
      {props.configured && confirming && (
        <div className="confirm">
          <span>恢复成接入前的配置？当前配置会先备份。</span>
          <button
            type="button"
            className="link danger"
            onClick={() => {
              setConfirming(false);
              props.onRestore();
            }}
          >
            确定恢复
          </button>
          <button type="button" className="link" onClick={() => setConfirming(false)}>
            取消
          </button>
        </div>
      )}
    </article>
  );
}

function ModelGroup(props: { title: string; items: ModelInfo[]; muted?: boolean }) {
  return (
    <div className={`group ${props.muted ? "muted" : ""}`}>
      <h4>
        {props.title} <span>{props.items.length}</span>
      </h4>
      {props.items.length === 0 ? (
        <p className="hint">无</p>
      ) : (
        <ul className="chips">
          {props.items.map((m) => (
            <li key={m.id}>{m.id}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

function ResultPanel({ result }: { result: ApplyResult }) {
  return (
    <section className="result" aria-live="polite">
      {result.codex && (
        <div>
          <h4>Codex 已接入</h4>
          <p>
            默认模型 <code>{result.codex.model}</code>，共 {result.codex.models.length} 个模型。
            <strong>请完全退出并重新打开 Codex App</strong>，CLI 新开会话即可。
          </p>
          <p className="path">配置：{result.codex.configPath}</p>
          <p className="path">备份：{result.codex.backupDir}</p>
        </div>
      )}
      {result.codexError && <p className="error">Codex 没有写入：{result.codexError}</p>}
      {result.claude && (
        <div>
          <h4>Claude Code 已接入</h4>
          <p>
            {aliasLine(result.claude.aliases)}。新开一个 <code>claude</code> 会话生效，<code>/model</code> 里能看到 NoneLink 的全部模型。
          </p>
          <p className="path">配置：{result.claude.settingsPath}</p>
          <p className="path">备份：{result.claude.backupDir}</p>
        </div>
      )}
      {result.claudeError && <p className="error">Claude Code 没有写入：{result.claudeError}</p>}
    </section>
  );
}
