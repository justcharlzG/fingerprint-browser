import { useMemo, useState } from "react";
import { api } from "../api";
import { confirmDialog, errText, formatBytes, formatTime, parseLaunchArgs, pickDirectory } from "../lib";
import {
  COUNTRY_PRESETS, SCREEN_SIZES, countryName,
  GLOBAL_CHROME_APP_ID, GLOBAL_FINGERPRINT_APP_ID,
  type BrowserApp, type Environment, type ProxyNode, type ProxyPool,
  type UserDataCandidate,
} from "../types";
import { Empty, Field, Modal, ProxyNodeSelect, type Notify } from "./ui";

/** Read-only note: browser app comes from the global Settings, no picker. */
function GlobalBrowserHint(props: { apps: BrowserApp[]; kind: "fingerprint" | "chrome" }) {
  const globalId =
    props.kind === "fingerprint" ? GLOBAL_FINGERPRINT_APP_ID : GLOBAL_CHROME_APP_ID;
  const app = props.apps.find((a) => a.id === globalId);
  const label =
    props.kind === "fingerprint"
      ? "Chromium.app（指纹内核）"
      : "Google Chrome.app";
  return (
    <Field label="浏览器（全局设置）">
      <div className="notice" style={{ margin: 0 }}>
        使用全局设置：{label}
        {app ? <span className="mono"> · {app.appPath}</span> : "（尚未就绪）"}
        ，可在设置页修改
      </div>
    </Field>
  );
}

interface Props {
  envs: Environment[];
  apps: BrowserApp[];
  pools: ProxyPool[];
  nodes: ProxyNode[];
  reload: () => Promise<void>;
  notify: Notify;
}

type Dialog = "fingerprint" | "chrome" | "batch" | null;

export default function EnvironmentsPage(props: Props) {
  const { envs, apps, nodes, reload, notify } = props;
  const [search, setSearch] = useState("");
  const [groupFilter, setGroupFilter] = useState("");
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [dialog, setDialog] = useState<Dialog>(null);
  const [editing, setEditing] = useState<Environment | null>(null);
  const [busy, setBusy] = useState(false);

  const groups = useMemo(
    () => [...new Set(envs.map((e) => e.groupName).filter(Boolean))].sort(),
    [envs],
  );
  const filtered = envs.filter((e) => {
    if (groupFilter && e.groupName !== groupFilter) return false;
    if (search && !`${e.name} ${e.groupName} ${e.note}`.toLowerCase().includes(search.toLowerCase()))
      return false;
    return true;
  });

  const appName = (id: string) => apps.find((a) => a.id === id)?.name ?? "（未知）";
  const nodeOf = (e: Environment) => nodes.find((n) => n.id === e.proxyNodeId) ?? null;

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

  function toggleCheck(id: string) {
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }

  async function batchLaunch(start: boolean) {
    const ids = [...checked];
    if (ids.length === 0) return;
    setBusy(true);
    let ok = 0;
    const errors: string[] = [];
    for (const id of ids) {
      try {
        if (start) await api.launchEnvironment(id);
        else await api.stopEnvironment(id);
        ok++;
      } catch (e) {
        errors.push(errText(e));
      }
    }
    await reload();
    setBusy(false);
    if (errors.length) notify("err", `成功 ${ok} 个，失败 ${errors.length} 个：${errors[0]}`);
    else notify("ok", `已${start ? "启动" : "停止"} ${ok} 个环境`);
  }

  async function removeEnv(e: Environment) {
    if (!(await confirmDialog(`删除环境「${e.name}」？`))) return;
    const alsoProfile =
      e.kind === "fingerprint" &&
      (await confirmDialog(`同时删除 profile 目录吗？\n\n确定 = 目录和登录态一并清除\n取消 = 只删记录，保留目录`));
    await act(() => api.deleteEnvironment(e.id, alsoProfile), "环境已删除");
  }

  return (
    <div>
      <div className="toolbar">
        <input
          className="search" placeholder="搜索名称 / 分组 / 备注"
          value={search} onChange={(e) => setSearch(e.target.value)}
        />
        <select value={groupFilter} onChange={(e) => setGroupFilter(e.target.value)}>
          <option value="">全部分组</option>
          {groups.map((g) => <option key={g} value={g}>{g}</option>)}
        </select>
        <span className="toolbar-spacer" />
        <button className="btn" disabled={busy || checked.size === 0} onClick={() => batchLaunch(true)}>
          批量启动{checked.size ? ` (${checked.size})` : ""}
        </button>
        <button className="btn" disabled={busy || checked.size === 0} onClick={() => batchLaunch(false)}>
          批量停止
        </button>
        <button className="btn btn-primary" onClick={() => setDialog("fingerprint")}>＋ 新建指纹环境</button>
        <button className="btn" onClick={() => setDialog("chrome")}>＋ 添加 Chrome 环境</button>
        <button className="btn" onClick={() => setDialog("batch")}>批量导入</button>
      </div>

      {filtered.length === 0 ? (
        <Empty text={envs.length === 0 ? "还没有环境。新建指纹环境，或添加已有的 Chrome userdata。" : "没有符合筛选条件的环境。"} />
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th style={{ width: 32 }}>
                <input
                  type="checkbox"
                  checked={filtered.length > 0 && filtered.every((e) => checked.has(e.id))}
                  onChange={(ev) =>
                    setChecked(ev.target.checked ? new Set(filtered.map((e) => e.id)) : new Set())
                  }
                />
              </th>
              <th>环境</th><th>分组</th><th>浏览器</th><th>代理节点</th>
              <th>出口国家</th><th>状态</th><th>最近启动</th><th style={{ width: 190 }}>操作</th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((e) => {
              const node = nodeOf(e);
              return (
                <tr key={e.id}>
                  <td>
                    <input type="checkbox" checked={checked.has(e.id)} onChange={() => toggleCheck(e.id)} />
                  </td>
                  <td>
                    <span className={`badge ${e.kind === "fingerprint" ? "badge-fp" : "badge-chrome"}`}>
                      {e.kind === "fingerprint" ? "指纹" : "Chrome"}
                    </span>{" "}
                    <strong>{e.name}</strong>
                    {e.kind === "fingerprint" && e.seed != null && (
                      <span className="muted"> · 种子 {e.seed}</span>
                    )}
                    <div className="muted small mono">{e.userDataDir}</div>
                  </td>
                  <td>{e.groupName || "—"}</td>
                  <td>{appName(e.browserAppId)}</td>
                  <td>{node ? node.name : <span className="warn">未绑定</span>}</td>
                  <td>{countryName(e.exitCountry ?? node?.country ?? null)}</td>
                  <td>
                    <span className={`dot ${e.running ? "dot-on" : "dot-off"}`} />
                    {e.running ? "运行中" : "已停止"}
                  </td>
                  <td className="muted">{formatTime(e.lastLaunchedAt)}</td>
                  <td>
                    {e.running ? (
                      <button className="btn btn-sm" disabled={busy}
                        onClick={() => act(() => api.stopEnvironment(e.id), `已停止「${e.name}」`)}>停止</button>
                    ) : (
                      <button className="btn btn-sm btn-primary" disabled={busy}
                        onClick={() => act(() => api.launchEnvironment(e.id), `已启动「${e.name}」`)}>启动</button>
                    )}{" "}
                    <button className="btn btn-sm" onClick={() => setEditing(e)}>编辑</button>{" "}
                    <button className="btn btn-sm btn-danger" disabled={busy} onClick={() => removeEnv(e)}>删除</button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}

      {dialog === "fingerprint" && (
        <FingerprintForm {...props} onClose={() => setDialog(null)} />
      )}
      {dialog === "chrome" && (
        <ChromeForm {...props} onClose={() => setDialog(null)} />
      )}
      {dialog === "batch" && (
        <BatchImport {...props} onClose={() => setDialog(null)} />
      )}
      {editing && (
        <EditForm {...props} env={editing} onClose={() => setEditing(null)} />
      )}
    </div>
  );
}

function ArgsField(props: {
  value: string;
  onChange: (v: string) => void;
  hint?: string;
}) {
  const parsed = parseLaunchArgs(props.value);
  return (
    <Field
      label="自定义启动参数"
      hint={props.hint ?? "一行一个参数，或直接粘贴整段启动命令；--user-data-dir / --proxy-server 由应用接管，会被剔除。"}
    >
      <textarea
        rows={3} className="mono" placeholder={"--disable-features=Translate\n--lang=en-US"}
        value={props.value} onChange={(e) => props.onChange(e.target.value)}
      />
      {props.value.trim() && (
        <span className="field-hint">
          解析出 {parsed.args.length} 个参数
          {parsed.dropped.length > 0 && `，剔除托管参数：${parsed.dropped.join(" ")}`}
          {parsed.dangerous.length > 0 && (
            <span className="warn"> ⚠ 危险参数：{parsed.dangerous.join(" ")}</span>
          )}
        </span>
      )}
    </Field>
  );
}

function DockFields(props: {
  icon: string; label: string; pinned: boolean;
  onIcon: (v: string) => void; onLabel: (v: string) => void;
  onPinned: (v: boolean) => void;
}) {
  return (
    <>
      <Field label="停靠栏图标" hint="单个 emoji 或 1-2 字；留空用标题首字">
        <input value={props.icon} onChange={(e) => props.onIcon(e.target.value)}
          placeholder="如 🦊" maxLength={8} />
      </Field>
      <Field label="停靠栏标题" hint="留空用环境名">
        <input value={props.label} onChange={(e) => props.onLabel(e.target.value)}
          placeholder="如 狐狸号" maxLength={12} />
      </Field>
      <Field label="锁定到停靠栏" hint="未锁定只在打开后出现在停靠栏">
        <label className="check-item">
          <input type="checkbox" checked={props.pinned}
            onChange={(e) => props.onPinned(e.target.checked)} />
          未打开时也显示，可从停靠栏直接打开
        </label>
      </Field>
    </>
  );
}

function FingerprintForm(props: Props & { onClose: () => void }) {
  const { apps, pools, nodes, reload, notify, onClose } = props;
  const [name, setName] = useState("");
  const [groupName, setGroupName] = useState("");
  const [proxyNodeId, setProxyNodeId] = useState<string | null>(null);
  const [country, setCountry] = useState("JP");
  const [screen, setScreen] = useState("1512x982");
  const [startupUrl, setStartupUrl] = useState("");
  const [argsText, setArgsText] = useState("");
  const [dockIcon, setDockIcon] = useState("");
  const [dockLabel, setDockLabel] = useState("");
  const [dockPinned, setDockPinned] = useState(false);
  const [busy, setBusy] = useState(false);

  const preset = COUNTRY_PRESETS.find((c) => c.code === country);

  async function submit() {
    if (!name.trim()) return notify("err", "请填写环境名称");
    const [w, h] = screen.split("x").map(Number);
    setBusy(true);
    try {
      await api.createFingerprintEnv({
        name: name.trim(), groupName: groupName.trim(),
        proxyNodeId, exitCountry: country,
        timezone: preset?.timezone ?? null, language: preset?.language ?? null,
        screenWidth: w, screenHeight: h,
        startupUrl: startupUrl.trim() || null,
        customArgs: parseLaunchArgs(argsText).args,
        dockIcon: dockIcon.trim() || null, dockLabel: dockLabel.trim() || null, dockPinned,
      });
      await reload();
      notify("ok", `指纹环境「${name.trim()}」已创建，种子已固定生成`);
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title="新建指纹环境" onClose={onClose}>
      <div className="form-grid">
        <Field label="名称 *"><input value={name} onChange={(e) => setName(e.target.value)} placeholder="如 账号 A" /></Field>
        <Field label="分组"><input value={groupName} onChange={(e) => setGroupName(e.target.value)} placeholder="如 Web3" /></Field>
        <GlobalBrowserHint apps={apps} kind="fingerprint" />
        <Field label="代理节点" hint="从代理池选择，固定绑定；不绑定则启动时按直连策略处理">
          <ProxyNodeSelect nodes={nodes} pools={pools} value={proxyNodeId} onChange={setProxyNodeId} />
        </Field>
        <Field label="出口国家预设" hint={preset ? `时区 ${preset.timezone} · 语言 ${preset.language}` : undefined}>
          <select value={country} onChange={(e) => setCountry(e.target.value)}>
            {COUNTRY_PRESETS.map((c) => (
              <option key={c.code} value={c.code}>{c.name} ({c.code})</option>
            ))}
          </select>
        </Field>
        <Field label="屏幕规格">
          <select value={screen} onChange={(e) => setScreen(e.target.value)}>
            {SCREEN_SIZES.map((s) => (
              <option key={s.label} value={`${s.width}x${s.height}`}>{s.label}</option>
            ))}
          </select>
        </Field>
        <Field label="启动页 URL"><input value={startupUrl} onChange={(e) => setStartupUrl(e.target.value)} placeholder="https://…" /></Field>
        <DockFields icon={dockIcon} label={dockLabel} pinned={dockPinned}
          onIcon={setDockIcon} onLabel={setDockLabel} onPinned={setDockPinned} />
      </div>
      <ArgsField value={argsText} onChange={setArgsText} />
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>创建</button>
      </div>
    </Modal>
  );
}

function ChromeForm(props: Props & { onClose: () => void }) {
  const { apps, pools, nodes, reload, notify, onClose } = props;
  const [name, setName] = useState("");
  const [groupName, setGroupName] = useState("");
  const [userDataDir, setUserDataDir] = useState("");
  const [proxyNodeId, setProxyNodeId] = useState<string | null>(null);
  const [startupUrl, setStartupUrl] = useState("");
  const [argsText, setArgsText] = useState("");
  const [dockIcon, setDockIcon] = useState("");
  const [dockLabel, setDockLabel] = useState("");
  const [dockPinned, setDockPinned] = useState(false);
  const [busy, setBusy] = useState(false);

  async function chooseDir() {
    const picked = await pickDirectory("选择 Chrome user-data-dir 目录");
    if (picked) {
      setUserDataDir(picked);
      if (!name) setName(picked.split("/").filter(Boolean).pop() ?? "");
    } else {
      notify("err", "未选择目录（浏览器预览环境请手动填写路径）");
    }
  }

  async function submit() {
    if (!userDataDir.trim()) return notify("err", "请填写 user-data-dir 路径");
    const fallbackName = userDataDir.trim().split("/").filter(Boolean).pop() ?? "Chrome 环境";
    setBusy(true);
    try {
      await api.addChromeEnv({
        name: name.trim() || fallbackName, groupName: groupName.trim(),
        userDataDir: userDataDir.trim(), proxyNodeId,
        startupUrl: startupUrl.trim() || null,
        customArgs: parseLaunchArgs(argsText).args,
        dockIcon: dockIcon.trim() || null, dockLabel: dockLabel.trim() || null, dockPinned,
      });
      await reload();
      notify("ok", "Chrome 环境已添加，登录态原样保留");
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title="添加 Chrome 环境（已有 userdata）" onClose={onClose}>
      <div className="notice">
        原地使用已有目录，不复制、不迁移；不加 --use-mock-keychain、不注入指纹参数。
        隔离靠独立 userdata + 独立代理出口，指纹仍是本机真实值。
      </div>
      <div className="form-grid">
        <Field label="名称"><input value={name} onChange={(e) => setName(e.target.value)} placeholder="留空则用目录名" /></Field>
        <Field label="分组"><input value={groupName} onChange={(e) => setGroupName(e.target.value)} /></Field>
        <GlobalBrowserHint apps={apps} kind="chrome" />
        <Field label="代理节点">
          <ProxyNodeSelect nodes={nodes} pools={pools} value={proxyNodeId} onChange={setProxyNodeId} />
        </Field>
      </div>
      <Field label="user-data-dir 路径 *">
        <div className="row">
          <input className="mono grow" value={userDataDir} onChange={(e) => setUserDataDir(e.target.value)}
            placeholder="/Users/you/chrome-data/profile-1" />
          <button className="btn" onClick={chooseDir}>选择目录…</button>
        </div>
      </Field>
      <div className="form-grid">
        <Field label="启动页 URL"><input value={startupUrl} onChange={(e) => setStartupUrl(e.target.value)} placeholder="https://…" /></Field>
        <DockFields icon={dockIcon} label={dockLabel} pinned={dockPinned}
          onIcon={setDockIcon} onLabel={setDockLabel} onPinned={setDockPinned} />
      </div>
      <ArgsField value={argsText} onChange={setArgsText} />
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>添加</button>
      </div>
    </Modal>
  );
}

function BatchImport(props: Props & { onClose: () => void }) {
  const { apps, pools, nodes, reload, notify, onClose } = props;
  const [parentDir, setParentDir] = useState("");
  const [candidates, setCandidates] = useState<UserDataCandidate[] | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [argsText, setArgsText] = useState("");
  const [strategy, setStrategy] = useState<"round" | "none" | "fixed">("round");
  const [fixedNodeId, setFixedNodeId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function chooseDir() {
    const picked = await pickDirectory("选择包含多个 userdata 的父目录");
    if (picked) setParentDir(picked);
    else notify("err", "未选择目录（浏览器预览环境请手动填写路径）");
  }

  async function scan() {
    if (!parentDir.trim()) return notify("err", "请填写父目录路径");
    setBusy(true);
    try {
      const found = await api.scanUserdata(parentDir.trim());
      setCandidates(found);
      setSelected(new Set(found.filter((c) => !c.alreadyAdded).map((c) => c.path)));
      if (found.length === 0) notify("err", "该目录下没有检测到 user-data-dir");
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  async function submit() {
    const items = (candidates ?? []).filter((c) => selected.has(c.path));
    if (items.length === 0) return notify("err", "请至少勾选一个候选目录");
    if (strategy === "round" && nodes.length === 0)
      return notify("err", "代理池为空，无法轮流分配；请先添加节点或改选不绑定");
    if (strategy === "fixed" && !fixedNodeId) return notify("err", "请选择要统一绑定的代理节点");
    const proxyNodeIds = items.map((_, i) =>
      strategy === "none" ? null
      : strategy === "fixed" ? fixedNodeId
      : nodes[i % nodes.length].id,
    );
    setBusy(true);
    try {
      const created = await api.batchAddChromeEnvs({
        items: items.map((c) => ({ name: c.name, userDataDir: c.path })),
        customArgs: parseLaunchArgs(argsText).args,
        proxyNodeIds,
      });
      await reload();
      notify("ok", `已批量添加 ${created.length} 个 Chrome 环境`);
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title="批量导入 Chrome userdata" onClose={onClose} wide>
      <Field label="父目录" hint="扫描其下子目录，含 Local State 或 Default/Preferences 的判定为 user-data-dir">
        <div className="row">
          <input className="mono grow" value={parentDir} onChange={(e) => setParentDir(e.target.value)}
            placeholder="/Users/you/chrome-data" />
          <button className="btn" onClick={chooseDir}>选择目录…</button>
          <button className="btn btn-primary" disabled={busy} onClick={scan}>扫描</button>
        </div>
      </Field>

      {candidates && (
        candidates.length === 0 ? <Empty text="没有检测到 user-data-dir。" /> : (
          <table className="table">
            <thead><tr><th style={{ width: 32 }} /><th>目录</th><th>Profile 数</th><th>大小</th><th>状态</th></tr></thead>
            <tbody>
              {candidates.map((c) => (
                <tr key={c.path} className={c.alreadyAdded ? "row-dim" : ""}>
                  <td>
                    <input type="checkbox" disabled={c.alreadyAdded}
                      checked={selected.has(c.path)}
                      onChange={() => setSelected((prev) => {
                        const next = new Set(prev);
                        if (next.has(c.path)) next.delete(c.path); else next.add(c.path);
                        return next;
                      })} />
                  </td>
                  <td><strong>{c.name}</strong><div className="muted small mono">{c.path}</div></td>
                  <td>{c.profileCount}</td>
                  <td>{formatBytes(c.sizeBytes)}</td>
                  <td>{c.alreadyAdded ? <span className="muted">已添加</span> : "可导入"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )
      )}

      <div className="form-grid">
        <GlobalBrowserHint apps={apps} kind="chrome" />
        <Field label="代理分配策略">
          <select value={strategy} onChange={(e) => setStrategy(e.target.value as typeof strategy)}>
            <option value="round">从代理池轮流分配</option>
            <option value="fixed">统一绑定一个节点</option>
            <option value="none">暂不绑定</option>
          </select>
        </Field>
        {strategy === "fixed" && (
          <Field label="统一代理节点">
            <ProxyNodeSelect nodes={nodes} pools={pools} value={fixedNodeId} onChange={setFixedNodeId} allowNone={false} />
          </Field>
        )}
      </div>
      <ArgsField value={argsText} onChange={setArgsText} hint="统一启动参数模板，应用到本次导入的全部环境。" />
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy || !candidates} onClick={submit}>
          批量添加{selected.size ? ` (${selected.size})` : ""}
        </button>
      </div>
    </Modal>
  );
}

function EditForm(props: Props & { env: Environment; onClose: () => void }) {
  const { apps, pools, nodes, reload, notify, env, onClose } = props;
  const [name, setName] = useState(env.name);
  const [groupName, setGroupName] = useState(env.groupName);
  const [note, setNote] = useState(env.note);
  const [proxyNodeId, setProxyNodeId] = useState<string | null>(env.proxyNodeId);
  const [startupUrl, setStartupUrl] = useState(env.startupUrl ?? "");
  const [dockIcon, setDockIcon] = useState(env.dockIcon ?? "");
  const [dockLabel, setDockLabel] = useState(env.dockLabel ?? "");
  const [dockPinned, setDockPinned] = useState(env.dockPinned);
  const [argsText, setArgsText] = useState(env.customArgs.join("\n"));
  const [busy, setBusy] = useState(false);

  async function submit() {
    if (!name.trim()) return notify("err", "请填写环境名称");
    setBusy(true);
    try {
      await api.updateEnvironment({
        id: env.id, name: name.trim(), groupName: groupName.trim(), note,
        customArgs: parseLaunchArgs(argsText).args,
        startupUrl: startupUrl.trim() || null, proxyNodeId,
        dockIcon: dockIcon.trim() || null, dockLabel: dockLabel.trim() || null, dockPinned,
      });
      await reload();
      notify("ok", "环境已更新");
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title={`编辑环境 · ${env.name}`} onClose={onClose}>
      <div className="notice">
        {env.kind === "fingerprint"
          ? `指纹环境 · 种子 ${env.seed ?? "—"} · ${env.timezone ?? ""} / ${env.language ?? ""} · ${env.screenWidth ?? "—"}×${env.screenHeight ?? "—"}（种子与指纹参数不可在此修改）`
          : `Chrome 环境 · ${env.userDataDir}`}
      </div>
      <div className="form-grid">
        <Field label="名称 *"><input value={name} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="分组"><input value={groupName} onChange={(e) => setGroupName(e.target.value)} /></Field>
        <GlobalBrowserHint apps={apps} kind={env.kind} />
        <Field label="代理节点" hint="换绑代理会改变出口 IP，指纹环境请谨慎">
          <ProxyNodeSelect nodes={nodes} pools={pools} value={proxyNodeId} onChange={setProxyNodeId} />
        </Field>
        <Field label="启动页 URL"><input value={startupUrl} onChange={(e) => setStartupUrl(e.target.value)} /></Field>
        <Field label="备注"><input value={note} onChange={(e) => setNote(e.target.value)} /></Field>
        <DockFields icon={dockIcon} label={dockLabel} pinned={dockPinned}
          onIcon={setDockIcon} onLabel={setDockLabel} onPinned={setDockPinned} />
      </div>
      <ArgsField value={argsText} onChange={setArgsText} />
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>保存</button>
      </div>
    </Modal>
  );
}
