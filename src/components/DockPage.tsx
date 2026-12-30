import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import { errText } from "../lib";
import type { Environment } from "../types";

/**
 * 停靠栏 Dock：常驻置顶窄条（?dock=1&pos=left|top）。
 * 运行中点击 = 置前该浏览器窗口；未运行点击 = 启动该环境。
 */
export default function DockPage() {
  const pos = new URLSearchParams(location.search).get("pos") === "top" ? "top" : "left";
  const [envs, setEnvs] = useState<Environment[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    try {
      setEnvs(await api.listEnvironments());
    } catch {
      /* transient poll failure: keep last state */
    }
  }, []);

  useEffect(() => {
    reload();
    const timer = setInterval(reload, 2000);
    return () => clearInterval(timer);
  }, [reload]);

  async function onEnvClick(env: Environment) {
    if (busyId) return;
    setBusyId(env.id);
    setError(null);
    try {
      if (env.running) await api.focusEnvironment(env.id);
      else await api.launchEnvironment(env.id);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusyId(null);
      reload();
    }
  }

  return (
    <div className={`dock dock-${pos}`} data-tauri-drag-region>
      <button
        className="dock-tool"
        title="打开千面浏览器主窗口"
        onClick={() => api.showMainWindow().catch((e) => setError(errText(e)))}
      >
        ⌂
      </button>
      <div className="dock-items">
        {envs.map((env) => {
          const label = env.dockLabel?.trim() || env.name;
          const icon = env.dockIcon?.trim() || [...label][0] || "?";
          return (
            <button
              key={env.id}
              className={`dock-item ${env.running ? "dock-item-on" : "dock-item-off"}`}
              title={`${env.name}${env.running ? "（运行中，点击置前）" : "（点击启动）"}`}
              disabled={busyId === env.id}
              onClick={() => onEnvClick(env)}
            >
              <span className="dock-icon">{busyId === env.id ? "…" : icon}</span>
              <span className="dock-label">{label}</span>
              <span className={`dock-dot ${env.running ? "dock-dot-on" : ""}`} />
            </button>
          );
        })}
        {envs.length === 0 && <div className="dock-empty">无环境</div>}
      </div>
      {error && (
        <div className="dock-error" title={error} onClick={() => setError(null)}>
          {error}
        </div>
      )}
      <button
        className="dock-tool"
        title="关闭停靠栏"
        onClick={() => api.closeDock().catch(() => {})}
      >
        ✕
      </button>
    </div>
  );
}
