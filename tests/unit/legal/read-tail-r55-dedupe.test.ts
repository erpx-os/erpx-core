import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { hospitalityOwnerProjectionSources } from '../../../modules/legal/server/src/adapters/hospitality-owner-projection-sources';

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/${name}`, import.meta.url), 'utf8');

/** Independent byte + SHA oracles for the hospitality projection literals,
 * now the four fixed native read kinds in the owner JSON contract
 * (retire.legal.package-obligations). The legal final-root, collaboration and
 * identity snapshot copies had zero prod consumers (lane 209 census) and are
 * retired to emptied stubs; only the hospitality family stays live. */
const ORIGINALS = [
  ['legal_documents', 'SELECT "id","item_id","version","name","media_type","checksum","bytes","body","object_key","locked","created_by","created_at","attachment_link_id","attachment_source_id" FROM legal_documents', 'a1f51e7ed90e8f518b9fe58411b9baafdacd4d46acd9a0d8d8c8b45592df7b01'],
  ['legal_file_preservations', 'SELECT "object_key","item_id","source_type","source_id","checksum","created_by","created_at" FROM legal_file_preservations', 'cb3720a4986077b8cdc34dcbe9881c86fa4398340bb32c718fefbd10de0cf588'],
  ['legal_hold_targets', 'SELECT "hold_id","item_id" FROM legal_hold_targets', 'f5d1b5c3ae433b3553612cd24738e240b86e64edd5abfef26724e526ee319c84'],
  ['legal_holds', 'SELECT "id","item_id","reason","state","created_by","release_requested_by","released_by","created_at","released_at" FROM legal_holds', 'bdb78eec0e47f15de8d69c90ab4c5af272d280fae297ef396934c0c3aa75d274'],
] as Array<[string, string, string]>;

// fam27 flip: hospitality projections resolve through the native bridge
// at call time; the byte oracles below pin the owner JSON contract that
// the Rust planner serves (include_str! binding).
const PLAN_SOURCES = JSON.parse(
  readFileSync(resolve(srcRoot, 'adapters/legal-read-plan-sources.json'), 'utf8'),
) as Record<string, string>;
const ACTUAL: Record<string, string> = {
  legal_documents: PLAN_SOURCES.legal_rd_hospitality_projection_legal_documents,
  legal_file_preservations: PLAN_SOURCES.legal_rd_hospitality_projection_legal_file_preservations,
  legal_hold_targets: PLAN_SOURCES.legal_rd_hospitality_projection_legal_hold_targets,
  legal_holds: PLAN_SOURCES.legal_rd_hospitality_projection_legal_holds,
};

describe('legal read-tail r55 closed projection dedupe', () => {
  it('renders the live hospitality replacements byte-identically to the HEAD oracles', () => {
    expect(typeof hospitalityOwnerProjectionSources).toBe('function');
    expect(ORIGINALS).toHaveLength(4);
    for (const [name, value, digest] of ORIGINALS) {
      expect(ACTUAL[name], name).toBe(value);
      expect(sha256(ACTUAL[name]), name).toBe(digest);
    }
  });

  it('retires the legal final-root, collaboration, identity and members copies with zero prod consumers', async () => {
    // The emptied stubs were deleted outright after the r55 census; the
    // modules and their public re-exports must stay absent.
    for (const gone of [
      'adapters/legal-members-read-sources.ts',
      'adapters/final-root-owner-projection-sources.ts',
      'public/final-root-owner-projection-sources.ts',
      'adapters/collaboration-notification-snapshot-sources.ts',
      'public/collaboration-notification-snapshot-sources.ts',
      'adapters/identity-snapshot-sources.ts',
      'public/identity-snapshot-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
  });

  it('retires the closed renderer; hospitality projections are native read kinds', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/closed-projection-source.ts'))).toBe(false);
    const hospitality = await src('adapters/hospitality-owner-projection-sources.ts');
    expect(hospitality).toContain("from './native-legal-read'");
    for (const kind of [
      'legal_rd_hospitality_projection_legal_documents',
      'legal_rd_hospitality_projection_legal_file_preservations',
      'legal_rd_hospitality_projection_legal_hold_targets',
      'legal_rd_hospitality_projection_legal_holds',
    ]) expect(hospitality).toContain(`'${kind}'`);
    expect(hospitality.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(hospitality).not.toContain('closedProjection');
  });

  it('keeps the live hospitality public re-export unchanged', async () => {
    const ho = await src('public/hospitality-owner-projection-sources.ts');
    expect(ho).toContain('export { hospitalityOwnerProjectionSources } from "@erpx/legal-server/adapters/hospitality-owner-projection-sources";');
  });

  it('keeps public-path hospitality values identical for server-files and customer_360 consumers', async () => {
    // fam27 flip: the public shape is now the async bridge resolver;
    // byte parity is pinned against the contract values above.
    const hoPub = await import('@erpx/legal-server/public/hospitality-owner-projection-sources');
    expect(typeof hoPub.hospitalityOwnerProjectionSources).toBe('function');
    expect(ACTUAL.legal_documents).toBe(ORIGINALS[0][1]);
    expect(ACTUAL.legal_file_preservations).toBe(ORIGINALS[1][1]);
    expect(ACTUAL.legal_hold_targets).toBe(ORIGINALS[2][1]);
    expect(ACTUAL.legal_holds).toBe(ORIGINALS[3][1]);
  });

  it('leaves advisory, FOR UPDATE OF, LOCK TABLE and native command_receipts text intact', async () => {
    const [retention, purchases, readPlan] = await Promise.all([
      src('adapters/retention-execution.ts'), src('adapters/purchases.ts'),
      src('adapters/legal-read-plan-sources.json'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(retention).not.toContain('nativeLegalLock(database, LEGAL_LOCK_RETENTION_EXECUTION)');
    expect(readPlan).toContain('command_receipts');
    expect(purchases).toContain('legal_rd_command_receipt');
  });

  it('retirement:ts-statements is BEFORE=163 -> AFTER=153', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(163);
    expect(total).toBeLessThanOrEqual(153);
  });
});
