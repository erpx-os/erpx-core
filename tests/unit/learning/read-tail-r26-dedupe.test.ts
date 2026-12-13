import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  actorScopeExistsProbe,
  clockedSourceCte,
  nativeSourceProbe,
} from '../../../modules/learning/server/src/adapters/learning-read-sql';

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Pre-r26 rendered fragments, captured verbatim from the retired TypeScript
// frame at the task-start source (learning-read-sql.ts imageChildFrame head).
// Byte-identity oracles only; the live bytes now sit in the native contract.
const cols = 'learning_source.company_id,?::text branch_id,?::text department_id';

describe('Learning read-tail r26 native contract owns clock and actor bytes', () => {
  test('renders keep their exact pre-r26 bytes', () => {
    const clockDefault = clockedSourceCte('learning_source_clock');
    expect(clockDefault).toBe(
      'WITH learning_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)',
    );
    expect(sha(clockDefault)).toBe('77c589ba01ba5520a0c5683c741df94d700906dd9e8f2abc25f446beab653c3b');
    expect(clockDefault.length).toBe(116);

    const clockNone = clockedSourceCte('learning_source_clock', '');
    expect(sha(clockNone)).toBe('34182368cf189190ea0a0fb4a90ea865023f75065a95b34ec129c65ead69d4f8');
    expect(clockNone.length).toBe(115);

    const actorDefault = actorScopeExistsProbe(cols);
    expect(sha(actorDefault)).toBe('52f30627c3bf4a27eaac5642aaf9c97d64c5996283d391b730248075511b4a3b');
    expect(actorDefault.length).toBe(707);
    expect(actorDefault.startsWith('EXISTS(SELECT 1 FROM(SELECT learning_source.company_id,?::text branch_id,?::text department_id)learning_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g')).toBe(true);

    const actorSpace = actorScopeExistsProbe(cols, ' ');
    expect(sha(actorSpace)).toBe('084a6691db871777e2694d18e936142053028048b1b6890aeb244a6039a7d214');
    expect(actorSpace.length).toBe(709);

    const probe = nativeSourceProbe('learning_source');
    expect(sha(probe)).toBe('c67de9ca7bcffe38b9c99c146c4c9de1eb541fbafecd3d85a3b1d30c2bf5d22a');
    expect(probe.length).toBe(1331);
    expect(probe.startsWith('SELECT 1 FROM (SELECT id,company_id,')).toBe(true);
  });

  test('no statement head remains in TypeScript', () => {
    const shared = src('learning-read-sql.ts');
    expect(selectCount(shared)).toBe(0);
    expect(shared).not.toContain('imageChildFrame');
    expect(shared).not.toContain('(SELECT');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const full = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(full, 'utf8'));
      }
    };
    walk(srcRoot);
    // retirement:ts-statements is BEFORE=1 -> AFTER=0 for the learning owner.
    expect(total).toBe(0);
  });

  test('native contract carries the migrated templates verbatim', () => {
    const contract = JSON.parse(src('learning-native-sources.json')) as Record<string, string>;
    expect(contract.clockProbe).toBe('MATERIALIZED (SELECT {clockSql} now_ms)');
    expect(contract.actorScopeExistsProbe).toBe(
      'EXISTS(SELECT 1 FROM{spacing}(SELECT {columns}){spacing}learning_actor_scope WHERE {assignmentReadSql})',
    );
  });

  test('dead TS records branch is deleted; Rust owns the records surface', () => {
    const purchases = src('record-purchases.ts');
    expect(purchases).toContain("surface:'staff'|'inbox'");
    expect(purchases).not.toContain("'records'");
    expect(purchases).not.toContain('workspace_records');
    expect(purchases).not.toContain('actual_learning');
  });
});
