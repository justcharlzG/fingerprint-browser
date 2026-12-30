import { useState } from "react";
import { api } from "../api";
import { errText } from "../lib";
import type { Environment, SyncStatus } from "../types";
import { Empty, Field, type Notify } from "./ui";

interface Props {
  envs: Environment[];
  sync: SyncStatus;
  reload: () => Promise<void>;
  notify: Notify;
}

export default function SyncPage(props: Props) {
  const { envs, sync, reload, notify } = props;
  const [masterId, setMasterId] = useState("");
  const [followers, setFollowers] = useState<Set<string>>(new Set());
  const [width, setWidth] = useState(1280);
  const [height, setHeight] = useState(800);
  const [clickDelay, setClickDelay] = useState(120);
  const [typingDelay, setTypingDelay] = useState(60);
  const [openUrl, setOpenUrl] = useState("");
  const [designated, setDesignated] = useState("");
  const [randomOrder, setRandomOrder] = useState(false);
  const [numMin, setNumMin] = useState(1);
  const [numMax, setNumMax] = useState(100);
  const [busy, setBusy] = useState(false);

  const envName = (id: string | null) => envs.find((e) => e.id === id)?.name ?? "—";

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

  function toggleFollower(id: string) {
    setFollowers((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }

  async function start() {
    if (!masterId) return notify("err", "请选择主窗口");
    if (followers.size === 0) return notify("err", "请至少选择一个从窗口");
    if (width < 400 || height < 300) return notify("err", "窗口尺寸太小（至少 400×300）");
    await act(
      () => api.syncStart({
        masterId, followerIds: [...followers],
        windowWidth: width, windowHeight: height,
        clickDelayMs: clickDelay, typingDelayMs: typingDelay,
      }),
      "同步已启动：在主窗口操作，从窗口实时跟随",
    );
  }

  return (
    <div>
      <div className="notice notice-warn">
        同步期间每个窗口会开启本机调试端口（仅 127.0.0.1、随机端口），本机其他进程可控制这些浏览器；
        CDP 连接也可能被站点探测，高风控站点建议只在指纹环境之间同步。验证码、拖拽、文件上传、钱包弹窗同步不可靠，逐个窗口手动处理。
      </div>

      <div className="sync-status card">
        <strong>同步状态：</strong>
        {sync.active ? (
          <>
            <span className="ok-text">运行中</span>
            <span>主窗口「{envName(sync.masterId)}」→ 从窗口 {sync.followerIds.map(envName).join("、")}</span>
            <span className={sync.eventsReceived > 0 ? "muted" : "warn"}>已采集事件 {sync.eventsReceived}{sync.eventsReceived === 0 ? "（在主窗口操作后仍为 0 说明采集通道异常）" : ""}</span>
            {sync.pausedIds.length > 0 && <span className="warn">已暂停：{sync.pausedIds.map(envName).join("、")}</span>}
            {sync.divergedIds.length > 0 && <span className="err-text">已偏离：{sync.divergedIds.map(envName).join("、")}（点一键对齐拉回）</span>}
          </>
        ) : (
          <span className="muted">未启动</span>
        )}
      </div>

      {envs.length < 2 ? (
        <Empty text="至少需要两个环境才能同步。先到「环境」页创建或添加。" />
      ) : (
        <div className="sync-grid">
          <section className="card">
            <h3>选择窗口</h3>
            <Field label="主窗口（你操作它）">
              <select value={masterId} disabled={sync.active}
                onChange={(e) => {
                  setMasterId(e.target.value);
                  setFollowers((prev) => {
                    const next = new Set(prev);
                    next.delete(e.target.value);
                    return next;
                  });
                }}>
                <option value="">（请选择主窗口）</option>
                {envs.map((e) => (
                  <option key={e.id} value={e.id}>
                    {e.kind === "fingerprint" ? "[指纹]" : "[Chrome]"} {e.name}{e.running ? " · 运行中" : ""}
                  </option>
                ))}
              </select>
            </Field>
            <div className="field">
              <span className="field-label">从窗口（可多选）</span>
              <div className="check-list">
                {envs.filter((e) => e.id !== masterId).map((e) => (
                  <label key={e.id} className="check-item">
                    <input type="checkbox" disabled={sync.active}
                      checked={followers.has(e.id)} onChange={() => toggleFollower(e.id)} />
                    <span className={`badge ${e.kind === "fingerprint" ? "badge-fp" : "badge-chrome"}`}>
                      {e.kind === "fingerprint" ? "指纹" : "Chrome"}
                    </span>
                    {e.name}
                    {e.running && <span className="muted small">运行中</span>}
                  </label>
                ))}
              </div>
            </div>
            <div className="form-grid">
              <Field label="窗口宽度"><input type="number" value={width} disabled={sync.active}
                onChange={(e) => setWidth(Number(e.target.value))} /></Field>
              <Field label="窗口高度"><input type="number" value={height} disabled={sync.active}
                onChange={(e) => setHeight(Number(e.target.value))} /></Field>
              <Field label="点击延迟上限 (ms)" hint="回放时随机抖动，降低机械同步特征">
                <input type="number" min={0} value={clickDelay} disabled={sync.active}
                  onChange={(e) => setClickDelay(Number(e.target.value))} />
              </Field>
              <Field label="输入延迟上限 (ms)">
                <input type="number" min={0} value={typingDelay} disabled={sync.active}
                  onChange={(e) => setTypingDelay(Number(e.target.value))} />
              </Field>
            </div>
            <p className="muted small">同步组强制同尺寸并平铺排列，窗口大小不一致是错位的第一大来源。</p>
            <div className="row">
              {!sync.active ? (
                <button className="btn btn-primary" disabled={busy} onClick={start}>开始同步</button>
              ) : (
                <button className="btn btn-danger" disabled={busy}
                  onClick={() => act(() => api.syncStop(), "同步已停止")}>停止同步</button>
              )}
              <button className="btn" disabled={busy || !sync.active}
                onClick={() => act(() => api.syncAlign(), "从窗口已对齐到主窗口页面")}>一键对齐</button>
            </div>

            {sync.active && (
              <div className="field">
                <span className="field-label">单窗暂停</span>
                <div className="check-list">
                  {sync.followerIds.map((id) => (
                    <label key={id} className="check-item">
                      <input type="checkbox" checked={sync.pausedIds.includes(id)}
                        onChange={(ev) => act(() => api.syncSetPaused(id, ev.target.checked))} />
                      暂停「{envName(id)}」
                      {sync.divergedIds.includes(id) && <span className="err-text small">已偏离</span>}
                    </label>
                  ))}
                </div>
              </div>
            )}
          </section>

          <section className="card">
            <h3>同步控制台</h3>
            <Field label="批量打开网址" hint="所有同步窗口打开同一 URL">
              <div className="row">
                <input className="grow" value={openUrl} onChange={(e) => setOpenUrl(e.target.value)}
                  placeholder="https://…" />
                <button className="btn" disabled={busy || !sync.active}
                  onClick={() => {
                    if (!/^https?:\/\//.test(openUrl.trim())) return notify("err", "请输入 http(s) 网址");
                    act(() => api.syncOpenUrl(openUrl.trim()), "已在所有窗口打开");
                  }}>打开</button>
              </div>
            </Field>
            <Field label="差异文本" hint="每行一条，先在主窗口点进输入框，再点填入；每窗填不同文案">
              <textarea rows={5} value={designated} onChange={(e) => setDesignated(e.target.value)}
                placeholder={"第一条文案\n第二条文案\n第三条文案"} />
            </Field>
            <div className="row">
              <label className="check-item">
                <input type="checkbox" checked={randomOrder}
                  onChange={(e) => setRandomOrder(e.target.checked)} />
                随机分配（默认按序）
              </label>
              <button className="btn" disabled={busy || !sync.active}
                onClick={() => {
                  const lines = designated.split("\n").map((s) => s.trim()).filter(Boolean);
                  if (lines.length === 0) return notify("err", "请先填写差异文本");
                  act(() => api.syncDesignatedText(lines, randomOrder), "差异文本已填入各窗口");
                }}>填入各窗口</button>
            </div>
            <Field label="随机数字" hint="每窗填入范围内不同的随机数">
              <div className="row">
                <input type="number" value={numMin} onChange={(e) => setNumMin(Number(e.target.value))} style={{ width: 100 }} />
                <span className="muted">~</span>
                <input type="number" value={numMax} onChange={(e) => setNumMax(Number(e.target.value))} style={{ width: 100 }} />
                <button className="btn" disabled={busy || !sync.active}
                  onClick={() => {
                    if (numMax < numMin) return notify("err", "最大值不能小于最小值");
                    act(() => api.syncRandomNumber(numMin, numMax), "随机数字已填入各窗口");
                  }}>填入</button>
              </div>
            </Field>
            {!sync.active && <p className="muted small">控制台功能需先启动同步。</p>}
          </section>
        </div>
      )}
    </div>
  );
}
