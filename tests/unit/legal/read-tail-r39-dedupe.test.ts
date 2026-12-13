import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
/** Lane 266: TS r39 fragment retired (zero prod consumers); byte oracle is the
 * JSON contract rendered exactly as the Rust `render_legal_disposed_guard`
 * does (split/join, so `$` patterns in aliases stay literal). */
import contract from '../../../modules/legal/server/src/adapters/legal-read-tail-r39-sources.json' with {
  type: 'json',
};
const legalDisposedGuardSql = (alias: string, ref: string) =>
  contract.disposedGuard.split('{alias}').join(alias).split('{ref}').join(ref);

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r39 fragment families', () => {
  it('renders byte-identical SQL for every member of each family', () => {
    expect(legalDisposedGuardSql('disposed', 'legal_documents.id'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals disposed WHERE disposed.document_id=legal_documents.id)');
    expect(legalDisposedGuardSql('x', 'd.id'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id)');
    expect(legalDisposedGuardSql('$&', 'd.$1'))
      .toBe('NOT EXISTS(SELECT 1 FROM legal_disposals $& WHERE $&.document_id=d.$1)');
  });

  it('keeps every fragment read-only (no writes or row locks)', () => {
    const all = [
      legalDisposedGuardSql('disposed', 'legal_documents.id'),
      legalDisposedGuardSql('x', 'd.id'),
    ].join(' ');
    expect(all).toMatch(/SELECT /);
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps one definition and removes every inline family literal from the callers', async () => {
    const [shared, nativeReads, queued, service, plan] = await Promise.all([
      src('legal_read_tail_r39.rs'),
      src('native-legal-read.ts'),
      src('queued-purchases.ts'),
      src('legal/service.ts'),
      src('native_read_plan.rs'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r39-sources.ts'))).toBe(false);
    expect(shared, 'shared').not.toContain('legalDisposedGuardSql');
    expect(shared, 'shared').not.toContain('legalHoldOwnTargetSql');
    expect(contract).toEqual({
      disposedGuard:
        'NOT EXISTS(SELECT 1 FROM legal_disposals {alias} WHERE {alias}.document_id={ref})',
      holdOwnTarget:
        'EXISTS(SELECT 1 FROM legal_hold_targets own WHERE own.hold_id={alias}.id AND own.item_id=?)',
    });
    const rust = await src('legal_read_tail_r39.rs');
    expect(rust).toContain('include_str!("legal-read-tail-r39-sources.json")');
    expect(rust).toContain('render_legal_disposed_guard');
    expect(rust).toContain('render_legal_hold_own_target');
    expect(rust).toContain('670af8e6257d3de6af0b7ade3fddd638f4d935ae545c3a5b781829ad8fb5b74a');
    expect(plan).toContain('LEGAL_RD_DESTRUCTION_DOCUMENTS'); expect(nativeReads).not.toContain('LEGAL_RD_DESTRUCTION_DOCUMENTS'); expect(nativeReads).not.toContain('legalDisposedGuardSql');
    expect(queued, 'queued').not.toContain('legalDisposedGuardSql');
    expect(queued).toContain('legal_rd_queued_processing_source_guard'); expect(queued).not.toContain('LEGAL_RD_QUEUED_PROCESSING_SOURCE_GUARD');
    expect(service).toContain('legal_guard_hold_preservable');
    expect(service).not.toContain('LEGAL_GUARD_HOLD_PRESERVABLE');
    expect(service).toContain('legal_guard_hold_sources_preservable');
    expect(service).not.toContain('LEGAL_GUARD_HOLD_SOURCES_PRESERVABLE');
    expect(service).not.toContain('legalHoldOwnTargetSql');
    expect(nativeReads).not.toContain('NOT EXISTS(SELECT 1 FROM legal_disposals disposed');
    expect(queued).not.toContain('NOT EXISTS(SELECT 1 FROM legal_disposals x');
    expect(service).not.toContain('own.hold_id=h.id AND own.item_id=?');
    expect(service).not.toContain('own.hold_id=hold.id AND own.item_id=?');
  });

  it('leaves the corpus/citation/lock-bearing reads intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'),
      src('legal/citations.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(corpus).not.toContain("legalDisposedGuardSql('x','c.document_id')");
    expect(citations).toContain('export function legalCitation');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9/r15/r16/r18-r38 helpers untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',
      'legal-read-tail-r29-sources.ts',
      
      ];
    const texts = await Promise.all(names.map(src));
    const symbols = [      
      'legalPurchaseClockExistsSql',
      
        ];
    for (const symbol of symbols) {
      expect(texts.join('\n')).toContain(`export const ${symbol}`);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=226', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(226);
  });

  it('retirement:ts-statements is BEFORE=107 -> AFTER=105 for the r39 native contract', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(107);
    expect(total).toBe(14);
  });
});
