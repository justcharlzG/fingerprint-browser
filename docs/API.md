# 前后端接口契约（Tauri commands）

所有命令经 `@tauri-apps/api/core` 的 `invoke(name, args)` 调用。
Rust 结构体 serde `rename_all = "camelCase"`，TS 类型与之镜像。
错误统一为字符串（`Result<T, String>`）。

## 类型

```ts
interface BrowserApp { id:string; name:string; appPath:string; executablePath:string;
  kind:"fingerprint"|"chrome"|"chromium"|"other"; version:string|null; sha256:string|null }
interface Environment { id:string; name:string; groupName:string; note:string;
  kind:"fingerprint"|"chrome"; browserAppId:string; userDataDir:string;
  customArgs:string[]; startupUrl:string|null; proxyNodeId:string|null;
  seed:number|null; screenWidth:number|null; screenHeight:number|null;
  timezone:string|null; language:string|null; exitCountry:string|null;
  createdAt:number; lastLaunchedAt:number|null; running:boolean }
interface ProxyPool { id:string; name:string; kind:"subscription"|"manual";
  subscriptionUrl:string|null; updatedAt:number|null }
interface ProxyNode { id:string; poolId:string; name:string; protocol:string;
  host:string; port:number; username:string|null; country:string|null;
  lastExitIp:string|null; lastLatencyMs:number|null; lastCheckedAt:number|null;
  lastCheckOk:boolean|null; boundEnvIds:string[] }
interface Settings { dataDir:string; defaultStartupUrl:string|null;
  exitCheckUrl:string; exitCheckEnabled:boolean; allowDirectLaunch:boolean;
  singboxPath:string|null;
  fingerprintAppPath:string|null;  // 全局指纹内核，默认 /Applications/Chromium.app
  chromeAppPath:string|null }      // 全局 Chrome，默认 /Applications/Google Chrome.app
interface UserDataCandidate { path:string; name:string; profileCount:number;
  sizeBytes:number; alreadyAdded:boolean }
interface SyncStatus { active:boolean; masterId:string|null; followerIds:string[];
  pausedIds:string[]; divergedIds:string[] }
```

## 命令

环境：
- `list_environments() -> Environment[]`
- `create_fingerprint_env({name, groupName, browserAppId?, proxyNodeId, exitCountry, timezone, language, screenWidth, screenHeight, startupUrl, customArgs}) -> Environment`
- `add_chrome_env({name, groupName, browserAppId?, userDataDir, proxyNodeId, startupUrl, customArgs}) -> Environment`
- `update_environment({id, name, groupName, note, browserAppId?, customArgs, startupUrl, proxyNodeId}) -> Environment`（browserAppId 省略 = 不改）

`browserAppId` 可选：省略时自动用设置页的全局浏览器（指纹环境 →
固定 id `global-fingerprint`，Chrome 环境 → `global-chrome`）；
全局路径不存在/未设置时报错并提示去设置页「全局浏览器」填写。
- `delete_environment({id, deleteProfile}) -> void`
- `launch_environment({id}) -> void` / `stop_environment({id}) -> void`
- `scan_userdata({parentDir}) -> UserDataCandidate[]`
- `batch_add_chrome_envs({items:{name,userDataDir}[], browserAppId?, customArgs, proxyNodeIds:(string|null)[]}) -> Environment[]`

浏览器应用：
- `list_browser_apps() -> BrowserApp[]`（全局应用未注册且路径存在时自动补注册）
- `detect_browser_apps() -> BrowserApp[]`（检测两个全局默认路径
  /Applications/Chromium.app 与 /Applications/Google Chrome.app，
  存在则填入设置并注册）
- `add_browser_app({appPath, name, kind}) -> BrowserApp`（手动添加其他浏览器）
- `delete_browser_app({id}) -> void`（全局应用 global-fingerprint /
  global-chrome 不可删除，只能在设置页改路径）

全局浏览器：`update_settings` 保存后按 `fingerprintAppPath` /
`chromeAppPath` 以固定 id 注册/更新 `browser_apps`（指纹内核记录
sha256，路径未变时保留已锁定哈希）；路径不存在时跳过注册但保存
本身成功。环境引用固定 id，改全局路径后已有环境自动跟随。

代理池：
- `list_proxy_pools() -> ProxyPool[]`
- `create_proxy_pool({name, kind, subscriptionUrl}) -> ProxyPool`
- `delete_proxy_pool({id}) -> void`
- `refresh_subscription({poolId}) -> ProxyNode[]`
- `list_proxy_nodes({poolId}) -> ProxyNode[]`（poolId 可 null = 全部）
- `add_manual_nodes({poolId, lines}) -> ProxyNode[]`（一行一个，支持
  socks5://user:pass@host:port、http://…、host:port:user:pass）
- `delete_proxy_node({id}) -> void`
- `check_proxy_node({id}) -> ProxyNode`（经本地 bridge 查出口 IP/国家/延迟）

设置：
- `get_settings() -> Settings` / `update_settings({settings}) -> Settings`

同步：
- `sync_start({masterId, followerIds, windowWidth, windowHeight, clickDelayMs, typingDelayMs}) -> SyncStatus`
- `sync_stop() -> void` / `sync_status() -> SyncStatus`
- `sync_set_paused({envId, paused}) -> SyncStatus`
- `sync_align() -> void`（从窗口导航到主窗口 URL）
- `sync_open_url({url}) -> void`
- `sync_designated_text({lines, random}) -> void`
- `sync_random_number({min, max}) -> void`
