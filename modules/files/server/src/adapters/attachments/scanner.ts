import "server-only";

import { spawn } from "node:child_process";
import { createConnection } from "node:net";
import { isAbsolute, join } from "node:path";
import { open } from "node:fs/promises";
import { attachmentsV2Enabled } from "@erpx/files-server/public/attachments/feature";

const DEFAULT_MAX_DEFINITION_AGE_MS = 24 * 60 * 60_000;

function boundedTimeout(environment:NodeJS.ProcessEnv,key:string,fallback:number){
  const configured=Number(environment[key]??fallback);
  return Number.isSafeInteger(configured)&&configured>=25&&configured<=fallback?configured:fallback;
}

function clamscanTimeout(environment:NodeJS.ProcessEnv,clamscanKey:string,legacyKey:string,fallback:number){
  if(environment[clamscanKey]!==undefined){
    const configured=Number(environment[clamscanKey]);
    if(!Number.isSafeInteger(configured)||configured<25||configured>fallback)throw new Error("CLAMSCAN_CONFIGURATION");
    return configured;
  }
  return boundedTimeout(environment,legacyKey,fallback);
}

const MAX_OUTPUT_BYTES = 4096;
const MAX_SCAN_BYTES = 10 * 1024 * 1024;

type RunResult = { code: number | null; stdout: string; stderr: string };
type ClamscanVerdict = { clean: boolean; signature: string | null };

function run(binary: string, args: string[], input: Uint8Array | null, timeoutMs: number, timeoutCode: string) {
  return new Promise<RunResult>((resolve, reject) => {
    let child;
    try {
      child = spawn(binary, args, { shell: false, stdio: ["pipe", "pipe", "pipe"] });
    } catch {
      reject(new Error("CLAMSCAN_UNAVAILABLE"));
      return;
    }
    const stdoutChunks: Buffer[] = [];
    const stderrChunks: Buffer[] = [];
    let stdoutBytes = 0;
    let stderrBytes = 0;
    let settled = false;
    let killed = false;
    let timedOut = false;
    let overflow = false;
    let failed = false;
    const finish = (error?: Error, result?: RunResult) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (error) reject(error);
      else resolve(result!);
    };
    const kill = () => {
      if (killed) return;
      killed = true;
      child.kill("SIGKILL");
    };
    const timer = setTimeout(() => {
      timedOut = true;
      kill();
    }, timeoutMs);
    child.stdout?.on("data", (chunk: Buffer) => {
      stdoutBytes += chunk.byteLength;
      if (stdoutBytes > MAX_OUTPUT_BYTES) {
        overflow = true;
        kill();
        return;
      }
      stdoutChunks.push(Buffer.from(chunk));
    });
    child.stderr?.on("data", (chunk: Buffer) => {
      stderrBytes += chunk.byteLength;
      if (stderrBytes > MAX_OUTPUT_BYTES) {
        overflow = true;
        kill();
        return;
      }
      stderrChunks.push(Buffer.from(chunk));
    });
    child.on("error", () => {
      failed = true;
    });
    child.on("close", (code) => {
      if (timedOut) return finish(new Error(timeoutCode));
      if (overflow) return finish(new Error("CLAMSCAN_OUTPUT_LIMIT"));
      if (failed) return finish(new Error("CLAMSCAN_UNAVAILABLE"));
      finish(undefined, {
        code,
        stdout: Buffer.concat(stdoutChunks).toString("utf8"),
        stderr: Buffer.concat(stderrChunks).toString("utf8"),
      });
    });
    if (input) {
      child.stdin?.on("error", () => {
        failed = true;
        kill();
      });
      child.stdin?.write(Buffer.from(input.buffer, input.byteOffset, input.byteLength));
    }
    child.stdin?.end();
  });
}

async function clamscanVersion(binary: string, databaseDir: string, timeoutMs: number, expectedDbVersion: string) {
  const result = await run(binary, ["-d", databaseDir, "--version"], null, timeoutMs, "CLAMSCAN_COMMAND_TIMEOUT");
  const version = result.stdout.endsWith("\n") ? result.stdout.slice(0, -1) : null;
  if (
    result.code !== 0 ||
    result.stderr !== "" ||
    !version ||
    version.includes("\r") ||
    version.includes("\n")
  ) throw new Error("CLAMSCAN_VERSION_INVALID");
  const rest = version.startsWith("ClamAV ") ? version.slice("ClamAV ".length) : null;
  const slash = rest?.indexOf("/") ?? -1;
  const engineVersion = slash >= 0 ? rest!.slice(0, slash) : "";
  const tail = slash >= 0 ? rest!.slice(slash + 1) : "";
  const tailSlash = tail.indexOf("/");
  const reportedDb = tailSlash >= 0 ? tail.slice(0, tailSlash) : "";
  const reportedDate = tailSlash >= 0 ? tail.slice(tailSlash + 1) : "";
  if (
    !/^\d+\.\d+\.\d+$/.test(engineVersion) ||
    reportedDb !== expectedDbVersion ||
    !reportedDate
  ) throw new Error("CLAMSCAN_VERSION_INVALID");
  return version;
}

let scanTail: Promise<void> = Promise.resolve();

async function clamscanScan(binary: string, databaseDir: string, bytes: Uint8Array, timeoutMs: number): Promise<ClamscanVerdict> {
  if (bytes.byteLength === 0 || bytes.byteLength > MAX_SCAN_BYTES) throw new Error("CLAMSCAN_STREAM_LIMIT");
  const startedAt = Date.now();
  const scan = async (): Promise<ClamscanVerdict> => {
    const elapsed = Date.now() - startedAt;
    if (elapsed >= timeoutMs) throw new Error("CLAMSCAN_SCAN_TIMEOUT");
    const result = await run(
      binary,
      ["-d", databaseDir, "--no-summary", "--official-db-only=yes", "--alert-exceeds-max=yes", "--max-scantime=60000", `--max-scansize=${MAX_SCAN_BYTES}`, `--max-filesize=${MAX_SCAN_BYTES}`, "--max-recursion=2", "--max-files=100", "-"],
      bytes,
      timeoutMs - elapsed,
      "CLAMSCAN_SCAN_TIMEOUT",
    );
    if (result.stderr !== "") throw new Error("CLAMSCAN_SCAN_RESPONSE");
    if (result.code === 0) {
      if (result.stdout !== "stdin: OK\n") throw new Error("CLAMSCAN_SCAN_RESPONSE");
      return { clean: true, signature: null };
    }
    if (result.code === 1) {
      const infected = result.stdout.match(/^stdin: ([^\r\n]+) FOUND\n$/);
      const signature = infected?.[1];
      if (!signature || /\s/.test(signature) || signature === "OK" || signature.startsWith("Heuristics.Limits.Exceeded.")) throw new Error("CLAMSCAN_SCAN_RESPONSE");
      return { clean: false, signature };
    }
    throw new Error("CLAMSCAN_SCAN_RESPONSE");
  };
  const queued = scanTail.then(scan, scan);
  scanTail = queued.then(() => undefined, () => undefined);
  return queued;
}

type ScannerProvider = "clamd" | "clamscan";

function scannerProvider(environment: NodeJS.ProcessEnv = process.env): ScannerProvider {
  const configured = environment.ERPX_CLAMAV_PROVIDER ?? "";
  if (configured === "clamd" || configured === "clamscan") return configured;
  if (configured !== "") throw new Error("ERPX_CLAMAV_PROVIDER_INVALID");
  if (environment.ERPX_CLAMD_SOCKET) return "clamd";
  if (environment.ERPX_CLAMSCAN_BIN) return "clamscan";
  return "clamscan";
}

function clamscanBinary(environment: NodeJS.ProcessEnv = process.env) {
  const value = environment.ERPX_CLAMSCAN_BIN ?? "";
  if (!value || !isAbsolute(value)) throw new Error("ERPX_CLAMSCAN_BIN_REQUIRED");
  return value;
}

function databaseDirectory(environment: NodeJS.ProcessEnv = process.env) {
  const directory = environment.ERPX_CLAMAV_DATABASE_DIR ?? "";
  if (!directory || !isAbsolute(directory)) throw new Error("ERPX_CLAMAV_DATABASE_DIR_REQUIRED");
  return directory;
}

function scannerSocket(environment: NodeJS.ProcessEnv = process.env) {
  const value = environment.ERPX_CLAMD_SOCKET ?? "";
  if (!value || !isAbsolute(value)) throw new Error("ERPX_CLAMD_SOCKET_REQUIRED");
  return value;
}

function command(value: string, environment: NodeJS.ProcessEnv = process.env) {
  return new Promise<string>((resolve, reject) => {
    const socket = createConnection({ path: scannerSocket(environment) });
    const chunks: Buffer[] = [];
    let settled = false;
    const finish = (error?: Error, response?: string) => {
      if (settled) return;
      settled = true;
      clearTimeout(timeout);
      socket.destroy();
      if (error) reject(error);
      else resolve(response!);
    };
    const parse = () => {
      const raw = Buffer.concat(chunks);
      const delimiter = raw.indexOf(0);
      if (delimiter < 0) return;
      const response = raw.subarray(0, delimiter).toString("utf8").trim();
      finish(response ? undefined : new Error("CLAMD_EMPTY_RESPONSE"), response);
    };
    const timeout = setTimeout(() => finish(new Error("CLAMD_TIMEOUT")), boundedTimeout(environment,"ERPX_CLAMD_COMMAND_TIMEOUT_MS",5_000));
    socket.on("connect", () => socket.write(`z${value}\0`));
    socket.on("data", (chunk) => { chunks.push(Buffer.from(chunk)); parse(); });
    socket.on("error", (error) => finish(error));
    socket.on("close", () => {
      if (settled) return;
      const response = Buffer.concat(chunks).toString("utf8").replace(/\0+$/g, "").trim();
      finish(response ? undefined : new Error("CLAMD_EMPTY_RESPONSE"), response);
    });
  });
}

type ScannerDefinition = { version: string; updatedAt: number };

async function scannerDefinition(environment: NodeJS.ProcessEnv = process.env): Promise<ScannerDefinition> {
  const directory = databaseDirectory(environment);
  let best: ScannerDefinition | null = null;
  for (const name of ["daily.cvd", "daily.cld"]) {
    let handle;
    try {
      handle = await open(join(/* turbopackIgnore: true */ directory, name), "r");
    } catch (error) {
      if ((error as NodeJS.ErrnoException)?.code === "ENOENT") continue;
      throw new Error("CLAMAV_DEFINITIONS_INVALID");
    }
    try {
      const header = Buffer.alloc(512);
      const { bytesRead } = await handle.read(header, 0, 512, 0);
      const rawHeader = header.subarray(0, bytesRead);
      const terminators = [rawHeader.indexOf(0), rawHeader.indexOf(0x0a), rawHeader.indexOf(0x0d)].filter((index) => index >= 0);
      const headerBytes = rawHeader.subarray(0, terminators.length ? Math.min(...terminators) : rawHeader.length);
      if (headerBytes.length === 0 || headerBytes.some((byte) => byte < 0x20 || byte > 0x7e)) throw new Error("CLAMAV_DEFINITIONS_INVALID");
      const text = new TextDecoder("utf-8", { fatal: true }).decode(headerBytes).trim();
      let version = "";
      let token = "";
      if (text.startsWith("ClamAV-VDB:")) {
        const fields = text.split(":");
        if (fields.length < 4) throw new Error("CLAMAV_DEFINITIONS_INVALID");
        version = fields[2] ?? "";
        token = fields[fields.length - 1] ?? "";
      } else if (text.startsWith("ClamAV-DB:")) {
        const rest = text.slice("ClamAV-DB:".length);
        const versionEnd = rest.indexOf(":");
        if (versionEnd < 0) throw new Error("CLAMAV_DEFINITIONS_INVALID");
        version = rest.slice(0, versionEnd);
        token = rest.slice(versionEnd + 1).split(":", 1)[0] ?? "";
      } else {
        throw new Error("CLAMAV_DEFINITIONS_INVALID");
      }
      if (!/^\d+$/.test(version) || !/^\d+$/.test(token)) throw new Error("CLAMAV_DEFINITIONS_INVALID");
      const buildTime = Number(token);
      if (!Number.isSafeInteger(buildTime) || buildTime <= 0 || buildTime > Math.floor(Number.MAX_SAFE_INTEGER / 1000)) throw new Error("CLAMAV_DEFINITIONS_INVALID");
      const updatedAt = buildTime * 1000;
      if (!best || updatedAt > best.updatedAt) best = { version, updatedAt };
    } finally {
      await handle.close();
    }
  }
  if (!best) throw new Error("CLAMAV_DEFINITIONS_MISSING");
  return best;
}

export type AttachmentScannerReadiness = {
  enabled: boolean;
  ready: boolean;
  engine: string | null;
  definitionUpdatedAt: number | null;
  error: string | null;
};

export async function attachmentScannerReadiness(environment: NodeJS.ProcessEnv = process.env): Promise<AttachmentScannerReadiness> {
  if (!attachmentsV2Enabled(environment)) return { enabled: false, ready: true, engine: null, definitionUpdatedAt: null, error: null };
  try {
    const provider = scannerProvider(environment);
    const definition = await scannerDefinition(environment);
    const version = provider === "clamd"
      ? await (async () => {
          const [pong, daemonVersion] = await Promise.all([
            command("PING", environment), command("VERSION", environment),
          ]);
          if (pong !== "PONG") throw new Error("CLAMD_UNHEALTHY");
          return daemonVersion;
        })()
      : await clamscanVersion(clamscanBinary(environment), databaseDirectory(environment), clamscanTimeout(environment, "ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS", "ERPX_CLAMD_COMMAND_TIMEOUT_MS", 5_000), definition.version);
    const configuredAge = environment.ERPX_CLAMAV_MAX_DEFINITION_AGE_MS;
    const configured = Number(configuredAge ?? DEFAULT_MAX_DEFINITION_AGE_MS);
    let maxAge = DEFAULT_MAX_DEFINITION_AGE_MS;
    if (Number.isSafeInteger(configured) && configured >= 60_000) maxAge = configured;
    else if (configuredAge !== undefined && provider === "clamscan") throw new Error("CLAMSCAN_CONFIGURATION");
    const definitionUpdatedAt = definition.updatedAt;
    const now = Date.now();
    if (definitionUpdatedAt > now) throw new Error("CLAMAV_DEFINITIONS_FUTURE");
    if (now - definitionUpdatedAt > maxAge) throw new Error("CLAMAV_DEFINITIONS_STALE");
    return { enabled: true, ready: true, engine: version, definitionUpdatedAt, error: null };
  } catch (error) {
    return { enabled: true, ready: false, engine: null, definitionUpdatedAt: null, error: error instanceof Error ? error.message : "CLAMAV_UNAVAILABLE" };
  }
}

export async function scanAttachmentBytes(bytes: Uint8Array, environment: NodeJS.ProcessEnv = process.env) {
  const readiness = await attachmentScannerReadiness(environment);
  if (!readiness.ready || !readiness.enabled) throw new Error(readiness.error ?? "ATTACHMENT_SCANNER_DISABLED");
  if (scannerProvider(environment) === "clamscan") {
    const verdict = await clamscanScan(clamscanBinary(environment), databaseDirectory(environment), bytes, clamscanTimeout(environment, "ERPX_CLAMSCAN_SCAN_TIMEOUT_MS", "ERPX_CLAMD_SCAN_TIMEOUT_MS", 30_000));
    const current = await attachmentScannerReadiness(environment);
    if (!current.ready || !current.enabled) throw new Error(current.error ?? "CLAMSCAN_SCAN_RESPONSE");
    if (current.engine !== readiness.engine || current.definitionUpdatedAt !== readiness.definitionUpdatedAt) throw new Error("CLAMSCAN_SCAN_RESPONSE");
    return { ...verdict, engine: current.engine!, definitionUpdatedAt: current.definitionUpdatedAt! };
  }
  return new Promise<{ clean: boolean; signature: string | null; engine: string; definitionUpdatedAt: number }>((resolve, reject) => {
    const socket = createConnection({ path: scannerSocket(environment) });
    const chunks: Buffer[] = [];
    let settled=false;
    const finish=(error?:Error,result?:{ clean: boolean; signature: string | null; engine: string; definitionUpdatedAt: number })=>{
      if(settled)return;
      settled=true;
      clearTimeout(timeout);
      socket.destroy();
      if(error)reject(error);else resolve(result!);
    };
    const parse=()=>{
      const raw=Buffer.concat(chunks),delimiter=raw.indexOf(0);
      if(delimiter<0)return;
      const result=raw.subarray(0,delimiter).toString("utf8").trim();
      if(!result)return finish(new Error("CLAMD_EMPTY_SCAN_RESPONSE"));
      if(result.endsWith(": OK"))return finish(undefined,{clean:true,signature:null,engine:readiness.engine??"clamd",definitionUpdatedAt:readiness.definitionUpdatedAt!});
      const infected=result.match(/:\s+(.+)\s+FOUND$/);
      if(infected)return finish(undefined,{clean:false,signature:infected[1]??"FOUND",engine:readiness.engine??"clamd",definitionUpdatedAt:readiness.definitionUpdatedAt!});
      finish(new Error(`CLAMD_SCAN_RESPONSE:${result.slice(0,160)}`));
    };
    const timeout = setTimeout(() => finish(new Error("CLAMD_SCAN_TIMEOUT")), boundedTimeout(environment,"ERPX_CLAMD_SCAN_TIMEOUT_MS",30_000));
    socket.on("connect", () => {
      socket.write("zINSTREAM\0");
      const chunkSize = 64 * 1024;
      for (let offset = 0; offset < bytes.byteLength; offset += chunkSize) {
        const part = Buffer.from(bytes.buffer, bytes.byteOffset + offset, Math.min(chunkSize, bytes.byteLength - offset));
        const length = Buffer.allocUnsafe(4); length.writeUInt32BE(part.byteLength, 0);
        socket.write(length); socket.write(part);
      }
      socket.write(Buffer.alloc(4));
    });
    socket.on("data", (chunk) => {chunks.push(Buffer.from(chunk));parse();});
    socket.on("error", (error)=>finish(error));
    socket.on("close", () => {
      if(settled)return;
      const result = Buffer.concat(chunks).toString("utf8").replace(/\0+$/g, "").trim();
      if(!result)return finish(new Error("CLAMD_EMPTY_SCAN_RESPONSE"));
      if (result.endsWith(": OK"))return finish(undefined,{ clean: true, signature: null, engine: readiness.engine ?? "clamd", definitionUpdatedAt: readiness.definitionUpdatedAt! });
      const infected = result.match(/:\s+(.+)\s+FOUND$/);
      if (infected)return finish(undefined,{ clean: false, signature: infected[1] ?? "FOUND", engine: readiness.engine ?? "clamd", definitionUpdatedAt: readiness.definitionUpdatedAt! });
      finish(new Error(`CLAMD_SCAN_RESPONSE:${result.slice(0, 160)}`));
    });
  });
}
