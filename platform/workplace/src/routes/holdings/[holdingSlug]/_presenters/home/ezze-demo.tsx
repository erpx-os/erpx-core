import { Agent, request } from "node:http";
import { headers } from "next/headers";
import Image from "next/image";
import { nativeHoldingConfiguration } from "@erpx/platform-native-sdk/benefits";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import sushi from "../../../../../../../../fixtures/pos/images/ezze-salmon-wasaccio.jpg";
import { EzzeReport, type EzzeMetrics } from "./ezze-report";
import styles from "./ezze-demo.module.css";

// Native Ezze reads call the Executive endpoints directly (the fail-closed
// transport shared with the retained metric-sources client). The native
// backend owns the demo gate; configuration, transport or shape problems throw.
const ezzeReadsEnv = "ERPX_NATIVE_EXECUTIVE_READS_CONFIG";
function ezzeObject(value: unknown): value is Record<string, unknown> { return !!value && typeof value === "object" && !Array.isArray(value); }
function ezzeText(value: unknown): value is string { return typeof value === "string" && value.length > 0; }
function ezzeInteger(value: unknown): value is number { return typeof value === "number" && Number.isSafeInteger(value); }
function ezzeSameSet(left: readonly string[], right: unknown) { return Array.isArray(right) && right.every(ezzeText) && left.length === right.length && new Set(left).size === new Set(right).size && left.every(value => right.includes(value)); }
function ezzeFail(code: string): never { throw new Error(code); }
function ezzeConfiguration() {
  const raw = process.env[ezzeReadsEnv];
  if (!raw) ezzeFail("NATIVE_EXECUTIVE_READS_CONFIGURATION_REQUIRED");
  const profile = process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost" ? "contributor" : "public";
  try {
    return nativeHoldingConfiguration(raw, profile);
  } catch {
    return ezzeFail("NATIVE_EXECUTIVE_READS_CONFIGURATION_INVALID");
  }
}
async function ezzeRequestTarget(actor: WorkContext, method: "GET" | "POST", suffix: string, body?: string): Promise<{ status: number; body: unknown }> {
  const config = ezzeConfiguration();
  const incoming = await headers();
  const target = config.holdings.find(candidate => new URL(candidate.origin).host === incoming.get("host") && candidate.holdingId === actor.holdingId && candidate.holdingSlug === actor.holdingSlug);
  if (!target || !actor.authority || !actor.iam) ezzeFail("WORK_CONTEXT_CHANGED");
  const origin = incoming.get("origin");
  if (origin !== null && origin !== target.origin) ezzeFail("ORIGIN_FORBIDDEN");
  const record: Record<string, string> = {
    host: new URL(target.origin).host,
    accept: "application/json",
    "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
    "x-erpx-context-assignment": actor.assignmentId,
    "x-erpx-context-revision": String(actor.authority.revision),
    "x-erpx-context-assignment-version": String(actor.authority.assignmentVersion),
  };
  if (body !== undefined) record["content-type"] = "application/json";
  const cookie = incoming.get("cookie");
  if (cookie) {
    if (Buffer.byteLength(cookie) > 8192) ezzeFail("NATIVE_EXECUTIVE_READS_UNAVAILABLE");
    record.cookie = cookie;
  }
  if (origin) record.origin = origin;
  if (actor.scope.kind !== "holding" && actor.scope.branchSlug) record["x-erpx-workspace-branch"] = actor.scope.branchSlug;
  if (actor.scope.kind === "department") record["x-erpx-workspace-department"] = actor.scope.departmentSlug;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/executive/${suffix}`, config.privateBaseUrl);
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import("node:http").ProxyEnv });
    const outgoing = request(url, { method, agent, headers: record, signal: AbortSignal.timeout(config.timeoutMs), maxHeaderSize: 8192 }, incomingResponse => {
      const chunks: Buffer[] = [];
      let size = 0;
      incomingResponse.on("data", (chunk: Buffer) => {
        size += chunk.length;
        if (size > 2 * 1024 * 1024) outgoing.destroy(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
        chunks.push(chunk);
      });
      incomingResponse.on("end", () => {
        agent.destroy();
        let value: unknown = null;
        try {
          value = JSON.parse(Buffer.concat(chunks).toString("utf8")) as unknown;
        } catch {
          reject(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
          return;
        }
        resolve({ status: incomingResponse.statusCode ?? 502, body: value });
      });
      incomingResponse.on("error", error => { agent.destroy(); reject(error); });
    });
    outgoing.on("error", error => { agent.destroy(); reject(error.message === "NATIVE_EXECUTIVE_READS_UNAVAILABLE" ? error : new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE")); });
    outgoing.end(body);
  });
}
function ezzeVerifiedData(actor: WorkContext, body: unknown): unknown {
  if (!ezzeObject(body) || !ezzeObject(body.context) || !(ezzeObject(body.data) || Array.isArray(body.data))) ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  const c = body.context;
  const expected = {
    holdingId: actor.holdingId,
    userId: actor.userId,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    branchSlug: actor.scope.kind === "holding" ? null : actor.scope.branchSlug ?? null,
    departmentSlug: actor.scope.kind === "department" ? actor.scope.departmentSlug : null,
    assignmentId: actor.assignmentId,
    assignmentVersion: actor.authority?.assignmentVersion,
    revision: actor.authority?.revision,
    role: actor.role,
    assignmentScopeKind: actor.assignmentScope,
  };
  if (Object.entries(expected).some(([key, value]) => c[key] !== value) || !actor.iam || !ezzeSameSet(actor.modules, c.modules) || !ezzeSameSet(actor.iam.permissions, c.permissions) || !ezzeInteger(c.expiresAt) || c.expiresAt <= Date.now()) ezzeFail("WORK_CONTEXT_CHANGED");
  return body.data;
}
function ezzeErrorCode(body: unknown): string | undefined {
  return ezzeObject(body) && ezzeObject(body.error) && ezzeText(body.error.code) ? body.error.code : undefined;
}
const ezzeMetricFields = ["salesCount", "salesMinor", "staffCount", "receivableCount", "receivableMinor", "payableCount", "payableMinor", "updatedAt"] as const;
function validEzzeMetrics(value: unknown): value is EzzeMetrics {
  return ezzeObject(value) && ezzeMetricFields.every(field => ezzeInteger(value[field]));
}
export async function nativeEzzeMetrics(actor: WorkContext): Promise<EzzeMetrics> {
  const reply = await ezzeRequestTarget(actor, "GET", "ezze-demo/metrics");
  if (reply.status !== 200) {
    const code = ezzeErrorCode(reply.body);
    ezzeFail(code ?? "NATIVE_EXECUTIVE_READS_UNAVAILABLE");
  }
  const data = ezzeVerifiedData(actor, reply.body) as Record<string, unknown>;
  if (!validEzzeMetrics(data)) ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  return {
    salesCount: data.salesCount, salesMinor: data.salesMinor, staffCount: data.staffCount,
    receivableCount: data.receivableCount, receivableMinor: data.receivableMinor,
    payableCount: data.payableCount, payableMinor: data.payableMinor, updatedAt: data.updatedAt,
  };
}
type EzzeDocumentLine = {
  id: string; number: string; party: string; date: string;
  kind: "receivable" | "payable"; status: string; totalMinor: number;
  description: string; quantityMillis: number; unitPriceMinor: number; lineTotalMinor: number;
};
type EzzeDocument = { header: EzzeDocumentLine; lines: EzzeDocumentLine[] };
function validEzzeLine(value: unknown): value is EzzeDocumentLine {
  return ezzeObject(value) && ezzeText(value.id) && ezzeText(value.number) && ezzeText(value.party) && ezzeText(value.date)
    && (value.kind === "receivable" || value.kind === "payable") && ezzeText(value.status) && ezzeInteger(value.totalMinor)
    && ezzeText(value.description) && ezzeInteger(value.quantityMillis) && ezzeInteger(value.unitPriceMinor) && ezzeInteger(value.lineTotalMinor);
}
export async function nativeEzzeDocuments(actor: WorkContext): Promise<EzzeDocument[]> {
  const reply = await ezzeRequestTarget(actor, "GET", "ezze-demo/documents");
  if (reply.status !== 200) {
    const code = ezzeErrorCode(reply.body);
    ezzeFail(code ?? "NATIVE_EXECUTIVE_READS_UNAVAILABLE");
  }
  const data = ezzeVerifiedData(actor, reply.body);
  if (!Array.isArray(data) || data.length > 100 || !data.every(document => ezzeObject(document) && validEzzeLine(document.header)
    && Array.isArray(document.lines) && document.lines.length > 0 && document.lines.length <= 1000
    && document.lines.every(validEzzeLine))) ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  return data as EzzeDocument[];
}

export function EzzeFeedHeader() {
  return <header className={styles.banner}>
    <div className={styles.intro}>
      <p className={styles.kicker}>Ezze Sushi · Main</p>
      <h1>Restaurant feed</h1>
      <p>Updates from the kitchen, front of house, and finance.</p>
      <nav className={styles.links} aria-label="Ezze Sushi apps">
        <a className={styles.primary} href="/main/apps?view=executive">Executive report <span aria-hidden="true">↗</span></a>
        <a href="/main/people/people/directory/current">Staff directory</a>
        <a href="/main/finance">Finance</a>
      </nav>
    </div>
    <div className={styles.photo}>
      <Image src={sushi} alt="Salmon Wasaccio at Ezze Sushi" fill unoptimized priority sizes="(max-width: 720px) 100vw, 400px" />
    </div>
  </header>;
}

export function EzzeFeedRail({ metrics }: { metrics: EzzeMetrics }) {
  return <aside className={`${styles.rail} ${styles.card}`} aria-labelledby="ezze-operations-heading">
    <h2 id="ezze-operations-heading">Restaurant operations</h2>
    <a href="/main/apps?view=documents">
      <strong>Review example documents</strong>
      <span>{metrics.receivableCount + metrics.payableCount} drafts</span>
    </a>
    <a href="/main/people/people/directory/current">
      <strong>Main branch roster</strong>
      <span>{metrics.staffCount} active</span>
    </a>
    <a href="/main/apps/work">Open My work <span aria-hidden="true">↗</span></a>
  </aside>;
}

export function EzzeExecutivePage({ metrics }: { metrics: EzzeMetrics }) { return <EzzeReport initial={metrics} />; }

const usd = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });

export async function EzzeDocumentsPage({ actor }: { actor: WorkContext }) {
  const documents = await nativeEzzeDocuments(actor);
  return <main className={styles.report}>
    <a className={styles.back} href="/main/apps">← Back to feed</a>
    <header className={styles.reportHeader}>
      <div>
        <p className={styles.kicker}>Ezze Sushi · Finance</p>
        <h1>Example documents</h1>
      </div>
      <a className={styles.primary} href="/main/finance">Open Finance</a>
    </header>
    <div className={styles.documents}>
      {documents.map(({ header, lines }) => <details className={styles.card} key={header.id}>
        <summary>
          <div><strong>{header.number}</strong><span>{header.party}</span></div>
          <div><strong>{usd.format(header.totalMinor / 100)}</strong><span>{header.status.replaceAll("_", " ")}</span></div>
        </summary>
        <p className={styles.documentDate}>
          {header.kind === "receivable" ? "Customer invoice" : "Supplier bill"} · <time dateTime={header.date}>{header.date}</time>
        </p>
        <div className={styles.documentTable}>
          <table>
            <thead><tr><th scope="col">Item</th><th scope="col">Qty</th><th scope="col">Unit price</th><th scope="col">Amount</th></tr></thead>
            <tbody>{lines.map(line => <tr key={line.description}>
              <td>{line.description}</td><td>{line.quantityMillis / 1000}</td>
              <td>{usd.format(line.unitPriceMinor / 100)}</td><td>{usd.format(line.lineTotalMinor / 100)}</td>
            </tr>)}</tbody>
          </table>
        </div>
      </details>)}
      {!documents.length && <p>No example documents are available.</p>}
    </div>
  </main>;
}
