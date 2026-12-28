import { useEffect, useState } from "react";
import { api } from "../api";
import { errText, pickApp } from "../lib";
import type { BrowserApp, BrowserAppKind, Settings } from "../types";
import { Empty, Field, Modal, type Notify } from "./ui";

interface Props {
  apps: BrowserApp[];
  settings: Settings | null;
  reload: () => Promise<void>;
  notify: Notify;
}

const KIND_LABEL: Record<BrowserAppKind, string> = {
  fingerprint: "指纹内核",
  chrome: "Google Chrome",
  chromium: "Chromium",
  other: "其他",
};

export default function SettingsPage(props: Props) {
  const { apps, settings, reload, notify } = props;
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<Settings | null>(null);

  useEffect(() => {
    if (settings) setForm({ ...settings });
  }, [settings]);

  async function act(fn: () => Promise<unknown>, okText?: string) {
    setBusy(true);
    try {
      await fn();
      await reload();
      if (okText) notify("ok", okText);
    } catch (e) {
      notify("err", errText(e));
    } finally {
      setBusy(false);
    }
  }

  async function saveSettings() {
    if (!form) return;
    if (form.exitCheckEnabled && !/^https?:\/\//.test(form.exitCheckUrl.trim()))
      return notify("err", "出口校验 URL 应以 http:// 或 https:// 开头");
    await act(
      () => api.updateSettings({
        ...form,
        defaultStartupUrl: form.defaultStartupUrl?.trim() || null,
        singboxPath: form.singboxPath?.trim() || null,
        exitCheckUrl: form.exitCheckUrl.trim(),
      }),
      "设置已保存",
    );
  }

  return (
    <div>
      <div className="toolbar">
        <strong>浏览器应用</strong>
        <span className="muted">指纹内核锁定 148.0.7778.215 并校验哈希，哈希变化将阻止启动</span>
        <span className="toolbar-spacer" />
        <button className="btn" disabled={busy}
          onClick={() => act(async () => {
            const found = await api.detectBrowserApps();
            notify("ok", `自动检测完成，共注册 ${found.length} 个浏览器应用`);
          })}>
          自动检测
        </button>
        <button className="btn btn-primary" onClick={() => setAdding(true)}>＋ 手动添加</button>
      </div>

      {apps.length === 0 ? (
        <Empty text="还没有浏览器应用。点「自动检测」扫描 /Applications，或手动添加 Chromium.app / Google Chrome.app。" />
      ) : (
        <table className="table">
          <thead>
            <tr><th>名称</th><th>类型</th><th>路径</th><th>版本</th><th>哈希状态</th><th style={{ width: 90 }}>操作</th></tr>
          </thead>
          <tbody>
            {apps.map((a) => (
              <tr key={a.id}>
                <td><strong>{a.name}</strong></td>
                <td><span className={`badge ${a.kind === "fingerprint" ? "badge-fp" : "badge-chrome"}`}>{KIND_LABEL[a.kind]}</span></td>
                <td className="mono small">{a.appPath}</td>
                <td>{a.version ?? "—"}</td>
                <td>
                  {a.kind === "fingerprint" ? (
                    a.sha256 ? (
                      <span className="ok-text" title={a.sha256}>已锁定 {a.sha256.slice(0, 12)}…</span>
                    ) : (
                      <span className="warn">未记录哈希</span>
                    )
                  ) : (
                    <span className="muted">不校验（自动更新）</span>
                  )}
                </td>
                <td>
                  <button className="btn btn-sm btn-danger" disabled={busy}
                    onClick={() => {
                      if (window.confirm(`删除浏览器应用「${a.name}」的注册？已用它的环境将无法启动。`))
                        act(() => api.deleteBrowserApp(a.id), "已删除");
                    }}>
                    删除
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <div className="toolbar" style={{ marginTop: 24 }}>
        <strong>通用设置</strong>
      </div>
      {form ? (
        <section className="card">
          <div className="form-grid">
            <Field label="数据目录" hint="指纹环境 profile 与数据库所在目录（权限 0700）">
              <input className="mono" value={form.dataDir} readOnly />
            </Field>
            <Field label="默认启动页 URL">
              <input value={form.defaultStartupUrl ?? ""}
                onChange={(e) => setForm({ ...form, defaultStartupUrl: e.target.value })}
                placeholder="https://…（留空则打开空白页）" />
            </Field>
            <Field label="出口校验 URL" hint="启动前经代理请求此端点核对出口 IP / 国家；该端点只看到代理出口，看不到真实 IP">
              <input className="mono" value={form.exitCheckUrl}
                onChange={(e) => setForm({ ...form, exitCheckUrl: e.target.value })} />
            </Field>
            <Field label="sing-box 路径" hint="订阅节点转发用；留空则使用内置/自动查找">
              <input className="mono" value={form.singboxPath ?? ""}
                onChange={(e) => setForm({ ...form, singboxPath: e.target.value })}
                placeholder="/opt/homebrew/bin/sing-box" />
            </Field>
          </div>
          <div className="check-list">
            <label className="check-item">
              <input type="checkbox" checked={form.exitCheckEnabled}
                onChange={(e) => setForm({ ...form, exitCheckEnabled: e.target.checked })} />
              启动前校验出口 IP 与时区 / 语言对齐（关闭后界面常驻提示未校验）
            </label>
            <label className="check-item">
              <input type="checkbox" checked={form.allowDirectLaunch}
                onChange={(e) => setForm({ ...form, allowDirectLaunch: e.target.checked })} />
              允许未绑定代理的环境直连启动（<span className="warn">会暴露真实 IP，默认禁止</span>）
            </label>
          </div>
          <div className="row" style={{ marginTop: 12 }}>
            <button className="btn btn-primary" disabled={busy} onClick={saveSettings}>保存设置</button>
          </div>
        </section>
      ) : (
        <Empty text="设置加载中…" />
      )}

      {adding && <AddApp {...props} onClose={() => setAdding(false)} />}
    </div>
  );
}

function AddApp(props: Props & { onClose: () => void }) {
  const { reload, notify, onClose } = props;
  const [appPath, setAppPath] = useState("");
  const [name, setName] = useState("");
  const [kind, setKind] = useState<BrowserAppKind>("chrome");
  const [busy, setBusy] = useState(false);

  async function choose() {
    const picked = await pickApp("选择浏览器 .app");
    if (picked) {
      setAppPath(picked);
      if (!name) setName(picked.split("/").pop()?.replace(/\.app$/, "") ?? "");
    } else {
      notify("err", "未选择应用（浏览器预览环境请手动填写路径）");
    }
  }

  async function submit() {
    if (!appPath.trim()) return notify("err", "请填写 .app 路径");
    setBusy(true);
    try {
      await api.addBrowserApp({ appPath: appPath.trim(), name: name.trim(), kind });
      await reload();
      notify("ok", "浏览器应用已添加");
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title="手动添加浏览器应用" onClose={onClose}>
      <Field label=".app 路径 *">
        <div className="row">
          <input className="mono grow" value={appPath} onChange={(e) => setAppPath(e.target.value)}
            placeholder="/Applications/Chromium.app" />
          <button className="btn" onClick={choose}>选择…</button>
        </div>
      </Field>
      <div className="form-grid">
        <Field label="名称"><input value={name} onChange={(e) => setName(e.target.value)} placeholder="留空自动推断" /></Field>
        <Field label="类型" hint="指纹内核会锁定版本并校验哈希">
          <select value={kind} onChange={(e) => setKind(e.target.value as BrowserAppKind)}>
            <option value="fingerprint">指纹内核 (fingerprint-chromium)</option>
            <option value="chrome">Google Chrome</option>
            <option value="chromium">Chromium</option>
            <option value="other">其他</option>
          </select>
        </Field>
      </div>
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>添加</button>
      </div>
    </Modal>
  );
}
