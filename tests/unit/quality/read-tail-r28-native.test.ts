import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd());
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const norm = (value: string) => value.replace(/\s+/g, '');

const KIND = 'quality_rd_alert_hold_id';
const SQL = 'SELECT a.hold_id FROM inventory_quality_alerts a JOIN inventory_quality_holds h ON h.id=a.hold_id WHERE a.id=? AND h.company_id=?';

const plans = read('modules/quality/server/src/adapters/native_quality_read_sql.rs');
const http = read('modules/quality/server/src/adapters/quality_http.rs');
const purchases = read('modules/quality/server/src/adapters/purchases.ts');
const records = read('modules/quality/server/src/adapters/record-purchases.ts');
const client = read('modules/quality/server/src/adapters/native-quality-read.ts');

/** The alert-to-hold lookup remains on the committed owner read path. */
describe('quality read-tail r28 native alert-to-hold point read', () => {
  it('registers one closed kind with byte-exact scoped SQL and two binds', () => {
    expect(plans).toContain(`"${KIND}"`);
    expect(plans).toContain(`"${SQL}"`);
    expect(plans).toContain('bind_count: 2,');
    expect(SQL.match(/\?/g)).toHaveLength(2);
    expect(SQL).toMatch(/^SELECT /);
    expect(SQL).not.toMatch(/FOR UPDATE|LOCK |;|INSERT |UPDATE |DELETE /);
    expect(SQL).toContain('company_id');
    expect(SQL).not.toContain('branch_id');
  });

  it('mounts the read-plan handler on the existing Quality router', () => {
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/quality/read-plan"');
    expect(http).toContain('post(read_plan)');
    expect(http).toContain('async fn read_plan(');
    expect(http).toContain('native_quality_read_sql::read_plan_statement(&kind)');
    expect(http).toContain('values.len() != plan.bind_count');
  });

  it('keeps byte parity with the retired literal and pins the native client', () => {
    expect(norm(plans)).toContain(norm(SQL));
    expect(purchases).not.toContain(SQL);
    expect(records).not.toContain(SQL);
    expect(client).not.toContain('export const RD_ALERT_HOLD_ID'); // retired export; Rust owns the kind
    expect(purchases).not.toContain('RD_ALERT_HOLD_ID');
  });

  it('keeps the committed cross-owner record purchase reader', () => {
    expect(purchases).not.toContain('qualityAlertHoldId');
    expect(records).not.toContain('nativeQualityReadFirst<{hold_id:string}>("quality_rd_alert_hold_id",[id],holding)');
  });

  it('retires the old Quality command adapter and its replay read plan', () => {
    expect(plans).not.toContain('quality_rd_receipt_replay');
    expect(client).not.toContain('quality_rd_receipt_replay');
    expect(purchases).not.toContain('withQualityPurchasedCommand');
    expect(purchases).not.toContain('FROM command_receipts');
  });

  it('pins the owner TypeScript SELECT KPI at 1 (34 at the original slice)', () => {
    const src = resolve(root, 'modules/quality/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(0);
  });

  it('keeps the scoped kind out of every TypeScript producer', () => {
    const src = resolve(root, 'modules/quality/server/src');
    const producers: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts') && readFileSync(path, 'utf8').includes(`"${KIND}"`)) producers.push(path.slice(src.length + 1));
      }
    };
    walk(src);
    expect(producers).toEqual([]);
  });

  it('never exposes the committed kind on the SQL-text plan route', () => {
    const plan = plans.slice(plans.indexOf('pub fn plan_statement('), plans.indexOf('pub fn data_statement('));
    expect(plan).not.toContain('RD_ALERT_HOLD_ID');
    expect(plan).not.toContain('RD_HOLD_EXISTS');
    expect(plan).not.toContain('RD_SPEC_EXISTS');
  });

  it('pins the live composition mount for the committed read route', () => {
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('erpx_quality_server::public::native_quality_read::router_for_holdings(');
    expect(mounts).toContain('erpx_quality_server::public::native_quality_read::NativeQualityReadTarget');
    expect(mounts).toContain('PRIVATE_API_QUALITY_NATIVE_READ_INVALID');
  });
});

/** G4 / retire.quality.next-read-family-2: the committed Quality reads leave the
 * SQL-text plan facade. The owner executes the allow-listed statement on the
 * registered Holding pool and returns the rows; the TypeScript client carries
 * only the bounded kind, the positional values and the Holding identity. */
describe('quality native committed read route', () => {
  const owner = read('modules/quality/server/src/adapters/native_quality_read/http.rs');
  const ownerPostgres = read('modules/quality/server/src/adapters/native_quality_read/postgres.rs');
  const ownerDomain = read('modules/quality/server/src/adapters/native_quality_read/domain.rs');
  const registry = read('modules/quality/server/src/adapters/native_quality_read_sql.rs');
  const client = read('modules/quality/server/src/adapters/native-quality-read.ts');
  const records = read('modules/quality/server/src/adapters/record-purchases.ts');

  it('mounts one data-returning route keyed by the exact Holding target', () => {
    expect(owner).toContain('"/api/v1/holdings/{holding_slug}/quality/native-read"');
    expect(owner).toContain('pub fn router_for_holdings(');
    expect(owner).toContain('pub struct NativeQualityReadTarget');
    expect(owner).toContain('.get(&(host.to_owned(), slug.to_owned()))');
    expect(owner).toContain('FailureKind::NotFound => StatusCode::NOT_FOUND');
    expect(owner).toContain('FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY');
    expect(owner).toContain('FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE');
  });

  it('admits only the committed kinds and leaves the transaction-bound kinds on the plan route', () => {
    const data = registry.slice(registry.indexOf('pub fn data_statement('), registry.indexOf('#[cfg(test)]'));
    expect(data).toContain('RD_ALERT_HOLD_ID => Some(&READ_ALERT_HOLD_ID)');
    expect(data).toContain('RD_HOLD_EXISTS => Some(&READ_HOLD_EXISTS)');
    expect(data).toContain('RD_SPEC_EXISTS => Some(&READ_SPEC_EXISTS)');
    for (const kind of [
      'quality_rd_attach_spec_cas',
      'quality_rd_attachment_descriptor',
      'quality_rd_attachment_spec_scope',
      'quality_rd_legacy_attachment_scope',
    ]) {
      expect(data).not.toContain(kind);
    }
  });

  it('executes the committed statement on the owner pool and guards the row shape', () => {
    expect(ownerPostgres).toContain('SELECT to_jsonb(t) AS row FROM');
    expect(ownerPostgres).toContain('DATABASE_NUMBER_OUT_OF_RANGE');
    expect(ownerDomain).toContain('data_statement(kind).ok_or_else(invalid)');
    expect(ownerDomain).toContain('values.len() != statement.bind_count');
  });

  it('keeps no committed-read client: the dead pair stays deleted (R8W346 fam2)', () => {
    // The committed-read pair (nativeQualityReadAll/First over /quality/native-read)
    // had zero production callers; committed kinds execute owner-side through
    // data_statement (asserted above) and transaction-bound kinds through plan().
    expect(client).not.toContain('nativeQualityReadAll');
    expect(client).not.toContain('nativeQualityReadFirst');
    expect(client).not.toContain('/quality/native-read');
    expect(client).not.toContain('type QualityHolding');
  });

  it('reads the committed kinds through the owner route on the actor Holding', () => {
    expect(records).not.toContain('const holding={holdingId:actor.holdingId,holdingSlug:actor.holdingSlug};');
    expect(records).not.toContain('nativeQualityReadFirst<{hold_id:string}>("quality_rd_alert_hold_id",[id],holding)');
    expect(records).not.toContain('nativeQualityReadFirst("quality_rd_hold_exists",[id],holding)');
    expect(records).not.toContain('nativeQualityReadFirst("quality_rd_spec_exists",[id],holding)');
    expect(records).not.toContain('SELECT hold_id FROM inventory_quality_alerts');
  });

  it('keeps the transaction-bound kinds on the caller unit', () => {
    expect(client).toContain('export async function nativeQualityPlanFirst<T>(');
    expect(client).toContain('export function nativeQualityGuardAssertion(');
    expect(client).toContain('export async function nativeQualityReadSql(');
  });
});
