// Fetch the pinned sing-box release binaries for macOS and place them in
// src-tauri/binaries/ as Tauri externalBin sidecars.
// Adapted from the diehao (叠号) project's scripts/fetch-sing-box.mjs,
// trimmed to macOS targets, plus SHA-256 verification of the downloaded
// archives (diehao's version does not verify).
//
// The pinned hashes below are the SHA-256 of the official release archives
// from https://github.com/SagerNet/sing-box/releases/tag/v1.12.24, computed
// from the HTTPS download of that release (upstream publishes no separate
// checksums file). Bump
// SING_BOX_VERSION and both hashes together; a mismatch aborts the build.
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
  copyFileSync,
} from "node:fs";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";

const SING_BOX_VERSION = "1.12.24";
const TARGET_ASSETS = {
  "aarch64-apple-darwin": {
    archive: `sing-box-${SING_BOX_VERSION}-darwin-arm64.tar.gz`,
    sha256: "74327e8cf7a78c584857a2214d0cfb4b0f29abcde8a063730723236117911b41",
    outName: "sing-box-aarch64-apple-darwin",
  },
  "x86_64-apple-darwin": {
    archive: `sing-box-${SING_BOX_VERSION}-darwin-amd64.tar.gz`,
    sha256: "df1a1df094aef7783405b31c2c10c375433bc7fef367d2e1836c18c9d81965e7",
    outName: "sing-box-x86_64-apple-darwin",
  },
};

function defaultHostTargets() {
  if (process.platform === "darwin") {
    return process.arch === "arm64" ? ["aarch64-apple-darwin"] : ["x86_64-apple-darwin"];
  }
  return [];
}

function parseTargetsArg(argv) {
  const idx = argv.indexOf("--targets");
  if (idx >= 0 && argv[idx + 1]) {
    return argv[idx + 1]
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }
  return defaultHostTargets();
}

async function fetchBinaryForTarget(target, binDir) {
  const spec = TARGET_ASSETS[target];
  if (!spec) {
    throw new Error(`Unsupported sing-box target triple: ${target} (macOS only)`);
  }
  const destPath = join(binDir, spec.outName);
  const stampPath = join(binDir, `.sing-box-version-${target}`);
  const stampedVersion = existsSync(stampPath) ? readFileSync(stampPath, "utf8").trim() : "";
  if (
    existsSync(destPath) &&
    statSync(destPath).size > 1024 * 1024 &&
    stampedVersion === SING_BOX_VERSION
  ) {
    console.log(`[sing-box] already present (v${SING_BOX_VERSION}): ${destPath}`);
    return;
  }

  const url = `https://github.com/SagerNet/sing-box/releases/download/v${SING_BOX_VERSION}/${spec.archive}`;
  console.log(`[sing-box] downloading ${url}`);
  const resp = await fetch(url, { redirect: "follow" });
  if (!resp.ok) {
    throw new Error(`Failed to download ${url}: HTTP ${resp.status}`);
  }
  const bytes = Buffer.from(await resp.arrayBuffer());

  const actualSha256 = createHash("sha256").update(bytes).digest("hex");
  if (spec.sha256) {
    if (actualSha256 !== spec.sha256) {
      throw new Error(
        `SHA-256 mismatch for ${spec.archive}:\n  expected ${spec.sha256}\n  actual   ${actualSha256}\nRefusing to bundle an unverified sing-box binary.`
      );
    }
    console.log(`[sing-box] sha256 verified: ${spec.archive}`);
  } else {
    console.warn(
      `[sing-box] WARNING: no pinned sha256 for ${spec.archive} (downloaded ${actualSha256}); pin it in scripts/fetch-sing-box.mjs`
    );
  }

  const tmpDir = join(binDir, `.tmp-${target}`);
  rmSync(tmpDir, { recursive: true, force: true });
  mkdirSync(tmpDir, { recursive: true });
  const archivePath = join(tmpDir, spec.archive);
  writeFileSync(archivePath, bytes);
  try {
    execFileSync("tar", ["-xzf", archivePath, "-C", tmpDir], { stdio: "inherit" });
    const innerFolder = spec.archive.replace(/\.tar\.gz$/, "");
    const extracted = join(tmpDir, innerFolder, "sing-box");
    if (!existsSync(extracted)) {
      throw new Error(`Expected binary not found in archive: ${extracted}`);
    }
    const stagingPath = `${destPath}.tmp-${process.pid}`;
    copyFileSync(extracted, stagingPath);
    chmodSync(stagingPath, 0o755);
    renameSync(stagingPath, destPath);
    writeFileSync(stampPath, `${SING_BOX_VERSION}\n`, "utf8");
    console.log(`[sing-box] ready (v${SING_BOX_VERSION}): ${destPath}`);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const targets = parseTargetsArg(process.argv.slice(2));
  if (targets.length === 0) {
    console.log("[sing-box] no macOS targets to fetch on this platform");
    return;
  }
  const binDir = resolve(process.cwd(), "src-tauri", "binaries");
  mkdirSync(binDir, { recursive: true });
  for (const target of targets) {
    await fetchBinaryForTarget(target, binDir);
  }
  // Tauri's universal-apple-darwin build expects a universal sidecar;
  // lipo the two slices together when both are present (diehao approach).
  if (process.platform === "darwin") {
    const arm64Bin = join(binDir, "sing-box-aarch64-apple-darwin");
    const x64Bin = join(binDir, "sing-box-x86_64-apple-darwin");
    const stampOk = (t) => {
      const p = join(binDir, `.sing-box-version-${t}`);
      return existsSync(p) && readFileSync(p, "utf8").trim() === SING_BOX_VERSION;
    };
    if (
      existsSync(arm64Bin) &&
      existsSync(x64Bin) &&
      stampOk("aarch64-apple-darwin") &&
      stampOk("x86_64-apple-darwin")
    ) {
      const universalBin = join(binDir, "sing-box-universal-apple-darwin");
      const universalTmp = `${universalBin}.tmp-${process.pid}`;
      execFileSync("lipo", ["-create", "-output", universalTmp, arm64Bin, x64Bin], {
        stdio: "inherit",
      });
      chmodSync(universalTmp, 0o755);
      renameSync(universalTmp, universalBin);
      console.log(`[sing-box] ready (v${SING_BOX_VERSION}): ${universalBin}`);
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
