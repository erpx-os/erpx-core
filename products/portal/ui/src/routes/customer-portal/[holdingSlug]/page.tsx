import {publicHoldingPath} from '@erpx/platform-runtime-ui/lib/holding-paths';
import {createHash} from 'node:crypto';
import { currentSession } from "@erpx/identity-access-server/public/authorization";
import { createCustomerPortalSessionApplication } from "@erpx/customer-360-server/public/verified-portal-account";
import { TimeText } from "@erpx/people-payroll-ui/components/time/time-preference-context";
import {PortalSupportAcknowledgement} from "@erpx/customer-authority-ui/components/portal-support-acknowledgement";
import { CustomerPortalActions } from "@erpx/customer-authority-ui/components/customer-portal-actions";
import { EmptyState, StatusBadge } from "@erpx/platform-ui/components/primitives";
import { QuickAccessShelf } from "@erpx/work-projection-ui/components/quick-access/shelf";
import rail from "@erpx/work-projection-ui/components/quick-access/area-rail.module.css";

import { customerPortalQuickAccess } from "@erpx/work-projection-server/public/portal-quick-access";
import { holdingBindingBySlug } from "../../../../../../../platform/runtime/server/src/public/runtime";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { PageContent, Card } from "@erpx/platform-ui/components/foundation";
import {redirect} from 'next/navigation';
import {headers} from 'next/headers';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeRequest} from '@erpx/platform-runtime-server/public/native-http';
import {portalActionsDisplay,portalPreferenceDisplay,portalPurchaseDisplay,portalSharedFilesDisplay,portalSupportThreadDisplay} from '@erpx/customer-authority-ui/lib/portal-display';

export const dynamic = "force-dynamic";

type PortalRecord = {
  binding_id: string; binding_version: number; number: string; kind: string; state: string;
  due_date: string; currency: string; fulfillments?: Array<Record<string, unknown>>;
  purchase?: Parameters<typeof portalPurchaseDisplay>[0];
  actions: Parameters<typeof portalActionsDisplay>[0];
  sharedFiles: Parameters<typeof portalSharedFilesDisplay>[0];
};
type NativeConfig = { base: string; timeoutMs: number; holdings: { host: string; holdingSlug: string }[] };

/** Missing or invalid configuration fails closed; there is no TypeScript
 * projection fallback. The presentation context still verifies the session
 * and supplies the actor for account-scoped client keys. */
function nativeConfiguration(): NativeConfig {
  const raw = process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG;
  if (raw === undefined) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 'The native customer portal service is unavailable.');
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; } catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); } catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  const timeoutMs = value.timeoutMs;
  function invalid(): never { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || base.origin !== String(value.privateBaseUrl) || base.username || base.password ||
    !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000) invalid();
  let holdings: NativeConfig['holdings'];
  if (value.holdings !== undefined) {
    if (!Array.isArray(value.holdings) || value.holdings.length === 0 || value.holdings.length > 64) invalid();
    const hosts = new Set<string>(), slugs = new Set<string>();
    holdings = value.holdings.map((holding) => {
      if (!holding || typeof holding !== 'object' || Array.isArray(holding)) invalid();
      const entry = holding as Record<string, unknown>;
      let origin: URL;
      try { origin = new URL(String(entry.origin)); } catch { invalid(); }
      if (origin.protocol !== 'https:' || origin.origin !== entry.origin || origin.username || origin.password ||
        typeof entry.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug) ||
        typeof entry.holdingId !== 'string' || !entry.holdingId || hosts.has(origin.host) || slugs.has(entry.holdingSlug as string)) invalid();
      hosts.add(origin.host); slugs.add(entry.holdingSlug as string);
      return { host: origin.host, holdingSlug: entry.holdingSlug as string };
    });
  } else {
    if (typeof value.host !== 'string' || value.host.length === 0 ||
      typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug)) invalid();
    holdings = [{ host: value.host as string, holdingSlug: value.holdingSlug as string }];
  }
  return { base: base.origin, timeoutMs: timeoutMs as number, holdings };
}

async function nativeCustomerPortalProjection(holdingSlug: string): Promise<{ items: PortalRecord[] }> {
  const config = nativeConfiguration();
  const target = config.holdings.find((holding) => holding.holdingSlug === holdingSlug);
  if (!target) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.');
  const incoming = await headers();
  const out: Record<string, string> = { host: target.host, accept: 'application/json', 'cache-control': 'no-cache' };
  const origin = incoming.get('origin'); if (origin) out.origin = origin;
  const cookie = incoming.get('cookie'); if (cookie) out.cookie = cookie;
  let response: Response;
  try { response = await nativeRequest(new URL(`/api/customer-portal/${encodeURIComponent(target.holdingSlug)}`, config.base), { method: 'GET', headers: out }, config.timeoutMs); }
  catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 'The native customer portal service is unavailable.'); }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(response.status, value?.error?.code ?? 'NATIVE_CUSTOMER_PORTAL_FAILED', value?.error?.message ?? 'The native customer portal service is unavailable.');
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  const data = value?.data;
  if (!data || typeof data !== 'object' || Array.isArray(data) || !Array.isArray((data as { items?: unknown }).items))
    throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID', 'The native customer portal reply was invalid.');
  return data as { items: PortalRecord[] };
}

/** The verified session cookie is forwarded over the same private loopback
 * transport as the projection above; the native quick-access owner performs
 * the session, binding and preference authority. The reply keeps the
 * retired transport bounds (at most six unique pins of at most 200 UTF-16
 * units and a non-negative safe-integer version). */
async function nativeQuickAccessPreference(holdingSlug: string): Promise<{ pinnedIds: string[] | null; version: number }> {
  const config = nativeConfiguration();
  const target = config.holdings.find((holding) => holding.holdingSlug === holdingSlug);
  if (!target) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.');
  const incoming = await headers();
  const out: Record<string, string> = { host: target.host, accept: 'application/json', 'cache-control': 'no-cache' };
  const origin = incoming.get('origin'); if (origin) out.origin = origin;
  const cookie = incoming.get('cookie'); if (cookie) out.cookie = cookie;
  let response: Response;
  try { response = await nativeRequest(new URL(`/api/customer-portal/${encodeURIComponent(target.holdingSlug)}/quick-access`, config.base), { method: 'GET', headers: out }, config.timeoutMs); }
  catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 'The native customer portal service is unavailable.'); }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(response.status, value?.error?.code ?? 'NATIVE_CUSTOMER_PORTAL_FAILED', value?.error?.message ?? 'The native customer portal service is unavailable.');
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  const data = value?.data;
  const invalid = () => { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID', 'The native customer portal reply was invalid.'); };
  if (!data || typeof data !== 'object' || Array.isArray(data)) invalid();
  const row = data as { pinnedIds?: unknown; version?: unknown };
  let pinnedIds: string[] | null;
  if (row.pinnedIds === null) pinnedIds = null;
  else if (Array.isArray(row.pinnedIds) && row.pinnedIds.length <= 6 && row.pinnedIds.every(id => typeof id === 'string' && id.length > 0 && id.length <= 200) && new Set(row.pinnedIds).size === row.pinnedIds.length) pinnedIds = row.pinnedIds as string[];
  else return invalid();
  if (!Number.isSafeInteger(row.version) || (row.version as number) < 0) invalid();
  return { pinnedIds, version: row.version as number };
}

export default async function Page({ params }: { params: Promise<{ holdingSlug: string }> }) {
  const { holdingSlug } = await params;
  const { data, items, preferences, accountKey } = await (async () => {
    const binding = await holdingBindingBySlug(holdingSlug);
    const { session } = await currentSession().catch(error=>{
      if(error instanceof Error&&error.message==='UNAUTHENTICATED'||error instanceof ApiError&&error.status===401)redirect('/login?'+new URLSearchParams({next:`${new URL(publicHoldingPath(holdingSlug,'customer-portal'),'https://path.invalid').pathname}`}));
      throw error;
    });
    const actor = createCustomerPortalSessionApplication({ error: (status, code, message) => new ApiError(status, code, message) }).verify(session.user);
    const data = await nativeCustomerPortalProjection(holdingSlug).catch(error=>{
      if(error instanceof Error&&error.message==='UNAUTHENTICATED'||error instanceof ApiError&&error.status===401)redirect('/login?'+new URLSearchParams({next:`${new URL(publicHoldingPath(holdingSlug,'customer-portal'),'https://path.invalid').pathname}`}));
      throw error;
    });
    const items = customerPortalQuickAccess(holdingSlug, data.items);
    const preferences = await nativeQuickAccessPreference(holdingSlug);
    const accountKey = createHash('sha256').update(JSON.stringify(['customer-portal',binding.id,actor.userId,actor.email.toLowerCase()])).digest('hex');
    return { data, items, preferences: portalPreferenceDisplay(preferences), accountKey };
  })().catch((error) => pageError(error));

  return (
    <>
      <a href="#customer-portal-content" className="skip-link">Skip to documents</a>
      <PageContent as="main" className="ui-page-content">
        <header>
          <h1>Customer documents</h1>
          <a href={`${publicHoldingPath(holdingSlug,'customer-portal')}/tickets`}>Support tickets</a>
          <p>Only documents explicitly approved for your verified account are shown. Each view is recorded in the access audit.</p>
        </header>
        <div className={rail.layout}>
        <aside className={rail.rail} aria-label="Quick access">
          <QuickAccessShelf key={accountKey} appearance="standard"
            title="Quick access"
            items={items}
            initialPreferences={preferences}
            defaultIds={items.slice(0, 6).map((item) => item.id)}
            endpoint={`/api/customer-portal/${encodeURIComponent(holdingSlug)}/quick-access`}
            requestMode="plain"
            embedded
            placement="rail"
            showAllMode={false}
          />
        </aside>
        <div id="customer-portal-content" tabIndex={-1} className={rail.content}>
          {data.items.map((record) => (
            <Card as="section" appearance="standard" className="ui-panel" id={`customer-order-${encodeURIComponent(String(record.binding_id))}`} key={`${accountKey}:${record.binding_id}`}>
              <h2>{String(record.number)}</h2>
              <p className="customer-record-meta"><StatusBadge appearance="standard" status={String(record.state)} /><span>{String(record.kind)} · Due {String(record.due_date)} · {String(record.currency)}</span></p>
              <h3>Deliveries</h3>
              {(Array.isArray(record.fulfillments) ? record.fulfillments : []).map((fulfillment: Record<string, unknown>) => (
                <p key={String(fulfillment.number)}>{String(fulfillment.number)} · recorded {<TimeText appearance="standard" value={Number(fulfillment.createdAt)} />}</p>
              ))}
              <CustomerPortalActions
                key={`${accountKey}:${record.binding_id}`}
                holdingSlug={holdingSlug}
                bindingId={String(record.binding_id)}
                bindingVersion={Number(record.binding_version)}
                purchase={portalPurchaseDisplay(record.purchase)}
                actions={portalActionsDisplay(record.actions)}
                sharedFiles={portalSharedFilesDisplay(record.sharedFiles)}
              />
            </Card>
          ))}
          {!data.items.length && <EmptyState title="No approved documents yet" description="Documents approved for your verified account will appear here." />}
        </div>
        </div>
      </PageContent>
    </>
  );
}
