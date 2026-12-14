import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

vi.mock('server-only', () => ({}));

// Byte oracle copied verbatim from the former inline journal literal in
// adapters/finance-record-sources.ts at HEAD f7f1b207f96a (1103 chars,
// four branches). The Rust-owned JSON contract must reproduce it exactly.
const JOURNAL = `SELECT r.company_id,p.journal_id id
    FROM hr_payroll_postings p JOIN hr_payroll_runs r ON r.id=p.run_id
    WHERE r.status='posted'
    UNION SELECT s.company_id,s.journal_id id
    FROM hr_payroll_payment_settlements s
      JOIN hr_payment_batches b ON b.id=s.batch_id AND b.company_id=s.company_id AND b.source_type='payroll'
      JOIN hr_payroll_runs r ON r.id=b.source_id AND r.company_id=b.company_id AND r.status='posted'
      JOIN hr_payment_batch_items i ON i.id=s.batch_item_id AND i.batch_id=b.id AND i.status='settled'
    UNION SELECT s.company_id,s.journal_id id
    FROM hr_payroll_statutory_remittances s
      JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id AND r.status='posted'
    UNION SELECT s.company_id,s.journal_id id
    FROM hr_payroll_recoveries s
      JOIN hr_payroll_runs r ON r.id=s.original_run_id AND r.company_id=s.company_id AND r.status='posted'
      JOIN hr_payroll_items i ON i.id=s.original_item_id AND i.run_id=r.id AND i.engagement_id=s.engagement_id AND i.status='posted'
    WHERE s.status='recognized' AND s.journal_id IS NOT NULL`;

import { payrollFinanceRecordSources } from '../../../modules/people-payroll/server/src/adapters/finance-record-sources';

const read = (rel: string) => readFileSync(new URL(`../../../${rel}`, import.meta.url), 'utf8');
const adapter = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll finance-record journal source (next-read-family)', () => {
  test('TS export renders the former inline journal byte-identically', () => {
    expect(JOURNAL).toHaveLength(1103);
    expect(payrollFinanceRecordSources.journal).toBe(JOURNAL);
    expect(Object.keys(payrollFinanceRecordSources)).toEqual(['journal']);
    expect(JOURNAL.match(/SELECT /g)).toHaveLength(4);
    expect(JOURNAL.match(/UNION SELECT /g)).toHaveLength(3);
    expect(JOURNAL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(JOURNAL).not.toContain('?');
  });

  test('every branch keeps its posted/settled/recognized company-scoped predicate', () => {
    for (const needle of [
      "FROM hr_payroll_postings p JOIN hr_payroll_runs r ON r.id=p.run_id\n    WHERE r.status='posted'",
      "b.source_type='payroll'",
      "r.status='posted'",
      "i.status='settled'",
      "s.status='recognized' AND s.journal_id IS NOT NULL",
      "i.status='posted'",
    ]) expect(JOURNAL, needle).toContain(needle);
    // The Finance owner-existence join consumes exactly (company_id, id).
    expect(JOURNAL.match(/journal_id id/g)).toHaveLength(4);
    expect(JOURNAL.match(/company_id/g)).toHaveLength(12);
  });

  test('Rust owns the contract and the TS adapter carries no statement token', () => {
    const contract = JSON.parse(adapter('finance-record-sources.json')) as { payrollFinanceJournal: string };
    expect(contract.payrollFinanceJournal).toBe(JOURNAL);
    const rust = adapter('finance_record_sources.rs');
    expect(rust).toContain('include_str!("finance-record-sources.json")');
    expect(rust).toContain('pub fn payroll_finance_record_journal()');
    expect(rust).toContain('1103');
    const port = readFileSync(new URL('../../../modules/people-payroll/server/src/public/finance_record_sources.rs', import.meta.url), 'utf8');
    expect(port).toContain('payroll_finance_record_journal');
    expect(port).toContain('FINANCE_RECORD_SOURCES_JSON');
    const ts = adapter('finance-record-sources.ts');
    expect(ts).not.toContain('SELECT ');
    expect(ts).not.toContain('UNION SELECT');
    expect(ts).toContain('finance-record-sources.json');
    // Native read locks and the public re-export stay unchanged.
    expect(ts).toContain("nativePpLock('pp_lock_payroll_finance_record_sources'");
    expect(read('modules/people-payroll/server/src/public/finance-record-sources.ts'))
      .toContain('export {payrollFinanceRecordSources,payrollFinanceRecordSourceReadLocks}');
  });

  test('the retained Finance consumer still splices the same journal under people.payroll', () => {
    const consumer = read('modules/finance/server/src/adapters/document-purchases.ts');
    expect(consumer).toContain('payrollFinanceRecordSources.journal');
    expect(consumer).toContain("capability===\"people.payroll\"");
    expect(consumer).toContain('if(kind==="journal"&&capability==="people.payroll")return await rootOwnerExists(await rootsFragment(kind), payrollFinanceRecordSources.journal, \'owner_source\');');
    expect(consumer).toContain("planFragment('finance_rd_document_owner_exists_head')");
    expect(consumer).toContain("planFragment('finance_rd_document_owner_exists_join')");
    // Composing the oracle through that join is byte-stable by construction.
    const composed = `EXISTS(SELECT 1 FROM (SELECT d.id,d.company_id) root JOIN (${JOURNAL}) owner_source ON owner_source.id=root.id AND owner_source.company_id=root.company_id)`;
    expect(composed).toContain('owner_source.id=root.id AND owner_source.company_id=root.company_id');
  });

  test('retirement:ts-statements drops strictly below BEFORE=104', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(104);
    expect(total).toBeLessThanOrEqual(100);
  });
});
