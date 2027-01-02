import { mapSpendingOrganization } from "./spending-organization";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { env } from "../runtime-env";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {saveExpense,transitionExpense,expenseUpdateSchema} from '@erpx/people-payroll-server/public/expenses';
import {getExpense} from '@erpx/people-payroll-server/public/expense-read';
import {saveExpenseAccounting} from '@erpx/people-payroll-server/public/expense-workflow';
import {request as httpRequest} from 'node:http';
import {nativeTestPasswordHash} from '../native-account-sso';
export const expenseDb = env.H001_DB,
  key = () => crypto.randomUUID();
export async function expenseFixture(mapped = true, withMoneyQuote = true, withFinancialReferences = true) {
  if (mapped && !withFinancialReferences) throw new Error("SPENDING_MAP_REQUIRES_FINANCIAL_REFERENCES");
  const f = await seedExpenseCompany(expenseDb, env.H001_FILES, withMoneyQuote, withFinancialReferences);
  if(mapped)await mapSpendingOrganization(f);
  const {
    db,
    company,
    branch,
    department,
    accountsDepartment,
    chart,
    period,
    accounts,
    claimant,
    head,
    tie,
    reviewer,
    manager,
    payer,
    owner,
    it,
    member,
    grant,
    attach,
  } = f;
  for (const [kind,step,user] of [["expense","department_approval",head.userId],["request","awaiting_approval",head.userId]]) {
    await db.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,branch_id,department_id,primary_user_id,created_by,reason,created_at) VALUES(?,?,?,?,?,?,?,?,?)").bind(company,kind,step,branch,department,user,owner.userId,"Fixture primary responsibility",Date.now()).run();
  }
  async function claim(who = claimant) {
    return String(
      (
        await saveExpense(
          who,
          null,
          expenseUpdateSchema.parse({
            expectedVersion: 1,
            expenseDate: "2026-09-01",
            merchant: "Supplier",
            receiptReference: key(),
            businessPurpose: "Travel to visit the customer",
            currency: "THB",
            amount: "100",
            tax: "7",
            categoryAccountId: accounts.expense,
          }),
          key(),
        )
      ).id,
    );
  }
  async function action(
    who: WorkContext,
    id: string,
    action: "submit" | "approve" | "reject" | "cancel",
  ) {
    const row = await getExpense(who, id);
    return transitionExpense(
      who,
      id,
      action,
      {
        expectedVersion: Number(row.version),
        reason: "Reviewed original evidence",
      },
      key(),
    );
  }
  async function throughAccounts(id: string) {
    await attach(id);
    await action(claimant, id, "submit");
    await action(head, id, "approve");
    const row = await getExpense(reviewer, id);
    await saveExpenseAccounting(
      reviewer,
      id,
      {
        expectedVersion: Number(row.version),
        categoryAccountId: accounts.expense,
        tax: "7",
        periodId: period,
        entryDate: "2026-09-02",
        note: "Documents verified",
      },
      key(),
    );
    await action(reviewer, id, "approve");
  }
  return {
    db,
    company,
    branch,
    department,
    accountsDepartment,
    chart,
    period,
    accounts,
    claimant,
    head,
    tie,
    reviewer,
    manager,
    payer,
    owner,
    it,
    member,
    grant,
    attach,
    claim,
    action,
    throughAccounts,
  };
}

export type NativeExpenseConfirmInput = { expectedVersion: number; date: string; amount: string; reference: string };
export type NativeExpenseConfirmResult = { id: string; draftId: string; paymentId?: string; version: number; outstandingMinor?: number };

const nativeExpenseHosts: Record<string, { slug: string; host: string }> = {
  h001: { slug: "acme", host: "acme.jesadakorn.com" },
  h002: { slug: "northstar", host: "northstar.jesadakorn.com" },
  h003: { slug: "erpx", host: "erpx-internal.jesadakorn.com" },
};
// Mirrors the verified-account fixture password in helpers/portal-account.ts.
const nativeExpensePassword = "Fictional-customer-preview-2026!";
type NativeExpenseSession = { base: string; host: string; jar: Map<string, string>; context: Record<string, string> };
const nativeExpenseSessions = new Map<string, Promise<NativeExpenseSession>>();

function nativeExpenseError(status: number, code: string, message: string) {
  const error = new Error(message) as Error & { status: number; code: string };
  error.status = status;
  error.code = code;
  return error;
}
function nativeExpenseTransport(): string {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG;
  const base = raw ? String((JSON.parse(raw) as { privateBaseUrl?: unknown }).privateBaseUrl ?? "") : "";
  if (!base) throw nativeExpenseError(503, "NATIVE_EXPENSE_CONFIRM_UNAVAILABLE", "The native expense confirm transport is unavailable in this suite.");
  return base;
}
function nativeCookieString(jar: Map<string, string>) {
  return [...jar].map(([name, value]) => `${name}=${value}`).join("; ");
}
function nativeCaptureCookies(setCookies: string[], jar: Map<string, string>) {
  for (const raw of setCookies) {
    const pair = raw.split(";")[0], eq = pair.indexOf("=");
    if (eq > 0) jar.set(pair.slice(0, eq).trim(), pair.slice(eq + 1).trim());
  }
}
async function nativeExpenseHttp(base: string, path: string, opts: { method?: string; host: string; origin: string; cookie?: string; headers?: Record<string, string>; body?: unknown; jar?: Map<string, string> }) {
  const target = new URL(path, base), payload = opts.body === undefined ? undefined : Buffer.from(JSON.stringify(opts.body));
  const headers: Record<string, string> = {
    host: opts.host, origin: opts.origin, accept: "application/json",
    ...(payload ? { "content-type": "application/json", "content-length": String(payload.length) } : {}),
    ...(opts.cookie ? { cookie: opts.cookie } : {}), ...opts.headers,
  };
  const response = await new Promise<{ status: number; raw: Buffer; setCookie: string[] }>((resolve, reject) => {
    const req = httpRequest({ host: target.hostname, port: Number(target.port), path: target.pathname + target.search, method: opts.method ?? "GET", headers }, res => {
      const chunks: Buffer[] = [];
      res.on("data", chunk => chunks.push(chunk as Buffer));
      res.on("end", () => resolve({ status: res.statusCode ?? 0, raw: Buffer.concat(chunks), setCookie: (res.headers["set-cookie"] ?? []).map(String) }));
    });
    req.once("error", reject);
    req.end(payload);
  });
  if (opts.jar) nativeCaptureCookies(response.setCookie, opts.jar);
  let json: { data?: unknown; error?: { code?: unknown; message?: unknown } } | null = null;
  try { json = JSON.parse(response.raw.toString()); } catch { /* surfaced by caller status handling */ }
  return { status: response.status, json };
}
function nativeContextFrom(facts: Record<string, unknown>): Record<string, string> {
  const text = (value: unknown) => (typeof value === "string" && value ? value : undefined);
  const context: Record<string, string> = {};
  const put = (name: string, value?: string) => { if (value) context[name] = value; };
  put("x-erpx-context-company", text(facts.companyId));
  put("x-erpx-context-holding", text(facts.holdingId));
  put("x-erpx-context-user", text(facts.userId));
  put("x-erpx-context-assignment", text(facts.assignmentId));
  if (typeof facts.revision === "number") context["x-erpx-context-revision"] = String(facts.revision);
  if (typeof facts.assignmentVersion === "number") context["x-erpx-context-assignment-version"] = String(facts.assignmentVersion);
  put("x-erpx-workspace-branch", text(facts.branchSlug));
  put("x-erpx-workspace-department", text(facts.departmentSlug));
  if (Array.isArray(facts.modules)) {
    const values = (facts.modules as unknown[]).filter((value): value is string => typeof value === "string" && Boolean(value));
    if (values.length) context["x-erpx-context-modules"] = values.join(",");
  }
  return context;
}
async function nativeExpenseSession(actor: WorkContext): Promise<NativeExpenseSession> {
  const cacheKey = `${actor.userId}:${actor.companyId}:${actor.holdingId}:${actor.assignmentId}`;
  let pending = nativeExpenseSessions.get(cacheKey);
  if (!pending) {
    pending = setupNativeExpenseSession(actor).catch(error => { nativeExpenseSessions.delete(cacheKey); throw error; });
    nativeExpenseSessions.set(cacheKey, pending);
  }
  return pending;
}
/** Real PDA session for fixture actors: sign-in plus SSO mint against the
 * spawned test API, with the company/assignment activated through the
 * native context endpoints. Returns the holding cookie and the minted
 * selection's revision/assignmentVersion so callers can enrich a
 * WorkContext from minted facts instead of inventing authority values.
 * Fails closed when the mint or its context facts are unavailable. */
export async function fixtureNativeSession(actor: WorkContext): Promise<{ cookie: string; host: string; revision: number; assignmentVersion: number; assignmentId: string; sessionId: string }> {
  const session = await nativeExpenseSession(actor);
  const cookie = nativeCookieString(new Map([...session.jar].filter(([name, value]) => name === '__Host-erpx-product' && value)));
  const revision = Number(session.context['x-erpx-context-revision']);
  const assignmentVersion = Number(session.context['x-erpx-context-assignment-version']);
  const assignmentId = session.context['x-erpx-context-assignment'];
  const holding = session.context['x-erpx-context-holding'];
  if (!cookie || !session.host || !Number.isSafeInteger(revision) || !Number.isSafeInteger(assignmentVersion)
    || assignmentId !== actor.assignmentId
    || session.context['x-erpx-context-user'] !== actor.userId
    || session.context['x-erpx-context-company'] !== actor.companyId
    || holding !== String(actor.holdingId)) {
    throw nativeExpenseError(503, "NATIVE_FIXTURE_SESSION_CONTEXT_FAILED", "The native fixture session context is unavailable or does not match the selected actor.");
  }
  const holdingDb = actor.holdingId === "h002" ? env.H002_DB : actor.holdingId === "h003" ? env.H003_DB : env.H001_DB;
  const sessionId = await holdingDb.prepare("SELECT session_id FROM active_work_contexts WHERE user_id=? AND company_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>? ORDER BY updated_at DESC LIMIT 1").bind(actor.userId, actor.companyId, assignmentId, revision, assignmentVersion, Date.now()).first<string>("session_id");
  if (!sessionId) {
    throw nativeExpenseError(503, "NATIVE_FIXTURE_SESSION_CONTEXT_FAILED", "The native fixture session context is unavailable or does not match the selected actor.");
  }
  return { cookie, host: session.host, revision, assignmentVersion, assignmentId, sessionId };
}
/** Full minted session facts (transport, host, cookie, signed-selection
 * context headers) for sibling native-read helpers such as the Inbox
 * page read. Same cache as the expense helpers. */
export async function fixtureNativeContext(actor: WorkContext): Promise<{ base: string; host: string; cookie: string; context: Record<string, string> }> {
  const session = await nativeExpenseSession(actor);
  return { base: session.base, host: session.host, cookie: nativeCookieString(session.jar), context: { ...session.context } };
}
export const fixtureNativeHttp = nativeExpenseHttp;
async function setupNativeExpenseSession(actor: WorkContext): Promise<NativeExpenseSession> {
  const base = nativeExpenseTransport();
  const target = nativeExpenseHosts[String(actor.holdingId)];
  if (!target) throw nativeExpenseError(409, "NATIVE_EXPENSE_CONFIRM_CONTEXT_FAILED", "The native fixture holding is unknown.");
  const origin = `https://${target.host}`, accountOrigin = "https://account-dev-erpx.jesadakorn.com";
  process.env.ERPX_ENVIRONMENT = "local";
  process.env.ERPX_PRODUCT_ENVIRONMENT = "development";
  process.env.ERPX_PRODUCT_ROUTING = "enabled";
  process.env.ERPX_PRODUCT_SSO = "enabled";
  const email = `${actor.userId}@example.test`, now = Date.now();
  await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?) ON CONFLICT DO NOTHING').bind(actor.userId, actor.name, email, now, now).run();
  await env.CONTROL_DB.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,issuer,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,\'local:credential\',?,?) ON CONFLICT DO NOTHING').bind(key(), actor.userId, actor.userId, await nativeTestPasswordHash(nativeExpensePassword), now, now).run();
  const { nativeAccountHttp } = await import("@erpx/identity-access-server/public/native-account-http");
  const { nativeTestSsoRequest } = await import("../native-account-sso");
  const request = (value: string, path: string, cookie = "", method = "GET", body?: unknown) => new Request(value + path, { method, headers: { host: new URL(value).host, origin: value, cookie, "content-type": "application/json" }, ...(body ? { body: JSON.stringify(body) } : {}) });
  const cookiesOf = (response: Response) => response.headers.getSetCookie().map(value => value.split(";")[0]).join("; ");
  const fail = (status: number, label: string) => nativeExpenseError(status || 503, "NATIVE_EXPENSE_CONFIRM_SSO_FAILED", `${label} failed: ${status}`);
  const signIn = await nativeAccountHttp(request(accountOrigin, "/api/auth/sign-in/email", "", "POST", { email, password: nativeExpensePassword }));
  if (signIn.status !== 200) throw fail(signIn.status, "Native expense confirm sign-in");
  const start = await nativeTestSsoRequest(request(origin, "/sso/start?next=%2F"), "start");
  if (start.status !== 303) throw fail(start.status, "Native expense confirm SSO start");
  const authorizeUrl = new URL(start.headers.get("location")!);
  const authorize = await nativeTestSsoRequest(request(accountOrigin, authorizeUrl.pathname + authorizeUrl.search, cookiesOf(signIn)), "authorize");
  if (authorize.status !== 303) throw fail(authorize.status, "Native expense confirm SSO authorize");
  const callbackUrl = new URL(authorize.headers.get("location")!);
  const callback = await nativeTestSsoRequest(request(origin, callbackUrl.pathname + callbackUrl.search, cookiesOf(start)), "callback");
  if (callback.status !== 303) throw fail(callback.status, "Native expense confirm SSO callback");
  const jar = new Map<string, string>();
  for (const pair of cookiesOf(callback).split("; ")) {
    const eq = pair.indexOf("=");
    if (eq > 0) jar.set(pair.slice(0, eq).trim(), pair.slice(eq + 1).trim());
  }
  const call = async (method: string, path: string, body?: unknown, headers: Record<string, string> = {}, callOrigin = origin) => {
    const withKey = method === "POST" && !Object.keys(headers).some(name => name.toLowerCase() === "idempotency-key") ? { ...headers, "idempotency-key": key() } : headers;
    const result = await nativeExpenseHttp(base, path, { method, host: target.host, origin: callOrigin, cookie: nativeCookieString(jar), headers: withKey, body, jar });
    if (result.status < 200 || result.status >= 300) throw nativeExpenseError(result.status || 503, String(result.json?.error?.code ?? "NATIVE_EXPENSE_CONFIRM_FAILED"), String(result.json?.error?.message ?? "Native expense confirm request failed."));
    return result.json?.data as Record<string, unknown> | undefined;
  };
  const slug = actor.holdingSlug;
  await call("POST", `/api/v1/holdings/${slug}/companies/active`, { companyId: actor.companyId });
  const facts = await call("GET", `/api/v1/holdings/${slug}/assignments/active`, undefined, { "x-erpx-requested-company": actor.companyId }) ?? {};
  if (facts.userId !== actor.userId || facts.companyId !== actor.companyId) {
    throw nativeExpenseError(409, "NATIVE_EXPENSE_CONFIRM_CONTEXT_FAILED", "The native fixture session does not match the selected actor.");
  }
  const options = (Array.isArray(facts.options) ? facts.options : []) as Array<Record<string, unknown>>;
  const selected = actor.assignmentId ? options.find(option => option.id === actor.assignmentId) : undefined;
  if (!selected) throw nativeExpenseError(409, "NATIVE_EXPENSE_CONFIRM_CONTEXT_FAILED", "The payer assignment is unavailable in the native context.");
  const activated = await call("POST", `/api/v1/holdings/${slug}/assignments/active`, { assignmentId: selected.id, revision: facts.revision }) ?? {};
  if (activated.assignmentId !== selected.id || activated.userId !== actor.userId || activated.companyId !== actor.companyId) {
    throw nativeExpenseError(409, "NATIVE_EXPENSE_CONFIRM_CONTEXT_FAILED", "The activated native assignment does not match the selected actor.");
  }
  let context: Record<string, string> = {};
  try {
    const data = await call("GET", `/internal/session-context?holding=${target.slug}`, undefined, { "x-erpx-requested-company": actor.companyId }, `http://127.0.0.1:${new URL(base).port}`) ?? {};
    context = nativeContextFrom(data);
  } catch { /* assignments facts below carry the same selection when the internal read is unmounted */ }
  context = { ...nativeContextFrom({ ...facts, assignmentId: selected.id, assignmentVersion: selected.version, companyId: actor.companyId }), ...context };
  context["x-erpx-context-holding"] ??= String(actor.holdingId);
  if (context["x-erpx-context-assignment"] !== selected.id
    || context["x-erpx-context-user"] !== actor.userId
    || context["x-erpx-context-company"] !== actor.companyId
    || context["x-erpx-context-holding"] !== String(actor.holdingId)) {
    throw nativeExpenseError(409, "NATIVE_EXPENSE_CONFIRM_CONTEXT_FAILED", "The native fixture session context does not match the selected actor.");
  }
  return { base, host: target.host, jar, context };
}

/** Native PDA confirm (gateway pin `expenses/{id}/payments/{paymentId}/confirm`),
 * proven live in N398/N399. First execution returns paymentId/outstandingMinor;
 * same-key replay returns the trimmed `{id, draftId, version}` receipt shape. */
export async function confirmExpensePaymentNative(actor: WorkContext, draftId: string, input: NativeExpenseConfirmInput, command: string): Promise<NativeExpenseConfirmResult> {
  const session = await nativeExpenseSession(actor);
  const expenseId = await expenseDb.prepare("SELECT expense_id FROM expense_payment_drafts WHERE id=? AND company_id=?").bind(draftId, actor.companyId).first<string>("expense_id");
  if (!expenseId) throw nativeExpenseError(404, "PAYMENT_DRAFT_NOT_FOUND", "Payment evidence does not belong to this claim.");
  const result = await nativeExpenseHttp(session.base, `/api/v1/holdings/${actor.holdingSlug}/expenses/${expenseId}/payments/${draftId}/confirm`, {
    method: "POST", host: session.host, origin: `https://${session.host}`, cookie: nativeCookieString(session.jar),
    headers: { ...session.context, "idempotency-key": command }, body: input, jar: session.jar,
  });
  const data = result.json?.data as NativeExpenseConfirmResult | undefined;
  if (result.status < 200 || result.status >= 300 || !data) throw nativeExpenseError(result.status || 503, String(result.json?.error?.code ?? "NATIVE_EXPENSE_CONFIRM_FAILED"), String(result.json?.error?.message ?? "Native expense confirm request failed."));
  return data;
}

export type NativeExpensePostInput = { expectedVersion: number; periodId: string; entryDate: string };
export type NativeExpenseReverseInput = NativeExpensePostInput & { reason: string };
/** Native write receipt (`ExpenseWriteResult`): post has no journal/invoice
 * ids and reverse reports `status: "rejected"` with `stage: "cancelled"`,
 * unlike the retired TS adapter shapes. */
export type NativeExpenseWriteResult = { id: string; status: string; stage?: string; version: number };
export type NativeExpensePaymentCreateResult = { id: string; draftId: string; version: number };
export type NativeExpensePreviewResult = { steps: unknown[]; blockers: string[] };

async function nativeExpenseCommand<T>(actor: WorkContext, path: string, body: unknown, command?: string): Promise<T> {
  const session = await nativeExpenseSession(actor);
  const result = await nativeExpenseHttp(session.base, path, {
    method: "POST", host: session.host, origin: `https://${session.host}`, cookie: nativeCookieString(session.jar),
    headers: { ...session.context, ...(command ? { "idempotency-key": command } : {}) }, body, jar: session.jar,
  });
  const data = result.json?.data as T | undefined;
  if (result.status < 200 || result.status >= 300 || !data) throw nativeExpenseError(result.status || 503, String(result.json?.error?.code ?? "NATIVE_EXPENSE_REQUEST_FAILED"), String(result.json?.error?.message ?? "Native expense request failed."));
  return data;
}

/** Native PDA post (gateway pin `expenses/{id}/post`). */
export async function postExpenseNative(actor: WorkContext, id: string, input: NativeExpensePostInput, command: string): Promise<NativeExpenseWriteResult> {
  return nativeExpenseCommand(actor, `/api/v1/holdings/${actor.holdingSlug}/expenses/${id}/post`, input, command);
}

/** Native PDA reverse (gateway pin `expenses/{id}/reverse`). */
export async function reverseExpenseNative(actor: WorkContext, id: string, input: NativeExpenseReverseInput, command: string): Promise<NativeExpenseWriteResult> {
  return nativeExpenseCommand(actor, `/api/v1/holdings/${actor.holdingSlug}/expenses/${id}/reverse`, input, command);
}

/** Native PDA payment preparation (gateway pin `expenses/{id}/payments`). */
export async function createExpensePaymentNative(actor: WorkContext, id: string, expectedVersion: number, command: string): Promise<NativeExpensePaymentCreateResult> {
  return nativeExpenseCommand(actor, `/api/v1/holdings/${actor.holdingSlug}/expenses/${id}/payments`, { expectedVersion }, command);
}

/** Native PDA receipt revoke (gateway pin `expenses/{id}/attachments/{attachmentId}/revoke`). */
export async function revokeExpenseAttachmentNative(actor: WorkContext, id: string, attachmentId: string, expectedVersion: number, command: string): Promise<NativeExpenseWriteResult> {
  return nativeExpenseCommand(actor, `/api/v1/holdings/${actor.holdingSlug}/expenses/${id}/attachments/${attachmentId}/revoke`, { expectedVersion }, command);
}

/** Native PDA preview (gateway pin `expenses/preview`, no Idempotency-Key). */
export async function previewExpenseNative(actor: WorkContext, raw: unknown): Promise<NativeExpensePreviewResult> {
  return nativeExpenseCommand(actor, `/api/v1/holdings/${actor.holdingSlug}/expenses/preview`, raw ?? {}, undefined);
}
