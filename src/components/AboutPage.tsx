import { api } from "../api";
import { errText } from "../lib";
import type { Notify } from "./ui";

const ENGINE_URL =
  "https://github.com/adryfish/fingerprint-chromium/releases/tag/148.0.7778.215";

export default function AboutPage({ notify }: { notify: Notify }) {
  async function openEngine() {
    try {
      await api.openExternalUrl(ENGINE_URL);
    } catch (e) {
      notify("err", errText(e));
    }
  }

  async function copyEngineUrl() {
    try {
      await navigator.clipboard.writeText(ENGINE_URL);
      notify("ok", "引擎链接已复制");
    } catch {
      notify("err", "复制失败，请手动复制链接文本");
    }
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14, maxWidth: 860 }}>
      <section className="card">
        <h3>千面浏览器</h3>
        <p style={{ margin: 0 }}>
          macOS 多环境指纹浏览器：一账号一环境一出口。指纹隔离、代理池
          分配、多窗口同步操作，已有 Chrome userdata 也可原样纳管。
        </p>
      </section>

      <section className="card">
        <h3>快速上手</h3>
        <ol style={{ margin: 0, paddingLeft: 20, lineHeight: 1.9 }}>
          <li>设置页确认全局浏览器路径（指纹内核 Chromium.app 与 Google Chrome.app）。</li>
          <li>代理池页添加节点：订阅链接或手动 socks5/http 节点。</li>
          <li>环境页新建指纹环境（或批量导入已有 Chrome userdata），绑定代理后启动。</li>
        </ol>
      </section>

      <section className="card">
        <h3>浏览器引擎</h3>
        <p style={{ marginTop: 0 }}>
          指纹环境使用 fingerprint-chromium 148.0.7778.215（基于
          Ungoogled Chromium 的指纹补丁内核，固定种子生成稳定指纹）。
          需自行下载该版本并在设置页填入 Chromium.app 路径；应用会锁定
          其版本与 SHA-256，哈希变化将阻止启动。
        </p>
        <div className="row">
          <button className="btn btn-primary" onClick={openEngine}>
            打开引擎下载页
          </button>
          <button className="btn" onClick={copyEngineUrl}>复制链接</button>
          <span className="mono small muted" style={{ wordBreak: "break-all" }}>
            {ENGINE_URL}
          </span>
        </div>
      </section>

      <section className="card">
        <h3>内置组件</h3>
        <p style={{ margin: 0 }}>
          sing-box 1.12.24 已打包在 app 内（CI 构建时下载官方版并校验
          SHA-256），订阅节点（ss/vmess/trojan/vless/hysteria2 等）经它
          转发，无需另外安装；设置页 sing-box 路径留空即用内置版。
          手动 socks5/http 节点经应用内置 bridge 转发。
        </p>
      </section>

      <section className="card">
        <h3>安全须知</h3>
        <ul style={{ margin: 0, paddingLeft: 20, lineHeight: 1.9 }}>
          <li><strong>主钱包不要放进指纹浏览器，只放小额热钱包。</strong>
            浏览器内核技术上能接触扩展与内存中的助记词/私钥。</li>
          <li>指纹内核版本锁定 148.0.7778.215 并校验哈希；升级内核前
            应先审计新版补丁。release 二进制与已审计源码的一致性不可证明。</li>
          <li>代理 fail-closed：上游代理不可达时拒绝连接，绝不回落直连
            暴露真实 IP；未绑定代理的环境默认禁止启动。</li>
          <li>多窗口同步期间会为参与环境开启本机随机调试端口（仅
            127.0.0.1），本机其他进程可借此控制浏览器；高风控站点
            建议只在指纹环境间同步或不用同步。</li>
          <li>指纹环境的时区/语言应与代理出口国家对齐，否则本身就是特征。</li>
        </ul>
      </section>
    </div>
  );
}
