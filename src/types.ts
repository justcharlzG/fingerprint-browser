// Mirror of docs/API.md — keep in sync with the Rust serde (camelCase) types.

export type BrowserAppKind = "fingerprint" | "chrome" | "chromium" | "other";
export type EnvironmentKind = "fingerprint" | "chrome";
export type ProxyPoolKind = "subscription" | "manual";
export type DockPosition = "left" | "top";

export interface BrowserApp {
  id: string;
  name: string;
  appPath: string;
  executablePath: string;
  kind: BrowserAppKind;
  version: string | null;
  sha256: string | null;
}

export interface Environment {
  id: string;
  name: string;
  groupName: string;
  note: string;
  kind: EnvironmentKind;
  browserAppId: string;
  userDataDir: string;
  customArgs: string[];
  startupUrl: string | null;
  proxyNodeId: string | null;
  seed: number | null;
  screenWidth: number | null;
  screenHeight: number | null;
  timezone: string | null;
  language: string | null;
  exitCountry: string | null;
  createdAt: number;
  lastLaunchedAt: number | null;
  running: boolean;
  /** 停靠栏图标：单个 emoji 或 1-2 字；null = 用标题/名称首字 */
  dockIcon: string | null;
  /** 停靠栏标题；null = 用环境名 */
  dockLabel: string | null;
  /** 锁定到停靠栏：未打开时也显示，可从停靠栏直接打开；未锁定只在打开后出现 */
  dockPinned: boolean;
}

export interface ProxyPool {
  id: string;
  name: string;
  kind: ProxyPoolKind;
  subscriptionUrl: string | null;
  updatedAt: number | null;
}

export interface ProxyNode {
  id: string;
  poolId: string;
  name: string;
  protocol: string;
  host: string;
  port: number;
  username: string | null;
  country: string | null;
  lastExitIp: string | null;
  lastLatencyMs: number | null;
  lastCheckedAt: number | null;
  lastCheckOk: boolean | null;
  boundEnvIds: string[];
}

export interface Settings {
  dataDir: string;
  defaultStartupUrl: string | null;
  exitCheckUrl: string;
  exitCheckEnabled: boolean;
  allowDirectLaunch: boolean;
  singboxPath: string | null;
  /** 全局指纹内核 Chromium.app 路径（设置页统一配置） */
  fingerprintAppPath: string | null;
  /** 全局 Google Chrome.app 路径（设置页统一配置） */
  chromeAppPath: string | null;
  /** 停靠栏位置：贴左缘竖排 / 贴顶缘横排 */
  dockPosition: DockPosition;
}

/** 全局浏览器固定 id：环境引用它，改设置路径后已有环境自动跟随 */
export const GLOBAL_FINGERPRINT_APP_ID = "global-fingerprint";
export const GLOBAL_CHROME_APP_ID = "global-chrome";
export const DEFAULT_FINGERPRINT_APP_PATH = "/Applications/Chromium.app";
export const DEFAULT_CHROME_APP_PATH = "/Applications/Google Chrome.app";

export interface UserDataCandidate {
  path: string;
  name: string;
  profileCount: number;
  sizeBytes: number;
  alreadyAdded: boolean;
}

export interface OrphanProfile {
  path: string;
  sizeBytes: number;
  modifiedAt: number | null;
}

export interface CleanupResult {
  deletedCount: number;
  freedBytes: number;
}

export interface SyncStatus {
  active: boolean;
  masterId: string | null;
  followerIds: string[];
  pausedIds: string[];
  divergedIds: string[];
  eventsReceived: number;
}

// ---- Country presets (must match backend) ----

export interface CountryPreset {
  code: string;
  name: string;
  timezone: string;
  language: string;
}

export const COUNTRY_PRESETS: CountryPreset[] = [
  { code: "US", name: "美国", timezone: "America/New_York", language: "en-US" },
  { code: "JP", name: "日本", timezone: "Asia/Tokyo", language: "ja-JP" },
  { code: "HK", name: "香港", timezone: "Asia/Hong_Kong", language: "zh-HK" },
  { code: "SG", name: "新加坡", timezone: "Asia/Singapore", language: "en-SG" },
  { code: "GB", name: "英国", timezone: "Europe/London", language: "en-GB" },
  { code: "DE", name: "德国", timezone: "Europe/Berlin", language: "de-DE" },
  { code: "TW", name: "台湾", timezone: "Asia/Taipei", language: "zh-TW" },
  { code: "KR", name: "韩国", timezone: "Asia/Seoul", language: "ko-KR" },
];

export function countryName(code: string | null): string {
  if (!code) return "—";
  const p = COUNTRY_PRESETS.find((c) => c.code === code.toUpperCase());
  return p ? `${p.name} (${p.code})` : code;
}

export const SCREEN_SIZES: { width: number; height: number; label: string }[] = [
  { width: 1280, height: 800, label: "1280×800" },
  { width: 1440, height: 900, label: "1440×900" },
  { width: 1512, height: 982, label: "1512×982" },
  { width: 1728, height: 1117, label: "1728×1117" },
  { width: 1920, height: 1080, label: "1920×1080" },
  { width: 2560, height: 1440, label: "2560×1440" },
];
