import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { repository } from '../../../modules/files/server/src/adapters/attachments/service-repository';

const transport = vi.hoisted(() => ({
  read: vi.fn(async (..._args: unknown[]) => ({ id: 'attachment-1' })),
  readAll: vi.fn(async (..._args: unknown[]) => ({ results: [{ id: 'attachment-1' }] })),
  guard: vi.fn(async (..._args: unknown[]) => undefined),
  write: vi.fn(),
  contexts: [] as Record<string, unknown>[],
}));
vi.mock('server-only', () => ({}));
vi.mock('../../../modules/files/server/src/adapters/native-files-command', () => ({
  nativeFilesRead: transport.read,
  nativeFilesReadAll: transport.readAll,
  nativeFilesGuard: transport.guard,
  nativeWrite: transport.write,
}));
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class extends Error {
    status: number;
    code: string;
    constructor(status: number, code: string, message: string) { super(message); this.status = status; this.code = code; }
  },
}));
vi.mock('@erpx/legal-server/public/hospitality-owner-projection-sources', () => ({ hospitalityOwnerProjectionSources: [] }));

const jobsState = vi.hoisted(() => ({
  slots: [] as { id: string; beta?: boolean }[],
  resources: new Map<string, { write: { kind: string; id: string }; files: { kind: string; id: string } }>(),
  v2: true,
  frozen: false,
  drain: vi.fn(async (..._args: unknown[]) => false),
  cleanup: vi.fn(async (..._args: unknown[]) => undefined),
}));
vi.mock('@erpx/platform-runtime-ui/public/native/native-runtime-command', () => ({ nativeRuntimeStatement: vi.fn() }));
vi.mock('@erpx/platform-runtime-ui/lib/application-origins', () => ({ applicationOrigin: vi.fn(() => 'https://example.invalid') }));
vi.mock('@erpx/platform-runtime-ui/lib/holding-hosts', () => ({ holdingRoutingEnabled: vi.fn(() => false), activeHoldingHosts: vi.fn(() => []) }));
vi.mock('@erpx/identity-access-server/public/technology', () => ({ drainProvisioning: vi.fn() }));
vi.mock('@erpx/people-payroll-server/public/people-lifecycle-jobs', () => ({ drainPeopleLifecycle: vi.fn() }));
vi.mock('@erpx/identity-access-server/public/directory-operations', () => ({ drainDirectoryOperations: vi.fn() }));
vi.mock('@erpx/collaboration-server/public/social-agent', () => ({ drainSocialAgent: vi.fn() }));
vi.mock('@erpx/platform-runtime-ui/lib/holding-registry', () => ({
  resourceSlots: () => jobsState.slots,
  registeredResources: (_env: unknown, id: string) => {
    const found = jobsState.resources.get(id);
    if (!found) throw new Error(`missing resources for ${id}`);
    return found;
  },
}));
vi.mock('@erpx/workflow-server/public/job-projector', () => ({ project: vi.fn() }));
vi.mock('@erpx/people-payroll-server/public/expense-ai', () => ({ drainExpenseAi: vi.fn() }));
vi.mock('@erpx/manage-erpx-server/public/beta-maintenance', () => ({ cleanupBetaResources: vi.fn() }));
vi.mock('@erpx/workflow-server/public/runtime-job-effects', () => ({ runtimeJobEffects: vi.fn() }));
vi.mock('@erpx/legal-server/public/runtime-job-health-effects', () => ({ runtimeLegalJobHealthEffects: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/adapters/runtime/native-legal-worker', () => ({ runNativeLegalWorker: vi.fn() }));
vi.mock('@erpx/manage-erpx-server/public/runtime-active-slot-source', () => ({ runtimeBetaSlotActive: vi.fn(async () => true) }));
vi.mock('@erpx/platform-runtime-server/public/runtime/holding-scope', () => ({ withHolding: (_id: string, run: () => unknown) => run(), currentHoldingId: () => undefined }));
vi.mock('@erpx/files-server/public/attachments/feature', () => ({
  attachmentsV2Enabled: () => jobsState.v2,
  attachmentUploadsFrozen: () => jobsState.frozen,
}));
vi.mock('@erpx/files-server/public/attachments/service', () => ({
  drainAttachmentScans: jobsState.drain,
  cleanupAttachmentDrafts: jobsState.cleanup,
}));

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('recorded attachment-set identity threading', () => {
  const application = read('modules/files/server/src/application/attachments/service.ts');
  const repository = read('modules/files/server/src/adapters/attachments/service-repository.ts');
  const adapter = read('modules/files/server/src/adapters/attachments/service.ts');

  it('recordedAttachmentSet carries user and assignment into both reads', () => {
    expect(application).toContain('db.readAttachmentSets9({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId})');
    expect(application).toContain('db.readAttachmentSetAlias({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId})');
  });

  it('create-set chain threads actor through lock, draft read, alias read and setRow', () => {
    expect(application).toContain('await tx.lock8({arg1:`attachment-set:${actor.companyId}:${actor.userId}:${idempotencyKey}`,userId:actor.userId,assignmentId:actor.assignmentId});');
    expect(application).toContain('userId:actor.userId,assignmentId:actor.assignmentId,arg9:Boolean(options.compatibilityAdapter)');
    expect(application).toContain('const saved=await tx.readAttachmentSetAlias({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId});');
    expect(application).toContain('return setDto(tx,(await setRow(tx,id,actor.companyId,actor)));');
  });

  it('repository forwards the resolved actor to the native Files read transport', () => {
    expect(repository).toContain("nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID', [facts.id, facts.companyId], db, facts.companyId, resolveActor({userId: facts.userId, assignmentId: facts.assignmentId}), unitOptions)");
    expect(repository).toContain("{userId: facts.userId, assignmentId: facts.assignmentId}).first<SetRow>()");
    expect(repository).toContain('advisory(facts.arg1, {userId: facts.userId, assignmentId: facts.assignmentId})');
    expect(repository).toContain('nativeFilesReadAll<T>(kind, values, db, companyId || unitCompany, resolveActor(actor), options ?? unitOptions)');
  });

  it('derives unit company, throwing unit actor and holding options only when unit fields are present', () => {
    expect(repository).toContain('export function repository(db: SqlDatabase, unit?: Readonly<{ companyId?: string; userId?: string; assignmentId?: string; holdingId?: string; holdingSlug?: string }>)');
    expect(repository).toContain('const unitCompany = unit?.companyId || undefined;');
    expect(repository).toContain('const unitActor = (() => { const userId = unit?.userId, assignmentId = unit?.assignmentId; if (!userId && !assignmentId) return undefined; if (!userId || !assignmentId) throw scopeError(); return { userId, assignmentId }; })();');
    expect(repository).toContain('const unitOptions = (unit?.holdingId || unit?.holdingSlug) ? { holdingId: unit.holdingId, holdingSlug: unit.holdingSlug } : undefined;');
  });

  it('resolveActor denies mismatched and partial actors instead of promoting unit scope', () => {
    expect(repository).toContain("const scopeError = () => new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.');");
    expect(repository).toContain('if ((actor?.userId && unitActor?.userId && actor.userId !== unitActor.userId) || (actor?.assignmentId && unitActor?.assignmentId && actor.assignmentId !== unitActor.assignmentId)) throw scopeError();');
    expect(repository).toContain('const userId = actor?.userId ?? unitActor?.userId, assignmentId = actor?.assignmentId ?? unitActor?.assignmentId;');
    expect(repository).toContain('if ((userId || assignmentId) && (!userId || !assignmentId)) throw scopeError();');
    expect(repository).toContain('return (userId && assignmentId) ? { userId, assignmentId } : undefined;');
    expect(repository).toContain('nativeFilesRead<T & Record<string, unknown>>(kind, values, db, companyId || unitCompany, resolveActor(actor), options ?? unitOptions)');
    expect(repository).toContain('nativeFilesReadAll<T>(kind, values, db, companyId || unitCompany, resolveActor(actor), options ?? unitOptions)');
    expect(repository).toContain("nativeFilesRead('RD_FILES_ADVISORY', [key], db, unitCompany, resolveActor(actor), unitOptions)");
    expect(repository).not.toContain('fillActor');
    expect(repository).not.toContain('? unitActor : actor');
    expect(repository).not.toContain('unitCompany || companyId');
    expect(repository).not.toContain('unitOptions ?? options');
    expect(repository).not.toContain('nativeFilesReadAll<T>(kind, values, db, companyId, actor)');
    expect(repository).not.toContain('db, facts.companyId, {userId: facts.userId, assignmentId: facts.assignmentId})');
  });

  it('both RD_FILES_SET_BY_ID reads resolve the actor and pass unit options', () => {
    expect(repository.match(/resolveActor\(\{userId: facts\.userId, assignmentId: facts\.assignmentId\}\), unitOptions/g) ?? []).toHaveLength(2);
  });

  it('unit-only direct reads pass unitActor and unitOptions', () => {
    expect(repository).toContain("nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID_FOR_UPDATE', [facts.setId, facts.companyId], db, facts.companyId, unitActor, unitOptions)");
    expect(repository).toContain("nativeFilesRead<Record<string, unknown>>('RD_FILES_SCAN_ATTEMPT', [facts.attachment_id], db, unitCompany, unitActor, unitOptions)");
  });

  it('lock140 dispatches only via systemCleanupOptions, never unit scope', () => {
    expect(repository).toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db, undefined, undefined, systemCleanupOptions())");
    expect(repository).not.toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db, unitCompany, unitActor, unitOptions)");
  });

  it('scan holding scope prefers explicit facts, checks holding, and denies holding without company', () => {
    expect(repository).toContain('const holdingId = facts.holdingId ?? unit?.holdingId, holdingSlug = facts.holdingSlug ?? unit?.holdingSlug;');
    expect(repository).toContain('if (facts.systemActor) { checkHolding(facts.holdingId, facts.holdingSlug); return systemCleanupOptions(); }');
    expect(repository).toContain('checkHolding(facts.holdingId, facts.holdingSlug);');
    expect(repository).toContain('if ((holdingId || holdingSlug) && !unitCompany) throw scopeError();');
    expect(repository).toContain('return (holdingId || holdingSlug) ? {holdingId, holdingSlug} : undefined;');
    expect(repository).toContain("nativeFilesRead<Record<string, unknown>>('RD_FILES_CLAIM_LEGACY_SCAN',[facts.now, facts.arg2, facts.lease, facts.arg4],db,unitCompany,unitActor,scanOptions(facts))");
    expect(repository).toContain("nativeFilesRead<Record<string, unknown>>('RD_FILES_ATTACHMENT_STAR', [facts.attachment_id], db, unitCompany, unitActor, scanOptions(facts))");
    expect(repository).not.toContain('{systemActor: true, holdingId: facts.holdingId, holdingSlug: facts.holdingSlug}');
    expect(repository).not.toContain('unit?.holdingId ?? facts.holdingId');
    expect(repository).not.toContain('unit?.holdingSlug ?? facts.holdingSlug');
    expect(repository).not.toContain('facts.systemActor ? unitCompany');
    expect(repository).not.toContain('facts.systemActor ? unitActor');
  });

  it('scanWrite gates systemActor, stamps trusted nonempty company_id, denies scoped writes without company, and contexts unit scope', () => {
    const scanWriteBlock = repository.slice(repository.indexOf('const scanWrite'), repository.indexOf('const cleanupWrite'));
    expect(scanWriteBlock).toContain('company_id?: unknown');
    expect(scanWriteBlock).toContain('if (facts.systemActor) { checkHolding(facts.holdingId, facts.holdingSlug); const options = systemCleanupOptions();');
    expect(scanWriteBlock).toMatch(/typeof facts\.company_id === 'string' && facts\.company_id/);
    expect(scanWriteBlock).toMatch(/companyId:\s*facts\.company_id|companyId\s*[,}]/);
    expect(scanWriteBlock).toContain('...options');
    expect(scanWriteBlock).not.toMatch(/[{,]\s*db\s*[,}]/);
    expect(repository).toContain('checkHolding(facts.holdingId, facts.holdingSlug);');
    expect(repository.match(/if \(!unitCompany && \(holdingId \|\| holdingSlug \|\| unitActor\)\) throw scopeError\(\);/g) ?? []).toHaveLength(2);
    expect(repository).toContain('if (!holdingId && !holdingSlug && !unitCompany && !unitActor) return effect;');
    expect(repository).toContain('const actor = resolveActor();');
    expect(repository).toContain('return effect.withContext({companyId: unitCompany, userId: actor?.userId, assignmentId: actor?.assignmentId, holdingId, holdingSlug});');
  });

  it('guard denies mismatched company, holding and actor facts before any repository call', () => {
    expect(repository).toContain('const checkCompany = (companyId?: string) => { if (companyId && unitCompany && companyId !== unitCompany) throw scopeError(); };');
    expect(repository).toContain('const checkHolding = (holdingId?: string, holdingSlug?: string) => { if ((holdingId && unit?.holdingId && holdingId !== unit.holdingId) || (holdingSlug && unit?.holdingSlug && holdingSlug !== unit.holdingSlug)) throw scopeError(); };');
    expect(repository).toContain("checkCompany(typeof f.companyId === 'string' ? f.companyId : typeof f.company_id === 'string' ? f.company_id : undefined);");
    expect(repository).toContain("checkCompany(typeof f.actor?.companyId === 'string' ? f.actor.companyId : undefined);");
    expect(repository).toContain("checkHolding(typeof f.holdingId === 'string' ? f.holdingId : undefined, typeof f.holdingSlug === 'string' ? f.holdingSlug : undefined);");
    expect(repository).toContain("checkHolding(typeof f.actor?.holdingId === 'string' ? f.actor.holdingId : undefined, typeof f.actor?.holdingSlug === 'string' ? f.actor.holdingSlug : undefined);");
    expect(repository).toContain('if ((typeof f.userId === \'string\' && unitActor?.userId && f.userId !== unitActor.userId) || (typeof f.assignmentId === \'string\' && unitActor?.assignmentId && f.assignmentId !== unitActor.assignmentId) || (typeof f.actor?.userId === \'string\' && unitActor?.userId && f.actor.userId !== unitActor.userId) || (typeof f.actor?.assignmentId === \'string\' && unitActor?.assignmentId && f.actor.assignmentId !== unitActor.assignmentId)) throw scopeError();');
    expect(repository).toContain("const guard = <T extends object>(repo: T): T => { const record = repo as Record<string, unknown>; for (const key of Object.keys(record)) { const fn = record[key]; if (typeof fn !== 'function') continue; record[key] = (facts?: unknown) => { checkFacts(facts); return (fn as (facts?: unknown) => unknown)(facts); }; } return repo; };");
    expect(repository).toContain('=> { checkCompany(companyId); return {');
    expect(repository).toContain('return guard(repo);');
  });

  it('orphan cleanup candidates are system-only with explicit holding, denying scoped and holdingless units', () => {
    expect(repository).toContain('const systemCleanupOptions = () => { if (unitCompany || unitActor) throw scopeError(); const holdingId = unit?.holdingId, holdingSlug = unit?.holdingSlug; if (!holdingId || !holdingSlug) throw scopeError(); return { systemActor: true, holdingId, holdingSlug }; };');
    expect(repository).toContain("return nativeFilesReadAll<{id:string}>('RD_FILES_ORPHAN_CLEANUP_CANDIDATES',[facts.now, facts.now],db,undefined,undefined,systemCleanupOptions());");
    expect(repository).not.toContain('db,unitCompany,resolveActor(),unitOptions');
    expect(repository).not.toContain('db,undefined,undefined,{systemActor: true}');
  });

  it('cleanupWrite is system-only with explicit holding, denies user units and missing context, and routes SR_051 to SR_055', () => {
    expect(repository).toContain('const cleanupWrite = (kind: string, values: unknown[]) => { const options = systemCleanupOptions(); return nativeWrite(kind, values).withContext({ db, ...options }); };');
    expect(repository).not.toContain('const actor = resolveActor(); return effect.withContext({ db, companyId: unitCompany,');
    expect(repository).toContain("return cleanupWrite('SR_051', [facts.now, facts.id]).first<{");
    expect(repository).toContain("return cleanupWrite('SR_052', [facts.now, facts.id]).run();");
    expect(repository).toContain("return cleanupWrite('SR_053', [facts.arg1, facts.company_id, facts.id, facts.now]).run();");
    expect(repository).toContain("return cleanupWrite('SR_054', [facts.eventId, facts.company_id, facts.id, facts.arg4]).run();");
    expect(repository).toContain("return cleanupWrite('SR_055', [facts.arg1, facts.id, facts.arg3, facts.arg4, facts.id]).run();");
    expect(repository).not.toContain("nativeWrite('SR_051'");
    expect(repository).not.toContain("nativeWrite('SR_052'");
    expect(repository).not.toContain("nativeWrite('SR_053'");
    expect(repository).not.toContain("nativeWrite('SR_054'");
    expect(repository).not.toContain("nativeWrite('SR_055'");
  });

  it('adapter create-set entry forwards the actor-bound unitFor scope', () => {
    expect(adapter).toContain('return service.createAttachmentSet(unitFor(db, actor, idempotencyKey), actor, input, idempotencyKey, options);');
    expect(adapter).not.toContain('setNativeContext(actor, idempotencyKey); return service.createAttachmentSet(unit(db), actor, input, idempotencyKey, options);');
  });

  it('cleanup entry resolves a trusted holding into a system unit and owned actions propagate it without actor promotion', () => {
    expect(adapter).toContain("if (systemHolding) { if (actor || !validGuardId(systemHolding.holdingId) || !validGuardId(systemHolding.holdingSlug)) throw offlineActorError(); captured = { companyId: '', key: captured.key, now: captured.now, holdingId: systemHolding.holdingId, holdingSlug: systemHolding.holdingSlug }; }");
    expect(adapter).toContain('messagingScopes,undefined,currentActor,captured.key,systemHolding);');
    expect(adapter).toContain('function systemUnitFor(db: SqlDatabase, holding: Readonly<{ holdingId?: string; holdingSlug?: string }>): AttachmentServiceUnit<SqlStatement> {');
    expect(adapter).toContain('return unitFor(db, undefined, undefined, undefined, holding);');
    expect(adapter).toContain('function trustedHoldingScope(options: Partial<HoldingIdentity>): { holdingId: string; holdingSlug: string } {');
    expect(adapter).toContain('return { holdingId: entry.holdingId, holdingSlug: entry.holdingSlug };');
    expect(adapter).toContain('export function cleanupAttachmentDrafts(db: SqlDatabase, files: FileStore, options: Partial<HoldingIdentity> = {}) {');
    expect(adapter).toContain('if (!attachmentsV2Enabled() || attachmentUploadsFrozen()) return service.cleanupAttachmentDrafts(unit(db), byteStore(files));');
    expect(adapter).toContain('const holding = trustedHoldingScope(options); return service.cleanupAttachmentDrafts(systemUnitFor(db, holding), byteStore(files));');
    expect(adapter).not.toContain('const holding = trustedScanActor(options); return service.cleanupAttachmentDrafts(systemUnitFor(db, holding), byteStore(files));');
    expect(adapter).toContain('options: { systemActor: true, holdingId: systemHolding.holdingId, holdingSlug: systemHolding.holdingSlug }');
    expect(adapter).not.toContain('export function cleanupAttachmentDrafts(db: SqlDatabase, files: FileStore) { return service.cleanupAttachmentDrafts(unit(db), byteStore(files)); }');
  });

  it('cleanup layered contract: adapter 3-arg public seam over application 2-arg unit-scoped core', () => {
    expect(application).toContain('async function cleanupAttachmentDrafts(db:AttachmentServiceUnit<Effect>,files:AttachmentByteStore<AttachmentServiceUnit<Effect>>){');
    expect(application).not.toContain('cleanupAttachmentDrafts(db:AttachmentServiceUnit<Effect>,files:AttachmentByteStore<AttachmentServiceUnit<Effect>>,');
    const publicService = read('modules/files/server/src/public/attachments/service.ts');
    expect(publicService).toContain('cleanupAttachmentDrafts} from "@erpx/files-server/adapters/attachments/service"');
    const callArgs = (source: string) => [...source.matchAll(/cleanupAttachmentDrafts\(([^)]*)\)/g)].map(match => match[1]!);
    const v2Calls = callArgs(read('tests/integration/shared.attachments/attachments-v2.test.ts'));
    expect(v2Calls.length).toBeGreaterThan(0);
    expect(v2Calls.every(call => call.includes('{holdingId:'))).toBe(true);
    expect(read('scripts/testing/fixtures/field-cleanup-legacy.ts')).toContain('cleanupAttachmentDrafts(db,files as never,selector)');
  });

  it('trustedScanActor accepts a unique holdingId-only selector and preserves pair handling', () => {
    expect(adapter).toContain('if (selectorSlug && !selectorId) throw unavailable();');
    expect(adapter).toContain('if (selectorId && !validGuardId(selectorId)) throw unavailable();');
    expect(adapter).toContain('entries.filter(entry => entry.holdingId === selectorId && (!selectorSlug || entry.holdingSlug === selectorSlug))');
    expect(adapter).toContain('if (matches.length === 0 || new Set(matches.map(entry => ');
  });

  it('trustedScanActor pins one company while trustedHoldingScope pins only the holding', () => {
    const holdingScope = adapter.slice(adapter.indexOf('function trustedHoldingScope'), adapter.indexOf('function trustedScanActor'));
    const scanActor = adapter.slice(adapter.indexOf('function trustedScanActor'), adapter.indexOf('export async function scanAttachmentNow'));
    expect(holdingScope).not.toContain('entry.companyId');
    expect(scanActor).toContain('entry.companyId');
  });

  it('cleanupGuardContext falls back to systemActor only for the trusted system unit', () => {
    expect(adapter).toContain('if (!systemHolding || currentActor || ctx.userId || ctx.assignmentId || !validGuardId(ctx.holdingId) || !validGuardId(ctx.holdingSlug) || ctx.holdingId !== systemHolding.holdingId || ctx.holdingSlug !== systemHolding.holdingSlug) throw offlineActorError();');
    expect(adapter).not.toContain('holdingId: ctx.holdingId, holdingSlug: ctx.holdingSlug } as { systemActor: boolean;');
  });

  it('system-unit nativeWrite stamps systemActor so global cleanup kinds dispatch authenticated', () => {
    expect(adapter).toContain('const systemActor = systemHolding && !currentActor && !ctx.userId && !ctx.assignmentId && !ctx.companyId;');
    expect(adapter).toContain('...(systemActor ? { systemActor: true } : {})');
  });

  it('offline scan drain stamps a system unit instead of trusting scan facts', () => {
    expect(adapter).toContain('if (options.offlineMigration) { const holding = trustedHoldingScope(options); options = { ...options, holdingId: holding.holdingId, holdingSlug: holding.holdingSlug }; return service.drainAttachmentScans(systemUnitFor(db, holding), byteStore(files), attachmentId, options); }');
    expect(adapter).not.toContain('if (options.offlineMigration) { const holding = trustedScanActor(options);');
    expect(adapter).toContain('const effective = actor !== undefined ? actor : trustedScanActor(options);');
    expect(adapter).toContain('if (options.holdingId || options.holdingSlug) { const holding = trustedHoldingScope(options); options = { ...options, holdingId: holding.holdingId, holdingSlug: holding.holdingSlug }; return service.drainAttachmentScans(systemUnitFor(db, holding), byteStore(files), attachmentId, options); }');
    expect(adapter).toContain('return service.drainAttachmentScans(unit(db), byteStore(files), attachmentId, options); }');
    expect(repository).not.toContain('facts.systemActor ? undefined : unitCompany');
    expect(repository).not.toContain('{systemActor: true, holdingId: facts.holdingId, holdingSlug: facts.holdingSlug}');
  });

  it('jobs attachmentWork drain and cleanup share one trusted slot holding selector', () => {
    const jobs = read('platform/runtime/server/src/adapters/runtime/jobs.ts');
    const work = jobs.slice(jobs.indexOf('export async function attachmentWork'), jobs.indexOf('export async function pmsWork'));
    const drainSelector = work.match(/attachments\.drainAttachmentScans\(write, files, undefined, ([^\n;]+)\)/)?.[1]?.trim();
    const cleanupSelector = work.match(/attachments\.cleanupAttachmentDrafts\(write, files, ([^\n;]+)\)/)?.[1]?.trim();
    expect(drainSelector).toBeTruthy();
    expect(cleanupSelector).toBe(drainSelector);
    const definition = /^[A-Za-z_$][\w$]*$/.test(drainSelector ?? '') ? work.match(new RegExp(`const ${drainSelector} = ([^;]+);`))?.[1] : drainSelector;
    expect(definition).toContain('slot.id');
    expect(definition).toMatch(/trustedHoldingSlug\(slot\.id\)|trusted\w+\(slot\.id\)/);
    expect(jobs).not.toContain('attachments.drainAttachmentScans(write, files)');
    expect(jobs).not.toContain('attachments.cleanupAttachmentDrafts(write, files)');
  });
});

describe('repository system-only scan and cleanup guards (behavioral)', () => {
  const db = {} as SqlDatabase;
  const userUnit = { companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug' };
  const systemUnit = { holdingId: 'holding-1', holdingSlug: 'holding-1-slug' };
  const denied = expect.objectContaining({ code: 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE' });

  beforeEach(() => {
    transport.contexts.length = 0;
    transport.read.mockClear();
    transport.readAll.mockClear();
    transport.guard.mockClear();
    transport.write.mockClear();
    transport.read.mockResolvedValue({ id: 'attachment-1' });
    transport.readAll.mockResolvedValue({ results: [{ id: 'attachment-1' }] });
    transport.write.mockImplementation(() => {
      const descriptor = {
        context: {} as Record<string, unknown>,
        withContext(context: Record<string, unknown>) { descriptor.context = { ...descriptor.context, ...context }; transport.contexts.push(descriptor.context); return descriptor; },
        run: vi.fn(async () => ({})),
        first: vi.fn(async () => null),
        all: vi.fn(async () => ({ results: [] })),
      };
      return descriptor;
    });
  });

  it('denies facts.systemActor on a user unit for scan reads without a native call', () => {
    const repo = repository(db, userUnit);
    expect(() => repo.readAttachments107({ attachment_id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(() => repo.readAttachmentScanAttempts106({ now: 1, arg2: 2, lease: 'lease-1', arg4: null, arg5: null, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(transport.read).not.toHaveBeenCalled();
  });

  it('denies facts.systemActor on a user unit for scan writes and the legacy scan guard', () => {
    const repo = repository(db, userUnit);
    expect(() => repo.stepAttachments119({ id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(() => repo.legacyScanGuard({ sourceId: 'source-1', jobId: 'job-1', lease: 'lease-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(transport.write).not.toHaveBeenCalled();
    expect(transport.contexts).toHaveLength(0);
  });

  it('denies facts.systemActor on a holdingless unit and on mismatched facts holding', () => {
    expect(() => repository(db).readAttachments107({ attachment_id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(() => repository(db, systemUnit).readAttachments107({ attachment_id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'other-slug', systemActor: true })).toThrowError(denied);
    expect(transport.read).not.toHaveBeenCalled();
  });

  it('system unit scan reads dispatch with the unit holding pair, never the facts pair', async () => {
    const repo = repository(db, systemUnit);
    await repo.readAttachments107({ attachment_id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.read).toHaveBeenCalledWith('RD_FILES_ATTACHMENT_STAR', ['attachment-1'], db, undefined, undefined, { systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' });
  });

  it('system unit scan writes and legacy scan guard stamp the unit system context', () => {
    const repo = repository(db, systemUnit);
    repo.stepAttachments119({ id: 'attachment-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenCalledWith('SR_044', ['attachment-1']);
    expect(transport.contexts).toEqual([{ systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' }]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['holdingId', 'holdingSlug', 'systemActor']);
    expect(transport.contexts[0]).not.toHaveProperty('companyId');
    repo.legacyScanGuard({ sourceId: 'source-1', jobId: 'job-1', lease: 'lease-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.contexts[1]).toMatchObject({ systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' });
    expect(transport.contexts[1]?.db).toBe(db);
    transport.contexts.length = 0;
    repo.legacyScanMark({ sourceId: 'source-1', holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenLastCalledWith('SR_033', ['source-1']);
    expect(transport.contexts).toEqual([{ systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' }]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['holdingId', 'holdingSlug', 'systemActor']);
    expect(transport.contexts[0]).not.toHaveProperty('companyId');
  });

  it('system unit company-bearing scan writes stamp the trusted nonempty company_id', () => {
    const repo = repository(db, systemUnit);
    const stamp = { systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', companyId: 'source-company-9' };
    repo.stepAttachmentEvents111({ arg1: 'event-1', company_id: 'source-company-9', id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenLastCalledWith('SR_036', ['event-1', 'source-company-9', 'attachment-1', 'system:jobs', 'scan.malware_rejected', 'detail-1', 7]);
    expect(transport.contexts).toEqual([stamp]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['companyId', 'holdingId', 'holdingSlug', 'systemActor']);
    expect(transport.contexts[0]).not.toHaveProperty('db');
    transport.contexts.length = 0;
    repo.stepAttachmentEvents116({ arg1: 'event-2', company_id: 'source-company-9', id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.available', arg6: 'detail-2', completed: 20, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenLastCalledWith('SR_041', ['event-2', 'source-company-9', 'attachment-1', 'system:jobs', 'scan.available', 'detail-2', 20]);
    expect(transport.contexts).toEqual([stamp]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['companyId', 'holdingId', 'holdingSlug', 'systemActor']);
    transport.contexts.length = 0;
    repo.stepAttachmentStorageLedger117({ arg1: 'ledger-1', company_id: 'source-company-9', id: 'attachment-1', previewKey: 'preview-key', byteLength: 10, completed: 20, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenLastCalledWith('SR_042', ['ledger-1', 'source-company-9', 'attachment-1', 'preview-key', 10, 20]);
    expect(transport.contexts).toEqual([stamp]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['companyId', 'holdingId', 'holdingSlug', 'systemActor']);
    transport.contexts.length = 0;
    repo.stepAttachmentEvents120({ arg1: 'event-3', company_id: 'source-company-9', id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.error', arg6: 'detail-3', completed: 20, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
    expect(transport.write).toHaveBeenLastCalledWith('SR_045', ['event-3', 'source-company-9', 'attachment-1', 'system:jobs', 'scan.error', 'detail-3', 20]);
    expect(transport.contexts).toEqual([stamp]);
    expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['companyId', 'holdingId', 'holdingSlug', 'systemActor']);
  });

  it('system unit company-bearing scan writes stay holding-only for empty or non-string company_id', () => {
    const repo = repository(db, systemUnit);
    const holdingOnly = { systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' };
    for (const company_id of ['', 42, null, undefined]) {
      transport.contexts.length = 0;
      repo.stepAttachmentEvents111({ arg1: 'event-1', company_id, id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true });
      expect(transport.contexts).toEqual([holdingOnly]);
      expect(Object.keys(transport.contexts[0]!).sort()).toEqual(['holdingId', 'holdingSlug', 'systemActor']);
      expect(transport.contexts[0]).not.toHaveProperty('companyId');
    }
  });

  it('denies company-bearing system writes on a user unit and on mismatched holding without a native write', () => {
    const repo = repository(db, userUnit);
    expect(() => repo.stepAttachmentEvents111({ arg1: 'event-1', company_id: 'source-company-9', id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7, holdingId: 'holding-1', holdingSlug: 'holding-1-slug', systemActor: true })).toThrowError(denied);
    expect(() => repository(db, systemUnit).stepAttachmentEvents111({ arg1: 'event-1', company_id: 'source-company-9', id: 'attachment-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7, holdingId: 'holding-1', holdingSlug: 'other-slug', systemActor: true })).toThrowError(denied);
    expect(transport.write).not.toHaveBeenCalled();
    expect(transport.contexts).toHaveLength(0);
  });

  it('user unit scan reads without systemActor keep the unit actor and holding scope', async () => {
    const repo = repository(db, userUnit);
    await repo.readAttachments107({ attachment_id: 'attachment-1' });
    expect(transport.read).toHaveBeenCalledWith('RD_FILES_ATTACHMENT_STAR', ['attachment-1'], db, 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' }, { holdingId: 'holding-1', holdingSlug: 'holding-1-slug' });
  });

  it('denies orphan cleanup and SR_051 on a user unit without any native write', () => {
    const repo = repository(db, userUnit);
    expect(() => repo.readAttachments138({ now: 1 })).toThrowError(denied);
    expect(() => repo.readAttachments142({ now: 1, id: 'attachment-1' })).toThrowError(denied);
    expect(transport.readAll).not.toHaveBeenCalled();
    expect(transport.write).not.toHaveBeenCalled();
    expect(transport.contexts).toHaveLength(0);
  });

  it('system unit orphan cleanup reads dispatch with the unit system context', async () => {
    const repo = repository(db, systemUnit);
    await repo.readAttachments138({ now: 1 });
    expect(transport.readAll).toHaveBeenCalledWith('RD_FILES_ORPHAN_CLEANUP_CANDIDATES', [1, 1], db, undefined, undefined, { systemActor: true, holdingId: 'holding-1', holdingSlug: 'holding-1-slug' });
  });
});

describe('marketing wave2 receipt statement-cache pin', () => {
  it('pins result and authority params to text on the shared receipt insert', () => {
    const lead = read('modules/marketing/server/src/adapters/lead_candidate.rs');
    expect(lead).toContain('VALUES($1,$2,$3,$4,$5,$6::text,$7,$8::text)');
    expect(lead).toContain('.bind(entry.result_json)');
  });
});

describe('attachmentWork jobs selectors (behavioral)', () => {
  const savedConfig = process.env.ERPX_NATIVE_FILES_CONFIG;
  let now = 1_800_000_000_000;
  let errors: string[] = [];
  let warns: string[] = [];
  let restores: Array<() => void> = [];
  let work: (env: never) => Promise<void>;

  const setSlots = (...ids: string[]) => {
    jobsState.slots = ids.map(id => ({ id }));
    jobsState.resources = new Map(ids.map(id => [id, { write: { kind: 'write', id }, files: { kind: 'files', id } }]));
  };
  const setConfig = (value: unknown) => {
    process.env.ERPX_NATIVE_FILES_CONFIG = typeof value === 'string' ? value : JSON.stringify(value);
  };
  const loadWork = async () => {
    vi.resetModules();
    const jobs = await import('../../../platform/runtime/server/src/adapters/runtime/jobs');
    return jobs.attachmentWork as unknown as (env: never) => Promise<void>;
  };

  beforeEach(async () => {
    jobsState.v2 = true;
    jobsState.frozen = false;
    jobsState.drain.mockReset();
    jobsState.drain.mockResolvedValue(false);
    jobsState.cleanup.mockReset();
    jobsState.cleanup.mockResolvedValue(undefined);
    now = 1_800_000_000_000;
    errors = [];
    warns = [];
    const errorSpy = vi.spyOn(console, 'error').mockImplementation((...args: unknown[]) => { errors.push(args.map(String).join(' ')); });
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation((...args: unknown[]) => { warns.push(args.map(String).join(' ')); });
    const nowSpy = vi.spyOn(Date, 'now').mockImplementation(() => now);
    restores = [() => errorSpy.mockRestore(), () => warnSpy.mockRestore(), () => nowSpy.mockRestore()];
    delete process.env.ERPX_NATIVE_FILES_CONFIG;
    work = await loadWork();
  });

  afterEach(() => {
    for (const restore of [...restores].reverse()) restore();
    restores = [];
    if (savedConfig === undefined) delete process.env.ERPX_NATIVE_FILES_CONFIG;
    else process.env.ERPX_NATIVE_FILES_CONFIG = savedConfig;
    vi.resetModules();
  });

  it('passes distinct trusted selectors per holding to both drain and cleanup', async () => {
    setSlots('holding-a', 'holding-b');
    setConfig({ holdings: [{ holdingId: 'holding-a', holdingSlug: 'alpha' }, { holdingId: 'holding-b', holdingSlug: 'beta' }] });
    await work({} as never);
    const a = jobsState.resources.get('holding-a');
    const b = jobsState.resources.get('holding-b');
    expect(jobsState.drain.mock.calls).toEqual([
      [a?.write, a?.files, undefined, { holdingId: 'holding-a', holdingSlug: 'alpha' }],
      [b?.write, b?.files, undefined, { holdingId: 'holding-b', holdingSlug: 'beta' }],
    ]);
    expect(jobsState.cleanup.mock.calls).toEqual([
      [a?.write, a?.files, { holdingId: 'holding-a', holdingSlug: 'alpha' }],
      [b?.write, b?.files, { holdingId: 'holding-b', holdingSlug: 'beta' }],
    ]);
    expect(errors).toEqual([]);
    expect(warns).toEqual([]);
  });

  it('repeats the same slot selector across drain iterations before cleanup', async () => {
    setSlots('holding-a');
    setConfig({ holdings: [{ holdingId: 'holding-a', holdingSlug: 'alpha' }] });
    jobsState.drain.mockResolvedValueOnce(true).mockResolvedValueOnce(true).mockResolvedValue(false);
    await work({} as never);
    const a = jobsState.resources.get('holding-a');
    const selector = { holdingId: 'holding-a', holdingSlug: 'alpha' };
    expect(jobsState.drain.mock.calls).toEqual([
      [a?.write, a?.files, undefined, selector],
      [a?.write, a?.files, undefined, selector],
      [a?.write, a?.files, undefined, selector],
    ]);
    expect(jobsState.cleanup.mock.calls).toEqual([[a?.write, a?.files, selector]]);
    expect(Math.max(...jobsState.drain.mock.invocationCallOrder)).toBeLessThan(jobsState.cleanup.mock.invocationCallOrder[0] ?? Infinity);
  });

  it('uses the undefined legacy selector when attachments v2 is disabled or uploads are frozen', async () => {
    setSlots('holding-a');
    setConfig({});
    jobsState.v2 = false;
    await work({} as never);
    const a = jobsState.resources.get('holding-a');
    expect(jobsState.drain.mock.calls).toEqual([[a?.write, a?.files, undefined, undefined]]);
    expect(jobsState.cleanup.mock.calls).toEqual([[a?.write, a?.files, undefined]]);
    expect(errors).toEqual([]);
    jobsState.v2 = true;
    jobsState.frozen = true;
    const frozenWork = await loadWork();
    await frozenWork({} as never);
    expect(jobsState.drain.mock.calls).toEqual([
      [a?.write, a?.files, undefined, undefined],
      [a?.write, a?.files, undefined, undefined],
    ]);
    expect(jobsState.cleanup.mock.calls).toEqual([
      [a?.write, a?.files, undefined],
      [a?.write, a?.files, undefined],
    ]);
    expect(errors).toEqual([]);
  });

  it('isolates a missing slug to its holding and still drains the resolved holding', async () => {
    setSlots('holding-a', 'holding-b');
    setConfig({ holdings: [{ holdingId: 'holding-b', holdingSlug: 'beta' }] });
    await work({} as never);
    const b = jobsState.resources.get('holding-b');
    const selector = { holdingId: 'holding-b', holdingSlug: 'beta' };
    expect(jobsState.drain.mock.calls).toEqual([[b?.write, b?.files, undefined, selector]]);
    expect(jobsState.cleanup.mock.calls).toEqual([[b?.write, b?.files, selector]]);
    expect(errors).toHaveLength(1);
    expect(JSON.parse(errors[0] ?? '{}')).toMatchObject({ event: 'attachment_work_failed', holdingId: 'holding-a' });
    expect(errors[0]).toContain('HOLDING_SLUG_UNRESOLVED:holding-a');
  });

  it('treats malformed native files config as unresolved without calling drains', async () => {
    setSlots('holding-a');
    setConfig('{broken');
    await work({} as never);
    expect(jobsState.drain).not.toHaveBeenCalled();
    expect(jobsState.cleanup).not.toHaveBeenCalled();
    expect(errors).toHaveLength(1);
    expect(errors[0]).toContain('HOLDING_SLUG_UNRESOLVED:holding-a');
  });

  it('isolates ambiguous slugs while duplicate identical entries still resolve', async () => {
    setSlots('holding-a', 'holding-b');
    setConfig({ holdings: [
      { holdingId: 'holding-a', holdingSlug: 'alpha' },
      { holdingId: 'holding-a', holdingSlug: 'alpha' },
      { holdingId: 'holding-b', holdingSlug: 'beta' },
      { holdingId: 'holding-b', holdingSlug: 'beta-two' },
    ] });
    await work({} as never);
    const a = jobsState.resources.get('holding-a');
    const selector = { holdingId: 'holding-a', holdingSlug: 'alpha' };
    expect(jobsState.drain.mock.calls).toEqual([[a?.write, a?.files, undefined, selector]]);
    expect(jobsState.cleanup.mock.calls).toEqual([[a?.write, a?.files, selector]]);
    expect(errors).toHaveLength(1);
    expect(errors[0]).toContain('HOLDING_SLUG_AMBIGUOUS:holding-b');
  });

  it('isolates a drain failure to its holding and continues elsewhere', async () => {
    setSlots('holding-a', 'holding-b');
    setConfig({ holdings: [{ holdingId: 'holding-a', holdingSlug: 'alpha' }, { holdingId: 'holding-b', holdingSlug: 'beta' }] });
    jobsState.drain.mockImplementation(async (...args: unknown[]) => {
      if ((args[0] as { id?: string })?.id === 'holding-a') throw new Error('drain boom');
      return false;
    });
    await work({} as never);
    expect(jobsState.drain.mock.calls).toHaveLength(2);
    const b = jobsState.resources.get('holding-b');
    expect(jobsState.cleanup.mock.calls).toEqual([[b?.write, b?.files, { holdingId: 'holding-b', holdingSlug: 'beta' }]]);
    expect(errors).toHaveLength(1);
    expect(errors[0]).toContain('drain boom');
    expect(errors[0]).toContain('"holdingId":"holding-a"');
  });

  it('advances the cleanup timestamp only after every due cleanup succeeds', async () => {
    setSlots('holding-a', 'holding-b');
    setConfig({ holdings: [{ holdingId: 'holding-a', holdingSlug: 'alpha' }, { holdingId: 'holding-b', holdingSlug: 'beta' }] });
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(2);
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(2);
    expect(jobsState.drain.mock.calls).toHaveLength(4);
    now += 60 * 60_000;
    jobsState.cleanup.mockImplementation(async (...args: unknown[]) => {
      if ((args[2] as { holdingSlug?: string })?.holdingSlug === 'beta') throw new Error('cleanup boom');
      return undefined;
    });
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(4);
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(6);
    jobsState.cleanup.mockImplementation(async () => undefined);
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(8);
    await work({} as never);
    expect(jobsState.cleanup.mock.calls).toHaveLength(8);
    expect(jobsState.drain.mock.calls).toHaveLength(12);
    expect(errors.filter(line => line.includes('cleanup boom'))).toHaveLength(2);
  });
});
