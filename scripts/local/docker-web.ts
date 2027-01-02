import { spawn, spawnSync } from "node:child_process";
import { accessSync, constants, existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { connect } from "node:net";
import { dirname, resolve } from "node:path";
import { appDefinition } from "@erpx/platform-contracts/apps";
import { nativeApiBase } from "./native-api-proxy";

const bad: string[] = [];
const notes: string[] = [];
const need = ["lsof", "ps", "tesseract", "pdftotext", "pdfinfo", "pdftoppm", "heif-convert"];
const opt = ["git"];

function findRoot(): string {
  let dir = resolve(import.meta.dirname);
  for (let i = 0; i < 8; i++) {
    if (existsSync(resolve(dir, "scripts/local/dev.ts")) && existsSync(resolve(dir, "package.json"))) return dir;
    const up = dirname(dir);
    if (up === dir) break;
    dir = up;
  }
  throw new Error("WEB_ROOT_NOT_FOUND");
}

function which(name: string): string | undefined {
  const path = process.env.PATH ?? "";
  for (const dir of [...path.split(":").filter(Boolean), "/usr/local/bin", "/usr/bin", "/bin"]) {
    const full = resolve(dir, name);
    try {
      accessSync(full, constants.X_OK);
      return full;
    } catch {
    }
  }
  return undefined;
}

function tcp(host: string, port: number, ms = 3000): Promise<boolean> {
  return new Promise(done => {
    const sock = connect({ host, port });
    const end = (v: boolean) => {
      sock.destroy();
      done(v);
    };
    sock.once("connect", () => end(true));
    sock.once("error", () => end(false));
    sock.setTimeout(ms, () => end(false));
  });
}

async function httpOk(url: string): Promise<boolean> {
  try {
    const res = await fetch(url, { signal: AbortSignal.timeout(3000) });
    await res.body?.cancel();
    return res.status === 200;
  } catch {
    return false;
  }
}

function strong(v: string | undefined): boolean {
  return Boolean(v && v.length >= 32 && !/^(generate-|local-development)/.test(v));
}

const root = findRoot();
const argv = process.argv.slice(2);
const check = argv.includes("--check");
const apps: string[] = [];
for (const arg of argv) {
  if (arg === "--check") continue;
  if (!/^--app=[a-z0-9][a-z0-9,-]*$/.test(arg)) {
    bad.push("unknown-option");
    continue;
  }
  for (const id of arg.slice(6).split(",").filter(Boolean)) {
    try {
      appDefinition(id);
      apps.push(id);
    } catch {
      bad.push(`unknown-app:${id}`);
    }
  }
}

const operatorRaw = process.env.ERPX_LOCAL_OPERATOR;
const operator = operatorRaw === "1";
if (operatorRaw !== undefined && operatorRaw !== "" && operatorRaw !== "1") bad.push("operator-value-invalid");
if (operator) notes.push("operator=enabled ERPX_LOCAL_OPERATOR=1");
const operatorDbs = ["erpx_dev_control", "erpx_dev_control_read", "erpx_dev_h001_write", "erpx_dev_h001_read", "erpx_dev_h002_write", "erpx_dev_h002_read", "erpx_dev_h003_write", "erpx_dev_h003_read", "erpx_dev_h004_write", "erpx_dev_h004_read"];

if (process.platform !== "linux") bad.push("platform-not-linux");
if (!existsSync("/.dockerenv")) bad.push("container-not-detected");
if (resolve(process.cwd()) !== root) bad.push("cwd-not-workspace-root");

const bunBin = process.env.ERPX_BUN_BIN ?? which("bun") ?? "/usr/local/bin/bun";
if (Bun.version !== "1.4.3") bad.push(`bun-version:${Bun.version}`);
notes.push(`toolchain bun=${Bun.version} bin=${bunBin}`);

const nodeBin = process.env.ERPX_NODE_BIN ?? "/usr/local/bin/node";
const nodeVer = spawnSync(nodeBin, ["--version"], { encoding: "utf8" });
if (nodeVer.status !== 0 || nodeVer.stdout.trim() !== "v26.11.1") bad.push("node-v26.11.1-required");
notes.push(`toolchain node=${nodeVer.stdout.trim() || "unknown"} bin=${nodeBin}`);
if (operator && nodeBin !== "/usr/local/bin/node") bad.push("operator-node-bin-not-pinned");
if (operator && bunBin !== "/usr/local/bin/bun") bad.push("operator-bun-bin-not-pinned");

for (const dep of need) {
  const at = which(dep);
  if (at) notes.push(`dep ${dep}=present:${at}`);
  else bad.push(`dep-missing:${dep}`);
}
for (const dep of opt) {
  const at = which(dep);
  notes.push(at ? `dep-optional ${dep}=present:${at}` : `dep-optional ${dep}=missing`);
}
const vips = existsSync("/opt/erpx-vips/lib/libvips.so.42");
notes.push(vips ? `dep-${operator ? "required" : "optional"} vips=present:/opt/erpx-vips/lib/libvips.so.42` : `dep-${operator ? "required" : "optional"} vips=missing:/opt/erpx-vips/lib/libvips.so.42`);
if (operator && !vips) bad.push("dep-missing:vips");

const nextBin = resolve(root, "node_modules/next/dist/bin/next");
if (!existsSync(nextBin)) bad.push("node-modules-next-missing");
const imgDir = resolve(root, "node_modules/@img");
if (existsSync(imgDir)) {
  const plats = readdirSync(imgDir).filter(n => n.includes("darwin") || n.includes("linux"));
  if (plats.some(n => n.includes("darwin"))) bad.push("node-modules-darwin-platform");
  else notes.push(`node-modules-img=${plats.join(",") || "none"}`);
}

const manifestRaw = process.env.ERPX_DATABASE_MANIFEST;
const manifest = manifestRaw ?? resolve(root, ".runtime/local/config/databases.json");
if (manifestRaw && !manifestRaw.startsWith("/")) bad.push("manifest-path-not-absolute");
if (operator && !manifest.startsWith(`${root}/`)) bad.push("operator-manifest-outside-workspace");
let manifestGood = false;
if (!existsSync(manifest)) {
  bad.push("manifest-missing");
} else if ((statSync(manifest).mode & 0o077) !== 0) {
  bad.push("manifest-permissions-not-0600");
} else {
  try {
    const before = bad.length;
    const parsed = JSON.parse(readFileSync(manifest, "utf8")) as { databases?: Record<string, string> };
    const hosts = new Set<string>();
    const names: string[] = [];
    for (const value of Object.values(parsed.databases ?? {})) {
      const url = new URL(value);
      if (url.protocol !== "postgresql:" && url.protocol !== "postgres:") throw new Error("scheme");
      hosts.add(`${url.hostname}:${url.port || 5432}`);
      if (operator) {
        names.push(url.pathname.slice(1));
        if (url.hostname !== "127.0.0.1" || (url.port || "5432") !== "5432" || !url.username || !url.password || url.search || url.hash) bad.push("operator-db-target-not-loopback-5432");
      }
    }
    if (!hosts.size) throw new Error("empty");
    if (operator) {
      const seen = new Set(names);
      for (const name of operatorDbs) if (!seen.has(name)) bad.push(`operator-db-missing:${name}`);
      for (const name of seen) {
        if (operatorDbs.includes(name)) continue;
        bad.push(name.startsWith("erpx_dev_rust_") ? "operator-db-leased-forbidden" : `operator-db-unexpected:${name}`);
      }
      if (names.length !== seen.size) bad.push("operator-db-duplicate");
      notes.push(`operator-db count=${names.length} expected=10 valid=${operatorDbs.every(name => seen.has(name)) && seen.size === 10 && names.length === 10}`);
    }
    manifestGood = bad.length === before;
    for (const hp of [...hosts].sort()) {
      const cut = hp.lastIndexOf(":");
      const host = hp.slice(0, cut);
      const port = Number(hp.slice(cut + 1));
      const ok = await tcp(host, port);
      notes.push(`db ${hp} reachable=${ok}`);
      if (!ok) bad.push(`db-unreachable:${hp}`);
    }
  } catch {
    bad.push("manifest-invalid");
  }
}
notes.push(`manifest=${manifest} valid=${manifestGood}`);

let auth: string | undefined;
if (strong(process.env.BETTER_AUTH_SECRET)) {
  auth = process.env.BETTER_AUTH_SECRET;
  notes.push("auth=present:env");
  if (operator) bad.push("operator-auth-env-forbidden");
} else if (process.env.BETTER_AUTH_SECRET) {
  bad.push("auth-env-weak");
} else if (process.env.ERPX_AUTH_SECRET_FILE) {
  const file = process.env.ERPX_AUTH_SECRET_FILE;
  if (!existsSync(file) || (statSync(file).mode & 0o077) !== 0) bad.push("auth-file-permissions-not-0600");
  else {
    const v = readFileSync(file, "utf8").trim();
    if (strong(v)) {
      auth = v;
      notes.push("auth=present:file");
    } else bad.push("auth-file-weak");
  }
} else bad.push("auth-missing:BETTER_AUTH_SECRET");

const nativeRaw = process.env.ERPX_DEV_NATIVE_API;
if (!nativeRaw) {
  if (operator) bad.push("operator-native-required:http://127.0.0.1:3197/");
  else notes.push("native=unset web-only no-api-started");
} else {
  try {
    const base = nativeApiBase(process.env);
    if (!base) throw new Error("empty");
    if (operator && (base.hostname !== "127.0.0.1" || base.port !== "3197" || base.username || base.password || base.hash)) bad.push("operator-native-not-loopback-3197");
    if (operator) notes.push("native-operator=127.0.0.1:3197 internal-routing host-publish=bridge-relay");
    const ok = await httpOk(`${base.origin}/api/health`);
    notes.push(`native=${base.hostname}:${base.port} reachable=${ok}`);
    if (!ok) bad.push(`native-unreachable:${base.port}`);
  } catch {
    bad.push("native-invalid");
  }
}

const busy3100 = await tcp("127.0.0.1", 3100, 800);
if (operator && busy3100) bad.push("operator-gateway-3100-occupied");
notes.push(`gateway3100 occupied=${busy3100} decision=${operator ? "operator-fail-closed-no-duplicate-writer" : "trusted-dev.ts"}`);

for (const line of notes) console.log(`docker-web: ${line}`);
if (bad.length) {
  for (const b of bad) console.error(`docker-web: FAIL ${b}`);
  process.exit(1);
}
if (check) {
  console.log("docker-web: check=pass no-process-started");
  process.exit(0);
}

const childEnv: NodeJS.ProcessEnv = {
  ...process.env,
  NODE_ENV: "development",
  ERPX_NODE_BIN: nodeBin,
  ERPX_DATABASE_MANIFEST: manifest,
};
if (auth && auth !== process.env.BETTER_AUTH_SECRET) childEnv.BETTER_AUTH_SECRET = auth;
if (operator) childEnv.ERPX_DEV_NATIVE_API = "http://127.0.0.1:3197/";
if (operator && await tcp("127.0.0.1", 3100, 800)) {
  console.error("docker-web: FAIL operator-gateway-3100-occupied");
  process.exit(1);
}
const devArgs = ["--no-env-file", resolve(root, "scripts/local/dev.ts")];
if (apps.length) devArgs.push(`--app=${[...new Set(apps)].join(",")}`);
const child = spawn(bunBin, devArgs, { cwd: root, env: childEnv, stdio: "inherit" });
let exited = false;
let code = 1;
child.once("exit", (c) => {
  exited = true;
  code = c ?? 1;
});
for (const sig of ["SIGTERM", "SIGINT"] as const) process.on(sig, () => child.kill(sig));
let ready = false;
while (!exited) {
  if (!ready && await httpOk("http://127.0.0.1:3100/api/health")) {
    ready = true;
    console.log(operator ? "docker-web: ready http://127.0.0.1:3100 container-loopback operator=1 host-publish=bridge-relay-127.0.0.1:3100" : "docker-web: ready http://127.0.0.1:3100 container-loopback publish=127.0.0.1:3100");
  }
  await Bun.sleep(500);
}
if (!ready) console.error("docker-web: FAIL gateway-exited-before-ready");
process.exit(ready ? code : 1);
