import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/attachment-read-sources.ts', import.meta.url);
const registryFile = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

// r21 owned the jsonb sibling-agg family in attachment-read-sources.ts. Both
// targets now plan their exact statement in the native registry (candidate
// predicate / offer EXISTS witness, same [id, company_id] binds); the TS
// renderer is retired. The caller-unit attachment locks stay in the caller.
const kinds = [
  'talent_rd_attachment_read_candidate',
  'talent_rd_attachment_read_offer',
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r21 jsonb sibling family native retirement', () => {
  it('retires the TS renderer and routes both targets through the native read', async () => {
    const text = await readFile(file, 'utf8');
    expect(text).not.toContain('jsonbAgg');
    expect(text).not.toContain('applicationImages');
    expect(text).not.toContain('database.prepare');
    expect(text).not.toContain('talentHirePeopleSources,');
    expect(text).toContain("'talent_rd_attachment_read_candidate'");
    expect(text).toContain("'talent_rd_attachment_read_offer'");
    expect(text).toContain('executeNativeFirst<{image:string}>(database,await nativeTalentPlan(kind,[id,companyId]))');
    expect(text).toContain('row?.image??null');
  });

  it('registers both byte-exact native attachment-read plans', async () => {
    const registry = await readFile(registryFile, 'utf8');
    for (const kind of kinds) expect(registry, kind).toContain(`&str = "${kind}"`);
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 91)');
    // Byte-exact tails: shared image head, candidate predicate, offer witness.
    expect(registry).toContain("SELECT jsonb_build_object('candidate',to_jsonb(c),\n 'privacy',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM talent_candidate_privacy_events event WHERE event.candidate_id=c.id AND event.company_id=c.company_id),");
    expect(registry).toContain('FROM talent_candidates c WHERE c.id=? AND c.company_id=?');
    expect(registry).toContain('FROM talent_candidates c WHERE EXISTS(SELECT 1 FROM talent_offers selected JOIN talent_applications a ON a.id=selected.application_id AND a.company_id=selected.company_id WHERE selected.id=? AND selected.company_id=c.company_id AND a.candidate_id=c.id) AND c.company_id=?');
    // The fixed hired-people receipt subquery is embedded byte-exactly.
    expect(registry).toContain("jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person");
  });

  it('keeps source locks and consumers unchanged', async () => {
    const text = await readFile(file, 'utf8');
    expect(text).toContain('talent_rd_attachment_source_locks');
    expect(text).toContain('talentHirePeopleSourceReadLocks(database)');
    expect(text).toContain('export async function talentAttachmentReadSourceLocks');
    expect(text).toContain("import {talentHirePeopleSourceReadLocks} from '@erpx/people-payroll-server/public/hire-purchase-sources'");
    expect(text).toContain('export async function talentAttachmentReadSourceImage');
    expect(text).toContain("throw new Error('TALENT_FILE_SOURCE_TARGET_REQUIRED')");
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });

  it('lowers the talent owner SELECT KPI strictly below the r20 after=69', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
