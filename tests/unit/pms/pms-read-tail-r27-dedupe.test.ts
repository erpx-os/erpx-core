import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { PMS_PURCHASE_CLOCK_CTE_SQL } from '../../../modules/pms/server/src/adapters/pms-read-tail-r27-sql';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r27-sql.ts';

const CTE = 'WITH purchase_clock AS MATERIALIZED (SELECT ${packageClockSql} observed_at) ';

const BOOKING = 'adapters/pms-booking.ts';
const SOURCE = 'adapters/pms/source.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r27 purchase-clock CTE dedupe', () => {
  it('reads the shared CTE head from the contract exactly once', async () => {
    const shared = await src(SHARED);
    expect(shared).toContain('read-tail-fragments.json');
    expect(shared).toContain('pmsPurchaseClockHead');
    expect(shared).not.toContain(CTE);
    expect(contract.pmsPurchaseClockHead).toBe('WITH purchase_clock AS MATERIALIZED (SELECT ');
    expect(PMS_PURCHASE_CLOCK_CTE_SQL).toBe(`WITH purchase_clock AS MATERIALIZED (SELECT ${packageClockSql} observed_at) `);
  });

  it('routes the remaining call site through the shared CTE with no inline literal', async () => {
    // The booking call site moved into the native owner: the enforced
    // purchase-clock now runs as PMS_RD_PUBLIC_BOOKING_HOTELS_ENFORCED.
    const booking = await src(BOOKING);
    expect(booking.split('PMS_PURCHASE_CLOCK_CTE_SQL').length - 1).toBe(0);
    expect(booking).not.toContain('WITH purchase_clock AS MATERIALIZED (SELECT');
    expect(booking).toContain('nativePmsReadFirst');
    expect(booking).toContain("'pms_rd_public_booking_hotels_enforced'");
    const source = await src(SOURCE);
    expect(source.split('PMS_PURCHASE_CLOCK_CTE_SQL').length - 1).toBe(2); // import + use
    expect(source).not.toContain('WITH purchase_clock AS MATERIALIZED (SELECT');
  });

  it('keeps the fragment read-only, moves the locks to the native owner and does not re-dedupe surviving r18-r22 and r24-r25 helpers', async () => {
    expect(CTE).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // The inline locks left the TypeScript call sites: every lock now runs in
    // the native PMS owner through an allow-listed lock kind.
    expect(await src('adapters/pms-stripe.ts')).not.toContain('FOR UPDATE');
    expect(await src('adapters/pms-stripe.ts')).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db)");
    expect(await src('adapters/feature-availability.ts')).not.toContain('FOR SHARE');
    expect(await src('adapters/feature-availability.ts')).toContain("nativePmsLockStatement('pms_lock_feature_rollout', [companyId, moduleId], db)");
    // The r17 write-context fragment itself was retired into the native owner.
    expect(existsSync(new URL('adapters/pms-read-tail-r17-sql.ts', dir).pathname)).toBe(false);
    const prior = [
      ['adapters/pms-read-tail-r20-sql.ts', 'PMS_PROPERTIES_PROJECTION_SQL'],
    ];
    for (const [file, constant] of prior) {
      expect((await src(file)).split(constant).length - 1).toBe(1);
    }
    expect((await src('adapters/pms-read-tail-r22-sql.ts')).split('PMS_STRIPE_REFUND_COLUMNS_SQL').length - 1).toBe(0);
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_RD_WRITE_CONTEXT');
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_GUARD_ROLLOUT_VERSION');
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_GUARD_COLLABORATION_SOURCE');
  });

  it('lowers the pms owner SELECT KPI strictly below the r26 after=405 baseline', async () => {
    let spaced = 0;
    let bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBeLessThanOrEqual(358);
    expect(bare).toBeLessThanOrEqual(360);
    expect(spaced).toBeLessThan(405);
    expect(bare).toBeLessThan(407);
  });
});
