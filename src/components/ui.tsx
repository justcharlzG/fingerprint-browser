import React from "react";
import type { BrowserApp, ProxyNode, ProxyPool } from "../types";

export interface Toast { id: number; kind: "ok" | "err"; text: string }
export type Notify = (kind: "ok" | "err", text: string) => void;

export function Modal(props: {
  title: string;
  onClose: () => void;
  children: React.ReactNode;
  wide?: boolean;
}) {
  return (
    <div className="modal-backdrop" onClick={props.onClose}>
      <div
        className={`modal${props.wide ? " modal-wide" : ""}`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>{props.title}</h3>
          <button className="btn btn-ghost btn-sm" onClick={props.onClose}>✕</button>
        </div>
        <div className="modal-body">{props.children}</div>
      </div>
    </div>
  );
}

export function Field(props: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <label className="field">
      <span className="field-label">{props.label}</span>
      {props.children}
      {props.hint && <span className="field-hint">{props.hint}</span>}
    </label>
  );
}

export function BrowserAppSelect(props: {
  apps: BrowserApp[];
  value: string;
  onChange: (id: string) => void;
  preferKind?: string;
}) {
  return (
    <select value={props.value} onChange={(e) => props.onChange(e.target.value)}>
      <option value="">（请选择浏览器应用）</option>
      {props.apps.map((a) => (
        <option key={a.id} value={a.id}>
          {a.name}{a.kind === "fingerprint" ? " · 指纹内核" : ""}
          {props.preferKind && a.kind === props.preferKind ? "（推荐）" : ""}
        </option>
      ))}
    </select>
  );
}

export function ProxyNodeSelect(props: {
  nodes: ProxyNode[];
  pools: ProxyPool[];
  value: string | null;
  onChange: (id: string | null) => void;
  allowNone?: boolean;
}) {
  const poolName = (id: string) => props.pools.find((p) => p.id === id)?.name ?? "";
  return (
    <select
      value={props.value ?? ""}
      onChange={(e) => props.onChange(e.target.value || null)}
    >
      {(props.allowNone ?? true) && <option value="">（不绑定代理）</option>}
      {props.nodes.map((n) => (
        <option key={n.id} value={n.id}>
          [{poolName(n.poolId)}] {n.name}
          {n.country ? ` · ${n.country}` : ""}
          {n.boundEnvIds.length > 0 ? ` · 已绑 ${n.boundEnvIds.length}` : ""}
        </option>
      ))}
    </select>
  );
}

export function Empty(props: { text: string }) {
  return <div className="empty">{props.text}</div>;
}
