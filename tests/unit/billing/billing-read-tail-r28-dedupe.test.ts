import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Verbatim pre-r28 storage-ledger statements, now authored only by the
 * Billing owner crate. */
const SOURCE_BY_ID = `SELECT bytes FROM billing_evidence_storage_ledger WHERE evidence_id=$1 AND holding_id=$2 AND object_key=$3 AND state='stored'`;
const STORED_TOTALS = `SELECT COALESCE(sum(bytes),0)::bigint stored_bytes,(SELECT count(*)::bigint FROM (SELECT object_key FROM billing_evidence_storage_ledger WHERE state='stored' GROUP BY object_key HAVING count(*)>1) duplicate_objects) AS duplicate_objects FROM billing_evidence_storage_ledger WHERE state='stored'`;

describe('billing read-tail r28 storage-ledger retirement', () => {
  it('retires the TypeScript storage-ledger SQL text file', async () => {
    await expect(src('billing-read-tail-r28-sql.ts')).rejects.toThrow();
  });

  it('routes the ledger and stored-totals reads through owner-authored native kinds', async () => {
    const attachments = await src('billing-attachments.ts');
    expect(attachments.split("'billing_rd_evidence_source_ledger'").length - 1).toBe(1);
    expect(attachments.split("'billing_rd_evidence_stored_totals'").length - 1).toBe(1);
    expect(attachments).toContain('[row.id,row.holding_id,row.object_key]');
    expect(attachments).not.toContain('billingStoredLedgerSql');
    expect(attachments).not.toContain("from './billing-read-tail-r28-sql'");
  });

  it('keeps each storage-ledger statement byte-identical in the owner crate', async () => {
    const rust = await src('billing_owner_write.rs');
    const domain = await readFile(new URL('../../../modules/billing/server/src/domain/billing_owner_write.rs', import.meta.url), 'utf8');
    for (const [kind, constant, sql] of [
      ['billing_rd_evidence_source_ledger', 'BILLING_RD_EVIDENCE_SOURCE_LEDGER', SOURCE_BY_ID],
      ['billing_rd_evidence_stored_totals', 'BILLING_RD_EVIDENCE_STORED_TOTALS', STORED_TOTALS],
    ]) {
      expect(rust).toContain(`${constant} => r####"${sql}"####`);
      expect(domain).toContain(`pub const ${constant}: &str = "${kind}"`);
    }
  });
});
