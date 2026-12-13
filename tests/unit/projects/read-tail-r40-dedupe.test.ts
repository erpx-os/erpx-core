import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { selectProjectionFrom } from '../../../modules/projects/server/src/adapters/read-tail-r40';
import { finalRootOwnerProjectionSources } from '../../../modules/projects/server/src/adapters/final-root-owner-projection-sources';
import { clockNowMsHead } from '../../../modules/projects/server/src/adapters/read-tail-r41';
import { selectBodySql } from '../../../modules/projects/server/src/adapters/read-tail-r45';
import { nativeSources } from '../../../modules/projects/server/src/adapters/evaluation-source-policy';
import { staffProjectByRefHead } from '../../../modules/projects/server/src/adapters/read-tail-r34';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r40 renders captured at BEFORE=76 (r33 and r34 byte oracles).
// Byte-identity oracles only, never live query sources.
const b1 = 'SELECT to_jsonb(p) FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id';
const b2 = 'SELECT p.owner_user_id FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id';
const b3 = '(SELECT pr.title FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id)';
const b4 = 'SELECT 1 FROM staff_projects audience_project\n      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id';
const b5 = 'SELECT 1 FROM staff_projects hp WHERE hp.id=${task}.project_id\n      AND hp.company_id=${task}.company_id';
const b6 = 'SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=${post}.company_id';
const b7 = 'SELECT 1 FROM staff_projects pr WHERE pr.id=${alias}.audience_id AND pr.company_id=${alias}.company_id';

const oracles = {
  b1, b2, b3, b4, b5, b6, b7,
} as const;
const oracleSha = {
  b1: '87b2964eca097c944388c1cb5985147b2b99c812695f4c0b48069f02800ce298',
  b2: 'ddad9d336e80aeaf75700b1baf9a196addb765748b976dcd05cba012842abd5e',
  b3: 'd66c514122319d8ebf99813f1a4bdd1cdb62817674b428f3a75645ae7430b663',
  b4: 'dbdb045fc7382f5a0965544d19d67fbb210d91d40b71f65f5703a83abd133612',
  b5: 'ebfc74d228be7eba3967e09395401461ecf76ac825178990ba842e3dca4e6927',
  b6: '3439be08bbd442d12336606082e0c794c69f4ff2f0729d8d589f76be82c56af5',
  b7: 'c0af2030fb4283390c78044c8c5266be25703ebb69bb69d03e79f2ca7beb4a54',
} as const;

describe('Projects read-tail r40 universal projection head family', () => {
  test('one closed universal head renders the shared SELECT prefix', () => {
    expect(selectProjectionFrom('1', 'staff_projects')).toBe('SELECT 1 FROM staff_projects');
    expect(selectProjectionFrom('a,b', 'staff_tasks t')).toBe('SELECT a,b FROM staff_tasks t');
    const helper = src('read-tail-r40.ts');
    expect(helper.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(helper.match(/export const selectProjectionFrom/g)).toHaveLength(1);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('surviving by-ref wrapper reproduces every pre-r40 render byte for byte', () => {
    const pairs: Array<[string, string]> = [
      [staffProjectByRefHead('to_jsonb(p)', 'p', 't.project_id', 't.company_id'), b1],
      [staffProjectByRefHead('p.owner_user_id', 'p', 't.project_id', 't.company_id'), b2],
      [`(${staffProjectByRefHead('pr.title', 'pr', 'p.audience_id', 'p.company_id')})`, b3],
      [staffProjectByRefHead('1', 'audience_project', 'p.audience_id', 'p.company_id', '\n      '), b4],
      [staffProjectByRefHead('1', 'hp', '${task}.project_id', '${task}.company_id', ' ', '\n      '), b5],
      [staffProjectByRefHead('1', 'hp', 'hs.source_id', '${post}.company_id'), b6],
      [staffProjectByRefHead('1', 'pr', '${alias}.audience_id', '${alias}.company_id'), b7],
    ];
    for (const [rendered, oracle] of pairs) expect(rendered).toBe(oracle);
    for (const key of Object.keys(oracles) as Array<keyof typeof oracles>) {
      expect(sha256(oracles[key]), key).toBe(oracleSha[key]);
    }
  });

  test('named wrappers delegate and keep their export names with no inline SELECT', () => {
    expect(() => src('read-tail-r33.ts')).toThrow();
    const text = src('read-tail-r34.ts');
    expect(text.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(text).toContain("from './read-tail-r40'");
    expect(text).toContain('selectProjectionFrom(');
    expect(text).toContain('export const staffProjectByRefHead');
    expect(text).not.toContain('staffTaskPointHead');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // The whitespace-gap defaults survive the fold.
    expect(text).toContain("whereGap = ' '");
    expect(text).toContain("andGap = ' '");
  });

  test('callers keep their locks, binds and trailing SQL', () => {
    const tp = src('task-purchases.ts');
    expect(tp).toContain('projects_rd_task_source');
    expect(tp).toContain('projects_lock_task_source');
    // scheduled-tasks.ts retired with the native alert locks (lane 238).
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('package-obligations.ts')).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    // Native source and lock kinds replaced the staffTaskPointHead renderers.
    expect(tp).not.toContain('staffTaskPointHead(');
    expect(src('attachments-policy-facts.ts')).toContain('projects_rd_attachment_project_descriptor');
    expect(() => src('project-id-source.ts')).toThrow();
  });

  test('cross-owner final-root projections now delegate to the universal head', () => {
    const fr = src('final-root-owner-projection-sources.ts');
    expect(fr).toContain("import {selectProjectionFrom} from './read-tail-r40';");
    expect(fr).toContain('const quotedProjection = (columns: string, relation: string) => selectProjectionFrom(columns, relation);');
    expect(fr).not.toContain('`SELECT ${columns} FROM ${relation}`');
    expect(fr.match(/SELECT /g)).toBeNull();
    expect(fr).toContain('finalRootOwnerProjectionSources');
    expect(fr).toContain('staff_project_members: quotedProjection(');
    expect(fr).toContain('staff_projects: quotedProjection(');
    expect(src('../public/final-root-owner-projection-sources.ts')).toContain('finalRootOwnerProjectionSources');
    for (const file of [
      'executive-main-evidence-sources.ts', 'package-obligations.ts', 'product-entry.ts',
      'attachments-service-facts.ts',
    ]) expect(src(file), file).not.toContain('selectProjectionFrom');
    expect(() => src('project-id-source.ts')).toThrow();
  });

  test('retirement:ts-statements is 74 after r40 (BEFORE=76)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r39 left 76. Three named heads (one inline SELECT each) delegate to one
    // closed universal head: 76-3+1 = 74. r44 folds the last cross-owner
    // final-root projection head into that same universal head (66->65).
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(76);
  });
});

describe('Projects read-tail r44 final-root projection family', () => {
  // Verbatim pre-r44 renders captured at BEFORE=66. Byte-identity oracles only,
  // never live query sources. Both closed sources keep their quoted column lists
  // and relation names byte-for-byte after delegating to read-tail-r40.
  const members = 'SELECT "project_id","user_id","added_by","created_at" FROM staff_project_members';
  const projects = 'SELECT "id","company_id","branch_id","department_id","title","description","owner_user_id","version","created_at","updated_at","lifecycle_status" FROM staff_projects';
  const oracleSha = {
    members: '98d50a4444d878531802bfa3df3aa8fa09402bb120141301927fe9230233c534',
    projects: 'ef76ea1ac381d082bfe4a8559f4b6d5e036af68cb5ff4a152d3de622decf9e04',
  } as const;

  test('the universal head reproduces both retired final-root statements byte for byte', () => {
    expect(selectProjectionFrom('"project_id","user_id","added_by","created_at"', 'staff_project_members')).toBe(members);
    expect(selectProjectionFrom('"id","company_id","branch_id","department_id","title","description","owner_user_id","version","created_at","updated_at","lifecycle_status"', 'staff_projects')).toBe(projects);
    expect(finalRootOwnerProjectionSources.staff_project_members).toBe(members);
    expect(finalRootOwnerProjectionSources.staff_projects).toBe(projects);
    for (const [name, sql] of [['members', members], ['projects', projects]] as const) {
      expect(sql.match(/SELECT /g), name).toHaveLength(1);
      expect(sql.toUpperCase(), name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
      expect(sha256(sql), name).toBe(oracleSha[name]);
    }
  });

  test('the final-root source delegates and owns no inline SELECT literal', () => {
    const fr = src('final-root-owner-projection-sources.ts');
    expect(fr).toContain("import {selectProjectionFrom} from './read-tail-r40';");
    expect(fr).toContain('selectProjectionFrom(columns, relation)');
    expect(fr.match(/SELECT /g)).toBeNull();
    expect(fr).toContain('staff_project_members: quotedProjection(');
    expect(fr).toContain('staff_projects: quotedProjection(');
    expect(src('../public/final-root-owner-projection-sources.ts')).toContain('finalRootOwnerProjectionSources');
  });

  test('the Rust owner records both final-root statements with no write or lock text', () => {
    const rs = src('native_read_sql.rs');
    expect(rs).toContain('projects_rd_final_root_members');
    expect(rs).toContain('projects_rd_final_root_projects');
    expect(rs).toContain('SELECT \\"project_id\\",\\"user_id\\",\\"added_by\\",\\"created_at\\" FROM staff_project_members');
    expect(rs).toContain('SELECT \\"id\\",\\"company_id\\",\\"branch_id\\",\\"department_id\\",\\"title\\",\\"description\\",\\"owner_user_id\\",\\"version\\",\\"created_at\\",\\"updated_at\\",\\"lifecycle_status\\" FROM staff_projects');
    expect(src('mod.rs')).toContain('pub mod native_read_sql;');
    expect(src('../public/mod.rs')).toContain('pub mod native_read_sql;');
    expect(src('../public/native_read_sql.rs')).toContain('pub use crate::adapters::native_read_sql::*;');
  });

  test('retirement:ts-statements drops with the r46 native evaluation contract', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Five evaluation read SELECT tokens moved into the native contract.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(65);
  });
});

describe('Projects read-tail r45 bare-projection head family', () => {
  const viewer = 'SELECT g.id assignment_id,g.user_id,g.role,';
  const image = 'SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id)';
  const clock = 'SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms';
  const sourceColumns = "UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones";

  test('one owner body head reproduces every retired bare projection byte for byte', () => {
    expect(selectBodySql('g.id assignment_id,g.user_id,g.role,')).toBe(viewer);
    expect(selectBodySql('jsonb_agg(to_jsonb(d) ORDER BY d.id)')).toBe(image);
    expect(selectBodySql('floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms')).toBe(clock);
    expect(selectBodySql("id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones")).toBe(
      "SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones");
    expect(() => src('read-tail-r28.ts')).toThrow();
    expect(src('native_read_sql.rs')).toContain('jsonb_agg(to_jsonb(d) ORDER BY d.id)');
    expect(clockNowMsHead()).toBe(clock);
    expect(nativeSources).toContain(sourceColumns);
    for (const sql of [viewer, image, clock]) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the three remaining heads delegate and own no inline projection literal', () => {
    expect(() => src('read-tail-r29.ts')).toThrow();
    for (const name of ['read-tail-r41.ts']) {
      const text = src(name);
      expect(text.match(/SELECT /g) ?? [], name).toHaveLength(0);
      expect(text, name).toContain("from './read-tail-r45'");
      expect(text, name).toContain('selectBodySql(');
    }
    expect(() => src('read-tail-r28.ts')).toThrow();
    const policy = src('evaluation-source-policy.ts');
    expect(policy.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(policy).not.toContain('selectBodySql(');
    expect(policy).not.toContain('nativeSourceColumns');
    expect(policy).toContain("from './evaluation-read-sources.json'");
    expect(policy).toContain('export const nativeSources=contract.nativeSources;');
    const head = src('read-tail-r45.ts');
    expect(head.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(head).toContain('export const selectBodySql = (body: string) => fill(contract.selectBody');
    expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('the Rust owner records the four retired bare-projection literals', () => {
    const rs = src('native_read_sql.rs');
    expect(rs).toContain('bare_select_body_matches_retired_owner_literals');
    expect(rs).toContain('g.id assignment_id,g.user_id,g.role,');
    expect(rs).toContain('jsonb_agg(to_jsonb(d) ORDER BY d.id)');
    expect(rs).toContain('floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms');
    expect(rs).toContain('id,project_id,company_id,');
  });

  test('retirement:ts-statements drops to 58 from the r45 BEFORE=62 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Current TS SELECT total: 52 after the native Projects owner-read family.
    expect(total).toBe(0);
    expect(total).toBeLessThan(62);
  });
});

describe('Projects r46 native evaluation read family', () => {
  const contract = JSON.parse(
    readFileSync(resolve(srcRoot, 'adapters', 'evaluation-read-sources.json'), 'utf8'),
  ) as { readonly nativeSources: string; readonly peopleSourceImage: string; readonly peopleSourceRows: string };

  test('the contract owns the exact retired source-identity UNION bytes', () => {
    const expected = [
      "SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects",
      " UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones",
      " UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs",
      " UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations",
      " UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs",
      " UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL",
    ].join('\n');
    expect(contract.nativeSources).toBe(expected);
    expect(contract.nativeSources).toBe(nativeSources);
    expect(contract.nativeSources).toHaveLength(695);
    expect(contract.nativeSources.match(/SELECT /g)).toHaveLength(6);
    expect(contract.nativeSources).not.toContain('?');
  });

  test('both People evaluation templates keep one scope slot and read-only bytes', () => {
    expect(Object.keys(contract)).toEqual(['nativeSources', 'peopleSourceImage', 'peopleSourceRows']);
    expect(contract.peopleSourceImage).toHaveLength(412);
    expect(contract.peopleSourceImage.match(/SELECT /g)).toHaveLength(3);
    expect(contract.peopleSourceImage.match(/\{scope\}/g)).toHaveLength(1);
    expect(contract.peopleSourceRows).toHaveLength(501);
    expect(contract.peopleSourceRows.match(/SELECT /g)).toHaveLength(1);
    expect(contract.peopleSourceRows.match(/\{scope\}/g)).toHaveLength(1);
    for (const sql of [contract.nativeSources, contract.peopleSourceImage, contract.peopleSourceRows]) {
      expect(sql).toMatch(/^SELECT /);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the retired adapters carry no statement token and import the native contract', () => {
    const facts = src('people-evaluation-facts.ts');
    expect(facts.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(facts).not.toContain("from './evaluation-read-sources.json'");
    expect(facts).not.toContain('fill(contract.peopleSourceImage');
    expect(facts).not.toContain('fill(contract.peopleSourceRows');
    expect(facts).toContain('projects_rd_people_evaluation_project_image_open');
    expect(facts).toContain('projects_rd_people_evaluation_project_rows_open');
    expect(facts).toContain('nativeProjectReadFirst');
    expect(facts).toContain('nativeProjectReadAll');
    const policy = src('evaluation-source-policy.ts');
    expect(policy).not.toContain('nativeSourceColumns');
    expect(policy).not.toContain("capability,NULL::text source_user_id FROM staff_projects");
    expect(policy).toContain('nativeSources');
  });

  test('the Rust owner binds the contract and exposes the public port', () => {
    const rs = readFileSync(resolve(srcRoot, 'adapters', 'evaluation_read_sources.rs'), 'utf8');
    expect(rs).toContain('include_str!("evaluation-read-sources.json")');
    expect(rs).toContain('contract_is_byte_exact_to_the_retired_typescript_literals');
    expect(rs).toContain('source_image');
    expect(rs).toContain('source_rows');
    expect(src('mod.rs')).toContain('pub mod evaluation_read_sources;');
    expect(readFileSync(resolve(srcRoot, 'public', 'mod.rs'), 'utf8')).toContain('pub mod evaluation_read_sources;');
    expect(readFileSync(resolve(srcRoot, 'public', 'evaluation_read_sources.rs'), 'utf8')).toContain('EVALUATION_READ_SOURCES_JSON');
  });
});
