import { useEffect, useState } from "react";
import { api } from "../api";
import { confirmDialog, errText, formatBytes, formatTime, pickApp } from "../lib";
import {
  DEFAULT_CHROME_APP_PATH, DEFAULT_FINGERPRINT_APP_PATH,
  GLOBAL_CHROME_APP_ID, GLOBAL_FINGERPRINT_APP_ID,
  type BrowserApp, type BrowserAppKind, type OrphanProfile, type Settings,
} from "../types";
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

const isGlobalApp = (a: BrowserApp) =>
  a.id === GLOBAL_FINGERPRINT_APP_ID || a.id === GLOBAL_CHROME_APP_ID;

export default function SettingsPage(props: Props) {
  const { apps, settings, reload, notify } = props;
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<Settings | null>(null);
  const [orphans, setOrphans] = useState<OrphanProfile[] | null>(null);

  useEffect(() => {
    if (settings) setForm({ ...settings });
  }, [settings]);

  const fpApp = apps.find((a) => a.id === GLOBAL_FINGERPRINT_APP_ID) ?? null;
  const chromeApp = apps.find((a) => a.id === GLOBAL_CHROME_APP_ID) ?? null;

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
        fingerprintAppPath: form.fingerprintAppPath?.trim() || null,
        chromeAppPath: form.chromeAppPath?.trim() || null,
      }),
      "设置已保存，全局浏览器已生效",
    );
  }

  async function scanOrphans() {
    setBusy(true);
    try {
      setOrphans(await api.listOrphanProfiles());
    } catch (e) {
      notify("err", errText(e));
    } finally {
      setBusy(false);
    }
  }

  async function deleteOrphans() {
    if (!orphans || orphans.length === 0) return;
    const total = orphans.reduce((s, o) => s + o.sizeBytes, 0);
    const ok = await confirmDialog(
      `删除全部 ${orphans.length} 个残留目录（共 ${formatBytes(total)}）？\n\n` +
        "这些目录不属于任何现存环境（多为删除环境时保留下来的 profile），" +
        "里面的登录态会一并清除，删除后不可恢复。现存环境的目录不会被动。",
    );
    if (!ok) return;
    setBusy(true);
    try {
      const r = await api.deleteOrphanProfiles();
      notify("ok", `已删除 ${r.deletedCount} 个残留目录，释放 ${formatBytes(r.freedBytes)}`);
      setOrphans(await api.listOrphanProfiles());
    } catch (e) {
      notify("err", errText(e));
      try { setOrphans(await api.listOrphanProfiles()); } catch { /* keep stale list */ }
    } finally {
      setBusy(false);
    }
  }

  async function detectGlobals() {
    setBusy(true);
    try {
      const found = await api.detectBrowserApps();
      const fp = found.find((a) => a.id === GLOBAL_FINGERPRINT_APP_ID);
      const chrome = found.find((a) => a.id === GLOBAL_CHROME_APP_ID);
      setForm((prev) =>
        prev
          ? {
              ...prev,
              fingerprintAppPath: fp?.appPath ?? prev.fingerprintAppPath ?? DEFAULT_FINGERPRINT_APP_PATH,
              chromeAppPath: chrome?.appPath ?? prev.chromeAppPath ?? DEFAULT_CHROME_APP_PATH,
            }
          : prev,
      );
      await reload();
      const parts = [
        fp ? `Chromium.app ✓` : "Chromium.app 未找到",
        chrome ? "Google Chrome.app ✓" : "Google Chrome.app 未找到",
      ];
      notify(fp && chrome ? "ok" : "err", `自动检测：${parts.join(" · ")}`);
    } catch (e) {
      notify("err", errText(e));
    } finally {
      setBusy(false);
    }
  }

  async function chooseGlobalPath(field: "fingerprintAppPath" | "chromeAppPath", title: string) {
    const picked = await pickApp(title);
    if (picked && form) setForm({ ...form, [field]: picked });
    else if (!picked) notify("err", "未选择应用（浏览器预览环境请手动填写路径）");
  }

  function globalStatus(app: BrowserApp | null, formPath: string | null | undefined) {
    if (!app)
      return <span className="warn">未就绪：路径不存在或尚未保存，创建环境时会提示先来这里填写</span>;
    const dirty = (formPath?.trim() || null) !== app.appPath;
    return (
      <span>
        已注册 · 版本 {app.version ?? "未知"}
        {app.kind === "fingerprint" &&
          (app.sha256 ? (
            <span className="ok-text" title={app.sha256}> · 哈希已锁定 {app.sha256.slice(0, 12)}…</span>
          ) : (
            <span className="warn"> · 哈希未记录</span>
          ))}
        {dirty && <span className="warn"> · 路径已修改，保存后生效</span>}
      </span>
    );
  }

  return (
    <div>
      <div className="toolbar">
        <strong>全局浏览器</strong>
        <span className="muted">
          在这里统一设置一次：指纹环境用 Chromium.app，Chrome 环境用 Google Chrome.app，
          创建环境时不再选路径；改路径后已有环境自动跟随
        </span>
        <span className="toolbar-spacer" />
        <button className="btn" disabled={busy} onClick={detectGlobals}>
          自动检测
        </button>
      </div>

      {form ? (
        <section className="card">
          <Field
            label="指纹内核 Chromium.app"
            hint="fingerprint-chromium 内核，锁定 148.0.7778.215 并校验哈希，哈希变化将阻止启动"
          >
            <div className="row">
              <input
                className="mono grow"
                value={form.fingerprintAppPath ?? ""}
                onChange={(e) => setForm({ ...form, fingerprintAppPath: e.target.value })}
                placeholder={DEFAULT_FINGERPRINT_APP_PATH}
              />
              <button className="btn" disabled={busy}
                onClick={() => chooseGlobalPath("fingerprintAppPath", "选择指纹内核 Chromium.app")}>
                选择…
              </button>
            </div>
            <span className="field-hint">{globalStatus(fpApp, form.fingerprintAppPath)}</span>
          </Field>
          <Field label="Google Chrome.app" hint="已有 Chrome userdata 环境使用">
            <div className="row">
              <input
                className="mono grow"
                value={form.chromeAppPath ?? ""}
                onChange={(e) => setForm({ ...form, chromeAppPath: e.target.value })}
                placeholder={DEFAULT_CHROME_APP_PATH}
              />
              <button className="btn" disabled={busy}
                onClick={() => chooseGlobalPath("chromeAppPath", "选择 Google Chrome.app")}>
                选择…
              </button>
            </div>
            <span className="field-hint">{globalStatus(chromeApp, form.chromeAppPath)}</span>
          </Field>
          <div className="row" style={{ marginTop: 12 }}>
            <button className="btn btn-primary" disabled={busy} onClick={saveSettings}>
              保存全局浏览器设置
            </button>
          </div>
        </section>
      ) : (
        <Empty text="设置加载中…" />
      )}

      <div className="toolbar" style={{ marginTop: 24 }}>
        <strong>已注册浏览器应用</strong>
        <span className="muted">全局浏览器由上方路径自动注册；其他浏览器可手动添加备用</span>
        <span className="toolbar-spacer" />
        <button className="btn" onClick={() => setAdding(true)}>＋ 手动添加其他浏览器</button>
      </div>

      {apps.length === 0 ? (
        <Empty text="还没有已注册的浏览器应用。在上方填写 Chromium.app / Google Chrome.app 路径并保存，或点「自动检测」。" />
      ) : (
        <table className="table">
          <thead>
            <tr><th>名称</th><th>类型</th><th>路径</th><th>版本</th><th>哈希状态</th><th style={{ width: 90 }}>操作</th></tr>
          </thead>
          <tbody>
            {apps.map((a) => (
              <tr key={a.id}>
                <td>
                  <strong>{a.name}</strong>
                  {isGlobalApp(a) && <span className="badge badge-fp" style={{ marginLeft: 6 }}>全局</span>}
                </td>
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
                  {isGlobalApp(a) ? (
                    <span className="muted small">上方修改路径</span>
                  ) : (
                    <button className="btn btn-sm btn-danger" disabled={busy}
                      onClick={async () => {
                        if (await confirmDialog(`删除浏览器应用「${a.name}」的注册？已用它的环境将无法启动。`))
                          act(() => api.deleteBrowserApp(a.id), "已删除");
                      }}>
                      删除
                    </button>
                  )}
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
            <Field label="停靠栏位置" hint="常驻置顶窄条，显示已打开的和锁定到停靠栏的浏览器，点图标置前/打开；改完保存后重新打开停靠栏生效">
              <select value={form.dockPosition ?? "left"}
                onChange={(e) => setForm({ ...form, dockPosition: e.target.value as Settings["dockPosition"] })}>
                <option value="left">左侧竖排</option>
                <option value="top">顶部横排</option>
              </select>
            </Field>
            <Field label="sing-box 路径" hint="订阅节点转发用；留空使用内置 sing-box（已打包在 app 内，无需安装）">
              <input className="mono" value={form.singboxPath ?? ""}
                onChange={(e) => setForm({ ...form, singboxPath: e.target.value })}
                placeholder="留空使用内置 sing-box" />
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

      <div className="toolbar" style={{ marginTop: 24 }}>
        <strong>残留目录清理</strong>
        <span className="muted">
          删除环境时保留下来的 profile 目录不属于任何现存环境，在这里扫描并一并删掉
        </span>
      </div>
      <section className="card">
        <div className="row">
          <button className="btn" disabled={busy} onClick={scanOrphans}>
            扫描残留目录
          </button>
          {orphans !== null &&
            (orphans.length === 0 ? (
              <span className="ok-text">没有残留目录</span>
            ) : (
              <>
                <span className="warn">
                  发现 {orphans.length} 个残留目录，共{" "}
                  {formatBytes(orphans.reduce((s, o) => s + o.sizeBytes, 0))}
                </span>
                <button className="btn btn-danger" disabled={busy} onClick={deleteOrphans}>
                  删除全部残留目录
                </button>
              </>
            ))}
        </div>
        {orphans !== null && orphans.length > 0 && (
          <table className="table" style={{ marginTop: 12 }}>
            <thead>
              <tr><th>目录</th><th>大小</th><th>最后修改</th></tr>
            </thead>
            <tbody>
              {orphans.map((o) => (
                <tr key={o.path}>
                  <td className="mono small">{o.path}</td>
                  <td>{formatBytes(o.sizeBytes)}</td>
                  <td>{formatTime(o.modifiedAt)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>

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
    <Modal title="手动添加其他浏览器应用" onClose={onClose}>
      <Field label=".app 路径 *">
        <div className="row">
          <input className="mono grow" value={appPath} onChange={(e) => setAppPath(e.target.value)}
            placeholder="/Applications/Brave Browser.app" />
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
