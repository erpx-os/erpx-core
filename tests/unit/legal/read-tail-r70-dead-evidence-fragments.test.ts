import { readFile } from 'node:fs/promises';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const ad = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r70 dead evidence fragments', () => {
  it('keeps no write-only SQL fragment composition in the evidence dispatch', async () => {
    const f = await src('executive-main-evidence-sources.ts');
    expect(f).not.toContain('activeSchedulePredicate');
    expect(f).not.toContain('conditions');
    expect(f).not.toContain('visibility.sql');
    expect(f).not.toContain('position(lower');
    expect(f).not.toContain("h.state IN ('active','release_requested')");
  });

  it('keeps native kind dispatch and bind order intact', async () => {
    const f = await src('executive-main-evidence-sources.ts');
    expect(f).toContain('legal_rd_evidence_obligation_search_n_open');
    expect(f).toContain('legal_rd_evidence_hold_point_r_eng');
    expect(f).toContain('nativeLegalReadAll<LegalEvidenceRow>(kind, nativeValues, db)');
    expect(f).toContain('nativeLegalReadFirst<LegalEvidenceRow>(kind, nativeValues, db)');
    expect(f).toContain('[...visibility.values]');
    expect(f).toContain('values.push(input.query)');
    expect(f).toContain('values.push(cursor.id)');
    expect(f).toContain('input.limit + 1');
  });

  it('keeps queued purchase reads owned by the native contract and Rust planner', async () => {
    const [contract, rust, queued] = await Promise.all([
      ad('legal-read-plan-sources.json'),
      ad('native_read_plan.rs'),
      src('queued-purchases.ts'),
    ]);
    for (const kind of ['legal_rd_queued_job_ai', 'legal_rd_queued_job_processing', 'legal_rd_queued_processing_source_guard']) {
      expect(contract).toContain(`"${kind}"`);
      expect(rust).toContain(kind);
      expect(queued).toContain(kind);
    }
    expect(queued).not.toMatch(/\.prepare\(|\bSELECT\b[^a-z]/);
  });
});
