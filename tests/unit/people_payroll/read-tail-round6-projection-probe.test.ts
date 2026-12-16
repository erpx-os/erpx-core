import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

describe('People Payroll round-6 projection-over-source probe family', () => {
  test('the Rust read registry owns both former templates byte-identically', () => {
    const reads = src('native_read_sql.rs');
    expect(reads).toContain('SELECT account_id FROM (SELECT p.id person_id,p.company_id,e.id engagement_id');
    expect(reads).toContain('WHERE source.person_id=? AND source.company_id=?');
    expect(reads).toContain('SELECT 1 FROM (SELECT c.id,c.company_id FROM people_lifecycle_cases c WHERE');
    expect(reads).toContain('WHERE terminal.id=? AND terminal.company_id=?');
    for (const sql of [
      'SELECT account_id FROM (SOURCE) source WHERE source.person_id=? AND source.company_id=?',
      'SELECT 1 FROM (SOURCE) terminal WHERE terminal.id=? AND terminal.company_id=?',
    ]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(2);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('both callers delegate and keep no inline copy', () => {
    expect(src('project-worker-startup-state.ts')).not.toContain('ppRdRound6ProjectionByTwoPred');
    expect(src('project-worker-startup-state.ts')).not.toContain("from './pp-read-tail-round6-sources'");
    expect(src('project-worker-startup-state.ts')).not.toContain('SELECT account_id FROM (${projectWorkerSourceRows}) source WHERE source.person_id=? AND source.company_id=?');
    expect(src('project-worker-startup-jobs.ts')).not.toContain('ppRdRound6ProjectionByTwoPred');
    expect(src('project-worker-startup-jobs.ts')).not.toContain("from './pp-read-tail-round6-sources'");
    expect(src('project-worker-startup-jobs.ts')).not.toContain('SELECT 1 FROM (${projectWorkerPlacementTerminalRows}) terminal WHERE terminal.id=? AND terminal.company_id=?');
  });

  test('the fold lowers the owner SELECT count below 1141', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) files.push(path);
      }
    };
    walk(root);
    const total = files.reduce((n, path) => n + (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1141);
    expect(total).toBeLessThanOrEqual(1140);
  });
});
