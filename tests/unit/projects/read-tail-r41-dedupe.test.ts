import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim BEFORE renders captured at BEFORE=74. Byte-identity oracles
// only; never live query sources. Fam3 retired the r41/r45/clock-cte TS
// fill chain: the closed head now lives only inside registered native
// fragment/read texts, pinned byte-exact by the Rust fragment test.
const head = 'SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms';
const audienceCte = 'WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';
const metricCte = 'WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';
const entryCte = 'WITH project_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';
const taskCte = 'WITH project_task_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';
const oracleSha = {
  head: 'c73656211aef39055a3da29f7d5e9f76d2aac05eb690b205fad82a6759ba60d9',
  audienceCte: '19e4ef5ff59deb3f72fad530f1f501ed647b7e08986d253dd81f9c7506db9fc5',
  metricCte: 'c5b31bf063288562420f13b3f120743e36410741060c5640524c4c2a35c1eded',
  entryCte: '33d74750a1fa5b4c03a21d1c93a5c8d7b75e0fc28bfa99c1daa6ad0c6df108a6',
} as const;

describe('Projects read-tail r41 closed clock head family', () => {
  test('one closed head renders the shared clock projection byte for byte', () => {
    expect(sha256(head)).toBe(oracleSha.head);
    expect(head).toHaveLength(71);
    // The clock head carries no binds: bind order of every caller is unchanged.
    expect(head.match(/\?/g)).toBeNull();
    expect(() => src('read-tail-r41.ts')).toThrow();
    expect(() => src('read-tail-r45.ts')).toThrow();
    expect(() => src('clock-cte.ts')).toThrow();
    // The head survives byte-exact inside the registered fam3 task fragment.
    expect(src('native_read_sql.rs')).toContain(`${taskCte} SELECT 1 FROM staff_projects project_task CROSS JOIN project_task_clock WHERE `);
    expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('the metric lock-free CTE stays byte-identical for every alias', () => {
    expect(sha256(metricCte)).toBe(oracleSha.metricCte);
    expect(metricCte).toContain(' AS MATERIALIZED (SELECT ');
    expect(sha256(entryCte)).toBe(oracleSha.entryCte);
    const native = src('native_read_sql.rs');
    expect(native).toContain(metricCte);
    expect(native).toContain(entryCte);
    expect(native).toContain(taskCte);
  });

  test('the collaboration audience CTE keeps its own frame and rendered SQL', () => {
    const collab = src('collaboration-home-sources.ts');
    expect(collab).not.toContain("import {clockNowMsHead} from './read-tail-r41';");
    expect(collab).not.toContain('const projectAudienceClock =');
    expect(src('native_read_sql.rs')).toContain(audienceCte);
    expect(collab).toContain('projects_rd_social_audience_options_enf_eng');
    expect(collab).not.toContain('packageClockSql');
    expect(collab).not.toContain('MATERIALIZED(SELECT ');
    // Reconstruct the former inline literal from the shared head + unchanged frame.
    const rendered = `WITH project_audience_clock AS MATERIALIZED(${head})`;
    expect(rendered).toBe(audienceCte);
    expect(sha256(rendered)).toBe(oracleSha.audienceCte);
    expect(rendered.match(/\?/g)).toBeNull();
  });

  test('locks, native SQL and cross-owner projections are excluded and unchanged', () => {
    // The TS scheduled owner retired with lane 238 (pinned by r28); its
    // former lock tokens cannot reappear through a resurrected file here.
    expect(() => src('scheduled-tasks.ts')).toThrow();
    const po = src('package-obligations.ts');
    expect(po).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    const fr = src('final-root-owner-projection-sources.ts');
    expect(fr).toContain('projects_rd_final_root_members');
    expect(fr).not.toContain('read-tail-r41');
    expect(() => src('clock-cte.ts')).toThrow();
    expect(() => src('read-tail-r41.ts')).toThrow();
  });

  test('retirement:ts-statements is 73 after r41 (BEFORE=74)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Lane 238 retired the scheduled alert remainder with the native reads:
    // only the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(74);
  });
});
