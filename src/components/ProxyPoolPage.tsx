import { useState } from "react";
import { api } from "../api";
import { confirmDialog, errText, formatTime } from "../lib";
import { countryName, type Environment, type ProxyNode, type ProxyPool } from "../types";
import { Empty, Field, Modal, type Notify } from "./ui";

interface Props {
  pools: ProxyPool[];
  nodes: ProxyNode[];
  envs: Environment[];
  reload: () => Promise<void>;
  notify: Notify;
}

export default function ProxyPoolPage(props: Props) {
  const { pools, nodes, envs, reload, notify } = props;
  const [selectedPool, setSelectedPool] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [importingTo, setImportingTo] = useState<ProxyPool | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const visibleNodes = selectedPool ? nodes.filter((n) => n.poolId === selectedPool) : nodes;
  const poolName = (id: string) => pools.find((p) => p.id === id)?.name ?? "—";
  const envName = (id: string) => envs.find((e) => e.id === id)?.name ?? id;

  async function act(id: string, fn: () => Promise<unknown>, okText?: string) {
    setBusyId(id);
    try {
      await fn();
      await reload();
      if (okText) notify("ok", okText);
    } catch (e) {
      notify("err", errText(e));
    } finally {
      setBusyId(null);
    }
  }

  async function checkAll() {
    setBusyId("check-all");
    let ok = 0, fail = 0;
    for (const n of visibleNodes) {
      try { await api.checkProxyNode(n.id); ok++; } catch { fail++; }
    }
    await reload();
    setBusyId(null);
    notify(fail ? "err" : "ok", `测速完成：成功 ${ok}，失败 ${fail}`);
  }

  return (
    <div>
      <div className="toolbar">
        <strong>代理池</strong>
        <span className="muted">订阅与手动节点统一入池，环境固定绑定、一账号一出口</span>
        <span className="toolbar-spacer" />
        <button className="btn btn-primary" onClick={() => setCreating(true)}>＋ 新建代理池</button>
      </div>

      {pools.length === 0 ? (
        <Empty text="还没有代理池。新建订阅池粘贴订阅链接，或建手动池批量导入购买的代理。" />
      ) : (
        <div className="pool-grid">
          <button
            className={`pool-card ${selectedPool === null ? "pool-active" : ""}`}
            onClick={() => setSelectedPool(null)}
          >
            <strong>全部节点</strong>
            <span className="muted">{nodes.length} 个节点</span>
          </button>
          {pools.map((p) => (
            <div key={p.id} className={`pool-card ${selectedPool === p.id ? "pool-active" : ""}`}
              onClick={() => setSelectedPool(p.id)}>
              <div className="row-between">
                <strong>{p.name}</strong>
                <span className="badge">{p.kind === "subscription" ? "订阅" : "手动"}</span>
              </div>
              <span className="muted small">
                {nodes.filter((n) => n.poolId === p.id).length} 个节点
                {p.updatedAt ? ` · 更新于 ${formatTime(p.updatedAt)}` : ""}
              </span>
              {p.subscriptionUrl && <span className="muted small mono ellipsis">{p.subscriptionUrl}</span>}
              <div className="row" onClick={(e) => e.stopPropagation()}>
                {p.kind === "subscription" ? (
                  <button className="btn btn-sm" disabled={busyId === p.id}
                    onClick={() => act(p.id, () => api.refreshSubscription(p.id), "订阅已刷新，已绑定的环境尽量保持原节点")}>
                    {busyId === p.id ? "刷新中…" : "刷新订阅"}
                  </button>
                ) : (
                  <button className="btn btn-sm" onClick={() => setImportingTo(p)}>批量导入节点</button>
                )}
                <button className="btn btn-sm btn-danger" disabled={busyId === p.id}
                  onClick={async () => {
                    if (await confirmDialog(`删除代理池「${p.name}」及其全部节点？已绑定环境将失去代理。`))
                      act(p.id, () => api.deleteProxyPool(p.id), "代理池已删除");
                  }}>
                  删除
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="toolbar">
        <strong>节点{selectedPool ? ` · ${poolName(selectedPool)}` : ""}</strong>
        <span className="toolbar-spacer" />
        <button className="btn" disabled={busyId !== null || visibleNodes.length === 0} onClick={checkAll}>
          {busyId === "check-all" ? "测速中…" : "全部测速"}
        </button>
      </div>

      {visibleNodes.length === 0 ? (
        <Empty text="暂无节点。订阅池点「刷新订阅」拉取，手动池点「批量导入节点」粘贴。" />
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th>节点</th><th>所属池</th><th>协议</th><th>国家</th><th>出口 IP</th>
              <th>延迟</th><th>状态</th><th>绑定环境</th><th style={{ width: 150 }}>操作</th>
            </tr>
          </thead>
          <tbody>
            {visibleNodes.map((n) => (
              <tr key={n.id}>
                <td>
                  <strong>{n.name}</strong>
                  <div className="muted small mono">{n.host}:{n.port}{n.username ? ` · ${n.username}` : ""}</div>
                </td>
                <td>{poolName(n.poolId)}</td>
                <td><span className="badge">{n.protocol}</span></td>
                <td>{countryName(n.country)}</td>
                <td className="mono">{n.lastExitIp ?? "—"}</td>
                <td>{n.lastLatencyMs != null ? `${n.lastLatencyMs} ms` : "—"}</td>
                <td>
                  {n.lastCheckOk === null ? <span className="muted">未检测</span>
                    : n.lastCheckOk ? <span className="ok-text">可用</span>
                    : <span className="err-text">失效</span>}
                  {n.lastCheckedAt && <div className="muted small">{formatTime(n.lastCheckedAt)}</div>}
                </td>
                <td>
                  {n.boundEnvIds.length === 0
                    ? <span className="muted">未绑定</span>
                    : n.boundEnvIds.map(envName).join("、")}
                </td>
                <td>
                  <button className="btn btn-sm" disabled={busyId === n.id}
                    onClick={() => act(n.id, () => api.checkProxyNode(n.id), `「${n.name}」检测完成`)}>
                    {busyId === n.id ? "检测中…" : "测速"}
                  </button>{" "}
                  <button className="btn btn-sm btn-danger" disabled={busyId === n.id}
                    onClick={async () => {
                      if (await confirmDialog(`删除节点「${n.name}」？`))
                        act(n.id, () => api.deleteProxyNode(n.id), "节点已删除");
                    }}>
                    删除
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {creating && <CreatePool {...props} onClose={() => setCreating(false)} />}
      {importingTo && (
        <ImportNodes {...props} pool={importingTo} onClose={() => setImportingTo(null)} />
      )}
    </div>
  );
}

function CreatePool(props: Props & { onClose: () => void }) {
  const { reload, notify, onClose } = props;
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"subscription" | "manual">("subscription");
  const [subscriptionUrl, setSubscriptionUrl] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit() {
    if (!name.trim()) return notify("err", "请填写代理池名称");
    if (kind === "subscription" && !subscriptionUrl.trim())
      return notify("err", "订阅池请填写订阅 URL");
    if (kind === "subscription" && !/^https?:\/\//.test(subscriptionUrl.trim()))
      return notify("err", "订阅 URL 应以 http:// 或 https:// 开头");
    setBusy(true);
    try {
      const pool = await api.createProxyPool({
        name: name.trim(), kind,
        subscriptionUrl: kind === "subscription" ? subscriptionUrl.trim() : null,
      });
      if (kind === "subscription") {
        try {
          const nodes = await api.refreshSubscription(pool.id);
          notify("ok", `订阅池已创建，拉取到 ${nodes.length} 个节点`);
        } catch (e) {
          notify("err", `池已创建，但首次拉取订阅失败：${errText(e)}`);
        }
      } else {
        notify("ok", "手动代理池已创建，接下来批量导入节点");
      }
      await reload();
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title="新建代理池" onClose={onClose}>
      <div className="form-grid">
        <Field label="名称 *"><input value={name} onChange={(e) => setName(e.target.value)} placeholder="如 订阅池 / webshare" /></Field>
        <Field label="类型">
          <select value={kind} onChange={(e) => setKind(e.target.value as typeof kind)}>
            <option value="subscription">订阅池（订阅链接自动拉取节点）</option>
            <option value="manual">手动池（粘贴 socks5/http 代理）</option>
          </select>
        </Field>
      </div>
      {kind === "subscription" && (
        <Field label="订阅 URL *" hint="订阅链接含 token，只保存在本机，不会进仓库">
          <input className="mono" value={subscriptionUrl} onChange={(e) => setSubscriptionUrl(e.target.value)}
            placeholder="https://…/subscribe?token=…" />
        </Field>
      )}
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>创建</button>
      </div>
    </Modal>
  );
}

function ImportNodes(props: Props & { pool: ProxyPool; onClose: () => void }) {
  const { pool, reload, notify, onClose } = props;
  const [lines, setLines] = useState("");
  const [busy, setBusy] = useState(false);
  const count = lines.split("\n").map((s) => s.trim()).filter(Boolean).length;

  async function submit() {
    if (count === 0) return notify("err", "请粘贴至少一行代理");
    setBusy(true);
    try {
      const created = await api.addManualNodes(pool.id, lines);
      await reload();
      notify("ok", `已导入 ${created.length} 个节点`);
      onClose();
    } catch (e) {
      notify("err", errText(e));
    } finally { setBusy(false); }
  }

  return (
    <Modal title={`批量导入节点 · ${pool.name}`} onClose={onClose}>
      <Field
        label="代理列表（一行一个）"
        hint="支持 socks5://user:pass@host:port、http://user:pass@host:port、host:port:user:pass"
      >
        <textarea rows={8} className="mono" value={lines} onChange={(e) => setLines(e.target.value)}
          placeholder={"socks5://user:pass@1.2.3.4:1080\nhttp://user:pass@5.6.7.8:8080\n9.10.11.12:1080:user:pass"} />
      </Field>
      <div className="modal-actions">
        <button className="btn" onClick={onClose}>取消</button>
        <button className="btn btn-primary" disabled={busy} onClick={submit}>
          导入{count ? ` (${count})` : ""}
        </button>
      </div>
    </Modal>
  );
}
