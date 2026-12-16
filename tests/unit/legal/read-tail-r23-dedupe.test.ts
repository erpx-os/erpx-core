import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const pointRead = (inequality: string) =>
  `SELECT 1 FROM legal_hold_targets t JOIN legal_holds h ON h.id=t.hold_id WHERE t.item_id=? AND h.state${inequality}'released'`;

describe('legal hold-active point read family (r23)', () => {
  it('keeps no definition, no prod caller (native held read owns the guard), and no inline literals', async () => {
    const retention = await readFile(
      new URL('../../../modules/legal/server/src/adapters/retention-execution.ts', import.meta.url),
      'utf8',
    );
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r23-sources.ts'))).toBe(false);
    expect(retention, 'retention').not.toContain('legalHoldActiveSql');
    expect(retention, 'retention').not.toContain(pointRead('!='));
    expect(retention, 'retention').not.toContain(pointRead('<>'));
    expect(retention, 'retention').not.toContain('LEGAL_RD_RETENTION_HOLD_ACTIVE');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements stays strictly below the recorded 262 r22 baseline', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(262);
    expect(total).toBeLessThanOrEqual(261);
  });
});
