# 指纹浏览器设计方案 v0.5（已审核，v0.1 已实施）

日期：2026-12-28
状态：用户已于 2026-12-28 审核通过，v0.1 代码已实施并提交（M1-M3 功能合并首版，macOS）。

## 1. 背景与已验证事实

- 目标：独立应用（管理壳）+ fingerprint-chromium 内核，每账号一套独立
  指纹 + 独立 profile + 独立代理出口，互不关联。
- 已排除路线：JS 扩展注入（Worker / WebGL2 线程绕过主线程钩子，
  2026-12-28 双 profile 实测 FP ID 相同）；Chrome for Testing（网站可检测）。
- 内核：adryfish/fingerprint-chromium 148.0.7778.215，Ungoogled Chromium
  魔改，`--fingerprint=<种子>` 在内核 C++ 层生成整套指纹。
  作者 18 个指纹补丁已审计：只改渲染层指纹面（UA / Client Hints、Canvas、
  WebGL / GPU、Audio、字体、时区、硬件参数、ClientRects、webdriver /
  headless / CDP 检测、fakeShadowRoot），无网络请求、无文件读写、无密码 /
  cookie / 扩展数据访问、无硬编码服务器地址。
  保留条件：release 二进制与已审计源码的一致性不可证明；Ungoogled 上游
  补丁未逐行审计；macOS 包为 ad-hoc 签名、无 Apple 公证；版本滞后于
  当前 Chrome。
- 实测（2026-12-28，macOS）：种子 1111（Asia/Tokyo、ja-JP）与 2222
  （America/New_York、en-US）CreepJS FP ID 完全不同（d1ecbe… / 8ca7ad…），
  WebGL GPU 分别报 Apple M4 / M2，WebRTC 两边均 blocked。
  未伪装项：屏幕分辨率（两边同为真实值 1512×982），需单独传参。
  未测项：代理绑定后的出口 IP / DNS / WebRTC 泄漏、刷新与重启后的
  FP ID 稳定性 —— 列入 M2 验收。

## 2. 目标与非目标

目标（MVP，两条核心线并列）：
- 指纹环境：macOS 上管理多个指纹浏览器账号，固定种子生成稳定指纹，
  重启不变，一键启动 / 停止、状态可见。
- Chrome 环境：手动或批量添加本地已有的 Chrome user-data-dir，
  使用全局设置的 Google Chrome.app 与自定义启动参数，
  纳入统一列表管理，登录态原样保留。
- 代理池（核心功能，不是二期）：订阅 / 手动节点统一入池，
  指纹环境与 Chrome 环境都从池中选代理、固定绑定、一账号一出口；
  启动前校验出口 IP 与时区 / 语言对齐，不对齐时警告。
- 代理失效时 fail-closed：宁可打不开网页，不许直连泄漏真实 IP。

非目标（MVP 不做）：
- Windows / Linux / 移动端（架构预留，M4 后再议）。
- 账号同步、云备份、多人协作、自动化脚本 / RPA。
- 内置钱包或任何资产功能。

## 3. 总体架构

```
┌──────────────────────── 管理壳 (Tauri 2) ────────────────────────┐
│  React + TS 前端        Rust 后端                                 │
│  账号列表 / 编辑 / 设置  ├─ account_store   SQLite 元数据          │
│                          ├─ fingerprint     种子与参数生成         │
│                          ├─ proxy_pool      订阅/手动节点池与分配   │
│                          ├─ proxy_bridge    本地无密码监听→上游代理 │
│                          ├─ launcher        拼参数、拉起/回收内核   │
│                          ├─ checker         出口IP/时区对齐校验    │
│                          ├─ importer        Chrome userdata 批量导入 │
│                          └─ engine          浏览器应用注册与校验    │
└──────────────┬──────────────────────────────┬────────────────────┘
               │ --user-data-dir=profiles/<id> │ --proxy-server=
               ▼                               ▼ http://127.0.0.1:<port>
   fingerprint-chromium 148          本地 bridge 监听（无密码）
   （外部安装，不进仓库）                    │ 带验证转发
                                            ▼
                                     上游代理（socks5/http）
```

技术选型：
- Tauri 2 + React + TypeScript + Rust：与叠号同一栈，账号 / 代理分配的
  经验和部分 Rust 代码（proxy_bridge 的本地监听转发思路，Apache-2.0）
  可复用；但本项目是干净新仓库，不带叠号的 IM / 同步 / 桌面控制等模块。
- SQLite（rusqlite bundled）存元数据；代理密码存 macOS Keychain，
  不落明文数据库。
- 内核不进仓库、不随应用打包（体积、签名、审计锁定三方面原因）：
  MVP 由用户指定已安装的 Chromium.app 路径，应用校验版本与哈希；
  二期再做应用内下载（锁定版本 + SHA-256 校验后才启用）。

## 4. 指纹参数配方（每账号固定）

启动参数由纯函数 `build_launch_args(account, proxy_port)` 生成，可单测：

```
--fingerprint=<seed>                  账号创建时随机生成，终身固定
--fingerprint-platform=macos          必须与真实系统一致
--fingerprint-brand=Chrome            默认 Chromium，必须改
--timezone=<IANA 时区>                与代理出口国家对齐
--lang=<语言>                         与代理出口国家对齐
--fingerprint-screen-width=<w>        从 Mac 常见规格中按账号固定选取
--fingerprint-screen-height=<h>       1440×900 / 1512×982 / 1728×1117 等
--user-data-dir=<app_data>/profiles/<account_id>
--proxy-server=http://127.0.0.1:<bridge_port>
--use-mock-keychain                   不碰系统钥匙串，profile 可迁移
--no-first-run --no-default-browser-check
```

规则：
- 种子只在用户显式“重置指纹”时变更，并明确警告这等于换一个身份，
  已登录站点可能触发风控；默认界面不暴露种子编辑。
- 时区 / 语言由出口国家预设表给出（国家 → 时区 + 语言），账号创建时
  按代理出口选定；换代理国家时提示同步修改。
- 平台伪装不跨系统：Mac 上只报 macOS，避免字体 / GPU 渲染矛盾。

## 5. 数据模型

统一抽象为“环境”（environment），两种类型共用列表、代理绑定与进程管理：

`environments` 表：
- id（UUID）、name、group_name、note、created_at、last_launched_at
- kind：`fingerprint`（指纹环境）或 `chrome`（已有 Chrome userdata）
- browser_app_id：用哪个浏览器应用启动（见 `browser_apps`）；
  新建环境默认引用全局固定 id（global-fingerprint / global-chrome）
- user_data_dir：指纹环境在应用数据目录下自动创建；
  Chrome 环境指向用户已有的目录（原地使用，不复制、不迁移）
- custom_args：用户自定义启动参数（字符串数组，见 §7）
- startup_url（可空）
- proxy_binding：绑定的代理池节点 id（可空 = 未绑定，启动时警告
  直连风险，默认禁止启动，可在设置中放行）
- 指纹环境专有：seed、screen_width、screen_height、timezone、
  language、exit_country

`browser_apps` 表：
- 全局浏览器（v0.5）：Chromium.app（指纹内核）与 Google Chrome.app
  在设置页统一配置路径（Settings.fingerprintAppPath /
  chromeAppPath，默认 /Applications/Chromium.app 与
  /Applications/Google Chrome.app），以固定 id global-fingerprint /
  global-chrome 注册；创建/批量导入/编辑环境不再选择浏览器路径，
  环境引用固定 id，改全局路径后已有环境自动跟随。保存设置时自动
  注册/更新（指纹内核记录 sha256，路径未变保留已锁定哈希），
  路径不存在时跳过注册但保存成功，创建环境时再明确报错提示。
- 其他浏览器仍可手动添加注册（id 为 UUID），仅作备用。
- 字段：id、name、app_path、executable_path、kind、version、
  sha256（指纹内核强制校验；普通 Chrome 只记录版本，自动更新后
  提示刷新，不阻止启动）

`proxy_pools` / `proxy_nodes` 表：见 §6。

`settings` 表：data_dir、default_startup_url、出口校验端点与开关、
  fingerprint_app_path / chrome_app_path（全局浏览器路径）。

文件布局（应用数据目录，权限 0700）：
```
<app_data>/
  app.db
  profiles/<environment_id>/   仅指纹环境，权限 0700
  logs/
```
Chrome 环境的 user-data-dir 在原位置，应用只记录路径，不接管目录；
删除环境记录默认不删目录，删目录必须单独确认。
`--use-mock-keychain` 只用于指纹环境；Chrome 环境绝不加——已有
profile 的 cookie 用真实钥匙串密钥加密，加了就解不开、登录态全丢。

## 6. 代理池（核心功能）

代理池与指纹、Chrome 环境同级，是 MVP 核心，不是二期。

入池来源：
- 订阅：填订阅 URL，解析节点（复用叠号 sing-box 订阅解析经验），
  支持手动刷新与定时刷新；刷新后节点按标识对账，已绑定环境尽量
  保持原节点，节点消失时标记失效并提示重新分配，不静默换出口。
- 手动节点：socks5 / http / https 代理（可带账号密码，如 webshare
  这类购买的代理），单条添加或批量粘贴导入（一行一个）。
- 多个池并存（如“订阅池”“购买代理池”），环境绑定到具体节点。

节点字段：id、pool_id、name、协议、host、port、username（密码只存
Keychain）、国家 / 地区（订阅标注或出口校验得出）、延迟与可用状态、
last_exit_ip、last_checked_at、被哪些环境绑定。

分配规则：
- 固定绑定（sticky）：环境绑定节点后出口不变，指纹与 IP 一起构成
  稳定身份；换绑是显式操作并警告。
- 批量分配：导入多个环境时可选逐个手选、按顺序轮流分配、或按
  国家筛选后分配；同一节点默认不分给两个环境（可强制共用并标记）。
- 健康检查：节点列表可批量测延迟 / 出口 IP / 国家；失效节点在
  环境列表上直接标红。

转发实现：
- Chromium 的 `--proxy-server` 不支持密码验证，订阅节点协议
  （vmess / trojan 等）也不能直连，故每环境启动时在本机开一个
  无密码监听端口作为唯一入口：
  - 手动 socks5 / http 节点：proxy_bridge 本地监听转发并完成验证
    （复用叠号已验证机制）；
  - 订阅节点：sing-box sidecar 承载，本地无密码 socks 端口出口。
    sing-box 二进制锁定版本 + SHA-256 校验（叠号现有实现未校验
    哈希，本项目不继承这个缺陷）。
- 监听随环境浏览器进程同生共死；fail-closed：上游不可达时拒绝
  连接，不回落直连；启动前 checker 经本地端口查出口 IP 与国家，
  与环境时区 / 语言比对（指纹环境），不一致弹警告。

出口校验请求只发往用户可配置的 IP 查询端点，默认端点在设置中
明示，可关闭自动校验（关闭后界面常驻提示未校验）。

## 7. Chrome 环境：手动 / 批量添加已有 userdata

添加方式：
- 手动单个：选 user-data-dir 目录 + 填启动参数（浏览器用全局
  Google Chrome.app）+
  从代理池选节点。
- 批量导入：选一个父目录，扫描其下子目录，凡含 `Local State` 或
  `Default/Preferences` 的判定为 user-data-dir，列出预览（目录名、
  检测到的 profile 数、占用大小、是否已被其他环境引用），勾选后
  批量建环境；也可粘贴多行路径批量添加。
- 批量导入时统一指定：启动参数模板、代理分配策略（浏览器统一
  用全局 Google Chrome.app）
  （逐个手选 / 轮流分配 / 按国家分配 / 暂不绑定）。

启动参数：
- 每环境可编辑 custom_args，支持从现有启动命令粘贴解析
  （自动拆出 --user-data-dir 与 --proxy-server 并提示将由应用接管，
  其余参数原样保留）。
- 应用托管参数优先：--user-data-dir、--proxy-server 由应用生成，
  与用户参数冲突时以托管为准并在界面标明被覆盖项。
- 危险参数标黄警告但不禁止（用户自己的机器、自己的选择）：
  --remote-debugging-port、--disable-web-security、
  --load-extension、--no-sandbox 等。
- 指纹参数（--fingerprint 等）只对 fingerprint-chromium 环境生成；
  普通 Chrome 环境不注入，避免无意义参数与误判。

注意事项（界面明示）：
- 同一 user-data-dir 不能被两个浏览器进程同时打开；启动前查
  SingletonLock，被占用时提示先关掉原窗口。
- 用比创建它更旧的 Chrome 打开新 profile 可能损坏或降级失败；
  记录每个环境上次启动的浏览器版本，版本倒退时警告。
- Chrome 环境没有指纹伪装：隔离靠独立 userdata + 独立代理出口，
  指纹仍是本机真实值，界面与指纹环境明确区分标识。

## 8. 多窗口同步操作（群控同步）

形态：一个主窗口 + 多个从窗口，你在主窗口的操作实时复制到从窗口。
指纹环境与 Chrome 环境都可加入同步组，可混编。

竞品做法（2026-12-28 调研）：AdsPower、BitBrowser、Hubstudio、
Dolphin Anty、MoreLogin 都有主从同步，形态高度一致——选主窗口、
控制台、平铺同尺寸、差异文本、随机延迟。实现上头部产品靠自有
内核：AdsPower 同步器只支持自家 SunBrowser 内核；开源 Donut
Browser 的 Wayfern 内核提供原生 CDP 扩展 Wayfern.enableInputCapture
在内核层采集输入，管理壳经 CDP Input 接口回放。我们的
fingerprint-chromium 没有输入采集 API，故用页面注入采集替代，
代价是浏览器 UI 层操作（地址栏、扩展弹窗）采不到，标签页靠
CDP Target 事件补齐。

实现路线（选 CDP，不选扩展注入、不选系统级键鼠镜像）：
- 扩展注入要逐 profile 装扩展，正式版 Chrome 已禁用
  --load-extension 自动加载；系统级镜像在 macOS 上无法可靠地把
  输入发给后台窗口。CDP 是唯一可控路线，fingerprint-chromium
  本身带 CDP 检测屏蔽补丁，也是为这类用法准备的。
- 同步组启动时，每环境额外带
  `--remote-debugging-port=<本机随机端口>`（仅绑 127.0.0.1），
  管理壳 Rust 后端作为同步中枢，与每个浏览器建 CDP WebSocket 连接。
  非同步启动不带此参数，默认零暴露。
- 主窗口采集：CDP 本身不广播用户输入，故经
  Page.addScriptToEvaluateOnNewDocument 注入采集脚本，监听
  mousedown/mouseup/click、input/change、keydown（功能键）、
  scroll，经 Runtime binding 回传中枢；导航与标签页变化由 CDP
  Page/Target 事件直接获知。跨域 iframe 用 Target auto-attach
  逐 frame 注入。
- 从窗口回放：不用 JS 合成事件（isTrusted=false，易被识别且
  部分站点不响应），用 CDP Input.dispatchMouseEvent /
  dispatchKeyEvent / insertText 回放，事件为可信事件；
  滚动用 mouseWheel 或元素 scrollTo 对齐。
- 坐标对齐：同步组启动时统一窗口尺寸（--window-size）并可平铺
  排列（宫格 / 重叠 / 多屏，借鉴 AdsPower / BitBrowser 的窗口
  管理）；回放坐标按各窗口 viewport 比例缩放。窗口大小不一致是
  同步错位的第一大来源，故默认强制同尺寸，并提供“一键同尺寸”。
- 元素锚点对齐（借鉴开源 Donut Browser 的 synchronizer 设计，
  只学架构不抄代码，其为 AGPL）：采集点击时同时记录目标元素的
  选择器与元素内相对位置，从窗口回放前先在自己页面找到同一
  元素、滚动到可见再点，页面布局 / 滚动条 / 窗口尺寸差异下
  仍落在同一元素上；找不到元素时退回坐标回放。
- 文本输入按“值同步”而非逐键复制：主窗口 input 事件带当前值，
  从窗口聚焦同位置元素后 insertText / 设值，中文输入法组词
  不会乱。密码框同样同步但绝不记录日志。
- 防回环：只有主窗口采集，从窗口只回放；可随时暂停某个从窗口、
  切换主窗口。
- 状态对齐：中枢周期比对各窗口 URL/标题，偏离的从窗口标黄；
  “一键对齐”把从窗口导航到主窗口当前 URL 并同步滚动位置；
  “同标签页”把主窗口的标签页组在从窗口打开（AdsPower 同款）。
  各账号页面内容本就可能不同（登录态、弹窗、验证码），同步是
  坐标级复制，错位时靠对齐与暂停兜底，不承诺语义级一致。
- 同步控制台（独立小窗，借鉴 AdsPower / BitBrowser）：主从切换、
  单窗暂停 / 前置、平铺与同尺寸、批量打开同一网址、清空 / 粘贴
  文本、差异文本（每窗预设不同文案按序或随机填入）、随机数字
  输入、点击 / 输入延迟模拟（随机抖动，降低机械同步特征）。
  AdsPower 的文本同步只支持英文、中文要走控制台模拟输入；
  我们的值同步天然支持中文，是可保留的差异点。

安全与检测风险（界面明示，同步组启动时确认）：
- 调试端口开着时，本机任何进程都能控制该浏览器；只绑
  127.0.0.1 + 随机端口 + 仅同步时开启，把暴露面压到最小。
- CDP 连接本身可能被站点探测（指纹内核有屏蔽补丁，普通 Chrome
  没有）；高风控站点建议不用同步，或只在指纹环境间同步。
- 验证码、拖拽、文件上传、扩展弹窗（如钱包确认）同步不可靠，
  v1 不承诺，逐个窗口手动处理。

分期：v1（M3）导航、点击、滚动、文本输入、同尺寸平铺、一键对齐；
v2（M4）标签页同步、iframe 深层同步、拖拽、主从热切换完善。

## 9. 进程管理

- 每账号同时只允许一个内核进程：启动前查 profile 的 SingletonLock
  与本应用记录的 PID，重复点击只聚焦已有窗口（或提示已运行）。
- 应用记录 PID + bridge 端口，轮询进程存活更新列表状态
  （运行中 / 已停止 / 异常退出）。
- 停止 = 向内核进程发正常退出信号，超时才强制结束，避免 profile 损坏。
- 应用退出时询问：关闭所有账号浏览器，或保持运行（bridge 必须随
  应用存活，选保持运行则应用最小化到托盘而非真退出）。

## 10. 安全设计

- 红线：主钱包不进指纹浏览器，只放小额热钱包；首次启动与账号创建
  界面明示。内核能接触扩展密码与内存中的私钥，这一点无法用管理壳消除，
  只能靠资产隔离。
- 内核锁定 148.0.7778.215：首次指定路径时计算并保存二进制 SHA-256，
  之后每次启动校验，哈希变化即阻止启动并提示重新审计；
  升级内核 = 先审计新版补丁，再更新锁定版本与哈希。
- 无遥测、无自动更新、无第三方服务器连接；管理壳自身的出站连接只有
  用户触发的出口 IP 校验（端点可配置、可关闭）。
- 代理密码进 Keychain；种子与 profile 视为敏感数据，不进日志；
  日志默认不记录 URL、账号名以外的站点信息。
- 默认 profile（~/Library/Application Support/Chromium）不使用、
  不登录任何账号；应用只用 profiles/<id> 目录。

## 11. 界面（MVP）

- 环境列表：指纹 / Chrome 两种环境同表，类型徽标区分；名称 / 分组、
  浏览器应用、代理节点与出口国家、状态、最近启动、启动 / 停止；
  搜索与分组筛选；批量启动 / 停止、批量换绑代理。
- 新建指纹环境：名称、分组、代理节点选择、出口国家预设（自动带出
  时区 / 语言）、屏幕规格、启动页；指纹重置在高级区，带警告。
- 添加 Chrome 环境：单选目录或批量扫描父目录预览勾选；启动参数
  编辑（粘贴命令解析）、代理分配策略；浏览器只读提示全局设置。
- 代理池：池列表与节点表（国家、延迟、出口 IP、绑定环境、状态），
  订阅刷新、批量测速、手动节点批量导入。
- 设置：顶部「全局浏览器」统一配置 Chromium.app / Google
  Chrome.app 路径（带选择按钮、自动检测默认路径、版本与哈希
  锁定状态），下方已注册应用只读列表（手动添加其他浏览器保留），
  数据目录、出口校验端点与开关。
- 顶部常驻风险条：小额热钱包提醒 + 指纹内核版本锁定状态。

## 12. 里程碑与验收

M1 骨架与双环境启动（审核通过后第一步）：
- Tauri 2 工程、环境 / 浏览器应用数据模型、指纹环境创建与参数生成、
  Chrome 环境手动添加（选 userdata + 选 Chrome 应用 + 自定义参数）、
  一键启动 / 停止、进程状态。
- 验收：两个指纹环境 CreepJS FP ID 不同且刷新 / 重启后各自稳定；
  一个已有 Chrome userdata 原样启动、登录态保留；重复启动不产生
  第二进程。

M2 代理池（核心）：
- 订阅入池与刷新对账、手动节点批量导入、节点健康检查、环境固定
  绑定与批量分配、proxy_bridge / sing-box 本地端口转发、
  启动前出口校验、fail-closed。
- 验收：指纹与 Chrome 环境各绑一个节点，出口 IP 与节点一致；
  订阅刷新后绑定不丢；WebRTC blocked、DNS 不泄漏；拔掉上游后
  网页打不开且不直连。

M3 批量导入、同步 v1 与日常可用：
- 父目录扫描批量导入 Chrome userdata、启动命令粘贴解析、
  批量启动 / 换绑、macOS .app 打包（ad-hoc 签名起步）、托盘、
  profile 备份 / 恢复。
- 多窗口同步 v1：主从组、同尺寸平铺、导航 / 点击 / 滚动 /
  文本输入同步、一键对齐（见 §8）。
- 验收：一批已有 userdata 一次导入并分配代理；备份恢复后登录态
  与 FP ID 不变；主窗口操作在 2 个以上从窗口同步生效且不错位。

M4 二期（另行审核）：同步 v2（标签页 / iframe / 拖拽）、应用内
指纹内核下载（哈希锁定）、扩展批量管理、Windows 支持评估。

## 13. 风险与未决

- 内核二进制不可证明与审计源码一致（已接受，靠版本锁定 + 哈希 +
  资产隔离对冲；终极方案是自编译内核，成本高，后议）。
- 内核版本滞后：148 与当前 Chrome 的版本差本身可能成为特征，
  升级节奏取决于作者补丁公开速度，每次升级都要重走审计。
- 出口 IP 校验端点会看到代理出口 IP（看不到真实 IP）；介意则关闭
  自动校验，改手动核对。
- 账号规模未知：MVP 按几十个账号设计；上百个需再议批量操作与
  bridge 端口管理。

## 14. 待审核决策点（附推荐默认）

- D1 仓库名 `fingerprint-browser`，公开仓库（用户 2026-12-28 决定；
  账号种子、代理凭据、profile 数据永不进仓库）。
- D2 MVP 只做 macOS。
- D3 代理池是核心：订阅 + 手动节点统一入池、固定绑定，M2 交付；
  sing-box 二进制锁定版本 + SHA-256 校验。
- D6 环境分两类同表管理：指纹环境（托管 profile + 种子）与
  Chrome 环境（已有 userdata 原地使用 + 自选 Chrome 应用 +
  自定义启动参数），都从代理池选代理；Chrome 环境不加
  --use-mock-keychain、不注入指纹参数。
- D7 Chrome 环境批量导入放 M3，手动单个添加 M1 先行。
- D8 多窗口同步走 CDP 路线（主窗口注入采集 + 从窗口可信事件
  回放），仅同步启动时开本机调试端口；v1 放 M3，v2 放 M4。
- D4 内核外部安装、应用只校验版本与哈希，不随应用打包。
- D5 Tauri 2 + React + Rust 新仓库，复用叠号代理转发思路与少量
  Apache-2.0 代码，不带其余模块。

审核方式：回复“通过”即按推荐默认开始 M1；或逐条指出要改的决策点。

v0.2 变更（2026-12-28 用户审核意见）：代理池由二期提升为核心
（§6 重写，M2 交付）；新增 Chrome 环境手动 / 批量添加已有
userdata、自选浏览器应用与启动参数、从代理池分配（§5、§7）。
v0.3 变更（2026-12-28 用户补充）：新增多窗口同步操作（§8，
CDP 主从同步，v1 入 M3）。
v0.4 变更（2026-12-28 竞品调研后）：同步设计补入元素锚点对齐、
同步控制台、差异文本 / 随机数字 / 延迟模拟、同标签页；明确
头部产品靠自有内核采集输入，我们用注入采集替代的边界。
v0.5 变更（2026-12-28 用户补充）：Chromium.app 与 Chrome.app 改为
设置页全局选项（固定 id 注册、改路径已有环境跟随），创建/批量
导入/编辑环境移除浏览器选择器，改为只读提示。
