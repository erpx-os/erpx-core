import { hasPortListener } from "./port-listeners";
import { createServer, request as httpRequest, type IncomingMessage, type ServerResponse } from "node:http";
import { connect } from "node:net";
import { PassThrough, type Duplex } from "node:stream";
import { spawn, type ChildProcess } from "node:child_process";
import { createWriteStream, readFileSync, mkdirSync, writeFileSync, renameSync, existsSync, readlinkSync } from "node:fs";
import { isAbsolute, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { recoverGatewayApps, inspectProcessIdentity, assertRetiredLeasePortsAvailable, linuxInitStartTime, type ProcessIdentity, type PidNamespace } from "./app-process-leases";
import { randomBytes, timingSafeEqual } from "node:crypto";
import {readContributorActionKey, type ContributorActionApp} from "./contributor-action-keys";
import { appDefinitions, appDirectory, appForHost, unregisteredDevelopmentProductHost } from "@erpx/platform-contracts/apps";
import {holdingRoutingEnabled,holdingHostForHost,holdingPathMatches,contributorExactOrigin,contributorOriginProfile,originProfile,originProfileForEnvironment} from '@erpx/platform-runtime-ui/lib/holding-hosts';
import { accountDevelopmentOrigin, activeHoldingHosts, holdingHostForHost as holdingHostForProfile, holdingHostForSlug } from "@erpx/platform-contracts/holding-hosts";
import { accountGatewayRoute, accountLoginBundleUrl, accountNativeTransportOptions, accountRecoveryCanonicalLocation, accountSsoRoute, browserAccountTransportOptions, proxyNativeAccount } from "./native-account-cutover";
import {holdingGatewayApp,holdingGatewayLocation} from './holding-gateway';
import { consoleWorkspaceCutoverBlockers } from "./console-workspace-cutover";
import {consoleRetirementResult,developmentConsoleRetired} from '@erpx/platform-contracts/console-retirement';
import { edgeSsoBase, edgeSsoDelegated, proxyEdgeSso } from "./edge-sso-proxy";
import { proxyOperatorReadiness, readinessPath } from "./native-api-proxy";
import { isPlatformBillingForecastPath, isPmsRecordShellPath, isShellBundlePath, isSupportShellPath, marketingPublicRoute, nativeApiBase, nativeApiError, nativeApiPath, nativeBrandingBrowserUnavailable, nativeGuidedIntakeUnavailable, nativeHandoverAckUnavailable, nativeHoldingRouteUnavailable, nativeMemberProfileUnavailable, nativePortalTicketUnavailable, nativeQualityUnavailable, nativeRequestPreviewUnavailable, nativeSupplierBillPolicyUnavailable, proxyNativeApi, proxyNativeMarketingPublic, proxyShellBundle, pmsRecordPathSlug, respondToShellBundleMethod, supportPathSlug, assetsRegisterPathSlug, legalRecordPathSlug, customerPortalPathSlug, isAssetsRegisterShellPath, isLegalRecordShellPath, isCustomerPortalShellPath, projectsPagePathSlug, isProjectsPageShellPath } from "./native-api-proxy";
import { financeReportsCompanyPageSlug, financeReportsCompanyRoute, financeSalesReceiptListRoute, financeSalesReceiptListSlug, financeSalesReceiptPagePath, financeSalesReceiptSlug, holdingBrandingBrowserRoute, respondToBrandingBrowserMethod, holdingSharedWriteAppAllowed, directHoldingResourceRoute, directHoldingResourceAppAllowed, respondToDirectHoldingResourceMethod, holdingNativeCutoverPath, isFinanceReportsCompanyShortPath, isFinanceSalesReceiptListShortPath, isHoldingAssignmentSelectionPath, isHoldingCompanySelectionPath, isHoldingGuidedIntakePath, isHoldingHandoverAckPath, isHoldingMemberProfilePath, isHoldingQualityPath, isHoldingRequestPreviewPath, isHoldingSocialActionPath, isHoldingSupplierBillPolicyPath, marketingLandingPageSlug, normalizeHoldingNativePath, portalTicketAcknowledgementSlug, portalTicketFilePreviewSlug, respondToPostOnlyMethod, respondToHoldingQualityMethod, respondToHoldingWriteMethod, respondToShellPreferenceMethod, respondToSupplierBillPolicyMethod, shellPreferenceRoute, supplierBillPolicyUsesLegacyMethods } from "./native-cutover-routes";

/** Optional local budget; isolated fixtures always retain their declared cap. */
export function developmentApplicationBudget(configured:number,override:string|undefined){
 if(!Number.isInteger(configured)||configured<1||configured>12)throw new Error('INVALID_WORKSPACE_SETTINGS');
 if(override===undefined)return configured;
 if(!/^(?:[1-9]|1[0-2])$/.test(override))throw new Error('INVALID_DEVELOPMENT_APP_BUDGET');
 return Number(override);
}

/** The qualified contributor trio uses Webpack: the pinned Turbopack runtime
 * emitted repeated restart updates after a preserved-cache container restart.
 * Public/native profiles and unqualified apps retain their configured compiler. */
export function developmentApplicationBundler(id:string,configured:string,environment:NodeJS.ProcessEnv){
 if(!["webpack","turbopack"].includes(configured))throw new Error("INVALID_APP_BUNDLER");
 const contributor=environment.NODE_ENV==='development'&&environment.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE==='container-localhost';
 return contributor&&["account","apps","service"].includes(id)?"webpack":configured;
}
export type WorkspaceGatewaySettings = { version: number; activeApps: string[]; maxApps: number; idleMinutes: number; bundlers: Record<string, string>; defaultBundler: string };
type RunningApp = { id: string; port: number; child: ChildProcess; started: Promise<void>; requests: number; upgraded: Set<Duplex>; lastUsed: number; identity: ProcessIdentity; startupAttempt: number; ready: boolean; servedRequest: boolean; intentionalStop: boolean };
export type WorkspaceGatewayOptions = {
 root:string;node:string;port:3100|3104;environment?:NodeJS.ProcessEnv;
 settings?:()=>WorkspaceGatewaySettings;appPorts?:ReadonlyMap<string,number>;
 fallback?:null;preview?:boolean;prewarm?:readonly string[];
};
/** Process supervision and streaming transport contain no business services. */
export async function startWorkspaceGateway(options:WorkspaceGatewayOptions) {
if(!isAbsolute(options.root))throw new Error("ABSOLUTE_WORKSPACE_ROOT_REQUIRED");
const repository = resolve(options.root), node = options.node, environment = {...(options.environment ?? process.env)};
if(JSON.parse(readFileSync(resolve(repository,"package.json"),"utf8")).name!=="erpx")throw new Error("ERPX_WORKSPACE_ROOT_REQUIRED");
if(options.fallback!==undefined && options.fallback!==null)throw new Error("INVALID_GATEWAY_FALLBACK");
if (process.version !== "v26.11.1" || !node || !node.startsWith("/") || execFileSync(node,["--version"],{encoding:"utf8"}).trim()!=="v26.11.1") throw new Error("PINNED_GATEWAY_RUNTIME_REQUIRED");
if (![3100,3104].includes(options.port)) throw new Error("OWNED_GATEWAY_PORT_REQUIRED");
// Fail before lease recovery, file writes or app startup on premature cutover.
settings();
const edgeBase = environment.ERPX_DEV_EDGE_SSO === "enabled" ? edgeSsoBase(environment) : undefined;
if (environment.ERPX_DEV_EDGE_SSO === "enabled" && !edgeBase) throw new Error("INVALID_DEV_EDGE_SSO_UPSTREAM");
const financeReportsEdgeBase = ((): URL | undefined => {
  if (environment.ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY !== "enabled") return undefined;
  const raw = environment.ERPX_DEV_FINANCE_REPORTS_EDGE;
  if (raw === undefined || raw === "") return undefined;
  let base: URL;
  try { base = new URL(raw); } catch { throw new Error("INVALID_DEV_FINANCE_REPORTS_EDGE"); }
  if (base.protocol !== "http:" || !["127.0.0.1", "localhost"].includes(base.hostname) || base.pathname !== "/" || base.search !== "" || base.hash !== "" || base.username !== "" || base.password !== "" || Number(base.port || 80) === options.port) throw new Error("INVALID_DEV_FINANCE_REPORTS_EDGE");
  return base;
})();
const financeSalesReceiptEdgeBase = ((): URL | undefined => {
  if (environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT !== "enabled" && environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_ANY_HOLDING !== "enabled" && environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST !== "enabled") return undefined;
  const raw = environment.ERPX_DEV_FINANCE_SALES_RECEIPT_EDGE;
  if (raw === undefined || raw === "") return undefined;
  let base: URL;
  try { base = new URL(raw); } catch { throw new Error("INVALID_DEV_FINANCE_SALES_RECEIPT_EDGE"); }
  if (base.protocol !== "http:" || !["127.0.0.1", "localhost"].includes(base.hostname) || base.pathname !== "/" || base.search !== "" || base.hash !== "" || base.username !== "" || base.password !== "" || Number(base.port || 80) === options.port) throw new Error("INVALID_DEV_FINANCE_SALES_RECEIPT_EDGE");
  return base;
})();
const marketingLandingEdgeBase = ((): URL | undefined => {
  if (environment.ERPX_DEV_BRIDGE_MARKETING_LANDING !== "enabled") return undefined;
  const raw = environment.ERPX_DEV_MARKETING_LANDING_EDGE;
  if (raw === undefined || raw === "") return undefined;
  let base: URL;
  try { base = new URL(raw); } catch { throw new Error("INVALID_DEV_MARKETING_LANDING_EDGE"); }
  if (base.protocol !== "http:" || !["127.0.0.1", "localhost"].includes(base.hostname) || base.pathname !== "/" || base.search !== "" || base.hash !== "" || base.username !== "" || base.password !== "") throw new Error("INVALID_DEV_MARKETING_LANDING_EDGE");
  return base;
})();
const assignedPorts = new Map(options.appPorts ?? appDefinitions.map(app=>[app.id,app.port] as [string,number]));
const observedPorts = new Set<number>();
for (const [id,port] of assignedPorts) {
 if ((!appDefinitions.some(app=>app.id===id)) || !Number.isInteger(port) || port<3200 || port>3299 || observedPorts.has(port)) throw new Error("INVALID_GATEWAY_APP_PORT_ASSIGNMENT");
 observedPorts.add(port);
}
const logs = resolve(repository, ".scratch/dev/apps"); mkdirSync(logs, { recursive: true, mode: 0o700 });
function processIdentity(pid: number): ProcessIdentity | null {
  return inspectProcessIdentity(pid, () => {
    const command = execFileSync("ps", ["-p", String(pid), "-o", "command="], {encoding:"utf8",stdio:["ignore","pipe","ignore"]}).trim();
    const started = execFileSync("ps", ["-p", String(pid), "-o", "lstart="], {encoding:"utf8",stdio:["ignore","pipe","ignore"]}).trim();
    const cwd = execFileSync("lsof", ["-a", "-p", String(pid), "-d", "cwd", "-Fn"], {encoding:"utf8",stdio:["ignore","pipe","ignore"]}).split("\n").find(line=>line.startsWith("n"))?.slice(1);
    if (!command || !started || !cwd) throw new Error("PROCESS_IDENTITY_UNAVAILABLE");
    return {command,cwd,started};
  }, processId => {process.kill(processId,0);});
}
function currentPidNamespace(): PidNamespace | undefined {
  if (process.platform !== 'linux') return undefined;
  try { const bootId=readFileSync('/proc/sys/kernel/random/boot_id','utf8').trim(),namespace=readlinkSync('/proc/self/ns/pid'),initStartTime=linuxInitStartTime(readFileSync('/proc/1/stat','utf8')); return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(bootId)&&/^pid:\[\d+\]$/.test(namespace)&&initStartTime?{bootId,namespace,initStartTime}:undefined; }
  catch { return undefined; } // Unproven namespace retains strict PID checks.
}
const pidNamespace=currentPidNamespace(), priorLease=resolve(logs,"leases.json");
if(existsSync(priorLease)) {
 const previous=JSON.parse(readFileSync(priorLease,"utf8"));
 const oldNamespace=await recoverGatewayApps(previous,repository,{
  identity:processIdentity,
  stop:pid=>{process.kill(pid,"SIGTERM");},
  waitForExit:async pid=>{const deadline=Date.now()+30_000;while(processIdentity(pid)){if(Date.now()>deadline)throw new Error("OWNED_APP_SHUTDOWN_TIMEOUT");await new Promise(done=>setTimeout(done,100));}},
 },assignedPorts,pidNamespace);
 if(oldNamespace) await assertRetiredLeasePortsAvailable(previous,options.port,async port=>hasPortListener(port)||await listenerExists(port));
}
// A routing preview changes the selected implementation, never host/session authority.
const preview = randomBytes(24).toString("hex");
if(options.preview!==false)writeFileSync(resolve(logs, "preview.json"), JSON.stringify({ token: preview, scope: "development-routing-only" }) + "\n", { mode: 0o600 });
const running = new Map<string, RunningApp>(), pendingDemand = new Map<string, number>(); let stopping = false;
function holdDemand(id: string) {
 pendingDemand.set(id,(pendingDemand.get(id)??0)+1);let released=false;
 return()=>{if(released)return;released=true;const remaining=(pendingDemand.get(id)??1)-1;if(remaining)pendingDemand.set(id,remaining);else pendingDemand.delete(id);};
}
function settings(): WorkspaceGatewaySettings {
  const configured = options.settings ? options.settings() : JSON.parse(readFileSync(resolve(repository, "scripts/local/workspace-settings.json"), "utf8")) as WorkspaceGatewaySettings;
  const value = options.settings ? configured : {...configured,maxApps:developmentApplicationBudget(configured.maxApps,options.port===3100?environment.ERPX_DEV_MAX_APPS:undefined)};
  if (value.version !== 1 || !Array.isArray(value.activeApps) || value.activeApps.some(id => !appDefinitions.some(app => app.id === id))
    || !Number.isInteger(value.maxApps) || value.maxApps < 1 || value.maxApps > 12 || !Number.isFinite(value.idleMinutes) || value.idleMinutes < 1
    || !["webpack", "turbopack"].includes(value.defaultBundler)) throw new Error("INVALID_WORKSPACE_SETTINGS");
  if (options.port === 3100 && environment.ERPX_CONSOLE_RETIRED === "enabled") {
    const blockers = consoleWorkspaceCutoverBlockers(value.activeApps, environment);
    if (blockers.length) throw new Error("DEVELOPMENT_CONSOLE_CUTOVER_NOT_READY:" + blockers.join("; "));
  }
  return value;
}
function listenerExists(port: number): Promise<boolean> {
  return new Promise(resolveResult => {
    const socket = connect({ host: "127.0.0.1", port });
    const done = (result: boolean) => { socket.destroy(); resolveResult(result); };
    socket.once("connect", () => done(true)); socket.once("error", () => done(false)); socket.setTimeout(500, () => done(false));
  });
}
function leases() {
  const temporary = resolve(logs, `leases-${process.pid}.tmp`), target = resolve(logs, "leases.json");
  writeFileSync(temporary, JSON.stringify({ version: pidNamespace ? 3 : 2, ...(pidNamespace ? {pidNamespace} : {}), gatewayPid: process.pid, root: repository,
    apps: [...running.values()].map(app => ({ id: app.id, pid: app.child.pid, port: app.port, identity: app.identity })) }, null, 2) + "\n", { mode: 0o600 });
  renameSync(temporary, target);
}
function stopApp(app: RunningApp) {
  if (app.requests || app.upgraded.size || pendingDemand.has(app.id)) return false;
  app.intentionalStop=true; app.child.kill("SIGTERM"); return true;
}
async function acquire(id: string, startupAttempt = 0): Promise<RunningApp> {
  if (stopping) throw new Error("DEVELOPMENT_STOPPING");
  const existing = running.get(id);
  if (existing && !existing.intentionalStop && existing.child.exitCode===null && !existing.child.signalCode) { existing.lastUsed = Date.now(); await existing.started; return existing; }
  if(existing?.intentionalStop && existing.child.exitCode===null && !existing.child.signalCode)await new Promise<void>((done,reject)=>{const timeout=setTimeout(()=>reject(new Error('APP_SHUTDOWN_TIMEOUT')),10_000);existing.child.once('exit',()=>{clearTimeout(timeout);done();});});
  const config = settings(), port = assignedPorts.get(id);
  if (!port) throw new Error("UNKNOWN_GATEWAY_APP");
  if (running.size >= config.maxApps) {
    const idle = [...running.values()].filter(app => !app.requests && !app.upgraded.size && !pendingDemand.has(app.id)).sort((a, b) => a.lastUsed - b.lastUsed)[0];
    if (!idle) throw new Error("DEVELOPMENT_APP_CAPACITY:close an unused app or raise maxApps");
    stopApp(idle);
    await new Promise<void>((done, reject) => { const timeout = setTimeout(() => reject(new Error("APP_SHUTDOWN_TIMEOUT")), 10_000); idle.child.once("exit", () => { clearTimeout(timeout); done(); }); });
  }
  if (hasPortListener(port) || await listenerExists(port)) throw new Error(`APP_PORT_OCCUPIED:${id}:${port}`);
  if (stopping) throw new Error("DEVELOPMENT_STOPPING");
  const bundler = developmentApplicationBundler(id, config.bundlers[id] ?? config.defaultBundler, environment);
  const log = createWriteStream(resolve(logs, `${id}.log`), { flags: "a", mode: 0o600 });
  const childEnvironment={...environment};
  if (id === 'portal' && holdingRoutingEnabled(environment)) {
    const base = nativeApiBase(environment);
    if (base && base.hostname === '127.0.0.1' && base.port && !base.username && !base.password) {
      const activeHoldings = activeHoldingHosts(originProfile());
      const holdings = activeHoldings.map(({ hostname, holdingSlug, holdingId }) => ({
        origin: `https://${hostname}`, holdingSlug, holdingId,
      }));
      if (!environment.ERPX_NATIVE_SUPPORT_TICKET_PORTAL_CONFIG) {
        childEnvironment.ERPX_NATIVE_SUPPORT_TICKET_PORTAL_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 5000,
          holdings,
        });
      }
      const firstHolding = activeHoldings[0];
      if (!environment.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          host: firstHolding.hostname,
          holdingSlug: firstHolding.holdingSlug,
          timeoutMs: 5000,
          holdings,
        });
      }
      if (!environment.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG) {
        childEnvironment.ERPX_NATIVE_PORTAL_ENROLLMENT_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          accountOrigin: accountDevelopmentOrigin(originProfile()),
          timeoutMs: 5000,
        });
      }
      if (!environment.ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG) {
        childEnvironment.ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 5000,
          holdings,
        });
      }
    }
  }
  if (id === 'forms' && holdingRoutingEnabled(environment) && environment.ERPX_ENVIRONMENT === 'local' && environment.ERPX_PRODUCT_ENVIRONMENT === 'development') {
    const base = nativeApiBase(environment);
    if (base && base.hostname === '127.0.0.1' && base.port && !base.username && !base.password) {
      if (environment.ERPX_NATIVE_MARKETING_READ_CONFIG === undefined && environment.ERPX_NATIVE_MARKETING_CONFIG === undefined) {
        childEnvironment.ERPX_NATIVE_MARKETING_READ_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: activeHoldingHosts(originProfileForEnvironment(environment)).map(({ hostname, holdingSlug, holdingId }) => ({
            origin: `https://${hostname}`, holdingSlug, holdingId,
          })),
        });
      }
    }
  }
  if (holdingRoutingEnabled(environment)) {
    const base = nativeApiBase(environment);
    if (base && base.hostname === '127.0.0.1' && base.port && !base.username && !base.password) {
      const firstHolding = activeHoldingHosts(originProfile()).find(holding => holding.holdingId === 'h001');
      if (!environment.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          portalHoldingSlug: firstHolding.holdingSlug,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId, companyId: 'acme-co' }],
        });
      }
      if (!environment.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId }],
        });
      }
      if (!environment.ERPX_NATIVE_MARKETING_LEAD_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_MARKETING_LEAD_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId }],
        });
      }
      if (!environment.ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId }],
        });
      }
      if (!environment.ERPX_NATIVE_HOME_METRICS_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_HOME_METRICS_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId }],
        });
      }
      if (!environment.ERPX_NATIVE_TALENT_READ_CONFIG && firstHolding) {
        childEnvironment.ERPX_NATIVE_TALENT_READ_CONFIG = JSON.stringify({
          privateBaseUrl: base.origin,
          timeoutMs: 10000,
          holdings: [{ origin: `https://${firstHolding.hostname}`, holdingSlug: firstHolding.holdingSlug, holdingId: firstHolding.holdingId }],
        });
      }
    }
  }
  const contributor=environment.NODE_ENV==='development'&&environment.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE==='container-localhost';
  if(contributor&&['account','apps','service'].includes(id)){
    const selectedKey=readContributorActionKey(resolve(repository,'.runtime/local/config'),id as ContributorActionApp);
    childEnvironment.NEXT_SERVER_ACTIONS_ENCRYPTION_KEY=selectedKey;
  }
  const child = spawn(node!, [resolve(repository, "node_modules/next/dist/bin/next"), "dev", resolve(repository, appDirectory(id)), "--port", String(port), "--hostname", "127.0.0.1", `--${bundler}`], {
    cwd: repository, stdio: ["ignore", "pipe", "pipe"], env: { ...childEnvironment, NODE_ENV: "development",
      ERPX_APP_ID: id, ERPX_APP_PORT: String(port), ERPX_PROCESS_ROLE: "app", ERPX_REPOSITORY_ROOT: repository,
      ERPX_DEV_PG_POOL_MAX: "1", ERPX_CONTROL_PG_POOL_MAX: "2",
      NODE_OPTIONS: `--max-old-space-size=${environment.ERPX_DEV_APP_HEAP_MIB ?? "4096"}` },
  });
  child.once("error",error=>console.error(`APP_PROCESS_START_FAILED:${id}:${(error as NodeJS.ErrnoException).code??"UNKNOWN"}`));
  child.stdout!.pipe(log, { end: false }); child.stderr!.pipe(log, { end: false });
  let identity: ProcessIdentity | null;
  try { identity=processIdentity(child.pid!); }
  catch(error) { child.kill("SIGTERM");log.end();throw error; }
  if(!identity){child.kill("SIGTERM");log.end();throw new Error("APP_PROCESS_IDENTITY_UNAVAILABLE");}
  const app: RunningApp = { id, port, child, identity, started: Promise.resolve(), requests: 0, upgraded: new Set(), lastUsed: Date.now(), startupAttempt, ready: false, servedRequest: false, intentionalStop: false };
  running.set(id, app); leases();
  child.once("exit", code => {
    const stoppedUnusedStartup = code===1 && app.ready && !app.intentionalStop && !app.servedRequest && app.startupAttempt===0 && !stopping;
    for(const socket of app.upgraded)socket.destroy();
    if(running.get(id)===app)running.delete(id);log.end();leases();
    // A CLI reminder can stop after its first health response. Restart an
    // unused prewarm once; no application request or mutation is replayed.
    if(stoppedUnusedStartup)queueMicrotask(()=>{void ensure(id,1).catch(error=>console.error(error.message));});
  });
  app.started = (async () => {
    const deadline = Date.now() + 120_000;
    let healthy = false;
    while (!healthy) {
      if (stopping || child.exitCode !== null || child.signalCode || Date.now() > deadline) {
        const exited = child.exitCode !== null || !!child.signalCode;
        child.kill("SIGTERM");
        throw Object.assign(new Error(`APP_STARTUP_FAILED:${id}`), {startupExited:exited});
      }
      if (await listenerExists(port)) {
        try {
          const response = await fetch(`http://127.0.0.1:${port}/api/health`, {signal:AbortSignal.timeout(10_000)});
          // Per-app /api/health stubs retired (78c83d71e5); gateway+Rust own health.
          // A 404 from the owned listener proves the Next app itself is serving.
          const accepted = ([200,503].includes(response.status) && response.headers.get("x-erpx-app") === id) || response.status===404;
          await response.arrayBuffer();
          healthy = accepted;
        } catch { /* The owned listener can still be compiling its first route. */ }
      }
      if (!healthy) await new Promise(done => setTimeout(done, 150));
    }
    // The pinned CLI can exit after its first healthy response. Keep the first
    // request queued through that startup window; never replay its stream.
    await new Promise(done=>setTimeout(done,startupAttempt===0?2000:500));
    if(child.exitCode!==null || child.signalCode || running.get(id)!==app)throw Object.assign(new Error(`APP_STARTUP_FAILED:${id}`),{startupExited:true});
    app.ready=true;
    console.log(`ERPX app HTTP ready: ${id} at 127.0.0.1:${port}`);
  })();
  try { await app.started; return app; }
  catch(error) {
    if(child.exitCode===null && !child.signalCode) {
      child.kill("SIGTERM");
      await new Promise<void>(done=>child.once("exit",()=>done()));
    }
    if(running.get(id)===app)running.delete(id);
    leases();throw error;
  }
}
const starting = new Map<string, Promise<RunningApp>>();
let launchQueue: Promise<unknown> = Promise.resolve();
async function ensure(id: string, startupAttempt = 0) {
  if(stopping)throw new Error('DEVELOPMENT_STOPPING');
  const ready=running.get(id);
  if(ready?.ready&&!ready.intentionalStop&&ready.child.exitCode===null&&!ready.child.signalCode){ready.lastUsed=Date.now();return ready;}
  const pending = starting.get(id); if (pending) return pending;
  const next = launchQueue.then(async () => {
    try { return await acquire(id,startupAttempt); }
    catch(error) {
      // Next's pinned CLI may stop once to show its upgrade recommendation.
      // Retry only an exited startup, before any client request was forwarded.
      if(startupAttempt!==0 || stopping || !(error instanceof Error) || error.message!==`APP_STARTUP_FAILED:${id}` || !(error as Error & {startupExited?:boolean}).startupExited)throw error;
      console.warn(`Retrying exited application startup once before serving requests: ${id}. Review its application log.`);
      return acquire(id,1);
    }
  }); launchQueue = next.catch(() => {}); starting.set(id, next);
  try { return await next; } finally { if (starting.get(id) === next) starting.delete(id); }
}
// The local gateway origin is the same retired Console surface. Restrict the
// alias to this listener so a private production or another project port is
// never treated as a development Console origin.
function retirementHost(host: string | undefined) {
  return host && [`127.0.0.1:${options.port}`, `localhost:${options.port}`, `[::1]:${options.port}`].includes(host)
    ? 'console-dev-erpx.jesadakorn.com' : host;
}
function target(req: IncomingMessage) {
  if (holdingRoutingEnabled(environment) && holdingHostForHost(req.headers.host)) {
    const id = holdingGatewayApp(req.headers.host!, req.url ?? '/', req.headers.referer);
    if (!id || !settings().activeApps.includes(id)) throw new Error('HOLDING_ROUTE_NOT_FOUND');
    return id;
  }
  if(developmentConsoleRetired(environment)&&retirementHost(req.headers.host)==='console-dev-erpx.jesadakorn.com'&&['/api/health','/api/ready'].includes((req.url??'').split('?')[0])){
    settings();return 'account';
  }
  const app = appForHost(req.headers.host ?? "",environment,originProfile());
  const cookies = (req.headers.cookie ?? "").split(";").map(value=>value.trim()).filter(value=>value.startsWith("__Host-erpx-dev-preview="));
  const header = req.headers["x-erpx-workspace-preview"] ?? (cookies.length===1 ? cookies[0].slice("__Host-erpx-dev-preview=".length) : undefined);
  const candidate = typeof header === "string" && /^[a-f0-9]{48}$/.test(header) ? Buffer.from(header) : null;
  const previewed = candidate && timingSafeEqual(candidate, Buffer.from(preview));
  if(app && (settings().activeApps.includes(app.id) || options.preview!==false && previewed))return app.id;
  throw new Error("HOST_OUTSIDE_DEVELOPMENT_PROFILE");
}
function erpxInternalRedirectLocation(req: IncomingMessage) {
  if (options.port !== 3100 || environment.ERPX_ENVIRONMENT !== 'local' || environment.ERPX_PRODUCT_ENVIRONMENT !== 'development' || !holdingRoutingEnabled(environment) || originProfileForEnvironment(environment) !== 'public') return null;
  if (req.method !== 'GET' && req.method !== 'HEAD') return null;
  if (req.rawHeaders.filter((value, index) => index % 2 === 0 && value.toLowerCase() === 'host').length !== 1) return null;
  if (req.headers.host !== 'erpx-internal.jesadakorn.com') return null;
  const canonical = holdingHostForSlug('erpx', 'public');
  if (!canonical || canonical.holdingId !== 'h003' || canonical.holdingSlug !== 'erpx' || canonical.hostname !== 'admin.jesadakorn.com') return null;
  const raw = req.url ?? '';
  if (!raw || raw.includes('#')) return null;
  const path = raw.split('?')[0] ?? '';
  if (!path.startsWith('/') || path.startsWith('//') || path.includes('%') || /[\u0000-\u001f\u007f\\]/.test(path)) return null;
  const seg = path.split('/').slice(1);
  if (!seg.length || seg.some(segment => !segment || segment === '.' || segment === '..')) return null;
  const listSlug = financeSalesReceiptListSlug(path);
  const receiptSlug = financeSalesReceiptSlug(path);
  const shortDetailId = seg.length === 5 && seg[0] === 'finance' && seg[1] === 'documents' && seg[2] === 'sales' && seg[3] === 'receipts' ? seg[4] : undefined;
  const shortDetail = shortDetailId !== undefined && shortDetailId.length <= 128 && /^[A-Za-z0-9\-_.:]+$/.test(shortDetailId);
  const allowed =
    listSlug === 'erpx' ||
    (receiptSlug === 'erpx' && listSlug === null) ||
    financeReportsCompanyPageSlug(path) === 'erpx' ||
    isFinanceSalesReceiptListShortPath(path) ||
    shortDetail ||
    isFinanceReportsCompanyShortPath(path);
  if (!allowed) return null;
  return `https://${canonical.hostname}${path}`;
}
function failed(res: ServerResponse, error: unknown) {
  if (error instanceof Error && error.message === 'HOLDING_ROUTE_NOT_FOUND' && !res.headersSent) { res.writeHead(404, {'Cache-Control':'private, no-store','Content-Type':'text/plain; charset=utf-8'});res.end('Not Found\n');return; }
  console.error(error instanceof Error ? error.message : "GATEWAY_REQUEST_FAILED");
  if (!res.headersSent) { res.writeHead(503, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" }); res.end(error instanceof Error&&error.message.startsWith("DEVELOPMENT_APP_CAPACITY:")?"Development app capacity reached. Close an unused development app tab or increase ERPX_DEV_MAX_APPS in your local configuration.":"Development application unavailable. See the owned application log."); }
  else res.destroy();
}
const server = createServer(async (req, res) => {
  const erpxInternalRedirect = erpxInternalRedirectLocation(req);
  if (erpxInternalRedirect) { res.writeHead(307, { Location: erpxInternalRedirect, 'Cache-Control': 'private, no-store', 'Referrer-Policy': 'no-referrer' }); res.end(); return; }
  const profile = originProfile();
  const browserAccount = accountGatewayRoute(req.url ?? '/', environment) && browserAccountTransportOptions(environment, options.port);
  if (browserAccount && req.headers.host === new URL(browserAccount.browserLoopbackOrigin).host) {
    await proxyNativeAccount({ ...browserAccount, req, res }).catch(error => failed(res, error));
    return;
  }
  if (contributorOriginProfile() && !contributorExactOrigin(req.headers.host) &&
      !([`127.0.0.1:${options.port}`,`localhost:${options.port}`,`[::1]:${options.port}`].includes(req.headers.host??'') && ['/api/health','/api/ready'].includes((req.url??'').split('?')[0]))) {
    res.writeHead(404,{'Cache-Control':'private, no-store'}); res.end(); return;
  }
  if(holdingRoutingEnabled(environment)&&!holdingHostForProfile(req.headers.host,profile)&&!appForHost(req.headers.host??'',environment,profile)&&
    !['console-dev-erpx.jesadakorn.com','dev-erpx.jesadakorn.com',`127.0.0.1:${options.port}`,`localhost:${options.port}`,`[::1]:${options.port}`].includes(req.headers.host??'')){
    res.writeHead(404,{'Cache-Control':'private, no-store','Content-Type':'text/plain; charset=utf-8'});res.end('Not Found\n');return;
  }
  if (unregisteredDevelopmentProductHost(req.headers.host,environment,originProfile())) {
    res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "private, no-store" });
    res.end("Not Found\n"); return;
  }
  try{
    const retired=consoleRetirementResult({host:retirementHost(req.headers.host),method:req.method??'GET',url:req.url??'/',accept:req.headers.accept},environment);
    if(retired){settings();res.writeHead(retired.status,retired.headers);res.end(retired.body);return;}
  }catch(error){failed(res,error);return;}
  const nativeBase = nativeApiBase(environment);
  const assetsBridgeEnabled = environment.ERPX_DEV_BRIDGE_ASSETS === "enabled";
  const legalBridgeEnabled = environment.ERPX_DEV_BRIDGE_LEGAL === "enabled";
  const customerPortalBridgeEnabled = environment.ERPX_DEV_BRIDGE_CUSTOMER_PORTAL === "enabled";
  const projectsBridgeEnabled = environment.ERPX_DEV_BRIDGE_PROJECTS === "enabled";
  const financeReportsCompanyBridgeEnabled = environment.ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY === "enabled";
  const financeSalesReceiptBridgeEnabled = environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT === "enabled";
  const financeSalesReceiptAnyHoldingBridgeEnabled = environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_ANY_HOLDING === "enabled";
  const financeSalesReceiptListBridgeEnabled = environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST === "enabled";
  const marketingLandingBridgeEnabled = environment.ERPX_DEV_BRIDGE_MARKETING_LANDING === "enabled";
  const requestUrl = req.url ?? "/";
  if (nativeBase && readinessPath(requestUrl)) {
    try { target(req); } catch (error) { failed(res, error); return; }
    await proxyOperatorReadiness(nativeBase, req.method, res);
    return;
  }
  const pmsRecordSlug = pmsRecordPathSlug(requestUrl);
  const hostHeaderCount = req.rawHeaders.filter((value, index) => index % 2 === 0 && value.toLowerCase() === "host").length;
  if (pmsRecordSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== pmsRecordSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const supportSlug = supportPathSlug(requestUrl);
  if (supportSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== supportSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const assetsRegisterSlug = assetsBridgeEnabled ? assetsRegisterPathSlug(requestUrl) : null;
  if (assetsRegisterSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== assetsRegisterSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const legalRecordSlug = legalBridgeEnabled ? legalRecordPathSlug(requestUrl) : null;
  if (legalRecordSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== legalRecordSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const customerPortalSlug = customerPortalBridgeEnabled ? customerPortalPathSlug(requestUrl) : null;
  if (customerPortalSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== customerPortalSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const projectsPageSlug = projectsBridgeEnabled ? projectsPagePathSlug(requestUrl) : null;
  if (projectsPageSlug !== null && (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== projectsPageSlug)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const accountCanonicalLocation = accountRecoveryCanonicalLocation(requestUrl, accountDevelopmentOrigin(profile));
  if (accountCanonicalLocation && req.headers.host === new URL(accountDevelopmentOrigin(profile)).host) {
    if (hostHeaderCount !== 1) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (req.method !== "GET" && req.method !== "HEAD") {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    res.writeHead(303, { Location: accountCanonicalLocation, "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer" });
    res.end();
    return;
  }
  const accountLoginUrl = accountLoginBundleUrl(requestUrl);
  if (accountLoginUrl && req.headers.host === new URL(accountDevelopmentOrigin(profile)).host) {
    if (hostHeaderCount !== 1) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!nativeBase) { nativeApiError(res, 503, "NATIVE_ACCOUNT_LOGIN_UNAVAILABLE", "The native account login page is unavailable."); return; }
    await proxyShellBundle({ base: nativeBase, req, res, url: accountLoginUrl }).catch(error => failed(res, error));
    return;
  }
  if (isShellBundlePath(requestUrl)
    || isPmsRecordShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug)
    || isSupportShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug)
    || (assetsBridgeEnabled && isAssetsRegisterShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug))
    || (legalBridgeEnabled && isLegalRecordShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug))
    || (customerPortalBridgeEnabled && isCustomerPortalShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug))
    || (projectsBridgeEnabled && isProjectsPageShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug))) {
    const loopbackHost = [`127.0.0.1:${options.port}`, `localhost:${options.port}`, `[::1]:${options.port}`].includes(req.headers.host ?? "");
    const allowed = !!holdingHostForProfile(req.headers.host, profile) || !!appForHost(req.headers.host ?? "", environment, profile) || loopbackHost;
    if (!allowed) { nativeApiError(res, 404, "NOT_FOUND", "Not found."); return; }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!nativeBase) { nativeApiError(res, 503, "NATIVE_SHELL_BUNDLE_UNAVAILABLE", "The native shell bundle is unavailable."); return; }
    await proxyShellBundle({ base: nativeBase, req, res, url: requestUrl }).catch(error => failed(res, error));
    return;
  }
  if (edgeSsoDelegated(environment, req.headers.host, req.method, requestUrl)) {
    await proxyEdgeSso({ base: edgeBase, req, res }).catch(error => failed(res, error));
    return;
  }
  const reportsRoute = financeReportsCompanyRoute({ url: requestUrl, holdingSlug: holdingHostForProfile(req.headers.host, profile)?.holdingSlug, env: environment });
  if (reportsRoute) {
    if (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== reportsRoute.holdingSlug) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!financeReportsEdgeBase) { nativeApiError(res, 503, "NATIVE_FINANCE_REPORTS_COMPANY_UNAVAILABLE", "The native finance reports company page is unavailable."); return; }
    await proxyShellBundle({ base: financeReportsEdgeBase, req, res, url: reportsRoute.url }).catch(error => failed(res, error));
    return;
  }
  if (financeReportsCompanyBridgeEnabled && (financeReportsCompanyPageSlug(requestUrl) !== null || isFinanceReportsCompanyShortPath(requestUrl))) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  if (financeSalesReceiptBridgeEnabled && financeSalesReceiptPagePath(requestUrl)) {
    if (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== 'acme') {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!financeSalesReceiptEdgeBase) { nativeApiError(res, 503, "NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE", "The native finance sales receipt page is unavailable."); return; }
    await proxyShellBundle({ base: financeSalesReceiptEdgeBase, req, res, url: requestUrl }).catch(error => failed(res, error));
    return;
  }
  const financeSalesReceiptAnyHoldingSlug = financeSalesReceiptAnyHoldingBridgeEnabled ? financeSalesReceiptSlug(requestUrl) : null;
  if (financeSalesReceiptAnyHoldingSlug !== null) {
    if (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== financeSalesReceiptAnyHoldingSlug) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!financeSalesReceiptEdgeBase) { nativeApiError(res, 503, "NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE", "The native finance sales receipt page is unavailable."); return; }
    await proxyShellBundle({ base: financeSalesReceiptEdgeBase, req, res, url: requestUrl }).catch(error => failed(res, error));
    return;
  }
  const receiptListRoute = financeSalesReceiptListRoute({ url: requestUrl, holdingSlug: holdingHostForProfile(req.headers.host, profile)?.holdingSlug, env: financeSalesReceiptListBridgeEnabled || financeSalesReceiptAnyHoldingBridgeEnabled ? { ...environment, ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "enabled" } : environment });
  if (receiptListRoute && (financeSalesReceiptListBridgeEnabled || receiptListRoute.alias === 'scoped')) {
    if (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== receiptListRoute.holdingSlug) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!financeSalesReceiptEdgeBase) { nativeApiError(res, 503, "NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE", "The native finance sales receipt page is unavailable."); return; }
    await proxyShellBundle({ base: financeSalesReceiptEdgeBase, req, res, url: receiptListRoute.url }).catch(error => failed(res, error));
    return;
  }
  if ((financeSalesReceiptListBridgeEnabled && (financeSalesReceiptListSlug(requestUrl) !== null || isFinanceSalesReceiptListShortPath(requestUrl))) || (financeSalesReceiptAnyHoldingBridgeEnabled && financeSalesReceiptListSlug(requestUrl) !== null)) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
  }
  const marketingLandingSlug = marketingLandingBridgeEnabled ? marketingLandingPageSlug(requestUrl) : null;
  if (marketingLandingSlug !== null) {
    if (hostHeaderCount !== 1 || holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== marketingLandingSlug) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found."); return;
    }
    if (respondToShellBundleMethod(res, req.method)) return;
    if (!marketingLandingEdgeBase) { nativeApiError(res, 503, "NATIVE_MARKETING_LANDING_UNAVAILABLE", "The native marketing landing page is unavailable."); return; }
    await proxyShellBundle({ base: marketingLandingEdgeBase, req, res, url: requestUrl }).catch(error => failed(res, error));
    return;
  }
  const accountRoute = accountGatewayRoute(requestUrl, environment);
  const holdingPlatformAuthWrite = accountRoute === 'auth-write' && !!nativeBase
    && req.headers.host !== new URL(accountDevelopmentOrigin(profile)).host
    && !!holdingHostForProfile(req.headers.host, profile)
    && nativeApiPath(environment, requestUrl, req.headers.host, req.method);
  if (accountRoute && !holdingPlatformAuthWrite) {
    const accountOrigin = accountDevelopmentOrigin(profile);
    const transport = accountNativeTransportOptions(environment.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG, accountOrigin,
      activeHoldingHosts(profile).map(entry => `https://${entry.hostname}`));
    const ssoClientOrigins = accountSsoRoute(requestUrl) === 'sso-client'
      ? transport.allowedOrigins.filter(origin => {
          const host = new URL(origin).host;
          const app = appForHost(host, environment, profile);
          return !!holdingHostForProfile(host, profile) || !!app && app.id !== 'account';
        })
      : [];
    await proxyNativeAccount({
      base: nativeBase, accountOrigin, ...transport, ssoClientOrigins, req, res,
    }).catch(error => failed(res, error));
    return;
  }
  const transport = /^\/__erpx\/([^/]+)(\/api\/[^?]*(?:\?.*)?)$/.exec(requestUrl);
  const holding = holdingRoutingEnabled(environment) ? holdingHostForHost(req.headers.host) : undefined;
  const preference = shellPreferenceRoute(requestUrl);
  if (preference) {
    const app = holding ? undefined : appForHost(req.headers.host ?? '', environment, originProfile());
    const allowed = holding
      ? !preference.app || preference.app !== 'account' && settings().activeApps.some(id => id === preference.app)
      : app && (!preference.app || preference.app === app.id) && !(app.id === 'account' && preference.kind === 'workspace');
    if (!allowed) {
      nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      return;
    }
    if (respondToShellPreferenceMethod(res, req.method, preference.kind, app?.id === 'pos' || app?.id === 'pms')) return;
    if (!nativeBase) {
      nativeApiError(res, 503, 'NATIVE_PREFERENCES_UNAVAILABLE', 'The native preference service is unavailable.');
      return;
    }
    await proxyNativeApi({base:nativeBase, environment, req, res, url:preference.url, shellPreference:preference.kind})
      .catch(error => failed(res, error));
    return;
  }
  const appUrl = transport && holding ? transport[2]! : requestUrl;
  const publicMarketing = (req.method === "GET" || req.method === "POST") ? marketingPublicRoute(appUrl) : undefined;
  if (publicMarketing) {
    const loopbackHost = [`127.0.0.1:${options.port}`, `localhost:${options.port}`, `[::1]:${options.port}`].includes(req.headers.host ?? "");
    let formsApp = transport?.[1] === "forms" || appForHost(req.headers.host ?? "", environment, profile)?.id === "forms";
    if (!formsApp && holding && !loopbackHost) {
      try { formsApp = target(req) === "forms"; } catch { formsApp = false; }
    }
    if (loopbackHost || formsApp) {
      const registered = activeHoldingHosts(profile).find(entry => entry.holdingSlug === publicMarketing.slug);
      const arrivingHost = req.headers.host ?? "";
      const arrivingOrigin = environment.ERPX_PUBLIC_ORIGIN ?? `${loopbackHost ? "http" : "https"}://${arrivingHost}`;
      try {
        await proxyNativeMarketingPublic({ base: nativeBase, req, res, route: publicMarketing,
          host: registered?.hostname, arrivingOrigin, versioned: formsApp });
      } catch (error) { failed(res, error); }
      return;
    }
  }
  const portalUrl = transport?.[2] ?? requestUrl;
  const portalFileSlug = portalTicketFilePreviewSlug(portalUrl);
  if (portalFileSlug) {
    if (holding?.holdingSlug !== portalFileSlug || (transport && transport[1] !== 'portal')) {
      return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
    }
    if (req.method !== 'GET') {
      res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not found');
      return;
    }
    if (!nativeBase) return nativePortalTicketUnavailable(res);
    await proxyNativeApi({ base: nativeBase, environment, req, res, url: portalUrl,
      portalTicketAcknowledgement: true }).catch(error => failed(res, error));
    return;
  }
  const portalSlug = portalTicketAcknowledgementSlug(portalUrl);
  if (portalSlug) {
    if (holding?.holdingSlug !== portalSlug || (transport && transport[1] !== 'portal')) {
      return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
    }
    if (req.method !== 'POST') {
      res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not found');
      return;
    }
    if (!nativeBase) return nativePortalTicketUnavailable(res);
    await proxyNativeApi({ base: nativeBase, environment, req, res, url: portalUrl,
      portalTicketAcknowledgement: true }).catch(error => failed(res, error));
    return;
  }
  const branding = holdingBrandingBrowserRoute(transport?.[2] ?? requestUrl);
  if (branding) {
    if (branding.privateAlias || holding?.holdingSlug !== branding.holdingSlug ||
        (transport && transport[1] !== "admin")) {
      return nativeApiError(res, 404, "NOT_FOUND", "Not found.");
    }
    if (respondToBrandingBrowserMethod(res, req.method)) return;
    if (!nativeBase) return nativeBrandingBrowserUnavailable(res, req.method);
    await proxyNativeApi({base: nativeBase, environment, req, res, url: branding.url,
      workspace: branding.workspace, brandingBrowser: true}).catch(error => failed(res, error));
    return;
  }
  const read = directHoldingResourceRoute(transport?.[2] ?? requestUrl, req.method);
  const assetsNativeRead = !!read && read.resource === "assets" && !!nativeBase
    && req.headers.host !== new URL(accountDevelopmentOrigin(profile)).host
    && !!holdingHostForProfile(req.headers.host, profile)
    && holding?.holdingSlug === read.holdingSlug
    && (transport?.[2] ?? requestUrl).split('?')[0] === `/api/v1/holdings/${read.holdingSlug}/assets`
    && nativeApiPath(environment, transport?.[2] ?? requestUrl, req.headers.host, req.method);
  if (read && !assetsNativeRead) {
    if (holding?.holdingSlug !== read.holdingSlug ||
        (transport && !directHoldingResourceAppAllowed(read.resource, transport[1]!))) {
      res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not found');
      return;
    }
    if (respondToDirectHoldingResourceMethod(res, req.method, read.resource)) return;
    if (read.resource === 'staff-work' && read.missing)
      return nativeApiError(res, 404, 'NOT_FOUND', 'Task resource not found.');
    if (!nativeBase) return nativeHoldingRouteUnavailable(res, read.resource);
    await proxyNativeApi({ base: nativeBase, environment, req, res, url: read.url,
      workspace: read.workspace, directHoldingResource: read.resource }).catch(error => failed(res, error));
    return;
  }
  if (isPlatformBillingForecastPath(appUrl)) {
    if (req.headers.host !== "admin.jesadakorn.com" || (transport && transport[1] !== "admin")) {
      nativeApiError(res, 404, "NOT_FOUND", "Not found.");
      return;
    }
    if (!nativeBase) {
      nativeApiError(res, 503, "NATIVE_BILLING_UNAVAILABLE", "The native Billing forecast is not configured.");
      return;
    }
    await proxyNativeApi({ base: nativeBase, environment, req, res, url: appUrl })
      .catch(error => failed(res, error));
    return;
  }
  const scoped = holding && normalizeHoldingNativePath(appUrl, holding.holdingSlug);
  const handover = holding && scoped && isHoldingHandoverAckPath(scoped.url, holding.holdingSlug);
  const socialAction = holding && scoped && isHoldingSocialActionPath(scoped.url, holding.holdingSlug);
  if ((handover || socialAction) && transport && transport[1] !== 'apps') {
    nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
    return;
  }
  if (holding && scoped && isHoldingGuidedIntakePath(scoped.url, holding.holdingSlug)) {
    if (transport && !holdingSharedWriteAppAllowed(transport[1]!))
      return nativeApiError(res, 404, "NOT_FOUND", "Not found.");
    if (respondToHoldingQualityMethod(res, req.method)) return;
  }
  if (holding && scoped && isHoldingMemberProfilePath(scoped.url, holding.holdingSlug)) {
    if (transport && !holdingSharedWriteAppAllowed(transport[1]!))
      return nativeApiError(res, 404, "NOT_FOUND", "Not found.");
    if (respondToHoldingWriteMethod(res, req.method, "PATCH")) return;
  }
  if (socialAction && respondToHoldingWriteMethod(res, req.method, "PUT")) return;
  if (holding && scoped && (isHoldingQualityPath(scoped.url, holding.holdingSlug) ||
      isHoldingAssignmentSelectionPath(scoped.url, holding.holdingSlug) || handover) &&
      !["GET", "HEAD", "POST"].includes(req.method ?? "")) {
    try {
      if ((appUrl === requestUrl || target(req) === transport?.[1]) &&
          respondToHoldingQualityMethod(res, req.method)) return;
    } catch (error) { failed(res, error); return; }
  }
  if (holding && scoped && (isHoldingCompanySelectionPath(scoped.url, holding.holdingSlug) ||
      isHoldingRequestPreviewPath(scoped.url, holding.holdingSlug)) && req.method !== 'POST') {
    try {
      if (appUrl !== requestUrl && target(req) !== transport?.[1]) throw new Error('HOLDING_ROUTE_NOT_FOUND');
      if (respondToPostOnlyMethod(res, req.method)) return;
    } catch (error) { failed(res, error); return; }
  }
  const cutover = holding && scoped && holdingNativeCutoverPath(scoped.url, holding.holdingSlug, req.method);
  if (holding && scoped && isHoldingSupplierBillPolicyPath(scoped.url, holding.holdingSlug)) {
    const nativeRead = !!nativeBase && nativeApiPath(environment, appUrl, req.headers.host, req.method);
    const useLegacyMethods = supplierBillPolicyUsesLegacyMethods(req.method, nativeRead);
    if ((cutover === "supplier-bill-policy" || useLegacyMethods) && transport && transport[1] !== "supply") {
      nativeApiError(res, 404, "NOT_FOUND", "Not found.");
      return;
    }
    if (useLegacyMethods) return respondToSupplierBillPolicyMethod(res, req.method);
  }
  const priceListWorkspaceNativeRead = cutover === "native-private-read" && !!nativeBase
    && req.headers.host !== new URL(accountDevelopmentOrigin(profile)).host
    && !!holdingHostForProfile(req.headers.host, profile)
    && !!scoped && !!holding
    && scoped.url.split('?')[0] === `/api/v1/holdings/${holding.holdingSlug}/sales/price-list-workspace`
    && nativeApiPath(environment, scoped.url, req.headers.host, req.method);
  if (cutover === "native-private-read" && !priceListWorkspaceNativeRead) {
    nativeApiError(res, 404, "NOT_FOUND", "Not found.");
    return;
  }
  const providerContextBase = (() => {
    const raw = environment.ERPX_DEV_PROVIDER_CONTEXT_API;
    if (!raw) return undefined;
    try {
      const url = new URL(raw);
      return url.protocol === 'http:' && ['127.0.0.1', 'localhost'].includes(url.hostname) && url.pathname === '/' && !url.search ? url : undefined;
    } catch { return undefined; }
  })();
  const accountProfileBase = (() => {
    const raw = environment.ERPX_DEV_ACCOUNT_PROFILE_API;
    if (!raw) return undefined;
    try {
      const url = new URL(raw);
      return url.protocol === 'http:' && ['127.0.0.1', 'localhost'].includes(url.hostname) && url.pathname === '/' && !url.search ? url : undefined;
    } catch { return undefined; }
  })();
  if ((providerContextBase && req.headers.host === 'admin.jesadakorn.com'
      && appUrl.split('?')[0] === '/api/v1/platform/context')
      || (accountProfileBase && req.headers.host === 'account-dev-erpx.jesadakorn.com'
      && appUrl.split('?')[0] === '/api/v1/account/profile')) {
    try { await proxyNativeApi({ base: accountProfileBase ?? providerContextBase!, environment, req, res, url: appUrl }); }
    catch (error) { failed(res, error); }
    return;
  }
  const nativeUrl = cutover && scoped ? scoped.url : appUrl;
  if (cutover || (nativeBase && nativeApiPath(environment, nativeUrl, req.headers.host, req.method))) {
    try {
      if (holding && !holdingPathMatches(holding.holdingSlug, nativeUrl.split('?')[0]!)) throw new Error('HOLDING_ROUTE_NOT_FOUND');
      if (appUrl !== requestUrl && target(req) !== transport?.[1]) throw new Error('HOLDING_ROUTE_NOT_FOUND');
      if (!nativeBase) {
        if (cutover === "routine-templates" || cutover === "routine-schedules") nativeApiError(res, 503, "NATIVE_ROUTINES_UNAVAILABLE", "The native Operations routine read is unavailable.");
        else if (cutover === "routine-command") nativeApiError(res, 503, "NATIVE_ROUTINES_UNAVAILABLE", "The native Operations routine command is unavailable.");
        else if (cutover === "assignment-selection") nativeApiError(res, 503, "NATIVE_ASSIGNMENTS_UNAVAILABLE", "The native assignment selection service is unavailable.");
        else if (cutover === "request-preview") nativeRequestPreviewUnavailable(res);
        else if (cutover === "member-profile") nativeMemberProfileUnavailable(res);
        else if (cutover === "member-profile-view") nativeMemberProfileUnavailable(res);
        else if (cutover === "guided-intake") nativeGuidedIntakeUnavailable(res);
        else if (cutover === "handover-ack") nativeHandoverAckUnavailable(res);
        else if (cutover === "supplier-bill-policy") nativeSupplierBillPolicyUnavailable(res);
        else if (cutover === "company-selection") nativeApiError(res, 503, "NATIVE_COMPANY_SELECTION_UNAVAILABLE", "The native Company selection service is unavailable.");
        else if (cutover === "plugins") nativeApiError(res, 503, "PLUGINS_UNAVAILABLE", "The native plugin catalogue is unavailable.");
        else if (cutover === "social") nativeApiError(res, 503, "NATIVE_SOCIAL_UNAVAILABLE", "The native Feed is unavailable.");
        else if (cutover === "quotation-summary") nativeApiError(res, 503, "SALES_UNAVAILABLE", "The quotation count is unavailable.");
        else if (cutover === "commerce-order-transition") nativeApiError(res, 503, "NATIVE_COMMERCE_ORDER_UNAVAILABLE", "The native Commerce order service is unavailable.");
        else if (cutover === "commerce-order-reservations") nativeApiError(res, 503, "NATIVE_COMMERCE_ORDER_UNAVAILABLE", "The native Commerce order service is unavailable.");
        else if (cutover === "commerce-sales-service-products") nativeApiError(res, 503, "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE", "The Sales service product catalogue is unavailable.");
        else if (cutover === "commerce-posting-setup") nativeApiError(res, 503, "COMMERCE_POSTING_SETUP_UNAVAILABLE", "The Commerce posting setup is unavailable.");
        else if (cutover === "manufacturing-posting-setup") nativeApiError(res, 503, "MANUFACTURING_POSTING_SETUP_UNAVAILABLE", "The Manufacturing posting setup is unavailable.");
        else if (cutover === "navigation-command") nativeApiError(res, 503, "NATIVE_WORK_NAVIGATION_UNAVAILABLE", "The native Work navigation is unavailable.");
        else if (cutover === "crm-command") nativeApiError(res, 503, "NATIVE_CRM_UNAVAILABLE", "The native CRM service is unavailable.");
        else if (cutover === "quality-read" || cutover === "quality-command" || cutover === "quality-missing") nativeQualityUnavailable(res);
        else nativeApiError(res, 503, "NATIVE_RECORD_REGISTRY_UNAVAILABLE", "The native Records registry is unavailable.");
      } else {
        await proxyNativeApi({ base: nativeBase, environment, req, res, url: nativeUrl, workspace: cutover && scoped ? scoped.workspace : undefined,
          contextGuard: cutover === "social" || cutover === "plugins" || cutover === "navigation-command" || cutover === "quotation-summary" || cutover === "commerce-order-transition" || cutover === "commerce-order-reservations" || cutover === "commerce-sales-service-products" || cutover === "commerce-posting-setup" || cutover === "manufacturing-posting-setup" || cutover === "request-preview" || cutover === "handover-ack" || cutover === "supplier-bill-policy" || cutover === "guided-intake" || cutover === "member-profile" || cutover === "member-profile-view" || cutover === "crm-command" ? cutover : undefined,
          requiresSession: (cutover === "routine-templates" || cutover === "routine-schedules") && ["GET", "HEAD"].includes(req.method ?? ""),
          recordAction: cutover === "record-action", routineCommand: cutover === "routine-command", qualityRead: cutover === "quality-read", qualityCommand: cutover === "quality-command", qualityMissing: cutover === "quality-missing" });
      }
    } catch (error) { failed(res, error); }
    return;
  }
  // A temporary host-only routing preference lets the normal browser review a
  // candidate app before its public host mapping changes. It grants no access.
  const previewPath = (req.url ?? "").split("?")[0];
  if (previewPath.startsWith("/.erpx-dev/preview/")) {
    const token=previewPath.slice("/.erpx-dev/preview/".length), clear=token==="clear";
    if (options.preview===false || req.method!=="GET" || !appForHost(req.headers.host ?? "",environment,originProfile()) || !clear && (!/^[a-f0-9]{48}$/.test(token) || !timingSafeEqual(Buffer.from(token),Buffer.from(preview)))) { res.writeHead(404,{"Cache-Control":"no-store"});res.end();return; }
    res.writeHead(303,{Location:"/","Cache-Control":"private, no-store","Referrer-Policy":"no-referrer",
      "Set-Cookie":`__Host-erpx-dev-preview=${clear ? "" : preview}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=${clear ? 0 : 3600}`});res.end();return;
  }
  let app: RunningApp | undefined, releaseDemand:(()=>void)|undefined;
  try {
    const id=target(req);releaseDemand=holdDemand(id);
    app = await ensure(id); if (req.destroyed) return;
    app.requests++;releaseDemand(); if(!["/api/health","/api/ready"].includes((req.url??"").split("?")[0]))app.servedRequest=true; app.lastUsed = Date.now(); const selected = app;
    let finished = false; const finish = () => { if (!finished) { finished = true; selected.requests--; selected.lastUsed = Date.now(); } };
    res.once("finish", finish); res.once("close", finish);
    // A failed upstream is never retried: this stream may be a business mutation.
    const headers = { ...req.headers }; delete headers["x-erpx-workspace-preview"];
    if (contributorExactOrigin(req.headers.host)) { delete headers["forwarded"]; delete headers["x-forwarded-for"]; delete headers["x-forwarded-server"]; delete headers["x-original-host"]; delete headers["x-original-proto"]; headers["x-forwarded-host"] = req.headers.host; headers["x-forwarded-port"] = "3443"; headers["x-forwarded-proto"] = "https"; }
    const transportPrefix=`/__erpx/${id}`;
    const holdingWorker=holdingRoutingEnabled(environment)&&!!holdingHostForHost(req.headers.host)&&(req.url??'').split('?')[0]===transportPrefix+'/erpx-push-sw.js';
    const upstreamPath=holdingRoutingEnabled(environment)&&holdingHostForHost(req.headers.host)&&((req.url??'').startsWith(transportPrefix+'/api/')||holdingWorker)?req.url!.slice(transportPrefix.length):req.url;
    const upstream = httpRequest({ host: "127.0.0.1", port: app.port, method: req.method, path: upstreamPath, headers }, response => {
      if(holdingWorker&&response.statusCode===200)response.headers['service-worker-allowed']='/';
      if(holdingRoutingEnabled(environment)&&response.headers.location)response.headers.location=holdingGatewayLocation(req.headers.host??'',req.url??'/',response.headers.location,id);
      res.writeHead(response.statusCode ?? 502, response.statusMessage, response.headers); response.pipe(res);
      response.once("error", error => failed(res, error));
    });
    req.once("aborted", () => upstream.destroy()); upstream.once("error", error => failed(res, error));
    res.once("close", () => { if (!res.writableFinished) upstream.destroy(); }); req.pipe(upstream);
  } catch (error) { failed(res, error); } finally {releaseDemand?.();}
});
server.on("upgrade", async (req, downstream, head) => {
  if (contributorOriginProfile() && !contributorExactOrigin(req.headers.host)) {
    downstream.end('HTTP/1.1 404 Not Found\r\nConnection: close\r\nCache-Control: private, no-store\r\nContent-Length: 0\r\n\r\n'); return;
  }
  const contributorOrigin = contributorExactOrigin(req.headers.host);
  if (contributorOrigin && req.headers.origin !== contributorOrigin) {
    downstream.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\nCache-Control: private, no-store\r\nContent-Length: 0\r\n\r\n'); return;
  }
  if(holdingRoutingEnabled(environment)&&!holdingHostForHost(req.headers.host)&&!appForHost(req.headers.host??'',environment,originProfile())&&
    !['console-dev-erpx.jesadakorn.com','dev-erpx.jesadakorn.com',`127.0.0.1:${options.port}`,`localhost:${options.port}`,`[::1]:${options.port}`].includes(req.headers.host??'')){
    downstream.end('HTTP/1.1 404 Not Found\r\nConnection: close\r\nCache-Control: private, no-store\r\nContent-Length: 0\r\n\r\n');return;
  }
  if (unregisteredDevelopmentProductHost(req.headers.host,environment,originProfile())) {
    downstream.end("HTTP/1.1 404 Not Found\r\nConnection: close\r\nCache-Control: private, no-store\r\nContent-Length: 0\r\n\r\n"); return;
  }
  let releaseDemand:(()=>void)|undefined, releaseHandshake:(()=>void)|undefined;
  const waiting=new PassThrough({highWaterMark:64*1024});
  downstream.once('error',()=>downstream.destroy());downstream.once('end',()=>downstream.destroy());
  downstream.once('close',()=>{releaseDemand?.();releaseHandshake?.();waiting.destroy();});
  waiting.once('error',()=>downstream.destroy());downstream.pipe(waiting);
  try {
    // Health exceptions apply to HTTP reads; retired origins never upgrade.
    if(consoleRetirementResult({host:retirementHost(req.headers.host),method:req.method??'GET',url:'/',accept:req.headers.accept},environment)){
      settings();downstream.unpipe(waiting);waiting.destroy();downstream.end('HTTP/1.1 404 Not Found\r\nConnection: close\r\nCache-Control: private, no-store\r\nContent-Length: 0\r\n\r\n');return;
    }
    const id=target(req);releaseDemand=holdDemand(id);
    const app = await ensure(id);if(downstream.destroyed)return;app.requests++;releaseDemand();app.servedRequest=true; app.lastUsed = Date.now();
    let finished=false;releaseHandshake=()=>{if(finished)return;finished=true;app.requests--;app.lastUsed=Date.now();};
    downstream.once('close',()=>releaseHandshake?.());
    const headers = { ...req.headers }; delete headers["x-erpx-workspace-preview"];
    if (contributorExactOrigin(req.headers.host)) { delete headers["forwarded"]; delete headers["x-forwarded-for"]; delete headers["x-forwarded-server"]; delete headers["x-original-host"]; delete headers["x-original-proto"]; headers["x-forwarded-host"] = req.headers.host; headers["x-forwarded-port"] = "3443"; headers["x-forwarded-proto"] = "https"; }
    const upstream = httpRequest({ host: "127.0.0.1", port: app.port, path: req.url, method: req.method, headers });
    downstream.once('close',()=>upstream.destroy());
    upstream.once("upgrade", (response, socket, upstreamHead) => {
      if(downstream.destroyed){releaseHandshake?.();socket.destroy();return;}
      app.upgraded.add(downstream);releaseHandshake?.(); downstream.once("close", () => { app.upgraded.delete(downstream); socket.destroy(); }); socket.once("close", () => downstream.destroy());
      downstream.write(`HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\n` + response.rawHeaders.reduce((text, value, index, values) => index % 2 ? text : text + value + ": " + values[index + 1] + "\r\n", "") + "\r\n");
      if (upstreamHead.length) downstream.write(upstreamHead); if (head.length) socket.write(head);
      socket.pipe(downstream); waiting.pipe(socket); socket.once("error", () => downstream.destroy()); downstream.once("error", () => socket.destroy());
    });
    upstream.once("response", response => { response.once('end',()=>releaseHandshake?.());response.once('error',()=>{releaseHandshake?.();downstream.destroy();});downstream.write(`HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\nConnection: close\r\n\r\n`); response.pipe(downstream); });
    upstream.once("error", () => {releaseHandshake?.();downstream.destroy();}); upstream.end();
  } catch { releaseHandshake?.();downstream.end("HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n"); }finally{releaseDemand?.();}
});
const idle = setInterval(() => {
  let limit:number;
  try {limit=settings().idleMinutes*60_000;} catch(error) {
    // Invalid live settings reject requests; they must not crash the supervisor
    // or choose processes to stop using an unvalidated configuration.
    console.error(error instanceof Error?error.message:'INVALID_WORKSPACE_SETTINGS');return;
  }
  for (const app of running.values()) if (Date.now() - app.lastUsed > limit) stopApp(app);
}, 30_000); idle.unref();
let stopped:Promise<void>|undefined;
function stop() {
 if(stopped)return stopped;
 stopping=true;clearInterval(idle);
 const serverClosed=new Promise<void>(done=>server.close(()=>done()));
 for(const app of running.values())for(const socket of app.upgraded)socket.end();
 const appsClosed=new Promise<void>(done=>{
  const drain=setInterval(()=>{
   for(const app of running.values())stopApp(app);
   if(!running.size&&!starting.size){clearInterval(drain);leases();done();}
  },100);
  for(const app of running.values())stopApp(app);
 });
 stopped=Promise.all([serverClosed,appsClosed]).then(()=>{});return stopped;
}
await new Promise<void>((done,reject)=>{
 server.once("error",reject);
 server.listen(options.port,"127.0.0.1",()=>{server.off("error",reject);leases();done();});
});
server.on("error",error=>{console.error(error.message);void stop();});
for(const id of options.prewarm??[])void ensure(id).catch(error=>console.error(error.message));
return {server,close:stop,prewarm:async(id:string)=>{await ensure(id);},leasePath:resolve(logs,"leases.json")};
}
