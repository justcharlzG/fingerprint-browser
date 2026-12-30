import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { errText } from "../lib";
import type { Environment } from "../types";

/**
 * 停靠栏 Dock：常驻置顶窄条（?dock=1&pos=left|top）。
 * 只显示已打开（running）的浏览器，点击 = 置前切换，不提供启动功能。
 * 窗口长边跟随运行数：轮询发现数量变化时让后端原地 resize。
 */
export default function DockPage() {
  const pos = new URLSearchParams(location.search).get("pos") === "top" ? "top" : "left";
  const [envs, setEnvs] = useState<Environment[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const runningCountRef = useRef<number | null>(null);

  const reload = useCallback(async () => {
    try {
      const list = await api.listEnvironments();
      setEnvs(list);
      const count = list.filter((e) => e.running).length;
      // First poll only records the baseline (backend sized the window on
      // open); resize only when the running count actually changes.
      if (runningCountRef.current !== null && runningCountRef.current !== count) {
        api.openDock(pos, true).catch(() => {});
      }
      runningCountRef.current = count;
    } catch {
      /* transient poll failure: keep last state */
    }
  }, [pos]);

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
      await api.focusEnvironment(env.id);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusyId(null);
      reload();
    }
  }

  const running = envs.filter((e) => e.running);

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
        {running.map((env) => {
          const label = env.dockLabel?.trim() || env.name;
          const icon = env.dockIcon?.trim() || [...label][0] || "?";
          return (
            <button
              key={env.id}
              className="dock-item dock-item-on"
              title={`${env.name}（点击置前）`}
              disabled={busyId === env.id}
              onClick={() => onEnvClick(env)}
            >
              <span className="dock-icon">{busyId === env.id ? "…" : icon}</span>
              <span className="dock-label">{label}</span>
              <span className="dock-dot dock-dot-on" />
            </button>
          );
        })}
        {running.length === 0 && <div className="dock-empty">暂无打开的浏览器</div>}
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
