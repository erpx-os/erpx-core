import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

/** Verbatim pre-r31 target-month reads captured at BEFORE=54 (HEAD fa51930df).
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const ORIGINALS = [
  {
    kind: 'billing_rd_target_approved_rating',
    constant: 'BILLING_RD_TARGET_APPROVED_RATING',
    full: "SELECT * FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'",
    sha256: '191f02eebdacd77a160f5f20bc46c3851a0be863ae2be970b68a2fdd422be13b',
  },
  {
    kind: 'billing_rd_target_approved_extras',
    constant: 'BILLING_RD_TARGET_APPROVED_EXTRAS',
    full: 'SELECT id,kind,description,amount_satang,evidence_id FROM billing_target_extras WHERE holding_id=$1 AND month=$2 ORDER BY approved_at,id',
    sha256: '1b11d3f44151e90e6f036f22f81bf76da766bcd2159bfe260d1ec020f6c06a0d',
  },
] as const;

describe('billing read-tail r31 target-month read retirement', () => {
  it('retires the TypeScript target-month SQL text file', async () => {
    await expect(src('billing-read-tail-r31-sql.ts')).rejects.toThrow();
  });

  it('keeps both target-month reads byte-identical in the owner crate', async () => {
    const rust = await src('billing_owner_write.rs');
    const domain = await readFile(new URL('../../../modules/billing/server/src/domain/billing_owner_write.rs', import.meta.url), 'utf8');
    for (const oracle of ORIGINALS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect((oracle.full.match(/\$\d/g) ?? []).join(',')).toBe('$1,$2');
      expect(rust).toContain(`${oracle.constant} => r####"${oracle.full}"####`);
      expect(domain).toContain(`pub const ${oracle.constant}: &str = "${oracle.kind}"`);
    }
  });

  it('routes every target call site through the native owner kinds', async () => {
    const text = await src('billing-target.ts');
    for (const oracle of ORIGINALS) {
      expect(text.split(oracle.full).length - 1).toBe(0);
      expect(text.split(`'${oracle.kind}'`).length - 1).toBe(1);
    }
    expect(text).not.toContain('./billing-read-tail-r31-sql');
  });

  it('keeps advisory and native lock reads untouched', async () => {
    const text = await src('billing-target.ts');
    expect(text.split('nativeBillingOwnerQuery').length - 1).toBeGreaterThan(0);
    expect(text.split('pg_advisory').length - 1).toBe(0);
  });
});
