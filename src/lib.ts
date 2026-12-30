// Small shared helpers: launch-command parsing, formatting, dir picker.

export const DANGEROUS_ARGS = [
  "--remote-debugging-port",
  "--disable-web-security",
  "--load-extension",
  "--no-sandbox",
  "--allow-running-insecure-content",
];

export interface ParsedArgs {
  args: string[];
  dropped: string[]; // managed args removed (--user-data-dir / --proxy-server)
  dangerous: string[];
}

/** Tokenize a shell-like string respecting single/double quotes and backslash escapes. */
function tokenize(input: string): string[] {
  const tokens: string[] = [];
  let cur = "";
  let quote: string | null = null;
  let escaped = false;
  for (const ch of input) {
    if (escaped) { cur += ch; escaped = false; continue; }
    if (ch === "\\" && quote !== "'") { escaped = true; continue; }
    if (quote) {
      if (ch === quote) quote = null;
      else cur += ch;
      continue;
    }
    if (ch === '"' || ch === "'") { quote = ch; continue; }
    if (/\s/.test(ch)) {
      if (cur) { tokens.push(cur); cur = ""; }
      continue;
    }
    cur += ch;
  }
  if (cur) tokens.push(cur);
  return tokens;
}

/**
 * Parse custom launch args. Accepts either one arg per line, space-separated
 * args, or a whole pasted launch command such as:
 *   open -a "Google Chrome" --args --user-data-dir=/x --lang=en
 *   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --proxy-server=...
 * Managed args (--user-data-dir / --proxy-server) are dropped and reported.
 */
export function parseLaunchArgs(input: string): ParsedArgs {
  const tokens = tokenize(input.replace(/\\\n/g, " "));
  const args: string[] = [];
  const dropped: string[] = [];
  let seenFlag = false;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (!seenFlag && !t.startsWith("--")) {
      // Skip command preamble: open / -a / app name / executable path / --args handled below.
      continue;
    }
    if (t === "--args") { seenFlag = true; continue; }
    if (!t.startsWith("-")) {
      // Bare value belonging to previous flag (e.g. --lang en) or a URL.
      if (args.length > 0 && !args[args.length - 1].includes("=")) args.push(t);
      continue;
    }
    seenFlag = true;
    const name = t.split("=")[0];
    if (name === "--user-data-dir" || name === "--proxy-server") {
      dropped.push(t);
      if (!t.includes("=") && tokens[i + 1] && !tokens[i + 1].startsWith("-")) i++;
      continue;
    }
    args.push(t);
  }
  const dangerous = args.filter((x) =>
    DANGEROUS_ARGS.some((d) => x === d || x.startsWith(d + "=")),
  );
  return { args, dropped, dangerous };
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export function formatTime(ts: number | null): string {
  if (!ts) return "—";
  const d = new Date(ts);
  const pad = (x: number) => String(x).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try { return JSON.stringify(e); } catch { return String(e); }
}

/**
 * Confirmation dialog. Tauri replaces window.confirm with an async dialog
 * returning a Promise, so it must never be used synchronously; use the
 * dialog plugin in the app and fall back to window.confirm in preview.
 */
export async function confirmDialog(message: string): Promise<boolean> {
  if ("__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>)) {
    try {
      const { confirm } = await import("@tauri-apps/plugin-dialog");
      return await confirm(message, { title: "千面浏览器" });
    } catch {
      return false;
    }
  }
  return window.confirm(message);
}

/** Pick a directory via Tauri dialog; returns null in browser preview / on cancel. */
export async function pickDirectory(title: string): Promise<string | null> {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, multiple: false, title });
    return typeof picked === "string" ? picked : null;
  } catch {
    return null;
  }
}

export async function pickApp(title: string): Promise<string | null> {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({
      directory: false, multiple: false, title,
      defaultPath: "/Applications",
    });
    return typeof picked === "string" ? picked : null;
  } catch {
    return null;
  }
}
