# fingerprint-browser（指纹浏览器）

独立的指纹浏览器管理应用（macOS）：管理壳负责指纹环境、已有 Chrome
userdata 环境、代理池分配、多窗口同步与一键启动，浏览器内核使用
[adryfish/fingerprint-chromium](https://github.com/adryfish/fingerprint-chromium)
148.0.7778.215（源码已审计，见设计文档）。

## 功能

- **指纹环境**：固定种子生成稳定指纹，独立 profile、独立代理出口，
  时区/语言与出口国家对齐，内核版本与 SHA-256 锁定校验。
- **Chrome 环境**：手动或批量添加本地已有 Chrome user-data-dir，
  自选 Chrome 应用与启动参数（支持粘贴启动命令解析），登录态原样保留。
- **代理池**：订阅节点与手动节点统一入池，环境固定绑定、一账号一出口，
  出口 IP/国家校验，代理失效 fail-closed 不直连。订阅节点经内置
  sing-box（1.12.24，CI 打包时 SHA-256 校验）转发，手动 socks5/http
  经本地 bridge 转发。订阅支持 Clash YAML / base64 URI / sing-box JSON。
- **多窗口同步**：主窗口操作（点击/输入/滚动/导航）经 CDP 同步到从窗口，
  元素锚点对齐、差异文本、随机数字、延迟模拟、一键对齐。

设计方案：[docs/DESIGN.md](docs/DESIGN.md)，接口契约：[docs/API.md](docs/API.md)

## 获取构建产物（推荐）

不在本地编译：GitHub Actions 在每次推送 main、打 `v*` 标签或手动
触发时自动跑核心测试 + 前端构建，并编译 macOS universal
（Apple Silicon + Intel）`.app` 与 `.dmg`，产物在仓库的
Actions 页对应运行里下载（artifact
`fingerprint-browser-macos-universal`，含 SHA256SUMS.txt）；
打标签或手动勾选 publish_release 时还会发布 GitHub Release。
应用为 ad-hoc 签名，首次打开请右键「打开」绕过 Gatekeeper 提示。
注：GitHub macOS arm64 runner 容量紧张时，job 可能长时间排队甚至被
取消（"job was not acquired by Runner"），这与代码无关，在 Actions
页对该运行点 Re-run jobs 或重新推送即可重试。

## 在 Mac 上本地运行（开发）

前置：Node.js、Rust（rustup）、Xcode Command Line Tools。

```bash
git clone https://github.com/justcharlzG/fingerprint-browser.git
cd fingerprint-browser
npm install
node scripts/fetch-sing-box.mjs --targets aarch64-apple-darwin,x86_64-apple-darwin  # 内置 sing-box sidecar（校验 SHA-256）
npm run tauri dev      # 开发模式
npm run tauri build    # 打包 .app / .dmg（src-tauri/target/release/bundle/）
```

首次使用：
1. 设置页点「自动检测」注册本机浏览器，或手动添加
   fingerprint-chromium 的 Chromium.app 并选类型「指纹内核」。
2. 代理池页建池：订阅池填订阅 URL（Clash YAML / base64 / sing-box
   JSON 均可），或手动池批量粘贴节点。sing-box 已内置在 app 里，
   无需安装；设置页 sing-box 路径留空即用内置版。
3. 环境页新建指纹环境或添加已有 Chrome userdata，绑定代理节点后启动。

## 红线

- 主钱包不进指纹浏览器，只放小额热钱包。
- 内核二进制与已审计源码的一致性不可证明，版本锁定 148.0.7778.215，
  升级必须先审计新版补丁并校验哈希。
- 不做遥测、不做自动更新、不向任何第三方服务器发送账号数据；
  代理密码与订阅凭据存 macOS Keychain，不进数据库、不进仓库。
