import { describe, it, expect, vi, beforeEach } from 'vitest';
import { readFileSync } from 'node:fs';

vi.mock('server-only', () => ({}));

const state = vi.hoisted(() => ({
  db: { token: 'unit' },
  purchase: undefined as unknown,
  headRow: null as unknown,
  eventRows: [] as unknown[],
  first: vi.fn(),
  all: vi.fn(),
  purchased: vi.fn(),
}));

vi.mock('../../../modules/procurement/server/src/adapters/native-procurement-read', () => ({
  nativeProcurementReadFirst: state.first,
  nativeProcurementReadAll: state.all,
}));

vi.mock('../../../modules/procurement/server/src/adapters/bill-purchases', () => ({
  withSupplierBillPurchasedRead: state.purchased,
}));

vi.mock('../../../platform/runtime/server/src/public/runtime', () => ({
  holdingResources: async () => ({ write: state.db }),
}));

import { nativeSupplierBillPolicy } from '../../../modules/procurement/server/src/adapters/native-supplier-bill-policy-read';

const actor = (permissions: string[], extra: Record<string, unknown> = {}) => ({
  userId: 'user',
  name: 'User',
  email: 'user@example.com',
  assignmentId: 'assignment',
  role: 'finance_approver',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  holdingId: 'h001',
  holdingSlug: 'acme',
  holdingName: 'Acme',
  scope: { kind: 'holding' },
  assignmentScope: 'holding',
  inherited: false,
  modules: ['procurement'],
  assignments: [],
  workspaces: [],
  iam: { permissions },
  ...extra,
}) as never;

const headRow = {
  matching_mode: 'required',
  version: 2,
  updated_by: 'approver',
  updated_at: 50,
  updated_by_name: null,
};
const eventRow = (version: number) => ({
  id: `policy-event-${version}`,
  company_id: 'company',
  version,
  previous_mode: 'optional',
  matching_mode: 'required',
  actor_id: 'approver',
  reason: 'Require supplier matches',
  created_at: 50,
  actor_name: 'Approver Name',
});
const purchase = { newWork: true, settleExisting: true, history: true, revision: 'rev-1' };

beforeEach(() => {
  state.first.mockReset();
  state.all.mockReset();
  state.purchased.mockReset();
  state.purchase = undefined;
  state.headRow = null;
  state.eventRows = [];
  state.purchased.mockImplementation(async (_actor: unknown, run: (db: unknown, p: unknown) => Promise<unknown>) =>
    run(state.db, state.purchase));
  state.first.mockImplementation(async () => state.headRow);
  state.all.mockImplementation(async () => ({
    results: state.eventRows,
    success: true,
    meta: { changes: 0, duration: 0 },
  }));
});

describe('nativeSupplierBillPolicy caller-unit bridge read', () => {
  it('projects retained defaults when the head row is absent and omits purchase when absent', async () => {
    const result = await nativeSupplierBillPolicy(actor(['finance.read']));
    expect(result).toEqual({
      matchingMode: 'optional',
      version: 0,
      updatedByName: null,
      updatedAt: null,
      canManage: false,
      events: [],
      companyId: 'company',
    });
    expect(state.first).toHaveBeenCalledWith('procurement_rd_supplier_bill_policy_head', ['company'], state.db);
    expect(state.all).not.toHaveBeenCalled();
  });

  it('reveals events newest first only under company-level finance.approve, with purchase overlay', async () => {
    state.headRow = headRow;
    state.eventRows = [eventRow(1), eventRow(2)];
    state.purchase = purchase;
    const result = await nativeSupplierBillPolicy(actor(['finance.read', 'finance.approve']));
    expect(result.matchingMode).toBe('required');
    expect(result.version).toBe(2);
    expect(result.updatedByName).toBe('approver');
    expect(result.updatedAt).toBe(50);
    expect(result.canManage).toBe(true);
    expect(result.events.map((event) => event.version)).toEqual([2, 1]);
    expect(result.events[0]).toEqual(eventRow(2));
    expect(result.purchase).toEqual(purchase);
    expect(state.all).toHaveBeenCalledWith('procurement_rd_supplier_bill_policy_events', ['company'], state.db);
  });

  it('hides events when approve is held only at branch scope', async () => {
    state.headRow = headRow;
    state.eventRows = [eventRow(2)];
    const result = await nativeSupplierBillPolicy(
      actor(['finance.read', 'finance.approve'], { branchId: 'branch' }),
    );
    expect(result.canManage).toBe(false);
    expect(result.events).toEqual([]);
    expect(state.all).not.toHaveBeenCalled();
  });

  it('fails closed without finance.read before opening the unit', async () => {
    await expect(nativeSupplierBillPolicy(actor(['commerce.read'])))
      .rejects.toMatchObject({ status: 403, code: 'PERMISSION_REQUIRED' });
    expect(state.purchased).not.toHaveBeenCalled();
  });

  it('refuses an event row from a foreign company', async () => {
    state.headRow = headRow;
    state.eventRows = [{ ...eventRow(2), company_id: 'foreign' }];
    await expect(nativeSupplierBillPolicy(actor(['finance.read', 'finance.approve'])))
      .rejects.toMatchObject({ status: 503, code: 'NATIVE_PROCUREMENT_RESPONSE_INVALID' });
  });

  it('refuses an invalid head matching mode', async () => {
    state.headRow = { ...headRow, matching_mode: 'unknown' };
    await expect(nativeSupplierBillPolicy(actor(['finance.read'])))
      .rejects.toMatchObject({ status: 503, code: 'NATIVE_PROCUREMENT_RESPONSE_INVALID' });
  });

  it('keeps the bespoke GET transport deleted behind the bridge kinds', () => {
    const source = readFileSync(
      new URL('../../../modules/procurement/server/src/adapters/native-supplier-bill-policy-read.ts', import.meta.url),
      'utf8',
    );
    expect(source).toContain("from './native-procurement-read'");
    expect(source).toContain('procurement_rd_supplier_bill_policy_head');
    expect(source).toContain('procurement_rd_supplier_bill_policy_events');
    expect(source).toContain('export async function nativeSupplierBillPolicy(actor: WorkContext)');
    expect(source).not.toContain('fetch(');
    expect(source).not.toContain('ERPX_NATIVE_PROCUREMENT_CONFIG');
    expect(source).not.toContain('next/headers');
  });
});
