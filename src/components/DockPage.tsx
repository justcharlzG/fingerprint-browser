import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { errText } from "../lib";
import type { Environment } from "../types";

/**
 * 停靠栏 Dock：常驻置顶窄条（?dock=1&pos=left|top）。
 * 显示已打开（running）的浏览器 + 锁定到停靠栏（dockPinned）的浏览器；
 * 未锁定的没打开时不显示，打开后才出现。
 * 运行中点击 = 置前切换；锁定未运行点击 = 直接打开。
 * 窗口长边跟随显示数：轮询发现数量变化时让后端原地 resize。
 */
export default function DockPage() {
  const pos = new URLSearchParams(location.search).get("pos") === "top" ? "top" : "left";
  const [envs, setEnvs] = useState<Environment[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const shownCountRef = useRef<number | null>(null);

  const reload = useCallback(async () => {
    try {
      const list = await api.listEnvironments();
      setEnvs(list);
      const count = list.filter((e) => e.running || e.dockPinned).length;
      // First poll only records the baseline (backend sized the window on
      // open); resize only when the shown count actually changes.
      if (shownCountRef.current !== null && shownCountRef.current !== count) {
        api.openDock(pos, true).catch(() => {});
      }
      shownCountRef.current = count;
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
      if (env.running) await api.focusEnvironment(env.id);
      else await api.launchEnvironment(env.id);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusyId(null);
      reload();
    }
  }

  const shown = envs.filter((e) => e.running || e.dockPinned);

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
        {shown.map((env) => {
          const label = env.dockLabel?.trim() || env.name;
          const icon = env.dockIcon?.trim() || [...label][0] || "?";
          return (
            <button
              key={env.id}
              className={env.running ? "dock-item dock-item-on" : "dock-item"}
              title={env.running ? `${env.name}（点击置前）` : `${env.name}（已锁定，点击打开）`}
              disabled={busyId === env.id}
              onClick={() => onEnvClick(env)}
            >
              <span className="dock-icon">{busyId === env.id ? "…" : icon}</span>
              <span className="dock-label">{label}</span>
              {env.running
                ? <span className="dock-dot dock-dot-on" />
                : <span className="dock-pin" title="已锁定到停靠栏">📌</span>}
            </button>
          );
        })}
        {shown.length === 0 && <div className="dock-empty">暂无打开的浏览器</div>}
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
