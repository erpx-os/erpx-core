import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');
const exists = (file: string) =>
  existsSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)));

const route = 'modules/pms/ui/src/routes/api/v1/holdings/[holdingSlug]/pms/imports/route.ts';
const compat = 'apps/compat/src/app/api/v1/holdings/[holdingSlug]/pms/imports/route.ts';
const pms = 'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/imports/route.ts';

describe('PMS import-batch list Next route retirement', () => {
  it('retires the shared handler and both app re-exports (native POST+GET own the URL)', () => {
    // Landed by 9879d0caee: the semantic POST write and the batch-list GET
    // both execute in Rust behind the gateway pins for pms/imports.
    expect(exists(route), route).toBe(false);
    expect(exists(pms), pms).toBe(false);
    expect(exists(compat), compat).toBe(false);
  });

  it('executes PMS SQL in the native owner and owns the bounded read and {data} envelope', () => {
    const sql = read('modules/pms/server/src/adapters/import_batches_postgres.rs');
    expect(sql).toContain('IMPORT_BATCHES_SQL');
    expect(sql).toContain('FROM pms_import_batches WHERE company_id=$1 AND property_id=$2');
    expect(sql).toContain('sqlx::query(IMPORT_BATCHES_SQL)');
    expect(sql).toContain('.fetch_all(&mut *connection)');
    const http = read('modules/pms/server/src/adapters/import_batches_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/imports"');
    expect(http).toContain('get(import_batches)');
    expect(http).toContain('valid_token(&value, 160)');
    expect(http).toContain('if property.is_some() {');
    expect(http).toContain('Json(BatchesEnvelope { data: batches })');
    expect(http).toContain('header::CACHE_CONTROL, "private, no-store"');
    const view = read('modules/pms/server/src/domain/import_batches.rs');
    expect(view).toContain('pub report: serde_json::Value');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain(
      'erpx_pms_server::public::import_batches::router_for_holdings(',
    );
  });

  it('keeps the browser batch read and POST command on the same native URL (9879d0caee)', () => {
    const client = read('modules/pms/ui/src/lib/import-command.ts');
    expect(client).toContain('new URLSearchParams({property:attempt.source.propertyId})');
    expect(client).toContain('method:"POST"');
    expect(client).toContain('"Idempotency-Key":attempt.key');
    expect(client).toContain('"x-erpx-actor-user":actorUser()');
    expect(client).toContain('"data" in body?body.data:undefined');
    expect(client).not.toContain('canonicalDestinationLinks');
    const presenter = read(
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/pms/import/screen.tsx',
    );
    expect(presenter).toContain('/pms/imports');
  });

  it('wires the property cutover gate into the native preview, approve and applied commands', () => {
    const application = read('modules/pms/server/src/application/pms_import.rs');
    expect(application).toMatch(/\.check_property_cutover\(\s*company\.as_str\(\),\s*property_id,\s*expected_version,\s*cutover_date,?\s*\)/);
    expect(application).toContain('&batch.property_id');
    expect(application).toContain('batch.expected_version');
    expect(application).toContain('&batch.cutover_date');
    const postgres = read('modules/pms/server/src/adapters/pms_import_postgres.rs');
    expect(postgres).toContain('SELECT state,version,property_id,cutover_date,property_version');
    expect(postgres).toContain('created_by,approved_by,opening_journal_id');
    expect(postgres).toContain('FROM pms_import_batches WHERE id=$1 AND company_id=$2');
    expect(postgres).toContain('expected_version = i64::from(row.try_get::<i32, _>("property_version")?)');
    expect(postgres).toContain('PgPmsPropertyCutover::new(&mut *self.connection)');
    expect(postgres).toContain('crate::application::property_cutover::check_property_cutover(');
  });

  it('wires approve input integrity: expected version, independence probe and actor-bound approved_by', () => {
    const application = read('modules/pms/server/src/application/pms_import.rs');
    expect(application).toContain('"PMS_IMPORT_STALE"');
    expect(application).toContain('"PMS_IMPORT_INDEPENDENT"');
    expect(application).toContain('same_person(&actor.user_id, &batch.created_by, company.as_str())');
    expect(application).toContain('user_id: &actor.user_id');
    const domain = read('modules/pms/server/src/domain/pms_import.rs');
    expect(domain).toContain('pub fn derive_batch_id(company_id: &str, key: &str) -> String');
    expect(domain).toContain('expected_version: optional_integer(raw, "expectedVersion", 1)?');
    const postgres = read('modules/pms/server/src/adapters/pms_import_postgres.rs');
    expect(postgres).toContain('SELECT iam_same_person($1,$2,$3)');
  });

  it('wires applied input integrity: expected version and the PMS_IMPORT_APPROVAL gate', () => {
    const application = read('modules/pms/server/src/application/pms_import.rs');
    expect(application).toContain('"PMS_IMPORT_APPROVAL"');
    expect(application).toContain(
      'Finance must approve this unchanged preview before applying it.',
    );
    expect(application).toContain('batch.approved_by');
    const domain = read('modules/pms/server/src/domain/pms_import.rs');
    // Approve and Applied share the same optional-integer compat: exactly
    // the two decision inputs parse `expectedVersion` that way.
    expect(
      domain.split('expected_version: optional_integer(raw, "expectedVersion", 1)?').length - 1,
    ).toBe(2);
  });

  it('wires the import simulation into preview, approve and applied', () => {
    const application = read('modules/pms/server/src/application/pms_import.rs');
    // One shared simulation builder: preview runs as the actor, approve
    // and applied re-simulate as the batch preparer.
    expect(application).toContain('&actor.user_id,');
    expect(application.split('&simulation_input(').length - 1).toBe(3);
    expect(application).toContain('&batch.created_by,');
    expect(application).toContain('simulate_import(records, input)');
    expect(application).toContain('repository.snapshot_records(property_id).await?');
    expect(application).toContain('"PMS_IMPORT_ERRORS"');
    expect(application).toContain('Correct all preview errors before approval.');
    expect(application).toContain('Preview contains errors.');
    // The cross-check stays the persisted-report guard.
    expect(application).toContain('validate_preview_report(');
    const postgres = read('modules/pms/server/src/adapters/pms_import_postgres.rs');
    expect(postgres).toContain('definition_json');
    expect(postgres).toContain('import_snapshot_records(');
    // The snapshot load is the room-board owner read, not new SQL here.
    const board = read('modules/pms/server/src/adapters/room_board.rs');
    expect(board).toContain('pub(crate) async fn import_snapshot_records(');
    expect(board).toContain('kind_records(c, property_id, kind, limit).await?');
    // The owner crate keeps the bind as a marked composition step; the
    // semantic browser route binds it (and money capture) in composition.
    expect(application).toContain('NEXT STEP — verify_opening bind (not wired in this slice)');
    const composition = read('platform/composition/src/pms_import_http.rs');
    expect(composition).toContain('verify_opening(&input, &mut facts)');
    expect(composition).toContain('plan_simulated_money_capture(');
  });

  it('applies through one native applied command with no TS persist or per-link writes', () => {
    const application = read('modules/pms/server/src/application/import.ts');
    const applyBody = application.slice(application.indexOf('async function applyPmsImport'));
    // Exactly one native applied call, bound to the caller's expected
    // version, returning the retained result the ledger receipt records.
    expect(applyBody.match(/tx\.appliedNative\(/g)).toHaveLength(1);
    expect(applyBody).toContain(
      'tx.appliedNative({ now: now, id: batch.id, expectedVersion: input.expectedVersion })',
    );
    expect(applyBody).toContain(
      '"pms.import.apply", input, batch.id, result.version, result, []',
    );
    // The direct-route TypeScript adapter retains its own verifyOpening;
    // the semantic browser route binds verify_opening natively in
    // composition (asserted in the simulation test above).
    expect(applyBody).toContain(
      'verifyOpening(tx, actor, snapshot, report, batch.opening_journal_id, definition, batch.id)',
    );
    // No TypeScript write path remains in apply that could double-apply
    // against the native command's own writes.
    for (const removed of [
      'tx.writeContext(',
      'tx.persist(',
      'tx.party(',
      'tx.payment(',
      'tx.balance(',
      'tx.document(',
      'tx.property(',
      'tx.applied(',
    ])
      expect(applyBody).not.toContain(removed);

    const adapter = read('modules/pms/server/src/adapters/pms/import.ts');
    expect(adapter).toContain(
      'write("applied", { now: facts.now, id: facts.id, expectedVersion: facts.expectedVersion })',
    );
    // The adapter dispatches only preview/approve/applied to the native
    // import router now; the standalone balance/document/property kinds
    // have no TypeScript unit caller left (transitional direct-fact
    // callers only, served by the Rust kinds).
    expect(adapter.match(/write\("(preview|approve|applied)"/g)).toHaveLength(3);
    for (const removed of [
      'write("balance"',
      'write("document"',
      'write("property"',
      'persistPmsRecords',
      'PMS_RD_WRITE_CONTEXT',
      'finance.party',
      'finance.payment',
      'persist:',
    ])
      expect(adapter).not.toContain(removed);
  });

  it('pins both the bounded GET read and the POST write to the native path entry', () => {
    const pinned = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    const entries = pinned.holdingPaths.filter((entry) => entry.path === 'pms/imports');
    expect(entries).toContainEqual({ method: 'GET', path: 'pms/imports' });
    expect(entries).toContainEqual({ method: 'POST', path: 'pms/imports' });
    const environment = {
      ERPX_DEV_NATIVE_PATHS: 'acme.jesadakorn.com|GET|/api/v1/holdings/acme/pms/imports',
    } as unknown as NodeJS.ProcessEnv;
    const base = '/api/v1/holdings/acme/pms/imports';
    expect(nativeApiPath(environment, `${base}?property=property-1`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(environment, base, 'acme.jesadakorn.com', 'POST')).toBe(false);
    expect(nativeApiPath(environment, `${base}?property=property-1`, 'unregistered.example.test', 'GET')).toBe(false);
  });
});
