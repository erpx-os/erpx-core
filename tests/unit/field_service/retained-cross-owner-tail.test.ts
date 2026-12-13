import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const repo = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(repo, path), 'utf8');
const walk = (dir: string): string[] => {
  const files: string[] = [];
  for (const entry of readdirSync(resolve(repo, dir), { withFileTypes: true })) {
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) files.push(...walk(path));
    else if (/\.(ts|tsx)$/.test(entry.name)) files.push(path);
  }
  return files;
};

const RECORDS_PORT = '@erpx/field-service-server/public/record-purchases';
const FINANCE_PORT = '@erpx/field-service-server/public/finance-record-sources';

/** The two caller-unit ports are deleted; no cross-owner importers remain.
 * Finance uses native FINANCE_RD_*_SERVICE read kinds (document-purchases),
 * Records owns the field partition successor, and the inbox test no longer
 * imports record-purchases. */
const IMPORTERS: Record<string, string[]> = {};

describe('field_service retained cross-owner records/finance tail', () => {
  test('the retired caller-unit ports have no remaining importers', () => {
    const observed: Record<string, string[]> = {};
    for (const file of [...walk('modules'), ...walk('platform'), ...walk('apps'), ...walk('tests')]) {
      if (file.startsWith('modules/field-service/server/') || file.startsWith('tests/unit/field_service/')) continue;
      let source: string;
      try {
        source = read(file);
      } catch (error) {
        // A sibling lane may delete a file between the directory scan and the
        // read; that file cannot hold a retained field_service port.
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') continue;
        throw error;
      }
      const ports = [RECORDS_PORT, FINANCE_PORT].filter(port => source.includes(port));
      if (ports.length) observed[file] = ports;
    }
    expect(observed).toEqual(IMPORTERS);
  });

  test('records registry fallback uses the records-owned field partition successors', () => {
    // r6 re-pin: records.ts is now a shim; the successor guard/scope live in
    // native-records-operation.ts delegating to Rust kinds (see r3/r5 probes).
    const shim = read('modules/records/server/src/adapters/records.ts');
    expect(shim).not.toContain(RECORDS_PORT);
    expect(shim).toContain("export { getRecord, searchReferences } from './native-records-operation';");
    const records = read('modules/records/server/src/adapters/native-records-operation.ts');
    expect(records).not.toContain(RECORDS_PORT);
    expect(records).toContain('function fieldServiceSourceReadScope(');
    // Step-8 Set A: the TS Field point-read guard/call and its native
    // source errors left the operation file with the require chain.
    expect(records).not.toContain('function requireFieldServiceWorkspaceRecordRead(');
    expect(records.match(/fieldServiceSourceReadScope\(database,actor,"records"\)/g)).toHaveLength(1);
    expect(records).not.toContain('requireFieldServiceWorkspaceRecordRead(database,actor,moduleId,id,provided)');
    expect(records).not.toContain('nativeFieldSourceRecord(actor, id)');
    expect(records).not.toContain('FIELD_RECORD_SOURCE_NATIVE_UNAVAILABLE');
    // Retained row-read positives: unchanged row kinds and the actor
    // context on the single native row read. F1: the finance history
    // gate is Rust-owned, so no TS finance require survives.
    expect(records).not.toContain('requireFinanceWorkspaceHistory');
    for (const kind of ['records_rd_workspace_record_department', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_company']) expect(records).toContain(kind);
    expect(records).toContain("nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,");
    // Rust/TS successors: composition gate + probe kind, and the
    // source-record policy port keeps the native-unit/unavailable errors.
    const composition = read('platform/composition/src/records.rs');
    expect(composition).toContain('async fn field_record_gate(');
    expect(composition).toContain('if is_native_module(module_id)');
    expect(composition).toContain('Err(native_unit_required())');
    expect(composition).toContain('require_service_workspace_record_read(&mut repository, module_id, id).await');
    // F1 successor finance gate: history denial, finance.read, lock probe.
    for (const ref of ['async fn finance_record_gate(', 'finance_purchase_denial(pool, clock, actor, module_id).await?', '"finance.accounting"', '"finance.read"', 'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS', '"FINANCE_ACCESS_CHANGED"']) expect(composition, ref).toContain(ref);
    const policy = read('modules/records/server/src/adapters/source-record-policy.ts');
    expect(policy).toContain('nativeFieldSourceRecord(a, id, requestedVersion)');
    expect(policy).toContain("'FIELD_RECORD_SOURCE_NATIVE_UNAVAILABLE'");
    expect(policy).toContain("'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'");
    const runtime = read('platform/runtime/server/src/adapters/executive/metrics.ts');
    expect(runtime).not.toContain(RECORDS_PORT);
    expect(runtime).not.toContain('field-service-server/public/native-executive');
    expect(runtime).toContain("from '@erpx/platform-native-sdk/field-service-parts'");
    expect(runtime).toContain('async function readNativeFieldReport(');
    expect(runtime).toContain('function fieldServiceMetricHistoryAccess(');
    expect(runtime).toContain('fieldServiceMetricHistoryAccess(db,a)');
    expect(runtime).toContain("metric: 'open-service-orders'");
    const evidence = read('platform/runtime/server/src/adapters/executive/evidence.ts');
    expect(evidence).not.toContain('@erpx/field-service-server/public/native-executive-evidence');
    expect(evidence).toContain('@erpx/platform-native-sdk/field-service-parts');
    expect(evidence).not.toContain('createNativeFieldEvidenceReader');
    expect(evidence).toContain('await nativeFieldEvidenceRequest({baseUrl:config.privateBaseUrl');
    expect(evidence).toContain('async function nativeFieldEvidence<');
  });

  test('collaboration staff notifications fail closed without the legacy native-source-record bridge', () => {
    const staff = read('modules/collaboration/server/src/adapters/staff-notifications.ts');
    expect(staff).not.toContain('native-source-record');
    expect(staff).not.toContain('requiredNativeSourceRecord');
    expect(staff).toContain('function requiredFieldServiceDetail(');
    expect(staff).toContain('fieldServiceDetail: requiredFieldServiceDetail');
    expect(staff).toContain('"FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED"');
    expect(staff).not.toContain('@erpx/field-service-server/public/native-work');
    expect(staff).not.toContain('nativeFieldOperationsWork');
    expect(staff).not.toContain('nativeFieldCollaborationWork');
    expect(staff).toContain('nativeFieldException(actor,id)');
    expect(staff).toContain('nativeFieldCollaborationCommand(actor,{id})');
    expect(staff).toContain("`/field-service/operations/${encodeURIComponent(id)}`");
    expect(staff).toContain("'/field-service/collaboration'");
  });

  test('work projection consumes no legacy native Field work-list transport', () => {
    const work = read('modules/work-projection/server/src/adapters/work-items.ts');
    expect(work).not.toContain('nativeFieldOperationsWork');
    expect(work).not.toContain('nativeFieldCollaborationWork');
    expect(work).toContain('.collaborationActionWork(actor)');
    expect(work).not.toContain('.operationsExceptionWork(actor)');
    const ops = read('modules/operations/server/src/adapters/operations-exceptions.ts');
    expect(ops).not.toContain('nativeField?:');
    expect(ops).not.toContain('NATIVE_FIELD_OPERATIONS_WORK_REQUIRED');
    expect(ops).toContain('operationsExceptionWork(a:WorkContext)');
    const collab = read('modules/collaboration/server/src/adapters/collaboration-work.ts');
    expect(collab).not.toContain('nativeField?:');
    expect(collab).not.toContain('NATIVE_FIELD_COLLABORATION_WORK_REQUIRED');
    expect(collab).toContain('collaborationActionWork(a:WorkContext)');
  });

  test('finance consumes no Field lineage port; native service read kinds own it', () => {
    for (const file of [
      'modules/finance/server/src/adapters/attachment-purchases.ts',
      'modules/finance/server/src/adapters/document-purchases.ts',
      'modules/finance/server/src/adapters/package-obligations.ts',
      'modules/finance/server/src/adapters/service-payment-purchases.ts',
    ]) {
      const source = read(file);
      expect(source, file).not.toContain(FINANCE_PORT);
      expect(source, file).not.toContain('nativeFieldFinance');
    }
    // Service history/guard/post/product reads are native FINANCE_RD kinds in
    // the Finance owner (Rust-backed); TS notification scope fails closed for
    // Field lineage behind the initial-stock predicate only.
    const document = read('modules/finance/server/src/adapters/document-purchases.ts');
    // r6 re-pin: uppercase TS constants replaced by lowercase native read kinds.
    expect(document).toContain("'finance_rd_document_history_invoice_service'");
    expect(document).toContain("'finance_rd_document_owner_guard_journal_service'");
    expect(document).toContain("'finance_rd_document_product_payment_service'");
    expect(document).toContain('if(capability==="finance.service-invoice")return kind==="journal"?serviceInitialStockJournalPredicate("d"):"FALSE";');
    // The Field lineage SQL contract itself is Rust/JSON-owned now
    // (field_finance_source / field_finance_source_read_locks). The PG oracle
    // still emitting the retired TS anchor is tracked with its Rust owner.
    const lineage = read('modules/field-service/server/src/adapters/finance_lineage.rs');
    expect(lineage).toContain('include_str!("finance-lineage-sources.json")');
    expect(lineage).toContain('pub fn field_finance_source(');
    expect(lineage).toContain('pub fn field_finance_source_read_locks(');
    expect(existsSync(resolve(repo, 'modules/field-service/server/src/adapters/finance-record-sources.ts'))).toBe(false);
    const oracle = read('tests/integration/finance/rust-journal-source-postgres.test.rs');
    expect(oracle).not.toContain('server-field_service/');
  });

  test('retired owner public surfaces stay deleted; Rust/records successors serve the contracts', () => {
    // Post-deletion truth: both TS public ports are gone (no .ts remains in
    // field-service/server/src). Records-owned successors (pinned above) and
    // the Rust finance lineage port now own the retained contracts.
    for (const gone of [
      'modules/field-service/server/src/public/record-purchases.ts',
      'modules/field-service/server/src/public/finance-record-sources.ts',
    ]) expect(existsSync(resolve(repo, gone)), gone).toBe(false);
    const records = read('modules/records/server/src/adapters/native-records-operation.ts');
    // Step-8 Set A: search scope retained in TS; the point-read guard
    // name is deleted from the operation file (Rust composition owns it).
    for (const name of ['fieldServiceSourceReadScope']) expect(records).toContain(name);
    expect(records).not.toContain('requireFieldServiceWorkspaceRecordRead');
    // F1: finance history gate is Rust-owned; no TS finance require remains.
    expect(records).not.toContain('requireFinanceWorkspaceHistory');
    const composition = read('platform/composition/src/records.rs');
    for (const ref of ['async fn finance_record_gate(', 'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS', '"FINANCE_ACCESS_CHANGED"']) expect(composition, ref).toContain(ref);
    const recordsScope = read('modules/records/server/src/adapters/field_service_record_scope.rs');
    for (const name of ['FRAG_FIELD_SERVICE_SOURCE_RECORDS', 'RD_FIELD_WORKSPACE_RECORD_PROBE', 'FIELD_SERVICE_SOURCE_FRAGMENT_SQL']) expect(recordsScope).toContain(name);
    const financeRust = read('modules/field-service/server/src/public/finance_lineage.rs');
    for (const name of ['field_finance_source', 'field_finance_source_read_locks']) expect(financeRust).toContain(name);
  });

  test('first-half importers consume no Field TS port; native successors own parts entry and work', () => {
    // Sibling-lane cuts (verified in tree): landings/workspace/launcher lost
    // the field-service rules/parts-entry import; flow-work/work-items lost
    // dynamic native-work imports. Successors: inventory stock-count entry,
    // commerce service-parts posting entry (Rust RD read via adapter port),
    // finance native field financial work, Rust work_snapshot for Field work.
    const files = [
      'modules/work-projection/server/src/domain/product-landings.ts',
      'modules/work-projection/server/src/application/product-launcher.ts',
      'modules/identity-access/server/src/application/product-workspace.ts',
      'modules/workflow/server/src/adapters/flow-work.ts',
      'modules/work-projection/server/src/adapters/work-items.ts',
    ];
    for (const file of files) {
      const source = read(file);
      expect(source, file).not.toContain('field-service-server/');
      expect(source, file).not.toContain('nativeServiceWork');
      expect(source, file).not.toContain('nativeFieldCollaborationWork');
      expect(source, file).not.toContain('nativeFieldOperationsWork');
      expect(source, file).not.toContain('rules/parts-entry');
    }
    const landings = read(files[0]!);
    expect(landings).toContain('serviceInitialPhysicalStockCountEntry');
    const flow = read('modules/workflow/server/src/adapters/flow-work.ts');
    expect(flow).toContain('nativeFieldFinancialWork');
    expect(flow).toContain('return items.filter(item=>item.type!=="field_service");');
    const work = read('modules/work-projection/server/src/adapters/work-items.ts');
    expect(work).toContain('case "fieldServiceWork": return []');
    expect(work).toContain('case "benefitWork": return []');
    expect(work).not.toContain('benefits-native-read');
    expect(work).toContain('.collaborationActionWork(actor)');
    expect(work).not.toContain('.operationsExceptionWork(actor)');
    expect(work).toContain('nativeFieldFinancialWork(actor)');
    for (const adapter of [
      'modules/identity-access/server/src/adapters/product-workspace.ts',
      'modules/work-projection/server/src/adapters/product-launcher.ts',
    ]) {
      const source = read(adapter);
      expect(source, adapter).not.toContain('field-service-server/');
      expect(source, adapter).not.toContain('servicePartsPostingSetupProductEntry');
      expect(source, adapter).not.toContain('servicePartsSetupEntry');
    }
  });

  test('both ports are backed by Rust-owned contracts with no TS SQL in owner or feature sources', () => {
    const rust = read('modules/field-service/server/src/adapters/record_probe.rs');
    expect(rust).toContain('include_str!("record-probe-sources.json")');
    const financeRust = read('modules/field-service/server/src/adapters/finance_lineage.rs');
    expect(financeRust).toContain('include_str!("finance-lineage-sources.json")');
    for (const root of ['modules/field-service/server/src', 'modules/field-service/ui/src']) {
      let total = 0;
      for (const file of walk(root)) total += (read(file).match(/SELECT /g) ?? []).length;
      expect(total, root).toBe(0);
    }
  });
});
