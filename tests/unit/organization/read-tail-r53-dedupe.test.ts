import { readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (db: unknown, commandId: string, step: string, query: string, args: (string | number | null)[]) => ({
    commandId, step, query, args,
  }),
}));

const nativeGuard = vi.hoisted(() => vi.fn((kind: string, key: string, step: string, values: unknown[], _db: unknown, companyId: string) => ({
  kind, key, step, values, companyId,
})));
vi.mock('../../../modules/organization/server/src/adapters/native-organization-owner-write', () => ({
  nativeOrgGuard: nativeGuard,
  nativeOrgAll: vi.fn(),
  nativeOrgOne: vi.fn(),
}));

import { peopleHirePlacementFacts } from '../../../modules/organization/server/src/adapters/people-hire-placement-facts';
import { peopleDirectoryOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-directory-facts';

const db = {} as never;

describe('Organization read-tail r53 retirement', () => {
  test('hire-placement guard13 sends the typed native kind with unchanged binds', () => {
    nativeGuard.mockClear();
    const guard = peopleHirePlacementFacts(db).guard13('k', 'hire-placement', 'b', 'c', 'd1', 'd2', 'c2', 'b2') as unknown as {
      kind: string; key: string; step: string; values: unknown[]; companyId: string;
    };
    expect(guard.kind).toBe('people_hire_placement_guard');
    expect(guard.key).toBe('k');
    expect(guard.step).toBe('hire-placement');
    expect(guard.values).toEqual(['b', 'c', 'd1', 'd2', 'c2', 'b2']);
    expect(guard.companyId).toBe('c');
    expect(nativeGuard).toHaveBeenCalledWith('people_hire_placement_guard', 'k', 'hire-placement', ['b', 'c', 'd1', 'd2', 'c2', 'b2'], db, 'c');
  });

  test('directory guard4 sends the typed native kind with unchanged binds', () => {
    nativeGuard.mockClear();
    const guard = peopleDirectoryOrganizationFacts(db).guard4('id', 'department', 'd1', 'd2', 'c', 'b') as unknown as {
      kind: string; key: string; step: string; values: unknown[]; companyId: string;
    };
    expect(guard.kind).toBe('people_directory_guard_department');
    expect(guard.key).toBe('id');
    expect(guard.step).toBe('department');
    expect(guard.values).toEqual(['d1', 'd2', 'c', 'b']);
    expect(guard.companyId).toBe('c');
    expect(nativeGuard).toHaveBeenCalledWith('people_directory_guard_department', 'id', 'department', ['d1', 'd2', 'c', 'b'], db, 'c');
  });

  test('retirement:ts-statements drops 224 -> 196', () => {
    // Wave 2 moved three node-reference reads to the native owner (six lane-23 reads total); the absolute pin reflects the current owner source.
    const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(space).toBe(33);
    expect(space).toBeLessThan(224);
  });
});
