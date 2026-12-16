import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const preDedupePrefix =
  'SELECT 1 FROM legal_hold_targets target JOIN legal_holds hold ON hold.id=target.hold_id WHERE ';

describe('legal hold-target guard read prefix family (r24)', () => {
  it('keeps no definition, no prod caller (native held read owns the guard), and no inline literals', async () => {
    const [mutation, service] = await Promise.all([
      readFile(new URL('../../../platform/runtime/server/src/adapters/runtime/native-legal-mutation.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/legal/server/src/adapters/legal/service.ts', import.meta.url), 'utf8'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r24-sources.ts'))).toBe(false);
    expect(mutation, 'mutation').not.toContain(preDedupePrefix);
    expect(mutation, 'mutation').not.toContain('legalHoldTargetGuardPrefix');
    expect(mutation, 'mutation').toContain('legal_rd_runtime_mutation');
    expect(mutation, 'mutation').toContain('assertNativeLegalRuntimeMutation');
    expect(service).toContain('legal_guard_hold_sources_preservable');
    expect(service).not.toContain('LEGAL_GUARD_HOLD_SOURCES_PRESERVABLE');
    expect(service).not.toContain('legalHoldTargetGuardPrefix');
  });

  it('retirement:ts-statements stays strictly below the recorded 261 r23 baseline', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(261);
    expect(total).toBeLessThanOrEqual(259);
  });
});
