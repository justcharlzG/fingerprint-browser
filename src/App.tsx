import { useCallback, useEffect, useRef, useState } from "react";
import { api, isTauri } from "./api";
import { errText } from "./lib";
import {
  GLOBAL_FINGERPRINT_APP_ID,
  type BrowserApp, type Environment, type ProxyNode, type ProxyPool,
  type Settings, type SyncStatus,
} from "./types";
import EnvironmentsPage from "./components/EnvironmentsPage";
import ProxyPoolPage from "./components/ProxyPoolPage";
import SyncPage from "./components/SyncPage";
import SettingsPage from "./components/SettingsPage";
import AboutPage from "./components/AboutPage";
import type { Notify, Toast } from "./components/ui";

type Tab = "environments" | "proxies" | "sync" | "settings" | "about";

const TABS: { key: Tab; label: string }[] = [
  { key: "environments", label: "环境" },
  { key: "proxies", label: "代理池" },
  { key: "sync", label: "同步" },
  { key: "settings", label: "设置" },
  { key: "about", label: "说明" },
];

export default function App() {
  const [tab, setTab] = useState<Tab>("environments");
  const [envs, setEnvs] = useState<Environment[]>([]);
  const [apps, setApps] = useState<BrowserApp[]>([]);
  const [pools, setPools] = useState<ProxyPool[]>([]);
  const [nodes, setNodes] = useState<ProxyNode[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [sync, setSync] = useState<SyncStatus>({
    active: false, masterId: null, followerIds: [], pausedIds: [], divergedIds: [], eventsReceived: 0,
  });
  const [dockOpen, setDockOpen] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const toastSeq = useRef(0);

  const notify: Notify = useCallback((kind, text) => {
    const id = ++toastSeq.current;
    setToasts((prev) => [...prev.slice(-4), { id, kind, text }]);
    setTimeout(() => setToasts((prev) => prev.filter((t) => t.id !== id)), 6000);
  }, []);

  const reload = useCallback(async () => {
    const [e, a, p, n, s, sy] = await Promise.all([
      api.listEnvironments(),
      api.listBrowserApps(),
      api.listProxyPools(),
      api.listProxyNodes(null),
      api.getSettings(),
      api.syncStatus(),
    ]);
    setEnvs(e); setApps(a); setPools(p); setNodes(n); setSettings(s); setSync(sy);
  }, []);

  useEffect(() => {
    reload().catch((e) => notify("err", `加载失败：${errText(e)}`));
  }, [reload, notify]);

  // Poll running state + sync status every 3s.
  useEffect(() => {
    const timer = setInterval(() => {
      Promise.all([api.listEnvironments(), api.syncStatus(), api.dockIsOpen()])
        .then(([e, sy, dock]) => { setEnvs(e); setSync(sy); setDockOpen(dock); })
        .catch(() => { /* transient poll failure: keep last state */ });
    }, 3000);
    return () => clearInterval(timer);
  }, []);

  async function toggleDock() {
    try {
      if (dockOpen) {
        await api.closeDock();
        setDockOpen(false);
      } else {
        await api.openDock(settings?.dockPosition ?? "left");
        setDockOpen(true);
      }
    } catch (e) {
      notify("err", errText(e));
    }
  }

  const fpApp = apps.find((a) => a.id === GLOBAL_FINGERPRINT_APP_ID) ?? apps.find((a) => a.kind === "fingerprint");
  const runningCount = envs.filter((e) => e.running).length;

  return (
    <div className="app">
      <div className="risk-bar">
        <span>⚠ 主钱包不要进指纹浏览器，只放小额热钱包</span>
        <span className="risk-sep">·</span>
        <span>
          指纹内核 {fpApp ? `${fpApp.version ?? "版本未知"}${fpApp.sha256 ? " · 哈希已锁定" : " · 哈希未锁定"}` : "未注册"}
        </span>
        {settings && !settings.exitCheckEnabled && (
          <>
            <span className="risk-sep">·</span>
            <span>出口校验已关闭</span>
          </>
        )}
        {!isTauri && (
          <>
            <span className="risk-sep">·</span>
            <span>浏览器预览模式（mock 数据）</span>
          </>
        )}
      </div>

      <header className="app-head">
        <h1>千面浏览器</h1>
        <nav className="tabs">
          {TABS.map((t) => (
            <button
              key={t.key}
              className={`tab ${tab === t.key ? "tab-active" : ""}`}
              onClick={() => setTab(t.key)}
            >
              {t.label}
              {t.key === "environments" && runningCount > 0 && (
                <span className="tab-count">{runningCount} 运行中</span>
              )}
              {t.key === "sync" && sync.active && <span className="tab-count">同步中</span>}
            </button>
          ))}
        </nav>
        <span className="toolbar-spacer" />
        <button
          className={`btn btn-sm ${dockOpen ? "btn-primary" : ""}`}
          title="常驻置顶停靠栏：显示已打开的和锁定的浏览器，点图标置前/打开（位置在设置页改）"
          onClick={toggleDock}
        >
          {dockOpen ? "关闭停靠栏" : "停靠栏"}
        </button>
        <span className="muted small">
          {envs.length} 个环境 · {nodes.length} 个代理节点
        </span>
      </header>

      <main className="app-main">
        {tab === "environments" && (
          <EnvironmentsPage envs={envs} apps={apps} pools={pools} nodes={nodes}
            reload={reload} notify={notify} />
        )}
        {tab === "proxies" && (
          <ProxyPoolPage pools={pools} nodes={nodes} envs={envs}
            reload={reload} notify={notify} />
        )}
        {tab === "sync" && (
          <SyncPage envs={envs} sync={sync} reload={reload} notify={notify} />
        )}
        {tab === "settings" && (
          <SettingsPage apps={apps} settings={settings} reload={reload} notify={notify} />
        )}
        {tab === "about" && <AboutPage notify={notify} />}
      </main>

      <div className="toasts">
        {toasts.map((t) => (
          <div key={t.id} className={`toast toast-${t.kind}`}
            onClick={() => setToasts((prev) => prev.filter((x) => x.id !== t.id))}>
            {t.text}
          </div>
        ))}
      </div>
    </div>
  );
}
