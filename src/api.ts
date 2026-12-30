// invoke wrapper. In a plain browser (vite dev without Tauri) every command
// is served by an in-memory mock so the UI can be previewed and clicked through.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import {
  GLOBAL_CHROME_APP_ID,
  GLOBAL_FINGERPRINT_APP_ID,
  type BrowserApp,
  CleanupResult,
  Environment,
  OrphanProfile,
  ProxyNode,
  ProxyPool,
  Settings,
  SyncStatus,
  UserDataCandidate,
} from "./types";

export const isTauri =
  typeof window !== "undefined" &&
  "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>);

type Args = Record<string, unknown> | undefined;

export async function call<T>(name: string, args?: Args): Promise<T> {
  if (isTauri) {
    return tauriInvoke<T>(name, args);
  }
  return mockCall(name, args) as Promise<T>;
}

// ---- Typed command helpers (names/args exactly per docs/API.md) ----

export const api = {
  listEnvironments: () => call<Environment[]>("list_environments"),
  createFingerprintEnv: (a: {
    name: string; groupName: string; browserAppId?: string | null;
    proxyNodeId: string | null; exitCountry: string | null;
    timezone: string | null; language: string | null;
    screenWidth: number | null; screenHeight: number | null;
    startupUrl: string | null; customArgs: string[];
    dockIcon: string | null; dockLabel: string | null; dockPinned: boolean;
  }) => call<Environment>("create_fingerprint_env", a),
  addChromeEnv: (a: {
    name: string; groupName: string; browserAppId?: string | null; userDataDir: string;
    proxyNodeId: string | null; startupUrl: string | null; customArgs: string[];
    dockIcon: string | null; dockLabel: string | null; dockPinned: boolean;
  }) => call<Environment>("add_chrome_env", a),
  updateEnvironment: (a: {
    id: string; name: string; groupName: string; note: string;
    browserAppId?: string | null; customArgs: string[];
    startupUrl: string | null; proxyNodeId: string | null;
    dockIcon: string | null; dockLabel: string | null; dockPinned: boolean;
  }) => call<Environment>("update_environment", a),
  deleteEnvironment: (id: string, deleteProfile: boolean) =>
    call<void>("delete_environment", { id, deleteProfile }),
  listOrphanProfiles: () => call<OrphanProfile[]>("list_orphan_profiles"),
  deleteOrphanProfiles: () => call<CleanupResult>("delete_orphan_profiles"),
  launchEnvironment: (id: string) => call<void>("launch_environment", { id }),
  stopEnvironment: (id: string) => call<void>("stop_environment", { id }),
  scanUserdata: (parentDir: string) =>
    call<UserDataCandidate[]>("scan_userdata", { parentDir }),
  batchAddChromeEnvs: (a: {
    items: { name: string; userDataDir: string }[];
    browserAppId?: string | null; customArgs: string[];
    proxyNodeIds: (string | null)[];
  }) => call<Environment[]>("batch_add_chrome_envs", a),

  listBrowserApps: () => call<BrowserApp[]>("list_browser_apps"),
  detectBrowserApps: () => call<BrowserApp[]>("detect_browser_apps"),
  addBrowserApp: (a: { appPath: string; name: string; kind: string }) =>
    call<BrowserApp>("add_browser_app", a),
  deleteBrowserApp: (id: string) => call<void>("delete_browser_app", { id }),

  listProxyPools: () => call<ProxyPool[]>("list_proxy_pools"),
  createProxyPool: (a: { name: string; kind: string; subscriptionUrl: string | null }) =>
    call<ProxyPool>("create_proxy_pool", a),
  deleteProxyPool: (id: string) => call<void>("delete_proxy_pool", { id }),
  refreshSubscription: (poolId: string) =>
    call<ProxyNode[]>("refresh_subscription", { poolId }),
  listProxyNodes: (poolId: string | null) =>
    call<ProxyNode[]>("list_proxy_nodes", { poolId }),
  addManualNodes: (poolId: string, lines: string) =>
    call<ProxyNode[]>("add_manual_nodes", { poolId, lines }),
  deleteProxyNode: (id: string) => call<void>("delete_proxy_node", { id }),
  checkProxyNode: (id: string) => call<ProxyNode>("check_proxy_node", { id }),

  getSettings: () => call<Settings>("get_settings"),
  updateSettings: (settings: Settings) =>
    call<Settings>("update_settings", { settings }),

  syncStart: (a: {
    masterId: string; followerIds: string[];
    windowWidth: number; windowHeight: number;
    clickDelayMs: number; typingDelayMs: number;
  }) => call<SyncStatus>("sync_start", a),
  syncStop: () => call<void>("sync_stop"),
  syncStatus: () => call<SyncStatus>("sync_status"),
  openExternalUrl: (url: string) => call<void>("open_external_url", { url }),
  syncSetPaused: (envId: string, paused: boolean) =>
    call<SyncStatus>("sync_set_paused", { envId, paused }),
  syncAlign: () => call<void>("sync_align"),
  syncOpenUrl: (url: string) => call<void>("sync_open_url", { url }),
  syncDesignatedText: (lines: string[], random: boolean) =>
    call<void>("sync_designated_text", { lines, random }),
  syncRandomNumber: (min: number, max: number) =>
    call<void>("sync_random_number", { min, max }),

  // ---- 停靠栏 Dock（显示已打开的 + 锁定的浏览器；运行中点击置前，锁定未运行点击打开） ----
  focusEnvironment: (id: string) => call<void>("focus_environment", { id }),
  openDock: (position?: string | null, resizeOnly = false) =>
    call<void>("open_dock", { position: position ?? null, resizeOnly }),
  closeDock: () => call<void>("close_dock"),
  dockIsOpen: () => call<boolean>("dock_is_open"),
  showMainWindow: () => call<void>("show_main_window"),
};

// ---- Mock backend for browser preview ----

const now = Date.now();
let seq = 100;
const nid = (p: string) => `${p}-mock-${seq++}`;

const mockApps: BrowserApp[] = [
  {
    id: GLOBAL_FINGERPRINT_APP_ID, name: "Chromium（指纹内核）",
    appPath: "/Applications/Chromium.app",
    executablePath: "/Applications/Chromium.app/Contents/MacOS/Chromium",
    kind: "fingerprint", version: "148.0.7778.215",
    sha256: "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2",
  },
  {
    id: GLOBAL_CHROME_APP_ID, name: "Google Chrome",
    appPath: "/Applications/Google Chrome.app",
    executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    kind: "chrome", version: "143.0.7499.41", sha256: null,
  },
];

const mockPools: ProxyPool[] = [
  { id: "pool-sub", name: "订阅池（示例）", kind: "subscription", subscriptionUrl: "https://example.com/sub?token=demo", updatedAt: now - 3600_000 },
  { id: "pool-manual", name: "购买代理（示例）", kind: "manual", subscriptionUrl: null, updatedAt: null },
];

const mockNodes: ProxyNode[] = [
  { id: "node-jp", poolId: "pool-sub", name: "JP 东京 01", protocol: "trojan", host: "jp1.example.com", port: 443, username: null, country: "JP", lastExitIp: "203.0.113.10", lastLatencyMs: 68, lastCheckedAt: now - 600_000, lastCheckOk: true, boundEnvIds: ["env-1"] },
  { id: "node-us", poolId: "pool-sub", name: "US 洛杉矶 02", protocol: "vmess", host: "us2.example.com", port: 8443, username: null, country: "US", lastExitIp: "198.51.100.23", lastLatencyMs: 142, lastCheckedAt: now - 600_000, lastCheckOk: true, boundEnvIds: [] },
  { id: "node-hk", poolId: "pool-manual", name: "HK 住宅", protocol: "socks5", host: "hk.proxy.example.com", port: 1080, username: "demo", country: "HK", lastExitIp: null, lastLatencyMs: null, lastCheckedAt: null, lastCheckOk: null, boundEnvIds: ["env-2"] },
];

const mockEnvs: Environment[] = [
  {
    id: "env-1", name: "账号 A", groupName: "Web3", note: "", kind: "fingerprint",
    browserAppId: GLOBAL_FINGERPRINT_APP_ID, userDataDir: "~/Library/Application Support/fingerprint-browser/profiles/env-1",
    customArgs: [], startupUrl: "https://example.com", proxyNodeId: "node-jp",
    seed: 1111, screenWidth: 1512, screenHeight: 982, timezone: "Asia/Tokyo",
    language: "ja-JP", exitCountry: "JP", createdAt: now - 86400_000,
    lastLaunchedAt: now - 3600_000, running: true, dockIcon: "🦊", dockLabel: "狐狸号", dockPinned: true,
  },
  {
    id: "env-2", name: "旧 Chrome 环境", groupName: "日常", note: "已有 userdata", kind: "chrome",
    browserAppId: GLOBAL_CHROME_APP_ID, userDataDir: "/Users/demo/chrome-data/profile-1",
    customArgs: ["--disable-features=Translate"], startupUrl: null, proxyNodeId: "node-hk",
    seed: null, screenWidth: null, screenHeight: null, timezone: null,
    language: null, exitCountry: null, createdAt: now - 172800_000,
    lastLaunchedAt: null, running: false, dockIcon: null, dockLabel: null, dockPinned: false,
  },
];

let mockSettings: Settings = {
  dataDir: "~/Library/Application Support/fingerprint-browser",
  defaultStartupUrl: null,
  exitCheckUrl: "https://ipapi.co/json/",
  exitCheckEnabled: true,
  allowDirectLaunch: false,
  singboxPath: null,
  fingerprintAppPath: "/Applications/Chromium.app",
  chromeAppPath: "/Applications/Google Chrome.app",
  dockPosition: "left",
};

let mockDockOpen = false;
let mockSync: SyncStatus = { active: false, masterId: null, followerIds: [], pausedIds: [], divergedIds: [], eventsReceived: 0 };

const clone = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const delay = () => new Promise((r) => setTimeout(r, 120));

function syncMockGlobalApps() {
  const fp = mockApps.find((x) => x.id === GLOBAL_FINGERPRINT_APP_ID);
  if (fp && mockSettings.fingerprintAppPath) {
    fp.appPath = mockSettings.fingerprintAppPath;
    fp.executablePath = `${mockSettings.fingerprintAppPath}/Contents/MacOS/Chromium`;
  }
  const chrome = mockApps.find((x) => x.id === GLOBAL_CHROME_APP_ID);
  if (chrome && mockSettings.chromeAppPath) {
    chrome.appPath = mockSettings.chromeAppPath;
    chrome.executablePath = `${mockSettings.chromeAppPath}/Contents/MacOS/Google Chrome`;
  }
}

async function mockCall(name: string, args?: Args): Promise<unknown> {
  await delay();
  const a = (args ?? {}) as Record<string, any>;
  switch (name) {
    case "open_external_url":
      window.open(String(a.url), "_blank", "noopener");
      return undefined;
    case "list_environments": return clone(mockEnvs);
    case "create_fingerprint_env": {
      const env: Environment = {
        id: nid("env"), name: a.name, groupName: a.groupName ?? "", note: "",
        kind: "fingerprint", browserAppId: a.browserAppId ?? GLOBAL_FINGERPRINT_APP_ID,
        userDataDir: `~/Library/Application Support/fingerprint-browser/profiles/${nid("p")}`,
        customArgs: a.customArgs ?? [], startupUrl: a.startupUrl ?? null,
        proxyNodeId: a.proxyNodeId ?? null,
        seed: Math.floor(Math.random() * 900000) + 1000,
        screenWidth: a.screenWidth ?? 1512, screenHeight: a.screenHeight ?? 982,
        timezone: a.timezone ?? null, language: a.language ?? null,
        exitCountry: a.exitCountry ?? null, createdAt: Date.now(),
        lastLaunchedAt: null, running: false,
        dockIcon: a.dockIcon ?? null, dockLabel: a.dockLabel ?? null, dockPinned: a.dockPinned ?? false,
      };
      mockEnvs.push(env); return clone(env);
    }
    case "add_chrome_env": {
      const env: Environment = {
        id: nid("env"), name: a.name, groupName: a.groupName ?? "", note: "",
        kind: "chrome", browserAppId: a.browserAppId ?? GLOBAL_CHROME_APP_ID, userDataDir: a.userDataDir,
        customArgs: a.customArgs ?? [], startupUrl: a.startupUrl ?? null,
        proxyNodeId: a.proxyNodeId ?? null, seed: null, screenWidth: null,
        screenHeight: null, timezone: null, language: null, exitCountry: null,
        createdAt: Date.now(), lastLaunchedAt: null, running: false,
        dockIcon: a.dockIcon ?? null, dockLabel: a.dockLabel ?? null, dockPinned: a.dockPinned ?? false,
      };
      mockEnvs.push(env); return clone(env);
    }
    case "update_environment": {
      const env = mockEnvs.find((e) => e.id === a.id);
      if (!env) throw "环境不存在";
      Object.assign(env, {
        name: a.name, groupName: a.groupName, note: a.note,
        browserAppId: a.browserAppId ?? env.browserAppId, customArgs: a.customArgs,
        startupUrl: a.startupUrl, proxyNodeId: a.proxyNodeId,
        dockIcon: a.dockIcon ?? null, dockLabel: a.dockLabel ?? null, dockPinned: a.dockPinned ?? false,
      });
      return clone(env);
    }
    case "delete_environment": {
      const i = mockEnvs.findIndex((e) => e.id === a.id);
      if (i >= 0) mockEnvs.splice(i, 1);
      return undefined;
    }
    case "list_orphan_profiles":
      return clone([] satisfies OrphanProfile[]);
    case "delete_orphan_profiles":
      return clone({ deletedCount: 0, freedBytes: 0 } satisfies CleanupResult);
    case "launch_environment": {
      const env = mockEnvs.find((e) => e.id === a.id);
      if (env) { env.running = true; env.lastLaunchedAt = Date.now(); }
      return undefined;
    }
    case "stop_environment": {
      const env = mockEnvs.find((e) => e.id === a.id);
      if (env) env.running = false;
      return undefined;
    }
    case "scan_userdata":
      return clone([
        { path: `${a.parentDir}/profile-1`, name: "profile-1", profileCount: 1, sizeBytes: 482_000_000, alreadyAdded: true },
        { path: `${a.parentDir}/profile-2`, name: "profile-2", profileCount: 2, sizeBytes: 1_240_000_000, alreadyAdded: false },
        { path: `${a.parentDir}/work`, name: "work", profileCount: 1, sizeBytes: 96_000_000, alreadyAdded: false },
      ] satisfies UserDataCandidate[]);
    case "batch_add_chrome_envs": {
      const created: Environment[] = (a.items as { name: string; userDataDir: string }[]).map(
        (item, i) => ({
          id: nid("env"), name: item.name, groupName: "", note: "", kind: "chrome" as const,
          browserAppId: a.browserAppId ?? GLOBAL_CHROME_APP_ID, userDataDir: item.userDataDir,
          customArgs: a.customArgs ?? [], startupUrl: null,
          proxyNodeId: (a.proxyNodeIds as (string | null)[])[i] ?? null,
          seed: null, screenWidth: null, screenHeight: null, timezone: null,
          language: null, exitCountry: null, createdAt: Date.now(),
          lastLaunchedAt: null, running: false, dockIcon: null, dockLabel: null, dockPinned: false,
        }),
      );
      mockEnvs.push(...created);
      return clone(created);
    }
    case "list_browser_apps": return clone(mockApps);
    case "detect_browser_apps": {
      if (!mockSettings.fingerprintAppPath)
        mockSettings.fingerprintAppPath = "/Applications/Chromium.app";
      if (!mockSettings.chromeAppPath)
        mockSettings.chromeAppPath = "/Applications/Google Chrome.app";
      syncMockGlobalApps();
      return clone(mockApps);
    }
    case "add_browser_app": {
      const app: BrowserApp = {
        id: nid("app"), name: a.name || "浏览器", appPath: a.appPath,
        executablePath: `${a.appPath}/Contents/MacOS/${(a.name || "Browser")}`,
        kind: a.kind ?? "other", version: null, sha256: null,
      };
      mockApps.push(app); return clone(app);
    }
    case "delete_browser_app": {
      if (a.id === GLOBAL_FINGERPRINT_APP_ID || a.id === GLOBAL_CHROME_APP_ID)
        throw "全局浏览器不能删除，请在设置页「全局浏览器」中修改其路径";
      const i = mockApps.findIndex((x) => x.id === a.id);
      if (i >= 0) mockApps.splice(i, 1);
      return undefined;
    }
    case "list_proxy_pools": return clone(mockPools);
    case "create_proxy_pool": {
      const pool: ProxyPool = {
        id: nid("pool"), name: a.name, kind: a.kind,
        subscriptionUrl: a.subscriptionUrl ?? null, updatedAt: null,
      };
      mockPools.push(pool); return clone(pool);
    }
    case "delete_proxy_pool": {
      const i = mockPools.findIndex((x) => x.id === a.id);
      if (i >= 0) mockPools.splice(i, 1);
      for (let j = mockNodes.length - 1; j >= 0; j--) {
        if (mockNodes[j].poolId === a.id) mockNodes.splice(j, 1);
      }
      return undefined;
    }
    case "refresh_subscription": {
      const pool = mockPools.find((x) => x.id === a.poolId);
      if (pool) pool.updatedAt = Date.now();
      return clone(mockNodes.filter((n) => n.poolId === a.poolId));
    }
    case "list_proxy_nodes":
      return clone(a.poolId ? mockNodes.filter((n) => n.poolId === a.poolId) : mockNodes);
    case "add_manual_nodes": {
      const lines = String(a.lines ?? "").split("\n").map((s: string) => s.trim()).filter(Boolean);
      const created: ProxyNode[] = lines.map((line: string) => {
        let protocol = "socks5", host = line, port = 1080, username: string | null = null;
        try {
          const u = new URL(line);
          protocol = u.protocol.replace(":", "");
          host = u.hostname; port = Number(u.port) || 1080;
          username = u.username || null;
        } catch {
          const parts = line.split(":");
          if (parts.length >= 2) { host = parts[0]; port = Number(parts[1]) || 1080; username = parts[2] ?? null; }
        }
        return {
          id: nid("node"), poolId: a.poolId, name: `${host}:${port}`, protocol,
          host, port, username, country: null, lastExitIp: null,
          lastLatencyMs: null, lastCheckedAt: null, lastCheckOk: null, boundEnvIds: [],
        };
      });
      mockNodes.push(...created);
      return clone(created);
    }
    case "delete_proxy_node": {
      const i = mockNodes.findIndex((x) => x.id === a.id);
      if (i >= 0) mockNodes.splice(i, 1);
      return undefined;
    }
    case "check_proxy_node": {
      const node = mockNodes.find((x) => x.id === a.id);
      if (!node) throw "节点不存在";
      node.lastCheckOk = true;
      node.lastLatencyMs = 40 + Math.floor(Math.random() * 160);
      node.lastExitIp = node.lastExitIp ?? "203.0.113.99";
      node.lastCheckedAt = Date.now();
      return clone(node);
    }
    case "get_settings": return clone(mockSettings);
    case "update_settings": {
      mockSettings = clone(a.settings as Settings);
      syncMockGlobalApps();
      return clone(mockSettings);
    }
    case "sync_start":
      mockSync = {
        active: true, masterId: a.masterId, followerIds: a.followerIds,
        pausedIds: [], divergedIds: [], eventsReceived: 0,
      };
      for (const e of mockEnvs) {
        if (e.id === a.masterId || (a.followerIds as string[]).includes(e.id)) e.running = true;
      }
      return clone(mockSync);
    case "sync_stop":
      mockSync = { active: false, masterId: null, followerIds: [], pausedIds: [], divergedIds: [], eventsReceived: 0 };
      return undefined;
    case "sync_status": return clone(mockSync);
    case "sync_set_paused": {
      const set = new Set(mockSync.pausedIds);
      if (a.paused) set.add(a.envId); else set.delete(a.envId);
      mockSync.pausedIds = [...set];
      return clone(mockSync);
    }
    case "focus_environment": {
      const env = mockEnvs.find((e) => e.id === a.id);
      if (!env?.running) throw "该环境未在运行";
      return undefined;
    }
    case "open_dock": mockDockOpen = true; return undefined;
    case "close_dock": mockDockOpen = false; return undefined;
    case "dock_is_open": return mockDockOpen;
    case "show_main_window": return undefined;
    case "sync_align":
    case "sync_open_url":
    case "sync_designated_text":
    case "sync_random_number":
      if (!mockSync.active) throw "同步未启动";
      return undefined;
    default:
      throw `未知命令（mock）: ${name}`;
  }
}
