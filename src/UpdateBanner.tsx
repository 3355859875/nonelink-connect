import { useEffect, useState } from "react";
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

type State =
  | { phase: "idle" }
  | { phase: "available"; version: string; body: string | null }
  | { phase: "downloading"; received: number; total: number | null }
  | { phase: "ready" }
  | { phase: "error"; message: string };

export default function UpdateBanner() {
  const [state, setState] = useState<State>({ phase: "idle" });

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const update = await check();
        if (!update || cancelled) return;
        setState({ phase: "available", version: update.version, body: update.body ?? null });
      } catch (e) {
        // 检查更新失败（比如离线）不打扰用户
        console.warn("检查更新失败：", e);
      }
    })();
    return () => { cancelled = true; };
  }, []);

  async function download() {
    if (state.phase !== "available") return;
    const version = state.version;
    setState({ phase: "downloading", received: 0, total: null });
    try {
      const update = await check();
      if (!update) return;
      let received = 0;
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setState({ phase: "downloading", received: 0, total: event.data.contentLength ?? null });
        } else if (event.event === "Progress") {
          received += event.data.chunkLength;
          setState((s) => s.phase === "downloading" ? { ...s, received } : s);
        } else if (event.event === "Finished") {
          setState({ phase: "ready" });
        }
      });
    } catch (e) {
      setState({ phase: "error", message: `下载 ${version} 失败：${e}` });
    }
  }

  if (state.phase === "idle") return null;

  if (state.phase === "available") {
    return (
      <div className="update-banner" role="status">
        <span>发现新版本 <strong>{state.version}</strong></span>
        {state.body && <span className="update-notes">{state.body}</span>}
        <button type="button" className="primary" onClick={download}>
          下载并安装
        </button>
        <button type="button" className="ghost" onClick={() => setState({ phase: "idle" })}>
          忽略
        </button>
      </div>
    );
  }

  if (state.phase === "downloading") {
    const pct = state.total ? Math.round((state.received / state.total) * 100) : null;
    return (
      <div className="update-banner" role="status">
        <span>正在下载更新…{pct !== null ? ` ${pct}%` : ""}</span>
        <progress
          value={pct ?? undefined}
          max={100}
          aria-label="下载进度"
        />
      </div>
    );
  }

  if (state.phase === "ready") {
    return (
      <div className="update-banner update-banner--ready" role="status">
        <span>更新已安装完成，重启生效。</span>
        <button type="button" className="primary" onClick={relaunch}>
          立刻重启
        </button>
      </div>
    );
  }

  if (state.phase === "error") {
    return (
      <p className="error" role="alert">
        {state.message}
      </p>
    );
  }

  return null;
}
