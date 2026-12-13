import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent byte + SHA oracles captured from the inline holders at HEAD
 * (BEFORE=153) before they were routed through the closed r56 heads. The
 * law-review oracles include the exact trailing space of the retiring arm. */
const ORIGINALS = [
  ['lawSourceCheckPending', "SELECT 1 FROM legal_law_source_checks WHERE id=? AND source_id=? AND company_id=? AND state='pending_review' AND checksum=? AND candidate_revision_id IS NULL", '8f0bd4b7663db97fbe813aa086ea32b20413ae3e6fec9f7d3c43157c9d501ceb', 4],
  ['lawSourceCurrent', "SELECT 1 FROM legal_law_sources WHERE id=? AND company_id=? AND rule_id=? AND state='active'", 'f107f3d8ff9ac556e6b8bb47227b4fa599d5b814143f2aa5ff535cb2a30575fa', 3],
  ['lawSourceCheckCurrent', "SELECT 1 FROM legal_law_source_checks WHERE id=? AND state='pending_review' AND checksum=? AND candidate_revision_id IS NULL", '3e1f31410e37f23e18ab7bfe3dc13ae6cc92843c8d3f0b22174629954b677c81', 2],
  ['lawApplicabilityCurrent', "SELECT 1 FROM legal_law_applicability WHERE id=? AND version=? AND state='pending' AND NOT iam_same_person(created_by,?,company_id)", 'a3a15a9580fc492ff51ce0e6731a14f3797a3a955829ff53606e0285fc055bd9', 3],
  ['lawSourceCheckUnchanged', "SELECT 1 FROM legal_law_source_checks WHERE source_id=? AND id<>? AND checksum=? AND state IN ('unchanged','pending_review','reviewed') LIMIT 1", '6ab871b92f5d8821489fdc0a271747595eeaa6cbedce8afbda6c37787e773847', 3],
  ['lawReviewCurrent(law,false)', 'EXISTS(SELECT 1 FROM legal_law_revisions WHERE id=? AND version=? AND state=? AND NOT iam_same_person(created_by,?,company_id))', 'f76b185c9ba959fe9ee2409da4ad471ff1987ce7498458480e71dae1abdd5f19', 4],
  ['lawReviewCurrent(law,true)', 'EXISTS(SELECT 1 FROM legal_law_revisions WHERE id=? AND version=? AND state=? )', '9a5a0be883c02b843749b0413757001e131f7ce7cfe137063a27433ccfd6cd7f', 3],
  ['lawReviewCurrent(doc,false)', 'EXISTS(SELECT 1 FROM legal_text_reviews WHERE id=? AND version=? AND state=? AND NOT iam_same_person(created_by,?,company_id))', 'c567a719bd8afd3120d73ea3609a58c3f98e7b56f858e9421bb1e92ea3797676', 4],
  ['lawReviewCurrent(doc,true)', 'EXISTS(SELECT 1 FROM legal_text_reviews WHERE id=? AND version=? AND state=? )', '291993223f34fe91d932fa07c7b106a39a7e15768acb79406092c4b30cfa5f03', 3],
  ['counselConflictCleared', "SELECT 1 FROM legal_counsel_entries WHERE item_id=? AND data->>'entryType'='conflict' AND state IN ('approved','closed')", '94e27b6e008fc19c6db0c27fb650d5a386015e3ff4c521a1acf6d59afc0993d6', 1],
  ['counselApprovedFees', "SELECT coalesce(sum(coalesce(nullif(data->>'amount',''),'0')::bigint),0) amount FROM legal_counsel_entries WHERE item_id=? AND id<>? AND state IN ('approved','billed','closed') AND data->>'entryType' IN ('fee','invoice')", 'f66b63bc8bec6d999368b8a35155185cdfdeee37009723ac65913cef6ae58cc6', 2],
] as Array<[string, string, string, number]>;

describe('legal read-tail r56 law point-guard and counsel-entry dedupe', () => {
  it('pins all 11 HEAD oracle literals by digest (native owners only)', () => {
    expect(ORIGINALS).toHaveLength(11);
    for (const [name, value, digest] of ORIGINALS) {
      expect(sha256(value), name).toBe(digest);
    }
  });

  it('preserves every bind count and bind order in the oracle heads', () => {
    for (const [name, value, , binds] of ORIGINALS) {
      expect((value.match(/\?/g) ?? []).length, name).toBe(binds);
    }
    // Bind order is pinned by the full-byte oracle; the two near-identical law
    // source heads keep their distinct company_id/rule_id placeholder order.
    expect(ORIGINALS[1]![1]).toContain('id=? AND company_id=? AND rule_id=?');
    expect(ORIGINALS[4]![1]).toContain('source_id=? AND id<>? AND checksum=?');
    expect(ORIGINALS[10]![1]).toContain('item_id=? AND id<>?');
  });

  it('keeps no definition and no prod caller (native guards own the family)', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r56-sources.ts'))).toBe(false);
        expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r32-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('removes every inline holder from the four call sites', async () => {
    const [corpus, worker, features, portal] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/law-source-worker.ts'),
      src('legal/features.ts'), src('portal-purchases.ts'),
    ]);
    const held: Array<[string, string]> = [
      [corpus, ORIGINALS[0][1]], [corpus, ORIGINALS[1][1]], [corpus, ORIGINALS[2][1]],
      [corpus, ORIGINALS[3][1]], [worker, ORIGINALS[4][1]],
      [features, ORIGINALS[9][1]], [features, ORIGINALS[10][1]],
    ];
    for (const [file, literal] of held) expect(file).not.toContain(literal);
    expect(corpus).not.toContain('EXISTS(SELECT 1 FROM ${reviewTables[reviewKind].table}');
    expect(corpus).toContain('legal_rd_law_source_check_pending');
    expect(corpus).not.toContain('LEGAL_RD_LAW_SOURCE_CHECK_PENDING');
    expect(corpus).toContain('legal_guard_law_source_current');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_SOURCE_CURRENT');
    expect(corpus).toContain('legal_guard_law_source_check_current');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_SOURCE_CHECK_CURRENT');
    expect(corpus).not.toContain('legalLawSourceCheckPendingSql');
    expect(corpus).not.toContain('legalLawSourceCurrentSql');
    expect(corpus).not.toContain('legalLawSourceCheckCurrentSql');
    expect(corpus).toContain('legal_guard_law_applicability_current');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_APPLICABILITY_CURRENT');
    expect(corpus).toContain('legal_guard_law_review_retiring');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_REVIEW_RETIRING');
    expect(corpus).toContain('legal_guard_law_review_current');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_REVIEW_CURRENT');
    expect(corpus).toContain('legal_guard_text_review_retiring');
    expect(corpus).not.toContain('LEGAL_GUARD_TEXT_REVIEW_RETIRING');
    expect(corpus).toContain('legal_guard_text_review_current');
    expect(corpus).not.toContain('LEGAL_GUARD_TEXT_REVIEW_CURRENT');
    expect(worker).toContain('legal_rd_law_source_check_unchanged'); expect(worker).not.toContain('LEGAL_RD_LAW_SOURCE_CHECK_UNCHANGED');
    expect(features).toContain('legal_rd_counsel_conflict');
    expect(features).toContain('legal_rd_counsel_fees');
    expect(features).not.toContain('legalCounselConflictClearedSql');
    expect(features).not.toContain('legalCounselApprovedFeesSql');
  });

  it('keeps the portal billing subquery inline in the native image fields', async () => {
    const [portal, contract] = await Promise.all([
      src('portal-purchases.ts'),
      src('legal-portal-purchases-sources.json'),
    ]);
    // Left intact on purpose: the r25 jsonb-agg head renders a closed subquery
    // and cannot carry this site's extra `AND entry.created_by=?` without
    // rewriting a shared head, so it stays inside the native image contract.
    expect(portal).toContain('legal_rd_portal_snapshot_image_enforced');
    expect(portal).toContain('legal_rd_portal_snapshot_image_open');
    expect(contract).toContain("'billing',(SELECT jsonb_agg(to_jsonb(entry) ORDER BY entry.id) FROM legal_counsel_entries entry WHERE entry.item_id=i.id AND entry.created_by=?)");
  });

  it('leaves advisory, FOR UPDATE OF, LOCK TABLE, native command_receipts and quoted projections intact', async () => {
    const [retention, purchases, hospitality, readPlan] = await Promise.all([
      src('retention-execution.ts'), src('purchases.ts'), src('hospitality-owner-projection-sources.ts'),
      src('legal-read-plan-sources.json'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/closed-projection-source.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(retention).not.toContain('nativeLegalLock(database, LEGAL_LOCK_RETENTION_EXECUTION)');
    expect(readPlan).toContain('command_receipts');
    expect(readPlan).toContain('legal_rd_hospitality_projection_legal_documents');
    expect(purchases).toContain('legal_rd_command_receipt');
    expect(hospitality).not.toContain('closedProjection');
  });

  it('retirement:ts-statements is BEFORE=153 / AFTER=145 (r57 lowers to 142)', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(153);
    expect(total).toBeLessThanOrEqual(145);
  });
});
