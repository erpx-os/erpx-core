import { randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import type { TransactionalSqlDatabase, SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { bindingIsCurrent, browserTransactionLifetime, safeProductReturnPath, sessionLifetime, singleUseGrantLifetime, type SsoSessionBinding } from "@erpx/identity-access-server/domain/product-sso";
import {deviceSessionSelected} from '@erpx/identity-access-server/adapters/device-account-store';

import { productSsoStore, ssoHash } from "@erpx/identity-access-server/adapters/product-sso-store";

export { ssoHash };
const secret = () => randomBytes(32).toString("base64url");
function equal(left: string, right: string) {
  const a = Buffer.from(left), b = Buffer.from(right);
  return a.length === b.length && timingSafeEqual(a, b);
}
function rejected(): never { throw new Error("INVALID_SSO_TRANSACTION"); }
type Transaction = { id: string; browser_hash: string; state_hash: string; challenge: string; audience: string; environment: string; callback: string; return_path: string; created_at: number; expires_at: number; consumed_at: number | null };
type Grant = { code_hash: string; transaction_id: string; parent_session_id: string; audience: string; environment: string; callback: string; state_hash: string; challenge: string; created_at: number; expires_at: number; consumed_at: number | null };
type BindingRow = { session_id: string; audience: string; environment: string; parent_session_id: string | null; authenticated_at: number; absolute_expires_at: number };
const binding = (row: BindingRow): SsoSessionBinding => ({ sessionId: row.session_id, audience: row.audience, environment: row.environment, parentSessionId: row.parent_session_id, authenticatedAt: Number(row.authenticated_at), absoluteExpiresAt: Number(row.absolute_expires_at) });

/** Writes the historical SSO fixture to the suite's disposable Control database.
 * Starts and exchanges use the supplied connection instead of runtime transport configuration. */
export function productSsoFixture(db: TransactionalSqlDatabase, environment: "development", origins: Readonly<Record<string, string>>, now = Date.now) {
  let verifiedDatabase: Promise<void> | undefined;
  function requireFixtureDatabase() {
    return verifiedDatabase ??= (async () => {
      const lease = await db.prepare("SELECT current_database() AS name, current_user AS actor")
        .first<{ name: string; actor: string }>();
      if (!lease || lease.actor !== "erpx_test_admin" || !/^erpx_test_[a-f0-9]{10}_control(?:_read)?_db$/.test(lease.name))
        throw new Error("DISPOSABLE_SSO_CONTROL_DATABASE_REQUIRED");
    })();
  }
  function callback(audience: string) {
    if (audience === "account" || !Object.hasOwn(origins, audience)) return rejected();
    return new URL("/sso/callback", origins[audience]).href;
  }
  async function central(database: SqlDatabase, id: string, instant: number, lock = false) {
    const row = await database.prepare(`SELECT b.*,s."userId" AS user_id,s."expiresAt" AS session_expires_at
      FROM sso_session_bindings b JOIN session s ON s.id=b.session_id
      WHERE b.session_id=? ${lock ? "FOR UPDATE OF s" : ""}`).bind(id).first<BindingRow & { user_id: string; session_expires_at: string }>();
    if (!row || row.parent_session_id || !bindingIsCurrent(binding(row), "account", environment, instant) || new Date(row.session_expires_at).getTime() <= instant || !await deviceSessionSelected(database, id)) return rejected();
    return row;
  }
  return {
    ...productSsoStore(db, environment, origins, now),
    async registerCentral(session: { id: string; createdAt: Date; expiresAt: Date }) {
      await requireFixtureDatabase();
      const authenticatedAt = session.createdAt.getTime();
      await db.prepare(`INSERT INTO sso_session_bindings
        (session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at)
        VALUES(?,'account',?,NULL,?,?)`)
        .bind(session.id, environment, authenticatedAt, Math.min(session.expiresAt.getTime(), authenticatedAt + sessionLifetime)).run();
    },
    async start(audience: string, returnPath?: string | null) {
      await requireFixtureDatabase();
      const instant = now(), id = randomUUID(), browser = secret(), verifier = secret(), state = secret();
      const redirectUri = callback(audience), challenge = ssoHash(verifier);
      await db.prepare(`INSERT INTO sso_browser_transactions
        (id,browser_hash,state_hash,challenge,audience,environment,callback,return_path,created_at,expires_at)
        VALUES(?,?,?,?,?,?,?,?,?,?)`).bind(id, ssoHash(browser), ssoHash(state), challenge, audience, environment, redirectUri, safeProductReturnPath(returnPath), instant, instant + browserTransactionLifetime).run();
      return { id, state, challenge, browserCookie: `${id}.${browser}.${verifier}`, callback: redirectUri };
    },
    async authorize(input: { transactionId: string; state: string; challenge: string; parentSessionId: string }) {
      await requireFixtureDatabase();
      const instant = now(), code = secret();
      return db.transaction(async tx => {
        const browser = await tx.prepare("SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE").bind(input.transactionId).first<Transaction>();
        if (!browser || browser.environment !== environment || browser.expires_at <= instant || browser.consumed_at !== null ||
          browser.callback !== callback(browser.audience) || !equal(browser.state_hash, ssoHash(input.state)) || !equal(browser.challenge, input.challenge)) return rejected();
        const parent = await central(tx, input.parentSessionId, instant, true);
        const expires = Math.min(instant + singleUseGrantLifetime, Number(browser.expires_at), Number(parent.absolute_expires_at), new Date(parent.session_expires_at).getTime());
        if (expires <= instant) return rejected();
        await tx.prepare(`INSERT INTO sso_authorization_grants
          (code_hash,transaction_id,parent_session_id,audience,environment,callback,state_hash,challenge,created_at,expires_at)
          VALUES(?,?,?,?,?,?,?,?,?,?)`).bind(ssoHash(code), browser.id, parent.session_id, browser.audience, environment, browser.callback, browser.state_hash, browser.challenge, instant, expires).run();
        return { code, callback: browser.callback };
      });
    },
    async consume(input: { audience: string; code: string; state: string; browserCookie: string }) {
      await requireFixtureDatabase();
      const parts = input.browserCookie.split(".");
      if (parts.length !== 3 || parts.some(part => !part || part.length > 128) || input.code.length > 128 || input.state.length > 128) return rejected();
      const [id, browserSecret, verifier] = parts;
      const instant = now(), token = secret(), sessionId = randomUUID();
      return db.transaction(async tx => {
        const browser = await tx.prepare("SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE").bind(id).first<Transaction>();
        const grant = await tx.prepare("SELECT * FROM sso_authorization_grants WHERE code_hash=? FOR UPDATE").bind(ssoHash(input.code)).first<Grant>();
        if (!browser || !grant || browser.consumed_at !== null || grant.consumed_at !== null || browser.expires_at <= instant || grant.expires_at <= instant ||
          browser.environment !== environment || grant.environment !== environment || browser.audience !== input.audience || grant.audience !== input.audience ||
          grant.transaction_id !== browser.id || grant.callback !== callback(input.audience) || browser.callback !== grant.callback ||
          !equal(browser.browser_hash, ssoHash(browserSecret)) || !equal(browser.state_hash, ssoHash(input.state)) || !equal(grant.state_hash, browser.state_hash) ||
          !equal(browser.challenge, ssoHash(verifier)) || !equal(grant.challenge, browser.challenge)) return rejected();
        const parent = await central(tx, grant.parent_session_id, instant, true);
        const expiresAt = Math.min(Number(parent.absolute_expires_at), new Date(parent.session_expires_at).getTime());
        const date = new Date(instant).toISOString();
        await tx.prepare(`INSERT INTO session(id,token,"userId","createdAt","updatedAt","expiresAt") VALUES(?,?,?,?,?,?)`)
          .bind(sessionId, ssoHash(token), parent.user_id, new Date(Number(parent.authenticated_at)).toISOString(), date, new Date(expiresAt).toISOString()).run();
        await tx.prepare(`INSERT INTO sso_session_bindings
          (session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES(?,?,?,?,?,?)`)
          .bind(sessionId, input.audience, environment, parent.session_id, parent.authenticated_at, expiresAt).run();
        await tx.prepare(`UPDATE sso_browser_transactions SET consumed_at=? WHERE id=?`).bind(instant, browser.id).run();
        await tx.prepare(`UPDATE sso_authorization_grants SET consumed_at=? WHERE code_hash=?`).bind(instant, grant.code_hash).run();
        return { token, sessionId, expiresAt, returnPath: browser.return_path };
      });
    },
  };
}
