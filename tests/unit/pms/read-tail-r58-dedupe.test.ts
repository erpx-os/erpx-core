import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import { pmsDocumentIdentityFromSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r58-sql';
import { pmsPaymentUnionSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r44-sql';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Byte oracles captured at HEAD before this dedupe (family-12 slice): the
// document-identity FROM/WHERE segment was copied verbatim in the Finance
// invoice source and in the r44 payment-union document arm.
const INVOICE = "SELECT p.company_id,d.finance_id id FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind='invoice' AND d.finance_id IS NOT NULL";
const INVOICE_SHA = 'bbb586a3344279b598d5e8cb122d161fa94598307f1752696d2a5ef9efaeca11';
const IDENTITY_TRUE = "SELECT p.company_id,d.finance_id id FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION SELECT company_id,finance_payment_id FROM pms_transfer_requests WHERE finance_payment_id IS NOT NULL UNION SELECT p.company_id,b.finance_payment_id FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL";
const IDENTITY_TRUE_SHA = 'edb55539355ffd12bf64586a86304e8425a03b83597a38ad738cc68d9ef7c4bc';
const IDENTITY_FALSE = "SELECT p.company_id,d.finance_id FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION SELECT company_id,finance_payment_id FROM pms_transfer_requests WHERE finance_payment_id IS NOT NULL UNION SELECT p.company_id,b.finance_payment_id FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL";
const IDENTITY_FALSE_SHA = '086927f6f07bad2f95889a953daddc9bfd8bdc6e0eaa08f7ed10bbc09de07575';
const SOURCE_IMAGE = "SELECT p.company_id,d.finance_id id,jsonb_build_object('property',to_jsonb(p),'document',to_jsonb(d)) source_image FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION ALL SELECT company_id,finance_payment_id,to_jsonb(d) FROM pms_transfer_requests d WHERE finance_payment_id IS NOT NULL UNION ALL SELECT p.company_id,b.finance_payment_id,jsonb_build_object('property',to_jsonb(p),'balance',to_jsonb(b)) FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL";
const SOURCE_IMAGE_SHA = '7caab7f88cca75ad120f24b3ae75e940fef3ef66a479b4b1593479007c002838';
const SEGMENT = 'FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind';

describe('pms read-tail r58 document-identity FROM dedupe (family-12)', () => {
  it('pins the exact HEAD bytes of the invoice and payment-union oracles', () => {
    expect(sha256(INVOICE), 'invoice sha').toBe(INVOICE_SHA);
    expect(INVOICE.length, 'invoice length').toBe(152);
    expect(sha256(IDENTITY_TRUE), 'identityTrue sha').toBe(IDENTITY_TRUE_SHA);
    expect(sha256(IDENTITY_FALSE), 'identityFalse sha').toBe(IDENTITY_FALSE_SHA);
    expect(sha256(SOURCE_IMAGE), 'sourceImage sha').toBe(SOURCE_IMAGE_SHA);
  });

  it('declares one closed fail-closed renderer with no caller SQL or write seam', async () => {
    const shared = await src('adapters/pms-read-tail-r58-sql.ts');
    expect(shared.split('pmsDocumentIdentityFromSql').length - 1).toBe(1);
    expect(shared).toContain("type DocumentKind = 'invoice' | 'receiptRefund'");
    expect(shared).toContain('PMS_RD_R58_DOCUMENT_KIND_REQUIRED');
    expect((shared.match(/SELECT\b/g) ?? []).length, 'renderer adds no SELECT token').toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(shared).not.toMatch(/\(\s*\w+\s*:\s*string\s*\)\s*=>/);
    expect(() => pmsDocumentIdentityFromSql('bogus' as never), 'unknown kind fails closed').toThrow('PMS_RD_R58_DOCUMENT_KIND_REQUIRED');
  });

  it('recomposes the invoice source and both payment arms byte-identically with zero binds', () => {
    const invoice = `SELECT p.company_id,d.finance_id id ${pmsDocumentIdentityFromSql('invoice')}`;
    expect(invoice, 'invoice render').toBe(INVOICE);
    expect(pmsPaymentUnionSql('identity', true), 'identityTrue render').toBe(IDENTITY_TRUE);
    expect(pmsPaymentUnionSql('identity', false), 'identityFalse render').toBe(IDENTITY_FALSE);
    expect(pmsPaymentUnionSql('sourceImage'), 'sourceImage render').toBe(SOURCE_IMAGE);
    for (const rendered of [invoice, pmsPaymentUnionSql('identity', true), pmsPaymentUnionSql('sourceImage')]) {
      expect((rendered.match(/\?/g) ?? []).length, 'zero binds').toBe(0);
    }
  });

  it('routes both surviving sites through the helper and retires the inline copies', async () => {
    const fin = await src('adapters/finance-record-sources.ts');
    expect(fin.split(SEGMENT).length - 1, 'finance inline segment retired').toBe(0);
    expect(fin).toContain('import { pmsDocumentIdentityFromSql } from "./pms-read-tail-r58-sql";');
    expect(fin).toContain("invoice: `${contract.pmsInvoiceIdentityHead}${pmsDocumentIdentityFromSql('invoice')}`");
    expect(fin).toContain('read-tail-fragments.json');
    expect(fin).toContain('export function pmsPaymentIdentityUnionSql(aliasDocumentId: boolean): string');
    const r44 = await src('adapters/pms-read-tail-r44-sql.ts');
    expect(r44.split(SEGMENT).length - 1, 'r44 inline segment retired').toBe(0);
    expect(r44).toContain("import { pmsDocumentIdentityFromSql } from './pms-read-tail-r58-sql';");
    expect(r44).toContain("${pmsDocumentIdentityFromSql('receiptRefund')}");
    expect(r44.split('pmsPaymentUnionSql').length - 1, 'r44 export mentions unchanged').toBe(1);
    const helper = await src('adapters/pms-read-tail-r58-sql.ts');
    expect(helper.split('FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE ').length - 1, 'segment head lives once in the helper').toBe(1);
    expect(helper.split("d.kind='invoice'").length - 1, 'invoice predicate once').toBe(1);
    expect(helper.split("d.kind IN ('receipt','refund')").length - 1, 'receipt/refund predicate once').toBe(1);
  });
});
