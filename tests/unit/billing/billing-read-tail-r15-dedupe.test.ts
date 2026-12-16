import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('billing read-tail r15 invoice-by-id retirement', () => {
  it('retires the TypeScript invoice-by-id SQL text file', async () => {
    await expect(src('billing-read-tail-r15-sql.ts')).rejects.toThrow();
  });

  it('routes both job invoice reads through the owner-authored native kind', async () => {
    const jobs = await src('billing-jobs.ts');
    expect(jobs.split("nativeBillingOwnerQuery(c,'billing_rd_invoice_by_id',[v0])").length - 1).toBe(2);
    expect(jobs).not.toContain('BILLING_INVOICE_BY_ID_SQL');
    expect(jobs).not.toContain('SELECT * FROM billing_invoices WHERE id=$1');
    const rust = await src('billing_owner_write.rs');
    expect(rust).toContain('BILLING_RD_INVOICE_BY_ID => r####"SELECT * FROM billing_invoices WHERE id=$1"####');
  });
});
