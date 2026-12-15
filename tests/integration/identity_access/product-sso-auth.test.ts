import { afterAll, beforeAll, expect, it, vi } from "vitest";
import { createHash, randomUUID } from "node:crypto";
import { hashPassword } from "better-auth/crypto";
import { env, applyMigrations } from "../../support/runtime-env";
import { revokeSsoFamily } from "./sso-family-oracle";
import { iamMfaEnrollment } from "../../../fixtures/identity_access/mfa-enrollment";

const providerRequestHeaders=vi.hoisted(()=>({value:new Headers()}));
const personalHoldingBindings=vi.hoisted(()=>({value:[] as {id:string;slug:string;displayName:string}[]}));
vi.mock('next/headers',()=>({headers:async()=>providerRequestHeaders.value}));
vi.mock("@erpx/platform-runtime-server/public/runtime/env",async original=>({...await original<typeof import("@erpx/platform-runtime-server/public/runtime/env")>(),getRuntime:()=>env}));
vi.mock("@erpx/platform-runtime-server/public/runtime", async () => ({ runtimeEnv: async () => (await import("../../support/runtime-env")).env,activeHoldingBindings:async()=>personalHoldingBindings.value,holdingBindingBySlug:async(slug:string)=>{const binding=personalHoldingBindings.value.find(item=>item.slug===slug);if(!binding)throw Error('Declared personal Account Holding required');return binding;},holdingResources:async(id:string)=>{if(id!=='h001')throw Error('Declared personal Account Holding required');return {write:env.H001_DB,files:env.H001_FILES};} }));
const issuer = "https://account-dev-erpx.jesadakorn.com", app = "https://finance-dev-erpx.jesadakorn.com";
const db = env.CONTROL_DB;
const fixturePassword = "Fictional-auth-fixture-2026!";
let email: string;
beforeAll(async () => {
  await applyMigrations(db, env.CONTROL_TEST_MIGRATIONS);
  vi.stubEnv("ERPX_ENVIRONMENT", "local");
  vi.stubEnv("ERPX_PRODUCT_ENVIRONMENT", "development");
  vi.stubEnv("ERPX_PRODUCT_ROUTING", "enabled");
  vi.stubEnv("ERPX_PRODUCT_SSO", "enabled");
  const userId = randomUUID(); email = `${userId}@example.test`;
  const instant = Date.now();
  await db.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId, "Fictional account owner", email, instant, instant).run();
  await db.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,?,?)')
    .bind(randomUUID(), userId, userId, await hashPassword(fixturePassword), instant, instant).run();
});
afterAll(() => vi.unstubAllEnvs());
function request(origin: string, path: string, cookie = "", method = "GET", body?: unknown) {
  return new Request(origin + path, { method, headers: { host: new URL(origin).host, origin, cookie, "content-type": "application/json" }, ...(body ? { body: JSON.stringify(body) } : {}) });
}
function cookies(response: Response) { return response.headers.getSetCookie().map(value => value.split(";")[0]).join("; "); }
async function nativePublicProfile(request: Request) {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;
  if (!raw) throw Error('NATIVE_ACCOUNT_PROFILE_CONFIG_REQUIRED');
  const config = JSON.parse(raw) as { privateBaseUrl: string; timeoutMs: number };
  const { nativeRequest } = await import('@erpx/platform-runtime-server/public/native-http');
  const headers: Record<string, string> = {
    host: new URL(request.url).host,
    origin: request.headers.get('origin') ?? new URL(request.url).origin,
    accept: 'application/json',
    cookie: request.headers.get('cookie') ?? '',
  };
  const body = request.method === 'GET' ? undefined : await request.text();
  if (body !== undefined) headers['content-type'] = 'application/json';
  return nativeRequest(new URL('/api/v1/account/profile', config.privateBaseUrl), { method: request.method, headers, ...(body === undefined ? {} : { body }) }, config.timeoutMs);
}
const profileRoute={GET:nativePublicProfile,PATCH:nativePublicProfile};
async function accountPreferencesSeam(request: Request) {
  const { accountPreferencesRequest } = await import("@erpx/identity-access-server/public/account-preferences");
  return accountPreferencesRequest(request);
}
const preferenceRoute = { GET: accountPreferencesSeam, PATCH: accountPreferencesSeam };
async function signIn(origin: string) {
  const { createAuth } = await import("@erpx/identity-access-server/adapters/auth");
  const response = await (await createAuth(origin)).handler(request(origin, "/api/auth/sign-in/email", "", "POST", { email, password: fixturePassword }));
  expect(response.status).toBe(200);
  return { response, cookie: cookies(response) };
}
async function nativeSignIn(accountEmail: string, password = fixturePassword, origin = issuer) {
  const { nativeAccountHttp } = await import("@erpx/identity-access-server/public/native-account-http");
  const response = await nativeAccountHttp(request(origin, "/api/auth/sign-in/email", "", "POST", { email: accountEmail, password }));
  expect(response.status).toBe(200);
  return { response, cookie: cookies(response) };
}
async function nativeSession(cookie: string, origin = issuer) {
  const { nativeAccountHttp } = await import("@erpx/identity-access-server/public/native-account-http");
  const response = await nativeAccountHttp(request(origin, "/api/auth/get-session", cookie));
  return await response.json() as { session: { id: string }; user: { id: string; email: string } } | null;
}
it("keeps equal external subjects separate across providers after the Better Auth account identity migration", async () => {
  const user = await db.prepare('SELECT id FROM "user" WHERE email=?').bind(email).first<{ id: string }>();
  const subject = randomUUID(), instant = Date.now();
  const insert = (provider: string) => db.prepare('INSERT INTO account(id,"accountId","providerId","userId","createdAt","updatedAt") VALUES(?,?,?,?,?,?)')
    .bind(randomUUID(), subject, provider, user!.id, instant, instant).run();
  await insert("directory-fixture-a");
  await insert("directory-fixture-b");
  const accounts = await db.prepare('SELECT "providerId",issuer FROM account WHERE "accountId"=? ORDER BY "providerId"').bind(subject).all();
  expect(accounts.results).toEqual([
    { providerId: "directory-fixture-a", issuer: null },
    { providerId: "directory-fixture-b", issuer: null },
  ]);
  await expect(insert("directory-fixture-a")).rejects.toThrow();
  expect((await signIn(issuer)).response.status).toBe(200);
});
it("registers central metadata through real credential sign-in and uses secure host-only cookies", async () => {
  const { createAuth } = await import("@erpx/identity-access-server/adapters/auth");
  const signedIn = await signIn(issuer);
  const auth = await createAuth(issuer);
  const session = await auth.api.getSession({ headers: request(issuer, "/", signedIn.cookie).headers });
  expect(session?.user.email).toBe(email);
  expect(await db.prepare("SELECT audience FROM sso_session_bindings WHERE session_id=?").bind(session!.session.id).first()).toEqual({ audience: "account" });
  const sessionCookie = signedIn.response.headers.getSetCookie().find(value => value.includes("erpx-account.session_token="))!;
  expect(sessionCookie).toContain("HttpOnly");
  expect(sessionCookie).toContain("Secure");
  expect(sessionCookie).toMatch(/SameSite=Lax/i);
  expect(sessionCookie).not.toMatch(/(?:^|;)\s*Domain=/i);
});
it("rejects a copied legacy signed cookie on session reads and protected raw auth mutations", async () => {
  const { nativeAccountHttp } = await import('@erpx/identity-access-server/public/native-account-http'); const GET = nativeAccountHttp, POST = nativeAccountHttp;
  const legacy = await signIn("http://localhost:3100");
  const copied = legacy.cookie.replaceAll("better-auth.", "__Secure-erpx-account.");
  const response = await GET(request(issuer, "/api/auth/get-session", copied));
  expect(await response.json()).toBeNull();
  expect((await POST(request(issuer, "/api/auth/update-user", copied, "POST", { name: "Must not change" }))).status).toBe(401);
  expect((await db.prepare('SELECT name FROM "user" WHERE email=?').bind(email).first<{ name: string }>())!.name).toBe("Fictional account owner");
});
it("completes start/authorize/callback with host-bound cookies and a clean URL through real handlers", async () => {
  const { nativeTestSsoRequest } = await import("../../support/native-account-sso");
  const account = await profileAccount();
  const central = await nativeSignIn(account.email);
  const parent = await nativeSession(central.cookie);
  expect(parent?.user.email).toBe(account.email);
  if (!parent) throw new Error("ACCOUNT_PARENT_SESSION_REQUIRED");
  const parentBinding = await db.prepare(`SELECT b.audience,b.environment,b.parent_session_id,s."userId" AS user_id
    FROM sso_session_bindings b JOIN session s ON s.id=b.session_id WHERE b.session_id=?`).bind(parent.session.id).first();
  expect(parentBinding).toEqual({ audience: "account", environment: "development", parent_session_id: null, user_id: parent.user.id });
  const start = await nativeTestSsoRequest(request(app, "/sso/start?next=" + encodeURIComponent("/holdings/acme/finance/documents?status=paid")), "start");
  expect(start.status).toBe(303);
  const authorizeUrl = new URL(start.headers.get("location")!);
  expect(authorizeUrl.origin).toBe(issuer);
  const authorize = await nativeTestSsoRequest(request(issuer, authorizeUrl.pathname + authorizeUrl.search, central.cookie), "authorize");
  const callbackUrl = new URL(authorize.headers.get("location")!);
  expect(callbackUrl.origin).toBe(app);
  const callback = await nativeTestSsoRequest(request(app, callbackUrl.pathname + callbackUrl.search, cookies(start)), "callback");
  expect(callback.status).toBe(303);
  expect(callback.headers.get("location")).toBe(app + "/holdings/acme/finance/documents?status=paid");
  expect(callback.headers.get("cache-control")).toContain("no-store");
  expect(callback.headers.get("referrer-policy")).toBe("no-referrer");
  const child = await nativeSession(cookies(callback), app);
  expect(child?.user.email).toBe(account.email);
  expect(child?.user.id).toBe(parent.user.id);
  if (!child) throw new Error("FINANCE_CHILD_SESSION_REQUIRED");
  const childBinding = await db.prepare(`SELECT b.audience,b.environment,b.parent_session_id,s."userId" AS user_id
    FROM sso_session_bindings b JOIN session s ON s.id=b.session_id WHERE b.session_id=?`).bind(child.session.id).first();
  expect(childBinding).toEqual({ audience: "finance", environment: "development", parent_session_id: parent.session.id, user_id: parent.user.id });
  const copied = await nativeSession(cookies(callback), "https://people-dev-erpx.jesadakorn.com");
  expect(copied).toBeNull();
  const replay = await nativeTestSsoRequest(request(app, callbackUrl.pathname + callbackUrl.search, cookies(start)), "callback");
  expect(replay.status).toBe(303);
  expect(replay.headers.get("location")).toBe(issuer + "/login?reason=sso_expired&app=finance");
  expect(replay.headers.get("cache-control")).toBe("private, no-store");
  expect(replay.headers.get("referrer-policy")).toBe("no-referrer");
  expect(replay.headers.getSetCookie()).toEqual([expect.stringContaining("__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0")]);
  expect(replay.headers.getSetCookie().some(value => value.startsWith("__Host-erpx-product="))).toBe(false);

  const expired = await nativeTestSsoRequest(request(app, "/sso/start"), "start");
  const expiredUrl = new URL(expired.headers.get("location")!);
  await db.prepare("UPDATE sso_browser_transactions SET created_at=created_at-300000,expires_at=expires_at-300000 WHERE id=?").bind(expiredUrl.searchParams.get("transaction")).run();
  const recovery = await nativeTestSsoRequest(request(issuer, expiredUrl.pathname + expiredUrl.search, central.cookie), "authorize");
  expect(recovery.status).toBe(303);
  expect(recovery.headers.get("location")).toBe(issuer + "/login?reason=sso_expired");
  expect(recovery.headers.get("location")).not.toMatch(/transaction|state|challenge|code/);
});

async function profileAccount(id:string=randomUUID()) {
  const profileEmail = `${id}@example.test`, name = `Fictional profile ${id}`, instant = Date.now();
  await db.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)')
    .bind(id, name, profileEmail, instant, instant).run();
  await db.prepare('INSERT INTO account(id,"accountId","providerId","userId",issuer,password,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,\'local:credential\',?,?,?)')
    .bind(randomUUID(), id, id, await hashPassword(fixturePassword), instant, instant).run();
  const signedIn = await nativeSignIn(profileEmail), cookie = signedIn.cookie, session = await nativeSession(cookie);
  return { id, name, email: profileEmail, cookie, sessionId: session!.session.id,
    input: { accountKey: createHash("sha256").update("account-profile:").update(id).digest("hex"), name: "Fictional updated name", expectedName: name, language: "th", appearance: "dark", expectedVersion: 0 } };
}

it("reads and changes a central Account profile without Company or Platform authority", async () => {
  const f = await profileAccount(), { GET, PATCH } = profileRoute;
  const before = await GET(request(issuer, "/api/v1/account/profile", f.cookie));
  expect(before.status).toBe(200);
  expect(before.headers.get("cache-control")).toBe("private, no-store");
  const native = await nativePublicProfile(request(issuer, "/api/v1/account/profile", f.cookie));
  expect(native.status).toBe(200);
  expect(await native.json()).toEqual({ data: { name: f.name, email: f.email, preferences: { language: "en", appearance: "system", version: 0 } } });
  expect(await before.json()).toEqual({ data: { name: f.name, email: f.email, preferences: { language: "en", appearance: "system", version: 0 } } });
  expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id=?").bind(f.id).first("total")).toBe(0);
  const changed = await PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input));
  expect(changed.status).toBe(200);
  expect(await changed.json()).toEqual({ data: { name: f.input.name, email: f.email, preferences: { language: "th", appearance: "dark", version: 1 } } });
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.input.name);
  expect(await db.prepare("SELECT count(*) total FROM platform_assignments WHERE user_id=?").bind(f.id).first("total")).toBe(0);
});

it("serves Account profile PATCH through the public Axum route", async () => {
  const f = await profileAccount();
  const changed = await nativePublicProfile(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input));
  expect(changed.status).toBe(200);
  expect(await changed.json()).toEqual({ data: { name: f.input.name, email: f.email, preferences: { language: "th", appearance: "dark", version: 1 } } });
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.input.name);
});

it("rejects forged profile scope, foreign origins, another audience and copied legacy cookies", async () => {
  const f = await profileAccount(), { GET, PATCH } = profileRoute;
  expect((await GET(request(issuer, "/api/v1/account/profile"))).status).toBe(401);
  expect((await PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", { ...f.input, userId: "another-user" }))).status).toBe(422);
  const foreign = request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input);
  foreign.headers.set("origin", "https://foreign.example.test");
  expect((await PATCH(foreign)).status).toBe(403);
  expect((await GET(request(app, "/api/v1/account/profile", f.cookie))).status).toBe(404);
  const legacy = await signIn("http://localhost:3100");
  expect((await GET(request(issuer, "/api/v1/account/profile", legacy.cookie.replaceAll("better-auth.", "__Secure-erpx-account.")))).status).toBe(401);
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.name);
  expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id=?").bind(f.id).first("total")).toBe(0);
});

it("serializes competing profile saves without partial names or lost preference versions", async () => {
  const f = await profileAccount(), { PATCH } = profileRoute;
  const alternatives = [f.input, { ...f.input, name: "Other fictional display name", language: "en", appearance: "light" }];
  const responses = await Promise.all(alternatives.map(input => PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", input))));
  expect(responses.map(response => response.status).sort()).toEqual([200, 409]);
  const winner = alternatives[responses.findIndex(response => response.status === 200)];
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(winner.name);
  expect(await db.prepare("SELECT language,appearance,version FROM account_preferences WHERE user_id=?").bind(f.id).first()).toEqual({ language: winner.language, appearance: winner.appearance, version: 1 });
  expect((await PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", { ...winner, expectedVersion: 1, expectedName: f.name }))).status).toBe(409);
  expect(await db.prepare("SELECT version FROM account_preferences WHERE user_id=?").bind(f.id).first("version")).toBe(1);
});

it("rolls back the profile name and preferences together on a declared deferred failure", async () => {
  const f = await profileAccount(), { PATCH } = profileRoute, fault = `profile_fault_${randomUUID().replaceAll("-", "")}`;
  await db.exec(`CREATE SEQUENCE ${fault};
    CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}'); RAISE EXCEPTION 'DECLARED_ACCOUNT_PREFERENCE_FAULT'; END $$;
    CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON account_preferences DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${fault}();`);
  try {
    expect((await PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input))).status).toBe(500);
    expect(await db.prepare(`SELECT is_called FROM ${fault}`).first("is_called")).toBe(true);
    expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.name);
    expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id=?").bind(f.id).first("total")).toBe(0);
  } finally { await db.exec(`DROP TRIGGER ${fault} ON account_preferences; DROP FUNCTION ${fault}(); DROP SEQUENCE ${fault};`); }
});

it("rejects a normally revoked central family without changing its profile", async () => {
  const f = await profileAccount(), { GET, PATCH } = profileRoute;
  await revokeSsoFamily(db, f.sessionId);
  expect((await GET(request(issuer, "/api/v1/account/profile", f.cookie))).status).toBe(401);
  expect((await PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input))).status).toBe(401);
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.name);
  expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id=?").bind(f.id).first("total")).toBe(0);
});

async function childProfileSession(f: Awaited<ReturnType<typeof profileAccount>>) {
  const { nativeTestSsoRequest } = await import("../../support/native-account-sso");
  const started = await nativeTestSsoRequest(request(app, "/sso/start?next=%2F"), "start"), authorizeUrl = new URL(started.headers.get("location")!);
  const authorized = await nativeTestSsoRequest(request(issuer, authorizeUrl.pathname + authorizeUrl.search, f.cookie), "authorize"), callbackUrl = new URL(authorized.headers.get("location")!);
  const child = await nativeTestSsoRequest(request(app, callbackUrl.pathname + callbackUrl.search, cookies(started)), "callback");
  expect(child.status).toBe(303);
  return cookies(child);
}

it("verifies the actual Commercial MFA dependency on its existing Admin child session without granting Platform authority or borrowing Account freshness",async()=>{
 const f=await profileAccount(),admin="https://admin-dev-erpx.jesadakorn.com",previous=providerRequestHeaders.value;
 const {totp}=await import("@erpx/identity-access-server/public/iam-mfa"),enrollment=await iamMfaEnrollment(db).begin({userId:f.id,sessionId:f.sessionId});
 const {nativeTestSsoRequest}=await import("../../support/native-account-sso"),started=await nativeTestSsoRequest(request(admin,"/sso/start?next=%2Fprovider%2Fcommercial"),"start"),authorizeUrl=new URL(started.headers.get("location")!),authorized=await nativeTestSsoRequest(request(issuer,authorizeUrl.pathname+authorizeUrl.search,f.cookie),"authorize"),callbackUrl=new URL(authorized.headers.get("location")!),child=await nativeTestSsoRequest(request(admin,callbackUrl.pathname+callbackUrl.search,cookies(started)),"callback");
 expect(child.status).toBe(303);const childCookie=cookies(child),childId=await db.prepare("SELECT session_id FROM sso_session_bindings WHERE parent_session_id=? AND audience='admin'").bind(f.sessionId).first<string>("session_id");expect(childId).toBeTruthy();expect(childId).not.toBe(f.sessionId);
 try{
  const {POST}=await import("@erpx/product-account-ui/routes/api/v1/account/iam/[[...path]]/route"),code=totp(enrollment.secret,Math.floor(Date.now()/30000)),call=()=>request(admin,"/api/v1/account/iam/mfa/verify",childCookie,"POST",{code});providerRequestHeaders.value=call().headers;
  const outside=call();outside.headers.set("origin","https://foreign.example.test");expect((await POST(outside,{params:Promise.resolve({path:["mfa","verify"]})})).status).toBe(403);expect(await db.prepare("SELECT count(*) n FROM iam_mfa_sessions WHERE user_id=?").bind(f.id).first("n")).toBe(0);
  const response=await POST(call(),{params:Promise.resolve({path:["mfa","verify"]})});expect(response.status).toBe(200);expect((await response.json()).data.verifiedUntil).toBeGreaterThan(Date.now());
  expect(await db.prepare("SELECT count(*) n FROM iam_mfa_sessions WHERE user_id=? AND session_id=? AND verified_at>?").bind(f.id,childId!,Date.now()-300000).first("n")).toBe(1);
  expect(await db.prepare("SELECT count(*) n FROM iam_mfa_sessions WHERE session_id=?").bind(f.sessionId).first("n")).toBe(0);expect(await db.prepare("SELECT count(*) n FROM platform_assignments WHERE user_id=?").bind(f.id).first("n")).toBe(0);
  expect((await POST(call(),{params:Promise.resolve({path:["mfa","verify"]})})).status).toBe(403);
 }finally{providerRequestHeaders.value=previous;}
});

it("shares saved preferences through the authenticated product host without a Company role or profile disclosure", async () => {
  const f = await profileAccount(), profile = profileRoute, preference = preferenceRoute;
  expect((await profile.PATCH(request(issuer, "/api/v1/account/profile", f.cookie, "PATCH", f.input))).status).toBe(200);
  const child = await childProfileSession(f), read = await preference.GET(request(app, "/api/v1/account/preferences", child));
  expect(read.status).toBe(200);
  expect(await read.json()).toEqual({ data: { key: f.input.accountKey, preference: { language: "th", appearance: "dark", version: 1 } } });
  const before = await db.prepare('SELECT name,"updatedAt" FROM "user" WHERE id=?').bind(f.id).first();
  const changed = await preference.PATCH(request(app, "/api/v1/account/preferences", child, "PATCH", { accountKey: f.input.accountKey, expectedVersion: 1, appearance: "light" }));
  expect(changed.status).toBe(200);
  expect(await changed.json()).toEqual({ data: { key: f.input.accountKey, preference: { language: "th", appearance: "light", version: 2 } } });
  expect(await db.prepare('SELECT name,"updatedAt" FROM "user" WHERE id=?').bind(f.id).first()).toEqual(before);
  const central = await preference.GET(request(issuer, "/api/v1/account/preferences", f.cookie));
  expect(await central.json()).toEqual({ data: { key: f.input.accountKey, preference: { language: "th", appearance: "light", version: 2 } } });
  await revokeSsoFamily(db, f.sessionId);
  expect((await preference.PATCH(request(app, "/api/v1/account/preferences", child, "PATCH", { accountKey: f.input.accountKey, expectedVersion: 2, appearance: "dark" }))).status).toBe(401);
  expect(await db.prepare("SELECT version FROM account_preferences WHERE user_id=?").bind(f.id).first("version")).toBe(2);
});

it("rejects a stale rendered account even when the replacement account has the same name and version", async () => {
  const one = await profileAccount(), two = await profileAccount(), profile = profileRoute, preference = preferenceRoute;
  await db.prepare('UPDATE "user" SET name=? WHERE id=?').bind(one.name, two.id).run();
  expect((await profile.GET(request(issuer, `/api/v1/account/profile?accountKey=${one.input.accountKey}`, two.cookie))).status).toBe(409);
  expect((await profile.GET(request(issuer, `/api/v1/account/profile?accountKey=${two.input.accountKey}`, two.cookie))).status).toBe(200);
  expect((await profile.PATCH(request(issuer, "/api/v1/account/profile", two.cookie, "PATCH", one.input))).status).toBe(409);
  expect((await preference.PATCH(request(issuer, "/api/v1/account/preferences", two.cookie, "PATCH", { accountKey: one.input.accountKey, expectedVersion: 0, appearance: "light" }))).status).toBe(409);
  expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(two.id).first("name")).toBe(one.name);
  expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id IN (?,?)").bind(one.id, two.id).first("total")).toBe(0);
});

it("keeps normal legacy preferences usable without upgrading a cookie to a product session", async () => {
  const { GET, PATCH } = preferenceRoute, legacy = await signIn("http://localhost:3100");
  const read = await GET(request("http://localhost:3100", "/api/v1/account/preferences", legacy.cookie));
  expect(read.status).toBe(200);
  const body = await read.json() as { data: { key: string; preference: { version: number } } };
  const updated = await PATCH(request("http://localhost:3100", "/api/v1/account/preferences", legacy.cookie, "PATCH", { accountKey: body.data.key, expectedVersion: body.data.preference.version, appearance: "light" }));
  expect(updated.status).toBe(200);
  const { createAuth } = await import("@erpx/identity-access-server/adapters/auth");
  const session = await (await createAuth("http://localhost:3100")).api.getSession({ headers: request("http://localhost:3100", "/", legacy.cookie).headers });
  expect(await db.prepare("SELECT count(*) total FROM sso_session_bindings WHERE session_id=?").bind(session!.session.id).first("total")).toBe(0);
  expect((await GET(request(issuer, "/api/v1/account/preferences", legacy.cookie.replaceAll("better-auth.", "__Secure-erpx-account.")))).status).toBe(401);
});

it("rechecks the parent family after deferred product preference effects and rolls the whole command back", async () => {
  const f = await profileAccount(), child = await childProfileSession(f), { PATCH } = preferenceRoute;
  const fault = `preference_revoke_${randomUUID().replaceAll("-", "")}`;
  await db.exec(`CREATE SEQUENCE ${fault};
    CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
      PERFORM nextval('${fault}'); DELETE FROM session WHERE id='${f.sessionId}'; RETURN NEW; END $$;
    CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON account_preferences DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${fault}();`);
  try {
    const response = await PATCH(request(app, "/api/v1/account/preferences", child, "PATCH", { accountKey: f.input.accountKey, expectedVersion: 0, appearance: "dark" }));
    expect(response.status).toBe(401);
    expect(await db.prepare(`SELECT is_called FROM ${fault}`).first("is_called")).toBe(true);
    expect(await db.prepare("SELECT count(*) total FROM account_preferences WHERE user_id=?").bind(f.id).first("total")).toBe(0);
    expect(await db.prepare("SELECT count(*) total FROM session WHERE id=?").bind(f.sessionId).first("total")).toBe(1);
    expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first("name")).toBe(f.name);
  } finally { await db.exec(`DROP TRIGGER ${fault} ON account_preferences; DROP FUNCTION ${fault}(); DROP SEQUENCE ${fault};`); }
});

const adminOrigin='https://admin-dev-erpx.jesadakorn.com';
async function providerFixture(){
 const f=await profileAccount(),{nativeTestSsoRequest}=await import('../../support/native-account-sso'),assignmentIds=[randomUUID(),randomUUID()];
 for(const [index,role]of ['platform_admin','platform_auditor'].entries())await db.prepare("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until) VALUES(?,?,?,'[]',0,9999999999999)").bind(assignmentIds[index],f.id,role).run();
 const started=await nativeTestSsoRequest(request(adminOrigin,'/sso/start?next=%2Fprovider'),'start'),url=new URL(started.headers.get('location')!),authorized=await nativeTestSsoRequest(request(issuer,url.pathname+url.search,f.cookie),'authorize'),callback=new URL(authorized.headers.get('location')!),response=await nativeTestSsoRequest(request(adminOrigin,callback.pathname+callback.search,cookies(started)),'callback');expect(response.status).toBe(303);const cookie=cookies(response),session=await nativeSession(cookie,adminOrigin);
 return {...f,adminCookie:cookie,adminSessionId:session!.session.id,assignmentIds};
}
function providerTransport(){const raw=process.env.ERPX_NATIVE_PROVIDER_CONTEXT_CONFIG;if(!raw)throw Error('NATIVE_PROVIDER_CONTEXT_REQUIRED');const value=JSON.parse(raw) as {privateBaseUrl:string;timeoutMs:number};return {base:value.privateBaseUrl,timeoutMs:value.timeoutMs};}
async function providerFetch(host:string,origin:string,cookie:string,method:'GET'|'POST',input?:unknown,key?:string,contentType='application/json'){
 const {base,timeoutMs}=providerTransport(),{nativeRequest}=await import('@erpx/platform-runtime-server/public/native-http'),headers:Record<string,string>={host,origin,accept:'application/json'};
 if(cookie)headers.cookie=cookie;
 if(input!==undefined){headers['content-type']=contentType;headers['Idempotency-Key']=key??randomUUID();}
 return nativeRequest(new URL('/api/v1/platform/context',base),{method,headers,...(input===undefined?{}:{body:JSON.stringify(input)})},timeoutMs);
}
async function providerSeed(f:Awaited<ReturnType<typeof providerFixture>>){const response=await providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'GET');expect(response.status).toBe(200);expect(response.headers.get('cache-control')).toBe('private, no-store');return (await response.json()).data as import("@erpx/identity-access-ui/lib/provider-context").ProviderContextSeed;}
async function providerSelect(f:Awaited<ReturnType<typeof providerFixture>>,input:unknown,key=randomUUID()){return providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'POST',input,key);}
it('provider context switches actual Platform-only assigned roles with exact receipt replay and no Company requirement',async()=>{
 const f=await providerFixture(),{providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context'),before=await providerSeed(f),selected=before.choices.find(choice=>choice.id!==before.selectedId)!,input=providerContextSelection(before,selected.id),key=randomUUID(),assignments=(await db.prepare('SELECT * FROM platform_assignments WHERE user_id=? ORDER BY id').bind(f.id).all()).results;
 expect(Object.keys(before).sort()).toEqual(['accountKey','choices','contextKey','revision','selectedId']);expect(before.revision).toBe(0);expect(before.choices).toHaveLength(2);expect(Object.keys(before.choices[0]).sort()).toEqual(['id','label','version']);
 const [a,b]=await Promise.all([providerSelect(f,input,key),providerSelect(f,input,key)]);expect([a.status,b.status]).toEqual([200,200]);const result=(await a.json()).data;expect((await b.json()).data).toEqual(result);expect(result).toMatchObject({selectedId:selected.id,revision:1});expect((await providerSeed(f))).toEqual(result);
 // No selection cookie is supplied: the actual original Platform actor reader
 // must consume the dedicated new Admin row after a normal SSO authentication.
 const {runWithRequestMemo}=await import('@erpx/platform-runtime-server/public/runtime/request-memo'),{requirePlatformContext}=await import('@erpx/identity-access-server/public/authorization');providerRequestHeaders.value=request(adminOrigin,'/provider',f.adminCookie).headers;expect(await runWithRequestMemo(()=>requirePlatformContext())).toMatchObject({assignmentId:selected.id,role:selected.id===f.assignmentIds[0]?'platform_admin':'platform_auditor'});
 expect((await db.prepare('SELECT * FROM platform_assignments WHERE user_id=? ORDER BY id').bind(f.id).all()).results).toEqual(assignments);expect(await db.prepare('SELECT count(*) n FROM account_workspace_preferences WHERE user_id=?').bind(f.id).first('n')).toBe(0);expect(await db.prepare("SELECT count(*) n FROM iam_audit WHERE actor_id=? AND action='provider.context.selected'").bind(f.id).first('n')).toBe(1);expect((await providerSelect(f,{...input,assignmentId:before.selectedId},key)).status).toBe(409);
});
it('provider context validates actual account, role choice version, Admin audience, origin, JSON and assigned scope',async()=>{
 const f=await providerFixture(),other=await providerFixture(),{providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context'),before=await providerSeed(f),input=providerContextSelection(before,before.choices.find(choice=>choice.id!==before.selectedId)!.id);
 for(const body of [{...input,companyId:'foreign-company'},{...input,userId:other.id}])expect((await providerSelect(f,body)).status).toBe(422);
 for(const body of [{...input,assignmentId:other.assignmentIds[0]},{...input,accountKey:'a'.repeat(64)},{...input,choiceVersion:'b'.repeat(64)}])expect((await providerSelect(f,body)).status).toBe(409);
 expect((await providerFetch(new URL(app).host,app,f.adminCookie,'GET')).status).toBe(404);expect((await providerFetch(new URL(adminOrigin).host,adminOrigin,f.cookie,'GET')).status).toBe(401);expect((await providerFetch(new URL(adminOrigin).host,'https://foreign.example.test',f.adminCookie,'POST',input)).status).toBe(403);expect((await providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'POST',input,randomUUID(),'text/plain')).status).toBe(415);
 expect(await db.prepare('SELECT count(*) n FROM admin_provider_contexts WHERE user_id=?').bind(f.id).first('n')).toBe(0);await db.prepare('UPDATE platform_assignments SET revoked_at=1,version=version+1 WHERE user_id=?').bind(f.id).run();expect((await providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'GET')).status).toBe(403);
});
it('provider context CAS admits only one competing selection and stale exact replay cannot reset a later selection',async()=>{
 const f=await providerFixture(),{providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context'),before=await providerSeed(f),options=before.choices.map(choice=>providerContextSelection(before,choice.id)),keys=[randomUUID(),randomUUID()],responses=await Promise.all(options.map((input,index)=>providerSelect(f,input,keys[index])));expect(responses.map(response=>response.status).sort()).toEqual([200,409]);const winner=responses.findIndex(response=>response.status===200),first=(await responses[winner].json()).data as typeof before;
 const second=await providerSelect(f,providerContextSelection(first,before.choices.find(choice=>choice.id!==first.selectedId)!.id));expect(second.status).toBe(200);expect((await second.json()).data.revision).toBe(2);expect((await providerSelect(f,options[winner],keys[winner])).status).toBe(409);expect((await providerSeed(f)).revision).toBe(2);
});
it('provider context rejects expiry, normal family revocation and Platform session tombstones including exact retry',async()=>{
 const {providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context');
 for(const fault of ['expiry','family','tombstone'] as const){const f=await providerFixture(),seed=await providerSeed(f),input=providerContextSelection(seed,seed.choices.find(choice=>choice.id!==seed.selectedId)!.id),key=randomUUID();expect((await providerSelect(f,input,key)).status).toBe(200);
  if(fault==='expiry')await db.prepare('UPDATE session SET "expiresAt"=? WHERE id=?').bind(new Date(0).toISOString(),f.sessionId).run();else if(fault==='family')await revokeSsoFamily(db, f.sessionId);else await db.prepare("INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) VALUES(?,'platform',?,?)").bind(f.adminSessionId,f.id,Date.now()).run();
  expect((await providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'GET')).status).toBe(401);expect((await providerSelect(f,input,key)).status).toBe(401);
 }
});
it('provider context rechecks actual deferred assignment and parent-family effects before committing selection or receipt',async()=>{
 const {providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context');
 for(const fault of ['assignment','family','identity'] as const){const f=await providerFixture(),seed=await providerSeed(f),input=providerContextSelection(seed,seed.choices.find(choice=>choice.id!==seed.selectedId)!.id),key=randomUUID(),trigger=`provider_late_${randomUUID().replaceAll('-','')}`,effect=fault==='assignment'?`UPDATE platform_assignments SET revoked_at=1,version=version+1 WHERE id='${input.assignmentId}'`:fault==='family'?`DELETE FROM session WHERE id='${f.sessionId}'`:`INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy) VALUES('platform','${f.id}','late-principal','suspended','local')`;await db.exec(`CREATE FUNCTION ${trigger}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${trigger} AFTER INSERT ON iam_audit DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='provider-context:${key}') EXECUTE FUNCTION ${trigger}()`);
  try{expect((await providerSelect(f,input,key)).status).toBe(fault==='family'?401:fault==='identity'?403:409);expect(await db.prepare('SELECT count(*) n FROM admin_provider_contexts WHERE user_id=?').bind(f.id).first('n')).toBe(0);expect(await db.prepare('SELECT count(*) n FROM iam_receipts WHERE id=?').bind(key).first('n')).toBe(0);expect(await db.prepare('SELECT revoked_at,version FROM platform_assignments WHERE id=?').bind(input.assignmentId).first()).toEqual({revoked_at:null,version:1});expect(await db.prepare('SELECT count(*) n FROM session WHERE id=?').bind(f.sessionId).first('n')).toBe(1);}finally{await db.exec(`DROP TRIGGER ${trigger} ON iam_audit;DROP FUNCTION ${trigger}()`);}
  expect((await providerSelect(f,input,key)).status).toBe(200);
 }
});
it('provider context upgrades populated Control0035 without changing old records or fabricating selections and keeps old-schema selection hints compatible',async()=>{
 const {mkdtemp,mkdir,readdir,cp,rm}=await import('node:fs/promises'),{join,resolve}=await import('node:path'),{migrateDatabase}=await import('@erpx/platform-runtime-server/public/runtime/migrations'),oldRoot=await mkdtemp(resolve('.runtime/tests/provider-before-')),newRoot=await mkdtemp(resolve('.runtime/tests/provider-current-')),source=resolve('migrations/postgres/control'),database=env.CONTROL_READ_DB;
 try{for(const root of [oldRoot,newRoot])await mkdir(join(root,'control'),{recursive:true});for(const file of(await readdir(source)).filter(name=>name.endsWith('.sql')&&Number(name.slice(0,4))<=36)){await cp(join(source,file),join(newRoot,'control',file));if(Number(file.slice(0,4))<=35)await cp(join(source,file),join(oldRoot,'control',file));}await migrateDatabase(database,'control',oldRoot);const id=randomUUID();await database.prepare('INSERT INTO "user"(id,name,email,"createdAt","updatedAt") VALUES(?,?,?,?,?)').bind(id,'Retained pre0036 account',`${id}@example.test`,1,1).run();await database.prepare("INSERT INTO account_workspace_preferences(user_id,platform_assignment_id,updated_at) VALUES(?,'legacy-retained-selection',1)").bind(id).run();expect(await database.prepare("SELECT to_regclass('public.admin_provider_contexts') table").first<string|null>('table')).toBeNull();expect(await database.prepare('SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=?').bind(id).first('platform_assignment_id')).toBe('legacy-retained-selection');
  const tables=(await database.prepare("SELECT tablename FROM pg_tables WHERE schemaname='public' AND tablename<>'erpx_migrations' ORDER BY tablename").all<{tablename:string}>()).results.map(row=>row.tablename),snapshot=async()=>{const rows=[];for(const table of tables){if(!/^[A-Za-z][A-Za-z0-9_]*$/.test(table))throw Error('DECLARED_PROVIDER_SCHEMA_TABLE_REQUIRED');rows.push({table,...await database.prepare(`SELECT count(*) rows,md5(coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)::text),'[]'::jsonb)::text) digest FROM "${table}" t`).first()});}return rows;},before=await snapshot(),receipts=(await database.prepare('SELECT name,checksum FROM erpx_migrations ORDER BY name').all()).results;
  await migrateDatabase(database,'control',newRoot);expect(await snapshot()).toEqual(before);expect((await database.prepare("SELECT name,checksum FROM erpx_migrations WHERE name NOT LIKE '0036_%' ORDER BY name").all()).results).toEqual(receipts);expect(await database.prepare('SELECT count(*) n FROM admin_provider_contexts').first('n')).toBe(0);await migrateDatabase(database,'control',oldRoot);expect(await snapshot()).toEqual(before);
 }finally{await rm(oldRoot,{recursive:true,force:true});await rm(newRoot,{recursive:true,force:true});}
});
it('provider context synchronizes the actual normal family deletion before its first source snapshot without deadlock or retry',async()=>{
 const f=await providerFixture(),{providerContextSelection}=await import('@erpx/identity-access-ui/lib/provider-context'),before=await providerSeed(f);expect((await providerSelect(f,providerContextSelection(before,before.choices.find(choice=>choice.id!==before.selectedId)!.id))).status).toBe(200);
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),trigger=`provider_family_order_${randomUUID().replaceAll('-','')}`;await db.exec(`CREATE SEQUENCE ${trigger};CREATE FUNCTION ${trigger}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${trigger}');PERFORM pg_sleep(0.4);RETURN OLD;END $$;CREATE TRIGGER ${trigger} BEFORE DELETE ON session FOR EACH ROW WHEN(OLD.id='${f.adminSessionId}') EXECUTE FUNCTION ${trigger}()`);
 try{const observed=await measureReads(async()=>{const deleting=revokeSsoFamily(db, f.sessionId);let waiting=false;for(let attempt=0;attempt<100;attempt++){waiting=!!await db.prepare(`SELECT is_called FROM ${trigger}`).first('is_called');if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(waiting).toBe(true);const response=await providerFetch(new URL(adminOrigin).host,adminOrigin,f.adminCookie,'GET');await deleting;return response;});expect(observed.result.status).toBe(401);expect(observed.metrics.deadlockFailures??0).toBe(0);expect(observed.metrics.serializationFailures??0).toBe(0);expect(observed.metrics.transactionRetries??0).toBe(0);expect(await db.prepare('SELECT count(*) n FROM admin_provider_contexts WHERE user_id=?').bind(f.id).first('n')).toBe(0);}finally{await db.exec(`DROP TRIGGER ${trigger} ON session;DROP FUNCTION ${trigger}();DROP SEQUENCE ${trigger}`);}
});

async function personalSecurity(f:Awaited<ReturnType<typeof profileAccount>>){const {nativeAccountHttp:GET}=await import('@erpx/identity-access-server/public/native-account-http'),response=await GET(request(issuer,'/api/v1/account/security',f.cookie));expect(response.status).toBe(200);const {accountSecuritySeedSchema}=await import('@erpx/identity-access-ui/lib/account-security');return accountSecuritySeedSchema.parse((await response.json()).data);}
async function personalMfa(f:Awaited<ReturnType<typeof profileAccount>>){const {totp}=await import('@erpx/identity-access-server/public/iam-mfa'),mfa=iamMfaEnrollment(db),actor={userId:f.id,sessionId:f.sessionId},enrolled=await mfa.begin(actor);await mfa.verify(actor,totp(enrolled.secret,Math.floor(Date.now()/30000)));}
async function personalSibling(f:Awaited<ReturnType<typeof profileAccount>>){const signedIn=await nativeSignIn(f.email),cookie=signedIn.cookie,session=await nativeSession(cookie);if(!session)throw Error('Actual central sibling session required');return {...f,cookie,sessionId:session.session.id};}
async function personalRevoke(f:Awaited<ReturnType<typeof profileAccount>>,input:unknown,key=randomUUID()){const {nativeAccountHttp:POST}=await import('@erpx/identity-access-server/public/native-account-http'),command=request(issuer,'/api/v1/account/security',f.cookie,'POST',input);command.headers.set('Idempotency-Key',key);return POST(command);}
it('opens only the current personal Account access and display-only security without Company Platform or People rights',async()=>{
 const f=await profileAccount(),other=await profileAccount(),seed=await personalSecurity(f);providerRequestHeaders.value=request(issuer,'/my-access',f.cookie).headers;const {currentAccountSelfAccess}=await import('@erpx/identity-access-server/public/account-self-access');expect(await currentAccountSelfAccess()).toEqual([]);expect(seed).toMatchObject({mfaEnabled:false,mfaFreshUntil:null,legacySessions:0});expect(seed.families).toHaveLength(1);expect(seed.families[0].current).toBe(true);const body=JSON.stringify(seed),token=await db.prepare('SELECT token FROM session WHERE id=?').bind(f.sessionId).first<string>('token');for(const secret of [f.id,f.sessionId,other.id,other.sessionId,token!,'permissions','authority_json','secret'])expect(body).not.toContain(secret);const {nativeAccountHttp:GET}=await import('@erpx/identity-access-server/public/native-account-http');expect((await GET(request(app,'/api/v1/account/security',f.cookie))).status).toBe(404);expect((await GET(request(issuer,'/api/v1/account/security'))).status).toBe(401);expect(await db.prepare('SELECT count(*) n FROM platform_assignments WHERE user_id=?').bind(f.id).first('n')).toBe(0);
});
it('requires real fresh MFA and current own account scope before personal family revocation',async()=>{
 const f=await profileAccount(),foreign=await profileAccount(),first=await personalSecurity(f),input={accountKey:first.accountKey,expectedRevision:first.revision,scope:'family',family:first.families[0].handle,reason:'Reviewing my own sign-in protection'};expect((await personalRevoke(f,input)).status).toBe(403);await personalMfa(f);const seed=await personalSecurity(f),current={...input,expectedRevision:seed.revision};expect((await personalRevoke(f,{...current,userId:foreign.id})).status).toBe(422);expect((await personalRevoke(f,{...current,accountKey:'0'.repeat(64)})).status).toBe(409);expect((await personalRevoke(f,{...current,family:(await personalSecurity(foreign)).families[0].handle})).status).toBe(404);expect((await personalRevoke(f,{...current,expectedRevision:first.revision})).status).toBe(409);const {nativeAccountHttp:POST}=await import('@erpx/identity-access-server/public/native-account-http'),outside=request(issuer,'/api/v1/account/security',f.cookie,'POST',current);outside.headers.set('origin','https://foreign.example.test');expect((await POST(outside)).status).toBe(403);const invalidType=request(issuer,'/api/v1/account/security',f.cookie,'POST',current);invalidType.headers.set('content-type','application/jsonjunk');expect((await POST(invalidType)).status).toBe(415);await db.prepare('UPDATE iam_mfa_sessions SET verified_at=verified_at-300001 WHERE session_id=?').bind(f.sessionId).run();expect((await personalRevoke(f,{...current,expectedRevision:(await personalSecurity(f)).revision})).status).toBe(403);expect(await db.prepare('SELECT count(*) n FROM session WHERE id IN (?,?)').bind(f.sessionId,foreign.sessionId).first('n')).toBe(2);
});
it('revokes one actual own sign-in family through normal SSO semantics and retains exact replay and independent accounts',async()=>{
 const f=await profileAccount(),sibling=await personalSibling(f),foreign=await profileAccount(),child=await childProfileSession(sibling);await personalMfa(f);const seed=await personalSecurity(f),family=seed.families.find(row=>!row.current);if(!family)throw Error('Actual independent sign-in required');const {productSsoFixture}=await import('../../support/product-sso-store-oracle'),store=productSsoFixture(db,'development',{account:issuer,finance:app}),pending=await store.start('finance'),grant=await store.authorize({transactionId:pending.id,state:pending.state,challenge:pending.challenge,parentSessionId:sibling.sessionId}),input={accountKey:seed.accountKey,expectedRevision:seed.revision,scope:'family',family:family.handle,reason:'Reviewing an independently signed-in device'},key=randomUUID(),first=await personalRevoke(f,input,key);expect(first.status).toBe(200);expect(await first.json()).toEqual({data:{revoked:true,count:2,reauthenticate:false}});expect((await personalRevoke(f,input,key)).status).toBe(200);expect((await personalRevoke(f,{...input,reason:'A different captured reason'},key)).status).toBe(409);expect(await nativeSession(child,app)).toBeNull();expect(await nativeSession(foreign.cookie,issuer)).not.toBeNull();await expect(store.consume({audience:'finance',code:grant.code,state:pending.state,browserCookie:pending.browserCookie})).rejects.toThrow('INVALID_SSO_TRANSACTION');expect((await personalSecurity(f)).families).toHaveLength(1);expect(await db.prepare("SELECT count(*) n FROM iam_audit WHERE id=? AND action='account.sessions.revoked'").bind(`account-security:${key}`).first('n')).toBe(1);
});
it('revokes all actual own devices and product sessions without touching another account or issuing a replacement grant',async()=>{
 const f=await profileAccount(),sibling=await personalSibling(f),foreign=await profileAccount(),child=await childProfileSession(sibling);await personalMfa(f);const legacy=randomUUID(),now=new Date().toISOString();await db.prepare('INSERT INTO session(id,token,"userId","createdAt","updatedAt","expiresAt") VALUES(?,?,?,?,?,?)').bind(legacy,randomUUID(),f.id,now,now,new Date(Date.now()+600000).toISOString()).run();const seed=await personalSecurity(f);expect(seed.legacySessions).toBe(1);const command=randomUUID(),result=await personalRevoke(f,{accountKey:seed.accountKey,expectedRevision:seed.revision,scope:'all',reason:'Reviewing all of my devices together'},command);expect(result.status).toBe(200);expect(await result.json()).toEqual({data:{revoked:true,count:4,reauthenticate:true}});expect(await db.prepare('SELECT count(*) n FROM session WHERE "userId"=?').bind(f.id).first('n')).toBe(0);expect(await db.prepare('SELECT count(*) n FROM session WHERE id=?').bind(foreign.sessionId).first('n')).toBe(1);expect(await nativeSession(child,app)).toBeNull();expect((await personalRevoke(f,{accountKey:seed.accountKey,expectedRevision:seed.revision,scope:'all',reason:'Reviewing all of my devices together'},command)).status).toBe(401);expect(await db.prepare('SELECT count(*) n FROM sso_session_bindings WHERE session_id=?').bind(f.sessionId).first('n')).toBe(1);
});
it('rolls personal session revocation receipts audits and all original sessions back after late authenticator or source effects',async()=>{
 for(const fault of ['mfa','session'] as const){const f=await profileAccount();await personalSibling(f);await personalMfa(f);const seed=await personalSecurity(f),family=seed.families.find(row=>!row.current);if(!family)throw Error('Actual independent sign-in required');const key=randomUUID(),trigger=`account_security_${randomUUID().replaceAll('-','')}`,effect=fault==='mfa'?`UPDATE iam_mfa SET enabled=false WHERE user_id='${f.id}'`:`UPDATE session SET "expiresAt"='1970-01-01T00:00:00Z' WHERE id='${f.sessionId}'`,sessions=(await db.prepare('SELECT to_jsonb(row)::text image FROM session row WHERE "userId"=? ORDER BY id').bind(f.id).all()).results;await db.exec(`CREATE FUNCTION ${trigger}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN ${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${trigger} AFTER INSERT ON iam_audit DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='account-security:${key}') EXECUTE FUNCTION ${trigger}()`);try{expect((await personalRevoke(f,{accountKey:seed.accountKey,expectedRevision:seed.revision,scope:'family',family:family.handle,reason:'Original current MFA must survive complete security effects'},key)).status).toBe(409);}finally{await db.exec(`DROP TRIGGER ${trigger} ON iam_audit;DROP FUNCTION ${trigger}()`);}expect((await db.prepare('SELECT to_jsonb(row)::text image FROM session row WHERE "userId"=? ORDER BY id').bind(f.id).all()).results).toEqual(sessions);expect(await db.prepare('SELECT enabled FROM iam_mfa WHERE user_id=?').bind(f.id).first('enabled')).toBe(true);expect(await db.prepare('SELECT count(*) n FROM iam_receipts WHERE id=?').bind(key).first('n')).toBe(0);expect(await db.prepare('SELECT count(*) n FROM iam_audit WHERE id=?').bind(`account-security:${key}`).first('n')).toBe(0);}
});
it('waits for actual normal family deletion before the first personal security source snapshot with zero retries or deadlocks',async()=>{
 const f=await profileAccount(),child=await childProfileSession(f);await personalMfa(f);const actual=await nativeSession(child,app);if(!actual)throw Error('Actual product child required');const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),{nativeAccountHttp:GET}=await import('@erpx/identity-access-server/public/native-account-http'),trigger=`account_family_order_${randomUUID().replaceAll('-','')}`;await db.exec(`CREATE SEQUENCE ${trigger};CREATE FUNCTION ${trigger}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${trigger}');PERFORM pg_sleep(0.4);RETURN OLD;END $$;CREATE TRIGGER ${trigger} BEFORE DELETE ON session FOR EACH ROW WHEN(OLD.id='${actual.session.id}') EXECUTE FUNCTION ${trigger}()`);
 try{const measured=await measureReads(async()=>{const deleting=revokeSsoFamily(db, f.sessionId);let waiting=false;for(let attempt=0;attempt<100;attempt++){waiting=!!await db.prepare(`SELECT is_called FROM ${trigger}`).first('is_called');if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(waiting).toBe(true);const response=await GET(request(issuer,'/api/v1/account/security',f.cookie));await deleting;return response;});expect(measured.result.status).toBe(401);expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);}finally{await db.exec(`DROP TRIGGER ${trigger} ON session;DROP FUNCTION ${trigger}();DROP SEQUENCE ${trigger}`);}
});
it('rejects stale all-device review after a concurrent normal family deletion without deleting the surviving account or retry masking',async()=>{
 const f=await profileAccount(),sibling=await personalSibling(f),child=await childProfileSession(sibling);await personalMfa(f);const seed=await personalSecurity(f),actual=await nativeSession(child,app);if(!actual)throw Error('Actual sibling product child required');const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),trigger=`account_all_order_${randomUUID().replaceAll('-','')}`,command=randomUUID();await db.exec(`CREATE SEQUENCE ${trigger};CREATE FUNCTION ${trigger}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${trigger}');PERFORM pg_sleep(0.4);RETURN OLD;END $$;CREATE TRIGGER ${trigger} BEFORE DELETE ON session FOR EACH ROW WHEN(OLD.id='${actual.session.id}') EXECUTE FUNCTION ${trigger}()`);
 try{const measured=await measureReads(async()=>{const deleting=revokeSsoFamily(db, sibling.sessionId);let waiting=false;for(let attempt=0;attempt<100;attempt++){waiting=!!await db.prepare(`SELECT is_called FROM ${trigger}`).first('is_called');if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(waiting).toBe(true);const response=await personalRevoke(f,{accountKey:seed.accountKey,expectedRevision:seed.revision,scope:'all',reason:'Previously reviewed all-device snapshot'},command);await deleting;return response;});expect(measured.result.status).toBe(409);expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);expect(await db.prepare('SELECT count(*) n FROM session WHERE "userId"=?').bind(f.id).first('n')).toBe(1);expect(await db.prepare('SELECT count(*) n FROM iam_receipts WHERE id=?').bind(command).first('n')).toBe(0);const current=await personalSecurity(f);expect((await personalRevoke(f,{accountKey:current.accountKey,expectedRevision:current.revision,scope:'all',reason:'Reviewed the current surviving sign-in'})).status).toBe(200);}finally{await db.exec(`DROP TRIGGER ${trigger} ON session;DROP FUNCTION ${trigger}();DROP SEQUENCE ${trigger}`);}
});
it('inspects actual own Company and Platform assignments from central Account without selecting a Company role or exposing another account',async()=>{
 await applyMigrations(env.H001_DB,env.STAFF_TEST_MIGRATIONS);const {seedExpenseCompany}=await import('../../../fixtures/expenses/company'),company=await seedExpenseCompany(env.H001_DB,env.H001_FILES),foreign=await seedExpenseCompany(env.H001_DB,env.H001_FILES),f=await profileAccount(company.owner.userId),assignment=randomUUID();await db.prepare("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until) VALUES(?,?,'platform_auditor','[]',0,9999999999999)").bind(assignment,f.id).run();personalHoldingBindings.value=[{id:'h001',slug:'acme',displayName:'Actual isolated Holding'}];providerRequestHeaders.value=request(issuer,'/my-access',f.cookie).headers;
 try{const {currentAccountSelfAccess}=await import('@erpx/identity-access-server/public/account-self-access'),access=await currentAccountSelfAccess();expect(access.map(row=>row.id)).toEqual(expect.arrayContaining([company.owner.assignmentId,assignment]));expect(access.map(row=>row.id)).not.toContain(foreign.owner.assignmentId);expect(access.find(row=>row.id===company.owner.assignmentId)).toMatchObject({active:true,scope:'Company'});expect(access.find(row=>row.id===assignment)).toMatchObject({active:true,company:'Platform',scope:'Platform'});expect(access.find(row=>row.id===company.owner.assignmentId)?.decisions.some(decision=>decision.result==='allowed')).toBe(true);expect(await env.H001_DB.prepare('SELECT count(*) n FROM active_work_contexts WHERE session_id=?').bind(f.sessionId).first('n')).toBe(0);await env.H001_DB.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(company.owner.assignmentId).run();expect((await currentAccountSelfAccess()).find(row=>row.id===company.owner.assignmentId)?.active).toBe(false);await revokeSsoFamily(db, f.sessionId);await expect(currentAccountSelfAccess()).rejects.toThrow();}finally{personalHoldingBindings.value=[];providerRequestHeaders.value=new Headers();}
});

async function accountQuickRequest(f:{cookie:string},input?:unknown,key=randomUUID(),area='my-access'){
 const req=request(issuer,`/api/v1/account/quick-access/${area}`,f.cookie,input===undefined?'GET':'POST',input);if(input!==undefined)req.headers.set('Idempotency-Key',key);providerRequestHeaders.value=req.headers;const route=await import('@erpx/product-account-ui/routes/api/v1/account/quick-access/[area]/route');return input===undefined?route.GET(req,{params:Promise.resolve({area})}):route.POST(req,{params:Promise.resolve({area})});
}
it('accountQuickControlFamily holds a normally authenticated Account family through its personal shortcut Control commit without retry masking',async()=>{
 await import('@erpx/product-account-ui/routes/api/v1/account/quick-access/[area]/route');
 const f=await profileAccount(),name='account_quick_family_'+randomUUID().replaceAll('-',''),gate=await db.pool.connect(),pid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);await db.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0));RETURN NEW;END $$;CREATE TRIGGER ${name} BEFORE INSERT ON quick_access_preferences FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${name}()`);
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),measured=await measureReads(async()=>{const saving=accountQuickRequest(f,{pinnedIds:['roles'],expectedVersion:0});let signingOut:Promise<Response|null>|undefined,signedOut=false,waiting=false;
 try{let entered=false;for(let i=0;i<100;i++){entered=!!await db.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(pid).first();if(entered)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(entered).toBe(true);signingOut=productSignOut(request(issuer,'/api/auth/sign-out',f.cookie,'POST')).then(response=>{signedOut=true;return response;});for(let i=0;i<100&&!signedOut;i++){waiting=!!await db.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect({waiting,signedOut}).toEqual({waiting:true,signedOut:false});}
 finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([saving,...(signingOut?[signingOut]:[])]);gate.release();await db.exec(`DROP TRIGGER ${name} ON quick_access_preferences;DROP FUNCTION ${name}()`);}
 const response=await saving;expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:['roles'],version:1}});expect((await signingOut)?.status).toBe(200);expect((await accountQuickRequest(f)).status).toBe(401);});expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);
});
it('accountQuickControlExpiry rolls back its personal shortcut and exact receipt after the actual central absolute lifetime expires during deferred effects',async()=>{
 await import('@erpx/product-account-ui/routes/api/v1/account/quick-access/[area]/route');const f=await profileAccount(),command=randomUUID(),name='account_quick_expiry_'+randomUUID().replaceAll('-',''),deadline=Date.now()+1500;await db.prepare('UPDATE sso_session_bindings SET absolute_expires_at=? WHERE session_id=?').bind(deadline,f.sessionId).run();await db.exec(`CREATE SEQUENCE ${name}_fired;CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${name}_fired');PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${name} AFTER INSERT ON quick_access_preference_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='${command}') EXECUTE FUNCTION ${name}()`);
 try{const response=await accountQuickRequest(f,{pinnedIds:['roles'],expectedVersion:0},command);expect(await db.prepare(`SELECT is_called FROM ${name}_fired`).first('is_called')).toBe(true);expect(Date.now()).toBeGreaterThan(deadline);expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await db.exec(`DROP TRIGGER ${name} ON quick_access_preference_receipts;DROP FUNCTION ${name}();DROP SEQUENCE ${name}_fired`);}
 expect(await db.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(f.id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();
});
it('accountQuickControlUnverified preserves original own-account shortcuts for a normally authenticated unverified Account without Company or Platform authority',async()=>{
 const f=await profileAccount();await db.prepare('UPDATE "user" SET "emailVerified"=0 WHERE id=?').bind(f.id).run();expect(await(await accountQuickRequest(f)).json()).toEqual({data:{pinnedIds:null,version:0}});const response=await accountQuickRequest(f,{pinnedIds:['roles'],expectedVersion:0});expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:['roles'],version:1}});expect(await db.prepare('SELECT 1 FROM platform_assignments WHERE user_id=?').bind(f.id).first()).toBeNull();expect(personalHoldingBindings.value).toEqual([]);
});
it('accountQuickControlScope preserves actual self-account CAS exact receipts surfaces legacy sign-in and unavailable pin policy without conferring work authority',async()=>{
 const f=await profileAccount(),other=await profileAccount();expect(await(await accountQuickRequest(f)).json()).toEqual({data:{pinnedIds:null,version:0}});expect(await(await accountQuickRequest(f,{pinnedIds:[],expectedVersion:0})).json()).toEqual({data:{pinnedIds:[],version:1}});const responses=await Promise.all([{pinnedIds:['roles'],expectedVersion:1},{pinnedIds:null,expectedVersion:1}].map(input=>accountQuickRequest(f,input)));expect(responses.map(response=>response.status).sort()).toEqual([200,409]);const command=randomUUID(),input={pinnedIds:['roles'],expectedVersion:2};expect(await(await accountQuickRequest(f,input,command)).json()).toEqual({data:{pinnedIds:['roles'],version:3}});expect(await(await accountQuickRequest(f,input,command)).json()).toEqual({data:{pinnedIds:['roles'],version:3}});expect((await accountQuickRequest(f,{...input,pinnedIds:[]},command)).status).toBe(409);expect((await accountQuickRequest(f,{pinnedIds:['workspace'],expectedVersion:3})).status).toBe(403);expect(await(await accountQuickRequest(f,undefined,randomUUID(),'security')).json()).toEqual({data:{pinnedIds:null,version:0}});expect(await(await accountQuickRequest(other)).json()).toEqual({data:{pinnedIds:null,version:0}});expect((await accountQuickRequest(other,input,command)).status).toBe(409);expect((await accountQuickRequest(f,{...input,userId:other.id})).status).toBe(422);expect((await accountQuickRequest(f,undefined,randomUUID(),'not-an-account-area')).status).toBe(404);expect((await accountQuickRequest(f,undefined,randomUUID(),'work-role')).status).toBe(422);
 const {POST}=await import('@erpx/product-account-ui/routes/api/v1/account/quick-access/[area]/route'),outside=request(issuer,'/api/v1/account/quick-access/my-access',f.cookie,'POST',{pinnedIds:['roles'],expectedVersion:3});outside.headers.set('origin','https://outside.example.test');outside.headers.set('Idempotency-Key',randomUUID());providerRequestHeaders.value=outside.headers;expect((await POST(outside,{params:Promise.resolve({area:'my-access'})})).status).toBe(403);
 const {createAuth}=await import('@erpx/identity-access-server/public/auth'),origin='https://console-dev-erpx.jesadakorn.com',signedIn=await(await createAuth(origin)).handler(request(origin,'/api/auth/sign-in/email','','POST',{email:f.email,password:fixturePassword}));expect(signedIn.status).toBe(200);const legacy=request(origin,'/api/v1/account/quick-access/my-access',cookies(signedIn),'POST',{pinnedIds:['security'],expectedVersion:3});legacy.headers.set('Idempotency-Key',randomUUID());providerRequestHeaders.value=legacy.headers;expect(await(await POST(legacy,{params:Promise.resolve({area:'my-access'})})).json()).toEqual({data:{pinnedIds:['security'],version:4}});expect(await db.prepare('SELECT 1 FROM platform_assignments WHERE user_id IN(?,?)').bind(f.id,other.id).first()).toBeNull();expect(personalHoldingBindings.value).toEqual([]);
});

async function frontQuickAccount(kind:'pos'|'pms',existing?:Awaited<ReturnType<typeof profileAccount>>){
 const f=existing??await profileAccount(),origin=`https://${kind}-dev-erpx.jesadakorn.com`,{nativeTestSsoRequest}=await import('../../support/native-account-sso'),start=await nativeTestSsoRequest(request(origin,'/sso/start?next=%2Ffront-access'),'start');expect(start.status).toBe(303);const authorizeUrl=new URL(start.headers.get('location')!),authorize=await nativeTestSsoRequest(request(issuer,authorizeUrl.pathname+authorizeUrl.search,f.cookie),'authorize');expect(authorize.status).toBe(303);const callbackUrl=new URL(authorize.headers.get('location')!),callback=await nativeTestSsoRequest(request(origin,callbackUrl.pathname+callbackUrl.search,cookies(start)),'callback');expect(callback.status).toBe(303);const cookie=cookies(callback),session=await nativeSession(cookie,origin);if(!session)throw Error('Actual normal Front product child required');return {...f,centralCookie:f.cookie,parentSessionId:f.sessionId,cookie,origin,sessionId:session.session.id};
}
async function frontQuickRequest(f:{cookie:string;origin:string},input?:unknown,key=randomUUID()){
 const req=request(f.origin,'/api/v1/front-access/quick-access',f.cookie,input===undefined?'GET':'POST',input);if(input!==undefined)req.headers.set('Idempotency-Key',key);providerRequestHeaders.value=req.headers;const route=await import('@erpx/platform-workplace/routes/api/v1/front-access/quick-access/route');return input===undefined?route.GET(req):route.POST(req);
}
it.each(['pos','pms'] as const)('frontQuickControlFamily holds a normal %s picker family through the actual personal shortcut Control save',async kind=>{
 await import('@erpx/platform-workplace/routes/api/v1/front-access/quick-access/route');const f=await frontQuickAccount(kind),name='front_quick_family_'+randomUUID().replaceAll('-',''),gate=await db.pool.connect(),pid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);await db.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0));RETURN NEW;END $$;CREATE TRIGGER ${name} BEFORE INSERT ON quick_access_preferences FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${name}()`);
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),measured=await measureReads(async()=>{const saving=frontQuickRequest(f,{pinnedIds:[],expectedVersion:0});let signingOut:Promise<Response|null>|undefined,signedOut=false,waiting=false;
 try{let entered=false;for(let i=0;i<100;i++){entered=!!await db.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(pid).first();if(entered)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(entered).toBe(true);signingOut=productSignOut(request(f.origin,'/api/auth/sign-out',f.cookie,'POST')).then(response=>{signedOut=true;return response;});for(let i=0;i<100&&!signedOut;i++){waiting=!!await db.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect({waiting,signedOut}).toEqual({waiting:true,signedOut:false});}
 finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([saving,...(signingOut?[signingOut]:[])]);gate.release();await db.exec(`DROP TRIGGER ${name} ON quick_access_preferences;DROP FUNCTION ${name}()`);}
 const response=await saving;expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[],version:1}});expect((await signingOut)?.status).toBe(200);expect((await frontQuickRequest(f)).status).toBe(401);});expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);
});
it.each(['pos','pms'] as const)('frontQuickControlExpiry rolls back the actual %s personal preference and receipt at the native child absolute lifetime',async kind=>{
 await import('@erpx/platform-workplace/routes/api/v1/front-access/quick-access/route');const f=await frontQuickAccount(kind),command=randomUUID(),name='front_quick_expiry_'+randomUUID().replaceAll('-',''),deadline=Date.now()+1500;await db.prepare('UPDATE sso_session_bindings SET absolute_expires_at=? WHERE session_id=?').bind(deadline,f.sessionId).run();await db.exec(`CREATE SEQUENCE ${name}_fired;CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${name}_fired');PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${name} AFTER INSERT ON quick_access_preference_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='${command}') EXECUTE FUNCTION ${name}()`);
 try{const response=await frontQuickRequest(f,{pinnedIds:[],expectedVersion:0},command);expect(await db.prepare(`SELECT is_called FROM ${name}_fired`).first('is_called')).toBe(true);expect(Date.now()).toBeGreaterThan(deadline);expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await db.exec(`DROP TRIGGER ${name} ON quick_access_preference_receipts;DROP FUNCTION ${name}();DROP SEQUENCE ${name}_fired`);}
 expect(await db.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(f.id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();
});
it.each(['pos','pms'] as const)('frontQuickControlUnverified preserves original own-account %s picker preferences without Company or Platform authority',async kind=>{
 const f=await frontQuickAccount(kind);await db.prepare('UPDATE "user" SET "emailVerified"=0 WHERE id=?').bind(f.id).run();expect(await(await frontQuickRequest(f)).json()).toEqual({data:{pinnedIds:null,version:0}});const response=await frontQuickRequest(f,{pinnedIds:[],expectedVersion:0});expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[],version:1}});expect(await db.prepare('SELECT 1 FROM platform_assignments WHERE user_id=?').bind(f.id).first()).toBeNull();expect(personalHoldingBindings.value).toEqual([]);
});
it('frontQuickControlScope preserves actual app and account isolation CAS exact receipts unavailable Company pins and the original declared legacy Front session',async()=>{
 const f=await frontQuickAccount('pos'),pms=await frontQuickAccount('pms',{...f,cookie:f.centralCookie,sessionId:f.parentSessionId}),other=await frontQuickAccount('pos');expect(await(await frontQuickRequest(f)).json()).toEqual({data:{pinnedIds:null,version:0}});expect(await(await frontQuickRequest(f,{pinnedIds:[],expectedVersion:0})).json()).toEqual({data:{pinnedIds:[],version:1}});const changes=await Promise.all([{pinnedIds:[],expectedVersion:1},{pinnedIds:null,expectedVersion:1}].map(input=>frontQuickRequest(f,input)));expect(changes.map(response=>response.status).sort()).toEqual([200,409]);const command=randomUUID(),input={pinnedIds:[],expectedVersion:2};for(let i=0;i<2;i++)expect(await(await frontQuickRequest(f,input,command)).json()).toEqual({data:{pinnedIds:[],version:3}});expect((await frontQuickRequest(f,{...input,pinnedIds:null},command)).status).toBe(409);expect((await frontQuickRequest(f,{pinnedIds:['company:test:unowned'],expectedVersion:3})).status).toBe(403);expect(await(await frontQuickRequest(pms)).json()).toEqual({data:{pinnedIds:null,version:0}});expect((await frontQuickRequest(pms,input,command)).status).toBe(409);expect(await(await frontQuickRequest(other)).json()).toEqual({data:{pinnedIds:null,version:0}});expect((await frontQuickRequest(other,input,command)).status).toBe(409);
 const {POST}=await import('@erpx/platform-workplace/routes/api/v1/front-access/quick-access/route'),outside=request(f.origin,'/api/v1/front-access/quick-access',f.cookie,'POST',{pinnedIds:[],expectedVersion:3});outside.headers.set('origin','https://outside.example.test');outside.headers.set('Idempotency-Key',randomUUID());providerRequestHeaders.value=outside.headers;expect((await POST(outside)).status).toBe(403);expect((await frontQuickRequest({...f,cookie:f.centralCookie})).status).toBe(401);
 const previous=process.env.ERPX_FRONT_POS_ORIGIN,origin='https://pos-legacy.example.test';vi.stubEnv('ERPX_FRONT_POS_ORIGIN',origin);
 try{const {createAuth}=await import('@erpx/identity-access-server/public/auth'),signedIn=await(await createAuth(origin)).handler(request(origin,'/api/auth/sign-in/email','','POST',{email:f.email,password:fixturePassword}));expect(signedIn.status).toBe(200);const legacy={cookie:cookies(signedIn),origin};expect(await(await frontQuickRequest(legacy,{pinnedIds:null,expectedVersion:3})).json()).toEqual({data:{pinnedIds:null,version:4}});}finally{if(previous===undefined)delete process.env.ERPX_FRONT_POS_ORIGIN;else process.env.ERPX_FRONT_POS_ORIGIN=previous;}
 expect(await db.prepare('SELECT 1 FROM platform_assignments WHERE user_id IN(?,?)').bind(f.id,other.id).first()).toBeNull();expect(personalHoldingBindings.value).toEqual([]);
});

type CompanyFrontAccount=Awaited<ReturnType<typeof frontQuickAccount>>&{holdingSlug:string;companySlug:string;companyId:string;app:'pos'|'pms'};
async function withCompanyFrontAccount(kind:'pos'|'pms',run:(account:CompanyFrontAccount)=>Promise<void>){
 await applyMigrations(env.H001_DB,env.STAFF_TEST_MIGRATIONS);const {seedExpenseCompany}=await import('../../../fixtures/expenses/company'),company=await seedExpenseCompany(env.H001_DB,env.H001_FILES),account=await frontQuickAccount(kind,await profileAccount(company.owner.userId)),slug=await env.H001_DB.prepare('SELECT slug FROM organization_nodes WHERE id=?').bind(company.company).first<string>('slug');if(!slug)throw Error('Actual native Front Company slug required');const before=personalHoldingBindings.value;personalHoldingBindings.value=[{id:'h001',slug:'test',displayName:'Actual isolated Front Holding'}];
 try{await run({...account,holdingSlug:'test',companySlug:slug,companyId:company.company,app:kind});}finally{personalHoldingBindings.value=before;providerRequestHeaders.value=new Headers();}
}
async function companyFrontQuickRequest(f:CompanyFrontAccount,input?:unknown,key=randomUUID()){
 const req=request(f.origin,`/api/v1/front/${f.holdingSlug}/${f.companySlug}/${f.app}/quick-access`,f.cookie,input===undefined?'GET':'POST',input);req.headers.set('x-erpx-front-location','holding');if(input!==undefined)req.headers.set('Idempotency-Key',key);providerRequestHeaders.value=req.headers;const route=await import('@erpx/platform-workplace/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route'),context={params:Promise.resolve({holdingSlug:f.holdingSlug,companySlug:f.companySlug,app:f.app,path:['quick-access']})};return input===undefined?route.GET(req,context):route.POST(req,context);
}
it.each(['pos','pms'] as const)('frontCompanyQuickControlFamily holds the actual normally selected %s Company role through its Control preference commit',async kind=>{
 await import('@erpx/platform-workplace/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route');await withCompanyFrontAccount(kind,async f=>{
 const baseline=await companyFrontQuickRequest(f);expect(baseline.status).toBe(200);expect(await baseline.json()).toEqual({data:{pinnedIds:null,version:0}});const name='front_company_quick_family_'+randomUUID().replaceAll('-',''),gate=await db.pool.connect(),pid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);await db.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0));RETURN NEW;END $$;CREATE TRIGGER ${name} BEFORE INSERT ON quick_access_preferences FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${name}()`);
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),measured=await measureReads(async()=>{const saving=companyFrontQuickRequest(f,{pinnedIds:[],expectedVersion:0});let signingOut:Promise<Response|null>|undefined,signedOut=false,waiting=false;
 try{let entered=false;for(let i=0;i<100;i++){entered=!!await db.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(pid).first();if(entered)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(entered).toBe(true);signingOut=productSignOut(request(f.origin,'/api/auth/sign-out',f.cookie,'POST')).then(response=>{signedOut=true;return response;});for(let i=0;i<100&&!signedOut;i++){waiting=!!await db.prepare("SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND NOT granted LIMIT 1").first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect({waiting,signedOut}).toEqual({waiting:true,signedOut:false});}
 finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([saving,...(signingOut?[signingOut]:[])]);gate.release();await db.exec(`DROP TRIGGER ${name} ON quick_access_preferences;DROP FUNCTION ${name}()`);}
 const response=await saving;expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[],version:1}});expect((await signingOut)?.status).toBe(200);expect((await companyFrontQuickRequest(f)).status).toBe(401);});expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);
 });
});
it.each(['pos','pms'] as const)('frontCompanyQuickControlExpiry rolls back actual %s Company shortcuts and receipt after the native child absolute deadline',async kind=>{
 await import('@erpx/platform-workplace/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route');await withCompanyFrontAccount(kind,async f=>{expect((await companyFrontQuickRequest(f)).status).toBe(200);const command=randomUUID(),name='front_company_quick_expiry_'+randomUUID().replaceAll('-',''),deadline=Date.now()+1500;await db.prepare('UPDATE sso_session_bindings SET absolute_expires_at=? WHERE session_id=?').bind(deadline,f.sessionId).run();await db.exec(`CREATE SEQUENCE ${name}_fired;CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${name}_fired');PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${name} AFTER INSERT ON quick_access_preference_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.id='${command}') EXECUTE FUNCTION ${name}()`);
 try{const response=await companyFrontQuickRequest(f,{pinnedIds:[],expectedVersion:0},command);expect(await db.prepare(`SELECT is_called FROM ${name}_fired`).first('is_called')).toBe(true);expect(Date.now()).toBeGreaterThan(deadline);expect(response.status).toBe(401);expect(await response.json()).toMatchObject({error:{code:'SESSION_REVOKED'}});}finally{await db.exec(`DROP TRIGGER ${name} ON quick_access_preference_receipts;DROP FUNCTION ${name}();DROP SEQUENCE ${name}_fired`);}expect(await db.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(f.id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();});
});
it.each(['pos','pms'] as const)('frontCompanyQuickControlBody refreshes the actual %s Holding role after a streamed body before any Control preference write',async kind=>{
 await withCompanyFrontAccount(kind,async f=>{expect((await companyFrontQuickRequest(f)).status).toBe(200);let entered!:()=>void,controller!:ReadableStreamDefaultController<Uint8Array>;const ready=new Promise<void>(resolve=>{entered=resolve;}),stream=new ReadableStream<Uint8Array>({start(value){controller=value;},pull(){entered();return new Promise<void>(()=>{});}},{highWaterMark:0}),command=randomUUID(),init:RequestInit&{duplex:'half'}={method:'POST',headers:{host:new URL(f.origin).host,origin:f.origin,cookie:f.cookie,'content-type':'application/json','Idempotency-Key':command,'x-erpx-front-location':'holding'},body:stream,duplex:'half'},req=new Request(`${f.origin}/api/v1/front/${f.holdingSlug}/${f.companySlug}/${f.app}/quick-access`,init);providerRequestHeaders.value=req.headers;const {POST}=await import('@erpx/platform-workplace/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route'),writing=POST(req,{params:Promise.resolve({holdingSlug:f.holdingSlug,companySlug:f.companySlug,app:f.app,path:['quick-access']})});
 try{await Promise.race([ready,writing.then(response=>{throw Error('Expected actual bounded Front body, got '+response.status);})]);await env.H001_DB.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE user_id=? AND company_id=?').bind(f.id,f.companyId).run();}finally{controller.enqueue(new TextEncoder().encode(JSON.stringify({pinnedIds:[],expectedVersion:0})));controller.close();}
 // Front now resolves the explicit Company rather than falling back to its
 // cookie. The refreshed owner rejects the revoked role before either write.
 const response=await writing;expect({status:response.status,body:await response.json()}).toMatchObject({status:403,body:{error:{code:'FRONT_ACCESS_DENIED'}}});expect(await db.prepare('SELECT 1 FROM quick_access_preferences WHERE user_id=?').bind(f.id).first()).toBeNull();expect(await db.prepare('SELECT 1 FROM quick_access_preference_receipts WHERE id=?').bind(command).first()).toBeNull();
 });
});
it.each(['pos','pms'] as const)('frontCompanyQuickControlScope preserves actual %s actions CAS replay legacy Front auth and unverified own-account preference policy',async kind=>{
 await withCompanyFrontAccount(kind,async f=>{const pin=kind==='pos'?'history':'dashboard',command=randomUUID(),input={pinnedIds:[pin],expectedVersion:0};await db.prepare('UPDATE "user" SET "emailVerified"=0 WHERE id=?').bind(f.id).run();for(let i=0;i<2;i++){const response=await companyFrontQuickRequest(f,input,command);expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[pin],version:1}});}const changes=await Promise.all([{pinnedIds:[],expectedVersion:1},{pinnedIds:null,expectedVersion:1}].map(value=>companyFrontQuickRequest(f,value)));expect(changes.map(response=>response.status).sort()).toEqual([200,409]);expect((await companyFrontQuickRequest(f,{pinnedIds:['not-an-authorized-action'],expectedVersion:2})).status).toBe(403);
 const previous=process.env[kind==='pos'?'ERPX_FRONT_POS_ORIGIN':'ERPX_FRONT_PMS_ORIGIN'],origin=`https://${kind}-company-legacy.example.test`,setting=kind==='pos'?'ERPX_FRONT_POS_ORIGIN':'ERPX_FRONT_PMS_ORIGIN';vi.stubEnv(setting,origin);
 try{const {createAuth}=await import('@erpx/identity-access-server/public/auth'),signedIn=await(await createAuth(origin)).handler(request(origin,'/api/auth/sign-in/email','','POST',{email:f.email,password:fixturePassword}));expect(signedIn.status).toBe(200);const response=await companyFrontQuickRequest({...f,cookie:cookies(signedIn),origin},{pinnedIds:[pin],expectedVersion:2});expect(response.status).toBe(200);expect(await response.json()).toEqual({data:{pinnedIds:[pin],version:3}});}finally{if(previous===undefined)delete process.env[setting];else process.env[setting]=previous;}
 const route=await import('@erpx/platform-workplace/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route'),wrong=request(f.origin,`/api/v1/front/${f.holdingSlug}/${f.companySlug}/${f.app}/quick-access`,f.cookie);wrong.headers.set('x-erpx-front-company','another-company');providerRequestHeaders.value=wrong.headers;expect((await route.GET(wrong,{params:Promise.resolve({holdingSlug:f.holdingSlug,companySlug:f.companySlug,app:f.app,path:['quick-access']})})).status).toBe(404);expect((await db.prepare('SELECT surface,context_key,version FROM quick_access_preferences WHERE user_id=?').bind(f.id).all()).results).toEqual([{surface:'front-'+kind,context_key:f.companyId,version:3}]);
 });
});

type AccountSettingsKind='profile'|'product-preferences';
async function accountSettingsFixture(kind:AccountSettingsKind){
 const f=await profileAccount();if(kind==='profile')return {...f,origin:issuer};
 const cookie=await childProfileSession(f),session=await nativeSession(cookie,app);if(!session)throw Error('Actual normal product settings session required');return {...f,cookie,origin:app,sessionId:session.session.id};
}
async function accountSettingsRequest(f:Awaited<ReturnType<typeof accountSettingsFixture>>,kind:AccountSettingsKind,method:'GET'|'PATCH'='GET'){
 const path=kind==='profile'?'/api/v1/account/profile':'/api/v1/account/preferences',input=kind==='profile'?f.input:{accountKey:f.input.accountKey,expectedVersion:0,language:'th',appearance:'dark'},route=kind==='profile'?profileRoute:preferenceRoute;return route[method](request(f.origin,path,f.cookie,method,method==='PATCH'?input:undefined));
}
it.each(['profile','product-preferences'] as const)('accountSettingsControlFamily queues a real normal sign-out behind the original %s owner save without retry masking',async kind=>{
 const f=await accountSettingsFixture(kind);expect((await accountSettingsRequest(f,kind)).status).toBe(200);const name='settings_family_'+randomUUID().replaceAll('-',''),gate=await db.pool.connect(),gatePid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);await db.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0));RETURN NEW;END $$;CREATE TRIGGER ${name} BEFORE INSERT ON account_preferences FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${name}()`);
 const {measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),{productSignOut}=await import('../../support/identity-oracle/product-sso'),measured=await measureReads(async()=>{const saving=accountSettingsRequest(f,kind,'PATCH');let signingOut:Promise<Response|null>|undefined,signedOut=false,waiting=false;
 try{let savingPid:number|undefined;for(let i=0;i<100;i++){const row=await db.prepare('SELECT pid FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(gatePid).first<{pid:number}>();if(row){savingPid=Number(row.pid);break;}await new Promise(resolve=>setTimeout(resolve,10));}expect(savingPid).toBeDefined();signingOut=productSignOut(request(f.origin,'/api/auth/sign-out',f.cookie,'POST')).then(response=>{signedOut=true;return response;});for(let i=0;i<100&&!signedOut;i++){waiting=!!await db.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(savingPid!).first();if(waiting)break;await new Promise(resolve=>setTimeout(resolve,10));}expect({waiting,signedOut}).toEqual({waiting:true,signedOut:false});}
 finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([saving,...(signingOut?[signingOut]:[])]);gate.release();await db.exec(`DROP TRIGGER ${name} ON account_preferences;DROP FUNCTION ${name}()`);}
 const response=await saving;expect(response.status).toBe(200);expect(await response.json()).toMatchObject({data:kind==='profile'?{name:f.input.name,preferences:{language:'th',appearance:'dark',version:1}}:{key:f.input.accountKey,preference:{language:'th',appearance:'dark',version:1}}});expect((await signingOut)?.status).toBe(200);expect((await accountSettingsRequest(f,kind)).status).toBe(401);});expect(measured.metrics.deadlockFailures??0).toBe(0);expect(measured.metrics.serializationFailures??0).toBe(0);expect(measured.metrics.transactionRetries??0).toBe(0);
});
it.each(['profile','product-preferences'] as const)('accountSettingsControlExpiry rolls back the original %s settings save after actual native absolute lifetime expiry in deferred effects',async kind=>{
 const f=await accountSettingsFixture(kind);expect((await accountSettingsRequest(f,kind)).status).toBe(200);const name='settings_expiry_'+randomUUID().replaceAll('-',''),deadline=Date.now()+1500;await db.prepare('UPDATE sso_session_bindings SET absolute_expires_at=? WHERE session_id=?').bind(deadline,f.sessionId).run();await db.exec(`CREATE SEQUENCE ${name}_fired;CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${name}_fired');PERFORM pg_sleep(1.7);RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${name} AFTER INSERT ON account_preferences DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.user_id='${f.id}') EXECUTE FUNCTION ${name}()`);
 try{const response=await accountSettingsRequest(f,kind,'PATCH');expect(await db.prepare(`SELECT is_called FROM ${name}_fired`).first('is_called')).toBe(true);expect(Date.now()).toBeGreaterThan(deadline);expect({status:response.status,body:await response.json()}).toMatchObject({status:401,body:{error:{code:'SESSION_REVOKED'}}});}finally{await db.exec(`DROP TRIGGER ${name} ON account_preferences;DROP FUNCTION ${name}();DROP SEQUENCE ${name}_fired`);}expect(await db.prepare('SELECT 1 FROM account_preferences WHERE user_id=?').bind(f.id).first()).toBeNull();expect(await db.prepare('SELECT name FROM "user" WHERE id=?').bind(f.id).first('name')).toBe(f.name);
});
it.each(['profile','product-preferences'] as const)('accountSettingsControlUnverified preserves the original unverified self-account %s policy without Company or Platform grants',async kind=>{
 const f=await accountSettingsFixture(kind);await db.prepare('UPDATE "user" SET "emailVerified"=0 WHERE id=?').bind(f.id).run();expect((await accountSettingsRequest(f,kind)).status).toBe(200);const response=await accountSettingsRequest(f,kind,'PATCH');expect(response.status).toBe(200);expect(await response.json()).toMatchObject({data:kind==='profile'?{name:f.input.name,preferences:{language:'th',appearance:'dark',version:1}}:{key:f.input.accountKey,preference:{language:'th',appearance:'dark',version:1}}});expect(await db.prepare('SELECT 1 FROM platform_assignments WHERE user_id=?').bind(f.id).first()).toBeNull();expect(personalHoldingBindings.value).toEqual([]);
});

async function adminDiscoverySession(f:Awaited<ReturnType<typeof profileAccount>>){
 const {nativeTestSsoRequest}=await import('../../support/native-account-sso'),started=await nativeTestSsoRequest(request(adminOrigin,'/sso/start?next=%2F'),'start'),authorizeUrl=new URL(started.headers.get('location')!),authorized=await nativeTestSsoRequest(request(issuer,authorizeUrl.pathname+authorizeUrl.search,f.cookie),'authorize'),callbackUrl=new URL(authorized.headers.get('location')!),callback=await nativeTestSsoRequest(request(adminOrigin,callbackUrl.pathname+callbackUrl.search,cookies(started)),'callback');expect(callback.status).toBe(303);const cookie=cookies(callback),session=await nativeSession(cookie,adminOrigin);if(!session)throw Error('Actual normal Admin session required');return {...f,cookie,sessionId:session.session.id};
}
async function withAdminDiscovery(run:(f:Awaited<ReturnType<typeof seedAdminDiscovery>>)=>Promise<void>){
 const f=await seedAdminDiscovery(),before=personalHoldingBindings.value;personalHoldingBindings.value=[{id:'h001',slug:'test',displayName:'Actual isolated Admin Holding'}];try{providerRequestHeaders.value=request(adminOrigin,'/apps',f.account.cookie).headers;await run(f);}finally{personalHoldingBindings.value=before;providerRequestHeaders.value=new Headers();}
}
async function seedAdminDiscovery(){
 await applyMigrations(env.H001_DB,env.STAFF_TEST_MIGRATIONS);const {seedExpenseCompany}=await import('../../../fixtures/expenses/company'),company=await seedExpenseCompany(env.H001_DB,env.H001_FILES),central=await profileAccount(company.owner.userId);await env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(['identity_access']),company.owner.assignmentId).run();return {...company,central,account:await adminDiscoverySession(central)};
}
it('normalAdminDiscoveryScope isolates actual Company Branch Department account and normal session families without selecting a role',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget}=await import('@erpx/identity-access-server/public/admin-workspace'),{readWorkSelection}=await import('@erpx/work-projection-server/public/work-role-store'),{seedExpenseCompany}=await import('../../../fixtures/expenses/company'),other=await seedExpenseCompany(env.H001_DB,env.H001_FILES),reader=adminWorkspaceAvailabilityReader(),input=(company:string,path:string)=>{const parsed=adminWorkspaceTarget(company,path);if(!parsed)throw Error('Actual Admin target required');return parsed;},base='/holdings/test',tail='/administration/technology/settings/roles',own=input(f.company,base+tail);
 expect(await readWorkSelection(env.H001_DB,f.account.sessionId,f.account.id,f.company)).toBeNull();for(const path of [base+tail,`${base}/branches/${f.branch}${tail}`,`${base}/branches/${f.branch}/departments/${f.department}${tail}`])expect(await reader(input(f.company,path))).toBe(true);expect(await readWorkSelection(env.H001_DB,f.account.sessionId,f.account.id,f.company)).toBeNull();
 await expect(reader(input(other.company,base+tail))).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});await expect(reader(input(f.company,`${base}/branches/${other.branch}${tail}`))).rejects.toThrow('WORKSPACE_NOT_FOUND');await expect(reader(input(f.company,`${base}/branches/${f.branch}/departments/${other.department}${tail}`))).rejects.toThrow('WORKSPACE_NOT_FOUND');
 const stranger=await adminDiscoverySession(await profileAccount());providerRequestHeaders.value=request(adminOrigin,'/apps',stranger.cookie).headers;await expect(reader(own)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});
 const signedIn=await nativeSignIn(f.central.email),second=await adminDiscoverySession({...f.central,cookie:signedIn.cookie});providerRequestHeaders.value=request(adminOrigin,'/apps',second.cookie).headers;expect(await reader(own)).toBe(true);const {productSignOut}=await import('../../support/identity-oracle/product-sso');expect((await productSignOut(request(adminOrigin,'/api/auth/sign-out',f.account.cookie,'POST')))?.status).toBe(200);providerRequestHeaders.value=request(adminOrigin,'/apps',f.account.cookie).headers;await expect(reader(own)).rejects.toThrow('UNAUTHENTICATED');providerRequestHeaders.value=request(adminOrigin,'/apps',second.cookie).headers;expect(await reader(own)).toBe(true);expect(await readWorkSelection(env.H001_DB,second.sessionId,second.id,f.company)).toBeNull();
 });
});
it('normalAdminDiscoveryVersion repeats native assignment version and revocation after discovery and leaves normal role page and choose fresh',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget,adminWorkRoleChoices,adminWorkspaceRequest}=await import('@erpx/identity-access-server/public/admin-workspace'),{readWorkSelection}=await import('@erpx/work-projection-server/public/work-role-store'),input=adminWorkspaceTarget(f.company,'/holdings/test/administration/technology/settings/roles?q=own#draft');if(!input)throw Error('Actual Admin target required');const reader=adminWorkspaceAvailabilityReader();expect(await reader(input)).toBe(true);const before=await adminWorkRoleChoices(input),owner=before.options.find(item=>item.assignmentId===f.owner.assignmentId);expect(owner?.assignmentVersion).toBe(1);
 const choose=(version:number,revision:number)=>{const req=new Request(adminOrigin+'/admin/launch',{method:'POST',headers:{host:new URL(adminOrigin).host,origin:adminOrigin,cookie:f.account.cookie,'content-type':'application/x-www-form-urlencoded'},body:new URLSearchParams({companyId:f.company,next:input.target,assignmentId:f.owner.assignmentId,assignmentVersion:String(version),revision:String(revision)})});providerRequestHeaders.value=req.headers;return adminWorkspaceRequest(req);};
 await env.H001_DB.prepare('UPDATE assignments SET version=version+1 WHERE id=?').bind(f.owner.assignmentId).run();expect(await reader(input)).toBe(true);const changed=await adminWorkRoleChoices(input);expect(changed.options).toMatchObject([{assignmentId:f.owner.assignmentId,assignmentVersion:2}]);const stale=await choose(1,before.revision);expect(stale.status).toBe(303);expect(new URL(stale.headers.get('location')!).searchParams.get('notice')).toBe('access-changed');const latest=await adminWorkRoleChoices(input),selected=await choose(2,latest.revision);expect(selected.status).toBe(303);expect(new URL(selected.headers.get('location')!).pathname).toBe('/admin/launch');expect((await readWorkSelection(env.H001_DB,f.account.sessionId,f.account.id,f.company))?.assignment_version).toBe(2);
 await env.H001_DB.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.owner.assignmentId).run();await expect(reader(input)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});await expect(adminWorkRoleChoices(input)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});const revoked=await choose(2,latest.revision);expect(revoked.status).toBe(303);expect(new URL(revoked.headers.get('location')!).searchParams.get('notice')).toBe('access-changed');expect(await env.H001_DB.prepare('SELECT revoked_at,version FROM assignments WHERE id=?').bind(f.owner.assignmentId).first()).toEqual({revoked_at:1,version:3});
 });
});
it('normalAdminDiscoveryScopedGrant keeps native branch and department Admin organization grants within their actual hierarchy',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget}=await import('@erpx/identity-access-server/public/admin-workspace'),reader=adminWorkspaceAvailabilityReader(),base='/holdings/test',tail='/administration/technology/organization',input=(path:string)=>{const value=adminWorkspaceTarget(f.company,path);if(!value)throw Error('Actual scoped Admin target required');return value;};
 for(const [member,scopeKind,scopeId]of [[f.head,'branch',f.branch],[f.tie,'department',f.department]]as const){await env.H001_DB.prepare('UPDATE assignments SET scope_kind=?,scope_node_id=?,branch_id=?,modules_json=?,version=version+1 WHERE id=?').bind(scopeKind,scopeId,f.branch,JSON.stringify(['identity_access']),member.assignmentId).run();const account=await adminDiscoverySession(await profileAccount(member.userId));providerRequestHeaders.value=request(adminOrigin,'/apps',account.cookie).headers;await expect(reader(input(base+tail))).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});const branch=input(`${base}/branches/${f.branch}${tail}`);if(scopeKind==='branch')expect(await reader(branch)).toBe(true);else await expect(reader(branch)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});expect(await reader(input(`${base}/branches/${f.branch}/departments/${f.department}${tail}`))).toBe(true);const sibling=input(`${base}/branches/${f.branch}/departments/${f.accountsDepartment}${tail}`);if(scopeKind==='branch')expect(await reader(sibling)).toBe(true);else await expect(reader(sibling)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});}
 });
});
it('normalAdminDiscoveryBeta reads the actual Company Beta ceiling afresh and does not borrow non-Beta discovery across access objects',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget,adminWorkRoleChoices}=await import('@erpx/identity-access-server/public/admin-workspace'),input=adminWorkspaceTarget(f.company,'/holdings/test/administration/technology/settings/roles');if(!input)throw Error('Actual Admin target required');const reader=adminWorkspaceAvailabilityReader();expect(await reader(input)).toBe(true);await env.H001_DB.prepare('INSERT INTO beta_policy(company_id,member_limit,branch_limit,ai_monthly_limit,storage_bytes,created_at) VALUES(?,10,3,10,1048576,1)').bind(f.company).run();
 try{await expect(reader(input)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});await expect(adminWorkRoleChoices(input)).rejects.toMatchObject({code:'ADMIN_ROLE_REQUIRED'});}finally{await env.H001_DB.prepare('DELETE FROM beta_policy WHERE company_id=?').bind(f.company).run();}expect(await reader(input)).toBe(true);expect(await env.H001_DB.prepare('SELECT 1 FROM active_work_contexts WHERE session_id=?').bind(f.account.sessionId).first()).toBeNull();
 });
});
/** Isolated native SELECT instrumentation retains every original policy row.
 * The extra volatile branch returns no row, so it adds no Beta entitlement. */
async function adminBetaSourceProbe(companyId:string,body:string){
 const name='admin_beta_probe_'+randomUUID().replaceAll('-','');await env.H001_DB.exec(`CREATE SEQUENCE ${name}_fired;CREATE FUNCTION ${name}() RETURNS boolean LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${name}_fired');${body};RETURN false;END $$;ALTER TABLE beta_policy RENAME TO ${name}_source;CREATE VIEW beta_policy AS SELECT * FROM ${name}_source UNION ALL SELECT '${companyId}'::text,0::bigint,0::bigint,0::bigint,0::bigint,0::bigint WHERE ${name}()`);return {name,cleanup:()=>env.H001_DB.exec(`DROP VIEW beta_policy;ALTER TABLE ${name}_source RENAME TO beta_policy;DROP FUNCTION ${name}();DROP SEQUENCE ${name}_fired`)};
}
it('normalAdminDiscoveryFallback excludes an actual selected-role403 after the native access snapshot and keeps a different healthy role available',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget}=await import('@erpx/identity-access-server/public/admin-workspace'),{loadIamAuthority}=await import('@erpx/identity-access-server/public/iam-store'),input=adminWorkspaceTarget(f.company,'/holdings/test/administration/technology/settings/roles');if(!input)throw Error('Actual Admin target required');await env.H001_DB.prepare("INSERT INTO assignments(id,user_id,role,company_id,modules_json,valid_from,valid_until,scope_kind) VALUES(?,?,'it_admin',?,'[\"identity_access\"]',0,9999999999999,'holding')").bind('healthy-admin-'+randomUUID(),f.account.id,f.company).run();const gate=await env.H001_DB.pool.connect(),name='admin_beta_gate_'+randomUUID().replaceAll('-',''),gatePid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);const probe=await adminBetaSourceProbe(f.company,`PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0))`),reader=adminWorkspaceAvailabilityReader(),reading=reader(input);
 try{let entered=false;for(let i=0;i<100;i++){entered=!!await env.H001_DB.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(gatePid).first();if(entered)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(entered).toBe(true);expect(await env.H001_DB.prepare(`SELECT is_called FROM ${probe.name}_fired`).first('is_called')).toBe(true);await env.H001_DB.prepare("UPDATE iam_roles SET status='archived' WHERE company_id='*' AND id='holding_owner'").run();await expect(loadIamAuthority(env.H001_DB,f.company,f.account.id,'holding_owner',f.account.sessionId)).rejects.toMatchObject({status:403,code:'ROLE_UNAVAILABLE'});await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);expect(await reading).toBe(true);expect(await env.H001_DB.prepare('SELECT 1 FROM active_work_contexts WHERE session_id=?').bind(f.account.sessionId).first()).toBeNull();}
 finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([reading]);await env.H001_DB.prepare("UPDATE iam_roles SET status='active' WHERE company_id='*' AND id='holding_owner'").run();await probe.cleanup();gate.release();}
 });
});
it('normalAdminDiscoveryUnexpected propagates an actual unexpected Beta source failure instead of treating it as an unavailable role',async()=>{
 await withAdminDiscovery(async f=>{const {adminWorkspaceAvailabilityReader,adminWorkspaceTarget}=await import('@erpx/identity-access-server/public/admin-workspace'),input=adminWorkspaceTarget(f.company,'/holdings/test/administration/technology/settings/roles');if(!input)throw Error('Actual Admin target required');const probe=await adminBetaSourceProbe(f.company,"RAISE EXCEPTION 'DECLARED_ADMIN_BETA_SOURCE_FAILURE' USING ERRCODE='P0001'");try{await expect(adminWorkspaceAvailabilityReader()(input)).rejects.toThrow('DECLARED_ADMIN_BETA_SOURCE_FAILURE');expect(await env.H001_DB.prepare(`SELECT is_called FROM ${probe.name}_fired`).first('is_called')).toBe(true);}finally{await probe.cleanup();}
 });
});


it("opens an original password recovery token on Account without requiring or creating a session", async () => {
  const { nativeAccountHttp:GET } = await import('@erpx/identity-access-server/public/native-account-http');
  const owner = await db.prepare('SELECT id FROM "user" WHERE email=?').bind(email).first<string>("id");
  const token = "account-recovery-" + randomUUID(), instant = Date.now();
  await db.prepare('INSERT INTO verification(id,identifier,value,"expiresAt","createdAt","updatedAt") VALUES(?,?,?,?,?,?)')
    .bind(randomUUID(), `reset-password:${token}`, owner, instant + 3600000, instant, instant).run();
  const before = await db.prepare('SELECT count(*)::int n FROM session WHERE "userId"=?').bind(owner).first("n");
  const response = await GET(request(issuer, `/api/auth/reset-password/${token}?callbackURL=` + encodeURIComponent(issuer + "/reset-password")));
  expect(response.status).toBe(302);
  const destination = new URL(response.headers.get("location")!);
  expect(destination.origin).toBe(issuer);
  expect(destination.pathname).toBe("/reset-password");
  expect(destination.searchParams.get("token")).toBe(token);
  expect(await db.prepare('SELECT count(*)::int n FROM session WHERE "userId"=?').bind(owner).first("n")).toBe(before);
  expect(await db.prepare("SELECT value FROM verification WHERE identifier=?").bind(`reset-password:${token}`).first("value")).toBe(owner);
  expect((await GET(request(issuer, "/api/auth/list-sessions"))).status).toBe(401);
});

async function nativeSwitcherRequest(origin:string,cookie:string,path:string,body?:unknown){
 const route=await import('@erpx/work-projection-server/public/account-switcher'),{runWithRequestMemo}=await import('@erpx/platform-runtime-server/public/runtime/request-memo');
 const req=request(origin,path,cookie,body===undefined?'GET':'POST',body);if(body!==undefined)req.headers.set('Idempotency-Key',randomUUID());providerRequestHeaders.value=req.headers;
 return runWithRequestMemo(()=>body===undefined?route.switcherContextRequest(req):route.roleSelectionRequest(req));
}
it('shared account menu selects native assigned Platform roles and remembers the choice without changing grants',async()=>{
 const f=await providerFixture(),before=(await(await nativeSwitcherRequest(adminOrigin,f.adminCookie,'/api/v1/account/switcher-context')).json()).data as import('@erpx/identity-access-ui/lib/device-accounts').SwitcherContext;
 expect(before.user.id).toBe(f.id);expect(before.workspaces).toEqual([]);expect(before.provider?.choices).toHaveLength(2);
 const choice=before.provider!.choices.find(choice=>choice.id!==before.provider!.selectedId)!,input={workspaceKey:'provider',assignmentId:choice.id,version:choice.version,revision:before.provider!.revision,accountKey:f.id};
 expect((await nativeSwitcherRequest(adminOrigin,f.adminCookie,'/api/v1/account/role-selection',input)).status).toBe(200);
 expect(await db.prepare('SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=?').bind(f.id).first('platform_assignment_id')).toBe(choice.id);
 expect((await providerSeed(f)).selectedId).toBe(choice.id);expect((await nativeSwitcherRequest(adminOrigin,f.adminCookie,'/api/v1/account/role-selection',input)).status).toBe(409);
 expect(await db.prepare('SELECT count(*) n FROM platform_assignments WHERE user_id=?').bind(f.id).first('n')).toBe(2);
 providerRequestHeaders.value=new Headers();
});
it('shared account menu uses native Company assignment version and revision checks and rejects revoked choices',async()=>{
 await withAdminDiscovery(async f=>{
  const extra=randomUUID();await env.H001_DB.prepare("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES(?,?,'holding_owner','[\"identity_access\"]',?,0,9999999999999,'holding')").bind(extra,f.owner.userId,f.company).run();
  const discovery=await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/switcher-context');expect(discovery.status).toBe(200);
  const available=(await discovery.json()).data as import('@erpx/identity-access-ui/lib/device-accounts').SwitcherContext;
  expect(await env.H001_DB.prepare('SELECT 1 FROM active_work_contexts WHERE session_id=?').bind(f.account.sessionId).first()).toBeNull();
  const workspace=available.workspaces.find(choice=>choice.kind==='admin'&&choice.companyId===f.company&&choice.target==='/holdings/test/administration')!;expect(workspace).toBeDefined();
  const read=await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/switcher-context?'+new URLSearchParams({workspace:workspace.key}));expect(read.status).toBe(200);const before=(await read.json()).data as import('@erpx/identity-access-ui/lib/device-accounts').SwitcherContext;
  expect(before.roles.some(role=>role.id===extra)).toBe(true);
  const input={workspaceKey:workspace.key,assignmentId:extra,version:1,revision:before.revision,accountKey:f.account.id};
  expect((await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/role-selection',{...input,accountKey:'foreign-account'})).status).toBe(409);
  expect((await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/role-selection',{...input,version:999})).status).toBe(409);
  expect((await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/role-selection',input)).status).toBe(200);
  expect(await env.H001_DB.prepare('SELECT assignment_id FROM active_work_contexts WHERE session_id=? AND company_id=?').bind(f.account.sessionId,f.company).first('assignment_id')).toBe(extra);
  await env.H001_DB.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(extra).run();
  const revoked=await nativeSwitcherRequest(adminOrigin,f.account.cookie,'/api/v1/account/role-selection',{...input,revision:before.revision+1});expect([403,409]).toContain(revoked.status);
 });
});

it('native device switch retirement fences queued Work authority and Push in the owning Holding without revoking another device',async()=>{
 // Oracle seeding only: the saved-account command surface is native
 // (`account_device_http.rs` over application/account_auth), so this seed mirrors
 // the native `PostgresAccountWorkContextInvalidation` retirement of one Holding.
 // The assertions below cover the retained TypeScript queued-authority and Push
 // consumers that must fail closed on that native evidence.
 await withAdminDiscovery(async f=>{
  const {runWithRequestMemo}=await import('@erpx/platform-runtime-server/public/runtime/request-memo'),{adminWorkRoleChoices,adminWorkspaceTarget}=await import('@erpx/identity-access-server/public/admin-workspace'),{requireWorkContext}=await import('@erpx/identity-access-server/public/authorization'),{requireQueuedCommandAuthority}=await import('@erpx/identity-access-server/public/queued-command-authority'),{currentPushSession}=await import('@erpx/identity-access-server/public/collaboration-push-session');
  const target=adminWorkspaceTarget(f.company,'/holdings/test/administration')!;
  const choices=await adminWorkRoleChoices(target),selected=choices.options.find(option=>option.assignmentId===f.owner.assignmentId)!;await(await import('@erpx/identity-access-server/public/admin-workspace')).selectAdminWorkRole(target,selected.assignmentId,choices.revision,selected.assignmentVersion);const actor=await runWithRequestMemo(()=>requireWorkContext('test'));
  await expect(requireQueuedCommandAuthority(env.H001_DB,actor,'iam.read')).resolves.toBeDefined();
  const subscription={session_id:f.account.sessionId,user_id:f.account.id,company_id:f.company};expect(await currentPushSession(db,env.H001_DB,subscription,Date.now())).toBe(true);
  const sibling=await adminDiscoverySession(await personalSibling(f.central));providerRequestHeaders.value=request(adminOrigin,'/holdings/test/administration',sibling.cookie).headers;const siblingChoices=await adminWorkRoleChoices(target);await(await import('@erpx/identity-access-server/public/admin-workspace')).selectAdminWorkRole(target,f.owner.assignmentId,siblingChoices.revision,selected.assignmentVersion);
  await env.H001_DB.transaction(async transaction=>{
   await transaction.prepare("LOCK TABLE iam_revoked_sessions,active_work_contexts IN SHARE ROW EXCLUSIVE MODE").run();
   await transaction.prepare(`INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) SELECT session_id,company_id,user_id,? FROM active_work_contexts WHERE session_id=? AND user_id=? ON CONFLICT(session_id,company_id) DO NOTHING`).bind(Date.now(),f.account.sessionId,f.account.id).run();
   await transaction.prepare('DELETE FROM active_work_contexts WHERE session_id=? AND user_id=?').bind(f.account.sessionId,f.account.id).run();
  });
  await expect(requireQueuedCommandAuthority(env.H001_DB,actor,'iam.read')).rejects.toMatchObject({code:'QUEUED_AUTHORITY_CHANGED'});
  expect(await currentPushSession(db,env.H001_DB,subscription,Date.now())).toBe(false);
  expect(await env.H001_DB.prepare('SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?').bind(f.account.sessionId,f.company,f.account.id).first()).not.toBeNull();
  expect(await env.H001_DB.prepare('SELECT 1 FROM active_work_contexts WHERE session_id=?').bind(sibling.sessionId).first()).not.toBeNull();
  expect(await currentPushSession(db,env.H001_DB,{...subscription,session_id:sibling.sessionId},Date.now())).toBe(true);
 });
});
