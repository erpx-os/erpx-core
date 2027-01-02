/**
 * Gateway native route templates for IAM, leave, executive, commerce,
 * expenses, invoicing and calendar.
 *
 * Canonical owner-local copy of this slice of
 * `scripts/local/native-api-paths.json` (holdingPaths, the `calendar`
 * holding prefix, platform executive). Order follows the pin file. Each
 * (method, path) has exactly one family: commerce fulfillments invoice is
 * invoicing, so commerce holds 53 and invoicing 14. Mirror of
 * `gateway_native_templates.rs`; both are locked against the pin file.
 */
export type GwFamily = 'iam' | 'leave' | 'executive' | 'commerce' | 'expenses' | 'invoicing' | 'calendar';
export const gwFamilies: readonly GwFamily[] = ['iam', 'leave', 'executive', 'commerce', 'expenses', 'invoicing', 'calendar'];
export type GwTemplate = { family: GwFamily; method: string; path: string };
const t = (family: GwFamily, method: string, path: string): GwTemplate => ({ family, method, path });

export const gwTemplates: readonly GwTemplate[] = [
  t('executive', 'GET', 'executive/connections'),
  t('executive', 'POST', 'executive/{id}/generate'),
  t('executive', 'POST', 'executive/{id}/cancel'),
  t('executive', 'GET', 'executive/{id}/jobs'),
  t('executive', 'POST', 'executive/connections'),
  t('executive', 'GET', 'executive'),
  t('executive', 'POST', 'executive'),
  t('executive', 'POST', 'executive/{id}/save'),
  t('executive', 'POST', 'executive/{id}/share'),
  t('executive', 'POST', 'executive/{id}/preview'),
  t('executive', 'POST', 'executive/{id}/transfer'),
  t('executive', 'POST', 'executive/{id}/revoke'),
  t('executive', 'POST', 'executive/{id}/restore'),
  t('executive', 'GET', 'executive/{id}/recipients'),
  t('executive', 'GET', 'executive/{id}/preview-contexts'),
  t('executive', 'GET', 'executive/{id}/transfer-candidates'),
  t('executive', 'GET', 'executive/{id}/events'),
  t('executive', 'POST', 'executive/ezze-demo'),
  t('leave', 'GET', 'leave/summary'),
  t('leave', 'GET', 'leave/admin'),
  t('leave', 'POST', 'leave/admin'),
  t('leave', 'GET', 'leave-requests'),
  t('leave', 'POST', 'leave-requests'),
  t('leave', 'POST', 'leave-requests/preview'),
  t('leave', 'GET', 'leave-requests/{id}'),
  t('leave', 'PATCH', 'leave-requests/{id}'),
  t('leave', 'POST', 'leave-requests/{id}/transition'),
  t('leave', 'POST', 'leave-requests/{id}/cancellation-review'),
  t('leave', 'POST', 'leave-requests/{id}/approve'),
  t('expenses', 'GET', 'expenses'),
  t('expenses', 'POST', 'expenses'),
  t('expenses', 'POST', 'expenses/preview'),
  t('expenses', 'GET', 'expenses/{id}'),
  t('expenses', 'POST', 'expenses/{id}'),
  t('expenses', 'GET', 'expenses/{id}/ai'),
  t('expenses', 'POST', 'expenses/{id}/ai'),
  t('expenses', 'POST', 'expenses/{id}/submit'),
  t('expenses', 'POST', 'expenses/{id}/accounting'),
  t('expenses', 'POST', 'expenses/{id}/payments'),
  t('expenses', 'POST', 'expenses/{id}/payments/{paymentId}/cancel'),
  t('expenses', 'POST', 'expenses/{id}/approve'),
  t('expenses', 'POST', 'expenses/{id}/reject'),
  t('expenses', 'POST', 'expenses/{id}/cancel'),
  t('expenses', 'POST', 'expenses/{id}/post'),
  t('expenses', 'POST', 'expenses/{id}/reverse'),
  t('expenses', 'POST', 'expenses/{id}/payments/{paymentId}'),
  t('expenses', 'POST', 'expenses/{id}/attachments/{attachmentId}/revoke'),
  t('expenses', 'POST', 'expenses/{id}/payments/{paymentId}/attachments/{attachmentId}/revoke'),
  t('expenses', 'POST', 'expenses/{id}/payments/{paymentId}/confirm'),
  t('iam', 'GET', 'iam/assignments'),
  t('iam', 'GET', 'iam/overview'),
  t('iam', 'GET', 'iam/my-access'),
  t('iam', 'GET', 'iam/audit'),
  t('iam', 'GET', 'iam/inspector'),
  t('iam', 'GET', 'iam/matrix/export'),
  t('iam', 'POST', 'iam/assignments/{id}/revoke'),
  t('iam', 'POST', 'iam/connections'),
  t('iam', 'POST', 'iam/connections/{id}/test'),
  t('iam', 'POST', 'iam/connections/{id}/activate'),
  t('iam', 'POST', 'iam/connections/{id}/disable'),
  t('commerce', 'GET', 'commerce/reorder-policies'),
  t('commerce', 'POST', 'commerce/reorder-policies'),
  t('commerce', 'POST', 'commerce/reorder-policies/{id}/{action}'),
  t('commerce', 'GET', 'commerce/sales-service-products'),
  t('commerce', 'POST', 'commerce/sales-service-products'),
  t('commerce', 'GET', 'commerce/posting-setup'),
  t('commerce', 'POST', 'commerce/posting-setup'),
  t('commerce', 'GET', 'commerce/sales-goods-posting-setup'),
  t('commerce', 'POST', 'commerce/sales-goods-posting-setup'),
  t('commerce', 'POST', 'commerce/posting-setup/charts'),
  t('commerce', 'POST', 'commerce/posting-setup/accounts'),
  t('commerce', 'POST', 'commerce/posting-setup/periods'),
  t('commerce', 'POST', 'commerce/posting-setup/rates'),
  t('commerce', 'GET', 'commerce/posting-setup/prerequisites'),
  t('commerce', 'GET', 'commerce/sales-posting-setup'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/charts'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/accounts'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/periods'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/rates'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/defaults'),
  t('commerce', 'POST', 'commerce/sales-posting-setup/defaults/{id}/decide'),
  t('commerce', 'GET', 'commerce/pending-quotations'),
  t('commerce', 'GET', 'commerce/editor-options'),
  t('commerce', 'GET', 'commerce/quality-receipt-origin'),
  t('commerce', 'POST', 'commerce/orders'),
  t('commerce', 'GET', 'commerce/orders/{id}'),
  t('commerce', 'POST', 'commerce/orders/{id}'),
  t('commerce', 'POST', 'commerce/orders/{id}/transition'),
  t('commerce', 'POST', 'commerce/orders/{id}/reservations'),
  t('commerce', 'POST', 'commerce/orders/{id}/fulfill'),
  t('commerce', 'GET', 'commerce/orders/{id}/fulfillments'),
  t('commerce', 'GET', 'commerce/pricing'),
  t('commerce', 'POST', 'commerce/returns/{id}/approve'),
  t('commerce', 'POST', 'commerce/returns/{id}/complete'),
  t('commerce', 'POST', 'commerce/purchase-orders/{id}/goods-receipts'),
  t('commerce', 'POST', 'commerce/command-plan'),
  t('commerce', 'POST', 'commerce/lock-plan'),
  t('commerce', 'POST', 'commerce/products'),
  t('commerce', 'POST', 'commerce/products/{id}'),
  t('commerce', 'POST', 'commerce/parties'),
  t('commerce', 'POST', 'commerce/parties/{id}'),
  t('commerce', 'POST', 'commerce/warehouses'),
  t('commerce', 'POST', 'commerce/warehouses/{id}'),
  t('invoicing', 'POST', 'commerce/fulfillments/{id}/invoice'),
  t('commerce', 'POST', 'commerce/invoices/{id}/settle'),
  t('commerce', 'POST', 'commerce/fulfillments/{id}/returns'),
  t('commerce', 'POST', 'commerce/returns/{id}/reject'),
  t('commerce', 'POST', 'commerce/pricing'),
  t('commerce', 'POST', 'commerce/pricing/{id}/edit'),
  t('commerce', 'POST', 'commerce/pricing/{id}'),
  t('commerce', 'POST', 'commerce/fulfillments/{id}/notify'),
  t('commerce', 'POST', 'commerce/customer-notifications/settings'),
  t('commerce', 'POST', 'commerce/customer-notifications/{id}/retry'),
  t('commerce', 'POST', 'commerce/customer-notifications/{id}/reconcile'),
  t('invoicing', 'GET', 'finance/invoices'),
  t('invoicing', 'GET', 'finance/sales/invoices'),
  t('invoicing', 'POST', 'finance/sales/invoices'),
  t('invoicing', 'GET', 'finance/invoices/{id}'),
  t('invoicing', 'POST', 'finance/invoices/{id}'),
  t('invoicing', 'POST', 'finance/invoices/{id}/void'),
  t('invoicing', 'POST', 'finance/invoices/{id}/post'),
  t('invoicing', 'POST', 'finance/invoices/{id}/confirm-no-charge'),
  t('invoicing', 'GET', 'finance/invoices/{id}/workspace'),
  t('iam', 'POST', 'iam/roles'),
  t('iam', 'POST', 'iam/reviews/{id}/decide'),
  t('iam', 'POST', 'iam/access-reviews'),
  t('iam', 'POST', 'iam/access-reviews/{id}/cancel'),
  t('iam', 'POST', 'iam/access-review-items/{id}/decide'),
  t('iam', 'POST', 'iam/user-management/preview'),
  t('iam', 'POST', 'iam/user-management/save'),
  t('iam', 'POST', 'iam/user-management/reviews/{id}/decide'),
  t('iam', 'GET', 'iam/people-relationships'),
  t('iam', 'POST', 'iam/people-relationships/preview'),
  t('iam', 'POST', 'iam/people-relationships/apply'),
  t('iam', 'GET', 'iam/directory-operations'),
  t('iam', 'GET', 'iam/people-access'),
  t('iam', 'POST', 'iam/people-access/preview'),
  t('iam', 'POST', 'iam/people-access/apply'),
  t('calendar', 'GET', 'calendar'),
  t('calendar', 'GET', 'calendar/availability'),
  t('calendar', 'GET', 'calendar/announcements'),
  t('calendar', 'GET', 'calendar/appointments'),
  t('calendar', 'GET', 'calendar/hierarchy'),
  t('calendar', 'POST', 'calendar/announcements'),
  t('calendar', 'POST', 'calendar/appointments'),
  t('calendar', 'POST', 'calendar'),
  t('calendar', 'POST', 'calendar/tasks'),
  t('calendar', 'POST', 'calendar/shifts'),
  t('invoicing', 'POST', 'billing/invoices'),
  t('invoicing', 'POST', 'billing/invoices/{invoice_id}/update'),
  t('invoicing', 'POST', 'billing/invoices/{invoice_id}/finalize'),
  t('invoicing', 'POST', 'billing/invoices/{invoice_id}/void'),
  t('executive', 'GET', 'executive/{id}'),
  t('executive', 'POST', 'executive/{id}'),
  t('executive', 'GET', 'executive/{id}/data'),
  t('executive', 'GET', 'executive/{id}/context'),
  t('executive', 'GET', 'executive/{id}/evidence'),
  t('executive', 'GET', 'executive/{id}/evidence/{metric}/{recordId}'),
  t('iam', 'GET', 'iam/user-management'),
];

/** Holding prefixes: any method at or under the prefix is native. */
export const gwPrefixes: readonly { family: GwFamily; prefix: string }[] = [
  { family: 'calendar', prefix: 'calendar' },
];

/** Platform-host templates in this slice, verbatim from the pin file. */
export const gwPlatform: readonly { host: string; method: string; path: string }[] = [
  { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/executive' },
  { host: 'erpx-internal.jesadakorn.com', method: 'GET', path: '/api/v1/platform/executive' },
  { host: 'acme.jesadakorn.com', method: 'GET', path: '/api/mcp/executive' },
  { host: 'acme.jesadakorn.com', method: 'POST', path: '/api/mcp/executive' },
  { host: 'acme.jesadakorn.com', method: 'DELETE', path: '/api/mcp/executive' },
  { host: 'northstar.jesadakorn.com', method: 'GET', path: '/api/mcp/executive' },
  { host: 'northstar.jesadakorn.com', method: 'POST', path: '/api/mcp/executive' },
  { host: 'northstar.jesadakorn.com', method: 'DELETE', path: '/api/mcp/executive' },
  { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/mcp/executive' },
  { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/mcp/executive' },
  { host: 'admin.jesadakorn.com', method: 'DELETE', path: '/api/mcp/executive' },
  { host: 'ezze-dev.jesadakorn.com', method: 'GET', path: '/api/mcp/executive' },
  { host: 'ezze-dev.jesadakorn.com', method: 'POST', path: '/api/mcp/executive' },
  { host: 'ezze-dev.jesadakorn.com', method: 'DELETE', path: '/api/mcp/executive' },
];

export function gwCount(family: GwFamily): number {
  return gwTemplates.filter(x => x.family === family).length;
}

/** Mirror of the gateway template match, on holding-relative segments. */
export function gwTemplateMatches(template: string, path: string): boolean {
  const pattern = template.split('/');
  const segments = path.split('/');
  return pattern.length === segments.length && pattern.every((part, i) => {
    const segment = segments[i]!;
    if (!/^\{[A-Za-z_][A-Za-z0-9_]*\}$/.test(part)) return part === segment;
    try {
      const id = decodeURIComponent(segment);
      return !!id && id !== '.' && id !== '..' && !/[/\\]/.test(id);
    } catch { return false; }
  });
}

/** True for an exact template match, or at/under a slice prefix (any method). */
export function gwIsNative(method: string, path: string): boolean {
  if (gwTemplates.some(x => x.method === method && gwTemplateMatches(x.path, path))) return true;
  return gwPrefixes.some(({ prefix }) => path === prefix || path.startsWith(`${prefix}/`));
}

/** Expand this slice into gateway env entries, mirroring expandNativeApiPaths. */
export function gwExpand(hostname: string, slug: string): string[] {
  const entries: string[] = [];
  for (const { prefix } of gwPrefixes) entries.push(`${hostname}|/api/v1/holdings/${slug}/${prefix}`);
  for (const x of gwTemplates) entries.push(`${hostname}|${x.method}|/api/v1/holdings/${slug}/${x.path}`);
  for (const x of gwPlatform) entries.push(`${x.host}|${x.method}|${x.path}`);
  return entries;
}

