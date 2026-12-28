import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Verbatim pre-r29 renderings of the attachment-target row head. They are
// byte-identity oracles only, never live query sources.
const OPERATIONAL = 'SELECT company_id,branch_id branch_id,NULL::text department_id,version FROM planning_scenarios WHERE id=? AND company_id=?';
const POLICY = 'SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM planning_scenarios WHERE id=? AND company_id=?';

describe('Planning r29 attachment-target SELECT head retirement', () => {
  test('registered native statements reproduce every retired row statement byte-for-byte', () => {
    const operational = registrySql('SQL_ATTACHMENT_SCENARIO_OPERATIONAL');
    const policy = registrySql('SQL_ATTACHMENT_SCENARIO_DESCRIPTOR');
    expect(operational).toBe(OPERATIONAL);
    expect(policy).toBe(POLICY);
    expect([operational, policy].map(sha)).toEqual([
      '581d7b62dbf1c791cba4b70b7aa9b89deacae9803f285fbd8f32ee6e265b5e33',
      'd051b20520618885d2f9b70e1bf6655a0f05e2fa6fbeb69e22e21d8a218c31dd',
    ]);
    for (const sql of [operational, policy]) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the retired head is gone; the TS wrapper is deleted and kinds own the rows', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(registrySql('SQL_ATTACHMENT_SCENARIO_DESCRIPTOR')).toBe(POLICY);
    expect(registrySql('SQL_ATTACHMENT_SCENARIO_OPERATIONAL')).toBe(OPERATIONAL);
    const planningFacts = readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/attachments/native-planning-facts.ts'), 'utf8');
    for (const kind of ['"attachments.planning-scenario-descriptor"', "'attachments.planning-scenario-version-guard'", '"attachments.planning-scenario-operational"']) {
      expect(planningFacts).toContain(kind);
      expect(planningFacts).not.toContain('planningAttachmentTarget');
    }
  });

  test('retirement:ts-statements drops 11 -> 10', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(11);
  });
});
