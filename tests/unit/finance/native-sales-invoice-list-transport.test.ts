import {describe,it,expect,vi} from 'vitest';
vi.mock('server-only',()=>({}));
const publicReceipt = vi.hoisted(() => ({
  field: vi.fn(), detail: vi.fn(), export: vi.fn(), workContext: vi.fn(),
}));
const { receiptHttp } = vi.hoisted(() => ({ receiptHttp: vi.fn() }));
const { defaultsHeaders } = vi.hoisted(() => ({
  defaultsHeaders: vi.fn(() => new Headers({
    host: 'acme.example.com',
    cookie: '__Host-erpx-product=session',
    origin: 'https://acme.example.com',
  })),
}));
vi.mock('next/headers', () => ({ headers: defaultsHeaders }));
vi.mock('../../../modules/finance/ui/src/adapters/server/native-journal-detail', async (original) => ({
  ...await original<typeof import('../../../modules/finance/ui/src/adapters/server/native-journal-detail')>(),
  directHttp: receiptHttp,
}));
vi.mock('@erpx/identity-access-server/public/authorization', () => ({
  requireWorkContext: publicReceipt.workContext,
  currentSession: async () => ({ requestHeaders: await defaultsHeaders() }),
  publicScope: (actor: { holdingSlug: string }) => ({ kind: 'holding', holdingSlug: actor.holdingSlug }),
}));
vi.mock('@erpx/identity-access-server/public/iam-permissions', () => ({
  requirePermission: (actor: unknown) => actor,
}));
vi.mock('@erpx/finance-ui/public/server', () => ({
  nativeServiceCustomerReceiptReadback: publicReceipt.field,
  nativeServiceCustomerReceipt: publicReceipt.field,
  nativeJournalPageFailure: () => undefined,
  requireNativeSalesReceipt: publicReceipt.detail,
  requireNativeSalesReceiptExport: publicReceipt.export,
}));
vi.mock('@erpx/finance-server/public/sales', () => ({
  salesWorkspace: vi.fn(), salesDefaultsWorkspace: vi.fn(),
}));
import {createNativeSalesInvoiceListReader} from '../../../modules/finance/ui/src/adapters/server/native-sales-invoice-list';
import {
  createStrictNativeSalesReceiptTransport,
  requireNativeSalesReceipt,
} from '../../../modules/finance/ui/src/adapters/server/native-sales-receipt';
import {nativeSalesDefaultsWorkspace} from '../../../modules/finance/ui/src/adapters/server/native-sales-defaults';
import type {NativeJournalPageContext} from '../../../modules/finance/ui/src/adapters/server/native-journal-page';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44993',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const headers=()=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  origin:'https://acme.example.com',
});
const actor:NativeJournalPageContext={
  userId:'user-1',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment',role:'holding_owner',
  assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},
  modules:['finance'],iam:{permissions:['finance.read']},
};
const context={...actor,userId:'user-1',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,
  branchSlug:null,departmentSlug:null,assignmentScopeKind:'holding',role:'holding_owner',assignmentVersion:3,revision:7,
  modules:['finance'],permissions:['finance.read'],expiresAt:9_007_199_254_740_991};
const invoice={id:'inv-1',number:'INV-1',date:'2026-01-01',status:'posted',currency:'THB',
  party_name:'Acme Customer',page_key:'100',outstanding_minor:5000};
const ok=()=>new Response(JSON.stringify({
  context,
  data:{
    query:{tab:'invoices',q:'',status:''},
    summary:[{currency:'THB',awaiting_minor:8000,overdue_minor:5000}],
    received:[{currency:'THB',received_minor:2000}],
    page:{items:[invoice],nextCursor:null,previousCursor:null,hasMore:false},
    permissionRequired:null,
  },
}),{status:200,headers:{'content-type':'application/json'}});

describe('native Finance sales-invoice list transport',()=>{
 it('forwards the configured Holding with the original session and CAS',async()=>{
  const transport=vi.fn().mockResolvedValue(ok());
  const read=createNativeSalesInvoiceListReader(config(),transport);
  const result=await read(headers(),actor,'acme',{tab:'invoices',status:'posted'});
  expect(result.summary[0]).toEqual({currency:'THB',awaiting_minor:8000,overdue_minor:5000});
  expect(result.received[0]).toEqual({currency:'THB',received_minor:2000});
  expect(result.page.items[0]).toMatchObject({id:'inv-1',number:'INV-1',party_name:'Acme Customer'});
  const [url,out]=transport.mock.calls[0];
  expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/finance/sales/invoices?tab=invoices&status=posted');
  expect(out.get('cookie')).toBe('__Host-erpx-product=session');
  expect(out.get('x-erpx-context-company')).toBe('company');
  expect(out.get('x-erpx-context-assignment')).toBe('assignment');
  expect(out.get('x-erpx-context-revision')).toBe('7');
  expect(out.get('x-erpx-context-assignment-version')).toBe('3');
  expect(out.get('origin')).toBe('https://acme.example.com');
 });

 it('rejects an unknown Holding or host before any request',async()=>{
  const transport=vi.fn();
  const read=createNativeSalesInvoiceListReader(config(),transport);
  await expect(read(headers(),actor,'other',{tab:'invoices'}))
    .rejects.toMatchObject({code:'NATIVE_FINANCE_AUTHORITY_INVALID'});
  const foreign=headers();foreign.set('host','evil.example.com');
  await expect(read(foreign,actor,'acme',{tab:'invoices'}))
    .rejects.toMatchObject({code:'NATIVE_FINANCE_AUTHORITY_INVALID'});
  expect(transport).not.toHaveBeenCalled();
 });

 it('rejects a changed rendered context or a malformed page',async()=>{
  const changed=vi.fn().mockResolvedValue(new Response(JSON.stringify({
    context:{...context,revision:8},
    data:{query:{tab:'invoices'},summary:[],received:[],page:{items:[],nextCursor:null,previousCursor:null,hasMore:false},permissionRequired:null},
  }),{status:200,headers:{'content-type':'application/json'}}));
  await expect(createNativeSalesInvoiceListReader(config(),changed)(headers(),actor,'acme',{tab:'invoices'}))
    .rejects.toMatchObject({code:'NATIVE_FINANCE_CONTEXT_CHANGED'});
  const malformed=vi.fn().mockResolvedValue(new Response(JSON.stringify({
    context,
    data:{query:{tab:'invoices'},summary:[],received:[],page:{items:[{id:'inv-1'}],nextCursor:null,previousCursor:null,hasMore:false},permissionRequired:null},
  }),{status:200,headers:{'content-type':'application/json'}}));
  await expect(createNativeSalesInvoiceListReader(config(),malformed)(headers(),actor,'acme',{tab:'invoices'}))
    .rejects.toMatchObject({code:'NATIVE_FINANCE_SALES_RESPONSE_INVALID'});
 });
});

describe('strict native Finance sales-receipt transport', () => {
  const snapshot = {
    schema: 'finance.customer-receipt.v1', documentNumber: 'REC-1',
    companyName: 'Company', customerName: 'Customer', customerCode: 'C1',
    date: '2026-01-01', currency: 'THB', amountMinor: '5000', paymentId: 'pay-1',
    paymentVersion: 1, bankReference: 'reference', journalId: 'journal-1',
    allocations: [{ invoiceId: 'inv-1', invoiceNumber: 'INV-1', amountMinor: '5000' }],
  };
  const sha256 = 'a'.repeat(64);
  const receipt = {
    id: 'receipt-1', company_id: 'company', payment_id: 'pay-1',
    document_number: 'REC-1', receipt_date: '2026-01-01', currency: 'THB',
    amount_minor: 5000, snapshot_json: JSON.stringify(snapshot, null, 2),
    export_sha256: sha256, issued_by: 'issuer', issued_at: 10,
    payment_status: 'voided', payment_version: 2,
  };

  it('reads detail with selected scope and returns the exact retained JSON row', async () => {
    const data = { sha256, receipt, snapshot, status: 'cancelled' };
    const transport = vi.fn().mockResolvedValue(Response.json({ context, data }));
    const incoming = headers();
    incoming.set('x-erpx-context-assignment', 'untrusted-assignment');
    incoming.set('origin', 'https://external.example.test');
    const reader = createStrictNativeSalesReceiptTransport(config(), transport);
    expect(await reader.detail(incoming, actor, 'acme', receipt.id)).toEqual(data);
    const [url, outgoing] = transport.mock.calls[0];
    expect(url.pathname).toBe('/api/v1/holdings/acme/finance/sales/receipts/receipt-1');
    expect(outgoing.get('host')).toBe('acme.example.com');
    expect(outgoing.get('cookie')).toBe('__Host-erpx-product=session');
    expect(outgoing.get('x-erpx-context-company')).toBe('company');
    expect(outgoing.get('x-erpx-context-assignment')).toBe('assignment');
    expect(outgoing.get('x-erpx-context-revision')).toBe('7');
    expect(outgoing.get('x-erpx-context-assignment-version')).toBe('3');
    expect(outgoing.has('origin')).toBe(false);
  });

  it('retains exact native business denials for detail and export', async () => {
    const examples = [
      [404, 'RECEIPT_NOT_FOUND', 'Receipt not found in this workspace.'],
      [403, 'PACKAGE_REQUIRED', 'This package does not permit the requested work.'],
      [409, 'WORK_CONTEXT_CHANGED', 'Your work role changed.'],
    ] as const;
    for (const [status, code, message] of examples) {
      const transport = vi.fn(async () => Response.json({ error: { code, message } }, { status }));
      const reader = createStrictNativeSalesReceiptTransport(config(), transport);
      await expect(reader.detail(headers(), actor, 'acme', receipt.id))
        .rejects.toMatchObject({ status, code, message });
      await expect(reader.export(headers(), actor, 'acme', receipt.id))
        .rejects.toMatchObject({ status, code, message });
    }
  });

  it('preserves the Field owner 503 with fixed public text for detail and export', async () => {
    const examples = [
      [
        'NATIVE_FINANCE_RECEIPT_REQUIRED',
        'NATIVE_FINANCE_RECEIPT_REQUIRED',
        'Use the native Field receipt interface. Native confirmation retains its issued copy.',
      ],
      ['INTERNAL_STORAGE_FAILURE', 'NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE', 'Unable to load the receipt.'],
    ] as const;
    for (const [ownerCode, code, message] of examples) {
      const transport = vi.fn(async () => Response.json(
        { error: { code: ownerCode, message: 'Internal owner detail' } },
        { status: 503 },
      ));
      const reader = createStrictNativeSalesReceiptTransport(config(), transport);
      await expect(reader.detail(headers(), actor, 'acme', receipt.id))
        .rejects.toMatchObject({ status: 503, code, message });
      await expect(reader.export(headers(), actor, 'acme', receipt.id))
        .rejects.toMatchObject({ status: 503, code, message });
    }
  });

  it('serves the immutable HTML copy and standard headers and rejects a missing hash', async () => {
    const html = '<!doctype html>ใบเสร็จ\n';
    const transport = vi.fn()
      .mockResolvedValueOnce(new Response(html, {
        headers: { 'Content-Type': 'text/html; charset=utf-8', 'X-Document-SHA256': sha256 },
      }))
      .mockResolvedValueOnce(new Response(html, { headers: { 'Content-Type': 'text/html' } }));
    const reader = createStrictNativeSalesReceiptTransport(config(), transport);
    const response = await reader.export(headers(), actor, 'acme', receipt.id);
    expect(transport.mock.calls[0][0].pathname).toBe('/api/v1/holdings/acme/finance/sales/receipts/receipt-1/export');
    expect(transport.mock.calls[0][1].get('accept')).toBe('text/html');
    expect(await response.text()).toBe(html);
    expect(Object.fromEntries(response.headers)).toEqual({
      'cache-control': 'private, no-store',
      'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'",
      'content-type': 'text/html; charset=utf-8',
      'x-content-type-options': 'nosniff',
      'x-document-sha256': sha256,
    });
    await expect(reader.export(headers(), actor, 'acme', receipt.id)).rejects.toMatchObject({ status: 503 });
  });

  it('fails closed on stale context, foreign receipt and unconfigured transport', async () => {
    const data = { sha256, receipt, snapshot, status: 'issued' };
    const transport = vi.fn()
      .mockResolvedValueOnce(Response.json({ context: { ...context, revision: 6 }, data }))
      .mockResolvedValueOnce(Response.json({
        context, data: { ...data, receipt: { ...receipt, company_id: 'another-company' } },
      }));
    const reader = createStrictNativeSalesReceiptTransport(config(), transport);
    await expect(reader.detail(headers(), actor, 'acme', receipt.id))
      .rejects.toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    await expect(reader.detail(headers(), actor, 'acme', receipt.id)).rejects.toMatchObject({ status: 503 });
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_RECEIPT_CONFIG', undefined);
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', undefined);
    try {
      await expect(requireNativeSalesReceipt(actor, 'acme', receipt.id, headers()))
        .rejects.toMatchObject({ status: 503, code: 'NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE' });
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('uses the journal mount for strict reads only when receipt configuration is absent', async () => {
    const data = { sha256, receipt, snapshot, status: 'issued' };
    receiptHttp.mockReset();
    receiptHttp.mockImplementation(async () => Response.json({ context, data }));
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_RECEIPT_CONFIG', undefined);
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', config());
    try {
      expect(await requireNativeSalesReceipt(actor, 'acme', receipt.id, headers())).toEqual(data);
      expect(receiptHttp.mock.calls[0][0].port).toBe('44993');
      vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_RECEIPT_CONFIG', config({ privateBaseUrl: 'http://127.0.0.1:44994' }));
      await expect(requireNativeSalesReceipt(actor, 'acme', receipt.id, headers())).resolves.toEqual(data);
      expect(receiptHttp.mock.calls[1][0].port).toBe('44994');
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('dispatches the actual receipt page to Field first, then the native generic owner', async () => {
    vi.stubEnv('ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG', 'test-field-config');
    try {
      publicReceipt.field.mockReset();
      publicReceipt.detail.mockReset();
      publicReceipt.export.mockReset();
      publicReceipt.workContext.mockReset();
      publicReceipt.workContext.mockResolvedValue(actor);
      const { renderToStaticMarkup } = await import('react-dom/server');
      const { default: ReceiptPage } = await import('../../../platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/sales/receipts/[id]/screen');
      const render = async () => renderToStaticMarkup(await ReceiptPage({ params: Promise.resolve({ holdingSlug: 'acme', id: receipt.id }) }));
      const data = { sha256, receipt, snapshot, status: 'issued' };
      publicReceipt.field.mockResolvedValueOnce({ data: { ...data, snapshot: { ...snapshot, companyName: 'Field Company' } } });
      const fieldHtml = await render();
      expect(fieldHtml).toContain('Field Company');
      expect(fieldHtml).toContain('REC-1');
      expect(publicReceipt.workContext).toHaveBeenCalledWith('acme');
      expect(publicReceipt.field).toHaveBeenCalledWith(actor, 'acme', receipt.id);
      expect(publicReceipt.detail).not.toHaveBeenCalled();
      publicReceipt.field.mockResolvedValueOnce(undefined);
      publicReceipt.detail.mockResolvedValueOnce(data);
      const html = await render();
      expect(html).toContain('Company');
      expect(html).toContain('REC-1');
      expect(publicReceipt.detail).toHaveBeenCalledWith(actor, 'acme', receipt.id);
      expect(html).toContain(`/finance/sales/receipts/${receipt.id}/export`);
    } finally {
      vi.unstubAllEnvs();
    }
  });
});

describe('native sales-defaults configuration resolution', () => {
  const defaultsData = {
    editions: [{ id: 1 }],
    options: { charts: [{ id: 2 }], accounts: [{ id: 3 }], parties: [{ id: 4 }] },
    usableDefaults: ['default-1'],
    issues: [],
  };
  const defaultsOk = () => new Response(JSON.stringify({ context, data: defaultsData }), {
    status: 200, headers: { 'content-type': 'application/json' },
  });

  it('uses the journal configuration when the sales-defaults configuration is absent', async () => {
    receiptHttp.mockReset();
    receiptHttp.mockResolvedValue(defaultsOk());
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG', undefined);
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', config());
    try {
      expect(await nativeSalesDefaultsWorkspace(actor, 'acme')).toEqual(defaultsData);
      expect(receiptHttp).toHaveBeenCalledTimes(1);
      const url = receiptHttp.mock.calls[0][0] as URL;
      expect(url.port).toBe('44993');
      expect(url.pathname).toBe('/api/v1/holdings/acme/finance/sales/defaults');
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('prefers the sales-defaults configuration over the journal configuration', async () => {
    receiptHttp.mockReset();
    receiptHttp.mockResolvedValue(defaultsOk());
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', config());
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG', config({ privateBaseUrl: 'http://127.0.0.1:44994' }));
    try {
      expect(await nativeSalesDefaultsWorkspace(actor, 'acme')).toEqual(defaultsData);
      expect(receiptHttp).toHaveBeenCalledTimes(1);
      expect((receiptHttp.mock.calls[0][0] as URL).port).toBe('44994');
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('fails closed when neither configuration is set and never calls transport', async () => {
    receiptHttp.mockReset();
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG', undefined);
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', undefined);
    try {
      await expect(nativeSalesDefaultsWorkspace(actor, 'acme'))
        .rejects.toMatchObject({ code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' });
      expect(receiptHttp).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('does not fall back to the journal configuration when the primary configuration is invalid', async () => {
    receiptHttp.mockReset();
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG', 'not-json');
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', config());
    try {
      await expect(nativeSalesDefaultsWorkspace(actor, 'acme'))
        .rejects.toMatchObject({ code: 'NATIVE_FINANCE_CONFIGURATION_INVALID' });
      expect(receiptHttp).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('fails closed on a missing actor when configuration is present', async () => {
    receiptHttp.mockReset();
    vi.stubEnv('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG', undefined);
    vi.stubEnv('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG', config());
    try {
      await expect(nativeSalesDefaultsWorkspace(undefined, 'acme'))
        .rejects.toMatchObject({ code: 'NATIVE_FINANCE_CONTEXT_CHANGED' });
      expect(receiptHttp).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllEnvs();
    }
  });
});
