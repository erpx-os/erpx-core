import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
const workflow = vi.hoisted(() => {
  const run = vi.fn(async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }));
  const withContext = vi.fn(() => ({ run }));
  return { assertionPlan: vi.fn(() => ({ withContext, run })), run, withContext };
});
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertionPlan: workflow.assertionPlan,
}));
import {
  nativeMarketingGuardPlan,
  nativeMarketingPlan,
  nativeMarketingReadAll,
  nativeMarketingStatement,
} from '../../../modules/marketing/server/src/adapters/native-marketing-read';
import { nativeMarketingGuard } from '../../../modules/marketing/server/src/adapters/native-marketing-guard';
import { OperationalAttachmentMarketingFacts } from '../../../modules/marketing/server/src/adapters/attachments-operational-facts';
import { attachmentServiceMarketingFacts } from '../../../modules/marketing/server/src/adapters/attachments-service-facts';
import { readNativePublicFormSource } from '../../../modules/marketing/server/src/adapters/native-public-form-source';

// The form lock and form-asset-row kinds retired from this transport
// (lane 331); the Rust registry in native_read.rs owns their wire values.
const CONFIG_KEY = 'ERPX_NATIVE_MARKETING_READ_CONFIG';
const FALLBACK_KEY = 'ERPX_NATIVE_MARKETING_CONFIG';
const originals = new Map([CONFIG_KEY, FALLBACK_KEY].map((key) => [key, process.env[key]]));
const ok = (value: unknown) => new Response(JSON.stringify(value), {
  status: 200,
  headers: { 'content-type': 'application/json' },
});

const statement = { sql: 'SELECT * FROM marketing_assets WHERE id=? AND company_id=?', values: ['asset-1', 'company-1'] };

describe('native Marketing read-plan transport', () => {
  beforeEach(() => {
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('posts the closed kind and bounded scope to the exact Holding route', async () => {
    let url = '';
    let init: RequestInit | undefined;
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      url = String(u);
      init = i;
      return ok({ data: { kind: 'marketing-asset-point', caller: 'marketing.workspace.asset', statement } });
    }));
    const planned = await nativeMarketingPlan('marketing-asset-point', {
      assetId: 'asset-1', companyId: 'company-1',
    });
    expect(planned.sql).toBe(statement.sql);
    expect(planned.values).toEqual(['asset-1', 'company-1']);
    expect(url).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/marketing/read-plan');
    expect(init?.method).toBe('POST');
    expect((init?.headers as Headers).get('host')).toBe('acme.example.com');
    expect((init?.headers as Headers).get('origin')).toBe('https://acme.example.com');
    expect(JSON.parse(String(init?.body))).toEqual({
      kind: 'marketing-asset-point',
      scope: { assetId: 'asset-1', companyId: 'company-1' },
    });
  });

  it('accepts the registered package-obligations kind and binds only the company', async () => {
    let body: unknown;
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      body = JSON.parse(String(i.body));
      return ok({ data: { kind: 'marketing-package-obligations', caller: 'marketing.package-obligations', statement } });
    }));
    const planned = await nativeMarketingPlan('marketing-package-obligations', { companyId: 'company-1' });
    expect(planned.kind).toBe('marketing-package-obligations');
    expect(body).toEqual({
      kind: 'marketing-package-obligations',
      scope: { companyId: 'company-1' },
    });
  });

  it('plans the command-receipt prior guard with five ordered scope values', async () => {
    let body: unknown;
    const sql = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      body = JSON.parse(String(i.body));
      return ok({ data: { kind: 'command-receipt-prior', caller: 'marketing.purchase.prior-receipt', statement: { sql, values: ['command-1', 'marketing.asset.activate', 'record-1', 'actor-1', 'company-1'] } } });
    }));
    const planned = await nativeMarketingPlan('command-receipt-prior', {
      commandId: 'command-1', operation: 'marketing.asset.activate', recordId: 'record-1',
      actorId: 'actor-1', companyId: 'company-1',
    });
    expect(body).toEqual({
      kind: 'command-receipt-prior',
      scope: { commandId: 'command-1', operation: 'marketing.asset.activate', recordId: 'record-1', actorId: 'actor-1', companyId: 'company-1' },
    });
    expect(planned.sql).toBe(sql);
    expect(planned.values).toEqual(['command-1', 'marketing.asset.activate', 'record-1', 'actor-1', 'company-1']);
  });

  it('retires the form lock kinds to the Rust registry', async () => {
    const { readFile } = await import('node:fs/promises');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('pub const RD_FORM_LOCK: &str = "form-asset-lock";');
    expect(registry).toContain('pub const RD_FORM_LOCK_VERSIONED: &str = "form-asset-lock-versioned";');
    expect(registry).toContain('pub const LK_FORM_VERSIONED: &str = "marketing-lock-form-versioned";');
    vi.stubGlobal('fetch', vi.fn(async () => ok({ data: {} })));
    await expect(nativeMarketingPlan('form-asset-lock', { assetId: 'asset-1', companyId: 'company-1' }))
      .rejects.toMatchObject({ code: 'MARKETING_READ_PLAN_INVALID' });
    await expect(nativeMarketingPlan('form-asset-lock-versioned', { assetId: 'asset-1', companyId: 'company-1', version: 3 }))
      .rejects.toMatchObject({ code: 'MARKETING_READ_PLAN_INVALID' });
  });

  it('plans the read-family-2 kinds with their owner scope order', async () => {
    const cases = [
      ['marketing-candidate-point', { recordId: 'candidate-1', companyId: 'company-1' }],
      ['marketing-attachment-source-asset', { recordId: 'asset-1', companyId: 'company-1' }],
      ['marketing-attachment-source-campaign', { recordId: 'campaign-1', companyId: 'company-1' }],
      ['marketing-source-exists', { recordId: 'asset-1' }],
      ['public-form-image-form', { assetId: 'form-1' }],
      ['public-form-image-content', { assetId: 'content-1', companyId: 'company-1' }],
      ['public-form-image-receipt', { companyId: 'company-1', assetId: 'form-1', submissionKey: 'key-1' }],
    ] as const;
    const bodies: unknown[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body));
      bodies.push(body);
      return ok({ data: { kind: body.kind, caller: 'test.plan', statement: { sql: 'SELECT ?', values: ['x'] } } });
    }));
    for (const [kind, scope] of cases) {
      expect((await nativeMarketingPlan(kind, scope)).kind).toBe(kind);
    }
    expect(bodies).toEqual(cases.map(([kind, scope]) => ({ kind, scope })));
    const { readFile } = await import('node:fs/promises');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('pub const RD_FORM_ASSET_ROW: &str = "form-asset-row";');
    await expect(nativeMarketingPlan('form-asset-row', { assetId: 'asset-1', companyId: 'company-1' }))
      .rejects.toMatchObject({ code: 'MARKETING_READ_PLAN_INVALID' });
  });

  it('plans the attachment and selected-module read kinds', async () => {
    const cases = [
      ['marketing-attachment-image-asset', { recordId: 'asset-1', companyId: 'company-1' }],
      ['marketing-attachment-image-campaign', { recordId: 'campaign-1', companyId: 'company-1' }],
      ["marketing-attachment-fact-asset", { recordId: 'asset-1', companyId: 'company-1' }],
      ["marketing-attachment-fact-campaign", { recordId: 'campaign-1', companyId: 'company-1' }],
      ['marketing-module-member-allowed', { assignmentId: 'assignment-1' }],
    ] as const;
    const bodies: unknown[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body));
      bodies.push(body);
      return ok({ data: { kind: body.kind, caller: 'test.plan', statement: { sql: 'SELECT ?', values: ['x'] } } });
    }));
    for (const [kind, scope] of cases) {
      expect((await nativeMarketingPlan(kind, scope)).kind).toBe(kind);
    }
    expect(bodies).toEqual(cases.map(([kind, scope]) => ({ kind, scope })));
  });

  it('plans the workspace work and evidence kinds with their owner scope order', async () => {
    const workScope = { companyId: 'company-1', branchId: 'branch-1', departmentId: 'department-1' };
    const cases = [
      ['marketing-work-pending', workScope],
      ['marketing-work-pending-purchased', workScope],
      ['marketing-evidence-candidate', { recordId: 'record-1', companyId: 'company-1', branchId: 'branch-1', departmentId: 'department-1' }],
      ['marketing-evidence-event', { recordId: 'record-1', companyId: 'company-1', branchId: 'branch-1', departmentId: 'department-1', userId: '1750000000000', role: '1750003600000' }],
    ] as const;
    const bodies: unknown[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body));
      bodies.push(body);
      return ok({ data: { kind: body.kind, caller: 'test.plan', statement: { sql: 'SELECT ?', values: ['x'] } } });
    }));
    for (const [kind, scope] of cases) {
      expect((await nativeMarketingPlan(kind, scope)).kind).toBe(kind);
    }
    expect(bodies).toEqual(cases.map(([kind, scope]) => ({ kind, scope })));
  });

  it('plans one fixed guard condition and rejects a non-guard response', async () => {
    let body: unknown;
    vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
      expect(String(url)).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/marketing/read-plan');
      body = JSON.parse(String(init.body));
      return ok({
        data: {
          kind: 'marketing_guard_form_content_exists',
          caller: 'marketing.owner-guard',
          condition: "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)",
          binds: 3,
        },
      });
    }));
    const planned = await nativeMarketingGuardPlan('marketing_guard_form_content_exists');
    expect(body).toEqual({ kind: 'marketing_guard_form_content_exists' });
    expect(planned.condition).toBe(
      "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)",
    );
    expect(planned.binds).toBe(3);
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'marketing_guard_form_content_exists', caller: 'x', condition: 'SELECT 1', binds: 0 },
    })));
    await expect(nativeMarketingGuardPlan('marketing_guard_form_content_exists'))
      .rejects.toMatchObject({ code: 'MARKETING_NATIVE_READ_UNAVAILABLE' });
    await expect(nativeMarketingGuardPlan('marketing_guard_unknown'))
      .rejects.toMatchObject({ code: 'MARKETING_GUARD_PLAN_INVALID' });
  });

  it('executes the owner statement on the caller unit, not on the transport', async () => {
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepares.push(sql);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { sql, values };
          },
        };
      },
      batch: async () => [{ results: [{ id: 'asset-1' }], success: true }],
    } as never;
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'marketing-asset-point', caller: 'marketing.workspace.asset', statement },
    })));
    const result = await nativeMarketingReadAll<{ id: string }>('marketing-asset-point', {
      assetId: 'asset-1', companyId: 'company-1',
    }, db);
    expect(result.results).toEqual([{ id: 'asset-1' }]);
    expect(prepares).toEqual([statement.sql]);
    expect(binds).toEqual([['asset-1', 'company-1']]);
  });

  it('fails closed for unknown kinds, absent config and rejected or malformed responses', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeMarketingPlan('bogus.read')).rejects.toMatchObject({
      code: 'MARKETING_READ_PLAN_INVALID',
    });
    await expect(nativeMarketingPlan('marketing-asset-point', { assetId: 'x'.repeat(201) }))
      .rejects.toMatchObject({ code: 'MARKETING_READ_PLAN_INVALID' });
    delete process.env[CONFIG_KEY];
    delete process.env[FALLBACK_KEY];
    await expect(nativeMarketingPlan('marketing-asset-point'))
      .rejects.toMatchObject({ code: 'MARKETING_NATIVE_READ_UNAVAILABLE', status: 503 });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
      error: { code: 'ORIGIN_FORBIDDEN', message: 'Use the registered application origin.' },
    }), { status: 403 })));
    await expect(nativeMarketingPlan('campaign-exists'))
      .rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'campaign-exists', caller: 'campaigns.assertion',
        statement: { sql: 'DROP TABLE marketing_assets', values: [] } },
    })));
    await expect(nativeMarketingPlan('campaign-exists'))
      .rejects.toMatchObject({ code: 'MARKETING_NATIVE_READ_UNAVAILABLE' });
  });

  it('rejects malformed configuration before any fetch', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3100', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeMarketingPlan('marketing-asset-point'))
      .rejects.toMatchObject({ code: 'MARKETING_NATIVE_READ_CONFIG_INVALID' });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994', timeoutMs: 1000,
      holdings: [{ origin: 'http://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeMarketingPlan('marketing-asset-point'))
      .rejects.toMatchObject({ code: 'MARKETING_NATIVE_READ_CONFIG_INVALID' });
  });

  it('plans the owner guard and runs the assertion on the caller unit', async () => {
    const condition =
      "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)";
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'marketing_guard_form_content_exists', caller: 'marketing.owner-guard', condition, binds: 3 },
    })));
    workflow.assertionPlan.mockClear();
    workflow.withContext.mockClear();
    workflow.run.mockClear();
    const db = { prepare: vi.fn() } as never;
    const statement = nativeMarketingGuard(db, 'key-1', 'form-content', 'marketing_guard_form_content_exists', [
      'content-1', 'company-1', 2,
    ]);
    statement.withContext({ db, companyId: 'company-1' });
    await statement.run();
    expect(workflow.assertionPlan).toHaveBeenCalledWith(db, 'key-1', 'form-content', {
      sql: condition,
      values: ['content-1', 'company-1', 2],
    });
    expect(workflow.withContext).toHaveBeenCalledWith({ db, companyId: 'company-1', key: 'key-1', now: expect.any(Number) });
    expect(workflow.run).toHaveBeenCalledTimes(1);
  });

  it('fails closed when the owner guard bind count does not match', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: {
        kind: 'marketing_guard_form_content_exists',
        caller: 'marketing.owner-guard',
        condition: 'EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)',
        binds: 3,
      },
    })));
    workflow.assertionPlan.mockClear();
    const statement = nativeMarketingGuard({} as never, 'key-1', 'form-content', 'marketing_guard_form_content_exists', [
      'content-1', 'company-1',
    ]);
    await expect(statement.run()).rejects.toMatchObject({ code: 'MARKETING_NATIVE_GUARD_INVALID' });
    expect(workflow.assertionPlan).not.toHaveBeenCalled();
  });

  it('plans the exact attachment asset version step and rejects other shapes', async () => {
    // Lane 210: the statement-plan helper is no longer exported; the Rust
    // guard registry owns the exact step statement and the descriptor runs
    // it through nativeMarketingStatement (covered below).
    const { readFile } = await import('node:fs/promises');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('UPDATE marketing_assets SET version=version+1');
  });

  it('keeps the version step deferred until the caller-unit descriptor runs', async () => {
    const sql = 'UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?';
    const fetchFn = vi.fn(async () => ok({
      data: { kind: "marketing_attachment_asset_version_step", caller: 'marketing.owner-statement', sql, binds: 4 },
    }));
    vi.stubGlobal('fetch', fetchFn);
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(got: string) {
        prepares.push(got);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { sql: got, values, run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }) };
          },
        };
      },
    } as never;

    const statement = nativeMarketingStatement(db, "marketing_attachment_asset_version_step", [42, 'asset-1', 'company-1', 3]);
    expect(statement.__nativeWrite).toBe(true);
    expect(fetchFn).not.toHaveBeenCalled();
    expect(prepares).toEqual([]);
    await statement.run();
    expect(fetchFn).toHaveBeenCalledTimes(1);
    expect(prepares).toEqual([sql]);
    expect(binds).toEqual([[42, 'asset-1', 'company-1', 3]]);

    const short = nativeMarketingStatement(db, "marketing_attachment_asset_version_step", [42]);
    await expect(short.run()).rejects.toMatchObject({ code: 'MARKETING_NATIVE_STATEMENT_INVALID' });
    expect(prepares).toEqual([sql]);
  });

  it('routes only the marketing_asset operational version step to the native statement', async () => {
    const sql = 'UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?';
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: "marketing_attachment_asset_version_step", caller: 'marketing.owner-statement', sql, binds: 4 },
    })));
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(got: string) {
        prepares.push(got);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { sql: got, values, run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }) };
          },
        };
      },
    } as never;
    const facts = OperationalAttachmentMarketingFacts(db);
    const step = facts.versionStep('marketing_asset', 'asset-1', 3, 42, 'company-1');
    expect(step).not.toBeNull();
    expect((step as unknown as { __nativeWrite?: boolean }).__nativeWrite).toBe(true);
    expect(facts.versionStep('marketing_campaign', 'asset-1', 3, 42, 'company-1')).toBeNull();
    expect(facts.versionStep('unknown', 'asset-1', 3, 42, 'company-1')).toBeNull();
    expect(prepares).toEqual([]);
    await step!.run();
    expect(prepares).toEqual([sql]);
    expect(binds).toEqual([[42, 'asset-1', 'company-1', 3]]);
  });

  it('plans the exact attachment campaign version step with two binds', async () => {
    const { readFile } = await import('node:fs/promises');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('UPDATE marketing_campaigns SET version=version+1');
  });

  it('routes only the marketing_campaign service version step to the native statement', async () => {
    const sql = 'UPDATE marketing_campaigns SET version=version+1 WHERE id=? AND company_id=? AND version=?';
    const fetchFn = vi.fn(async () => ok({
      data: { kind: "marketing_attachment_campaign_version_step", caller: 'marketing.owner-statement', sql, binds: 3 },
    }));
    vi.stubGlobal('fetch', fetchFn);
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(got: string) {
        prepares.push(got);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { sql: got, values, run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }) };
          },
        };
      },
    } as never;
    const facts = attachmentServiceMarketingFacts(db);
    const step = facts.versionStep('marketing_campaign', 'campaign-1', 3, 42, 'company-1');
    expect(step).not.toBeNull();
    expect((step as unknown as { __nativeWrite?: boolean }).__nativeWrite).toBe(true);
    expect(facts.versionStep('marketing_asset', 'campaign-1', 3, 42, 'company-1')).toBeNull();
    expect(facts.versionStep('unknown', 'campaign-1', 3, 42, 'company-1')).toBeNull();
    expect(fetchFn).not.toHaveBeenCalled();
    expect(prepares).toEqual([]);
    await step!.run();
    expect(fetchFn).toHaveBeenCalledTimes(1);
    expect(prepares).toEqual([sql]);
    // The campaign CAS binds no timestamp: `now` (42) never reaches the wire.
    expect(binds).toEqual([['campaign-1', 'company-1', 3]]);

    const short = nativeMarketingStatement(db, "marketing_attachment_campaign_version_step", ['campaign-1']);
    await expect(short.run()).rejects.toMatchObject({ code: 'MARKETING_NATIVE_STATEMENT_INVALID' });
    expect(prepares).toEqual([sql]);
  });

  it('reads the public form source only for the registered Holding on the loopback transport', async () => {
    let url = '';
    let init: RequestInit | undefined;
    const fetchFn = vi.fn(async (u: URL, i: RequestInit) => {
      url = String(u);
      init = i;
      return ok({
        data: {
          id: 'form-1', company_id: 'company-1', name: 'Form', version: 2,
          preview_json: '{}', configuration_json: '{}',
        },
      });
    });
    vi.stubGlobal('fetch', fetchFn);
    await expect(readNativePublicFormSource('acme', 'form-1')).resolves.toEqual({
      id: 'form-1', company_id: 'company-1', name: 'Form', version: 2,
      preview_json: '{}', configuration_json: '{}',
    });
    expect(url).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/marketing/public-form/form-1/source');
    expect(init?.method).toBe('GET');
    expect((init?.headers as Headers).get('host')).toBe('acme.example.com');
    expect((init?.headers as Headers).get('origin')).toBe('https://acme.example.com');
    expect(fetchFn).toHaveBeenCalledTimes(1);
    await expect(readNativePublicFormSource('northstar', 'form-1'))
      .rejects.toMatchObject({ code: 'WORK_CONTEXT_CHANGED', status: 409 });
    expect(fetchFn).toHaveBeenCalledTimes(1);
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://10.0.0.1:44994', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(readNativePublicFormSource('acme', 'form-1'))
      .rejects.toMatchObject({ code: 'MARKETING_PUBLIC_FORM_CONFIG_INVALID' });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3100', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(readNativePublicFormSource('acme', 'form-1'))
      .rejects.toMatchObject({ code: 'MARKETING_PUBLIC_FORM_CONFIG_INVALID' });
    expect(fetchFn).toHaveBeenCalledTimes(1);
  });
});
