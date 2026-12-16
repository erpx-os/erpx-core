/**
 * R3 native-read templates mounted by composition but routed three ways.
 *
 * Census for `integration.r3.next-api-native-reads`: every Axum route in
 * the R3 slice (Agent governance/workspace/assistant, People Payroll
 * summary/runs) classified by how the dev gateway reaches it.
 * - `r3Pin`: browser-gateway pin entries in
 *   `scripts/local/native-api-paths.json` (`holdingPaths`), pin order.
 * - `r3Direct`: the `agents` direct holding resource (`scripts/local/
 *   native-cutover-routes.ts`, admin app, GET/HEAD/POST), bypassing the pin.
 * - `r3Transport`: server-side direct native transport only (the People
 *   Payroll native client calls the native API base directly); no browser
 *   gateway route. Paths are the exact Axum templates (`{group_id}`).
 * Matching reuses `gwTemplateMatches`. Mirror of `r3_templates.rs`.
 */
import { gwTemplateMatches } from '@erpx/platform-runtime-server/domain/gateway-native-templates';

export type R3Template = { method: string; path: string };
const t = (method: string, path: string): R3Template => ({ method, path });

/** Pinned browser-gateway templates, in pin-file order (11). */
export const r3Pin: readonly R3Template[] = [
  t('GET', 'people/payroll/summary'),
  t('GET', 'people/payroll/runs'),
  t('POST', 'people/payroll/runs'),
  t('GET', 'people/payroll/runs/{id}'),
  t('POST', 'people/payroll/runs/{id}/calculate'),
  t('POST', 'people/payroll/runs/{id}/cancel'),
  t('POST', 'people/payroll/runs/{id}/post'),
  t('POST', 'people/payroll/runs/{id}/approve'),
  t('GET', 'assistant'),
  t('POST', 'assistant'),
  t('POST', 'agent/workspace-read'),
];

/** `agents` direct holding resource templates (2); absent from the pin. */
export const r3Direct: readonly R3Template[] = [
  t('GET', 'agents'),
  t('POST', 'agents'),
];

/** Direct-transport-only templates (3); absent from the pin and the
 * direct-resource list. `runs-page` has no browser caller found. */
export const r3Transport: readonly R3Template[] = [
  t('GET', 'people/payroll/runs-page'),
  t('GET', 'people/payroll/work-rows'),
  t('POST', 'people/payroll/groups/{group_id}/schedule'),
];

const hit = (list: readonly R3Template[], method: string, path: string): boolean =>
  list.some(x => x.method === method && gwTemplateMatches(x.path, path));

/** True when `path` is a pinned R3 browser-gateway route for `method`. */
export function r3PinIsNative(method: string, path: string): boolean {
  return hit(r3Pin, method, path);
}

/** True when `path` is the R3 `agents` direct holding resource for `method`. */
export function r3DirectIsNative(method: string, path: string): boolean {
  return hit(r3Direct, method, path);
}

/** True when `path` is an R3 direct-transport-only route for `method`. */
export function r3TransportIsNative(method: string, path: string): boolean {
  return hit(r3Transport, method, path);
}

/** Expand `r3Pin` into gateway env entries, mirroring `expandNativeApiPaths`. */
export function r3PinExpand(hostname: string, slug: string): string[] {
  return r3Pin.map(x => `${hostname}|${x.method}|/api/v1/holdings/${slug}/${x.path}`);
}
