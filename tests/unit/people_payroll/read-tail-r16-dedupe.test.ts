import {describe,expect,test} from 'vitest';
import {readFileSync} from 'node:fs';
import {PP_RD16_HR_PEOPLE_P_JOIN_SQL} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r16-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const LITERAL = 'JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p';
const QUOTED = '"' + LITERAL.replace(/"/g, '\\"') + '"';
const CALLERS = [
  'identity-snapshot-sources.ts',
];

describe('People Payroll read-tail r16 byte-identical dedupe', () => {
  test('canonical constant owns the exact 235-character hr_people JOIN projection', () => {
    expect(PP_RD16_HR_PEOPLE_P_JOIN_SQL).toBe(LITERAL);
    expect(PP_RD16_HR_PEOPLE_P_JOIN_SQL).toContain('SELECT ');
    expect(PP_RD16_HR_PEOPLE_P_JOIN_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('the sole runtime consumer imports the constant with no local copy', () => {
    for (const name of CALLERS) {
      const s = src(name);
      expect(s, name).toContain("import {PP_RD16_HR_PEOPLE_P_JOIN_SQL} from './pp-read-tail-r16-sources'");
      expect(s, name).not.toContain(QUOTED);
    }
    const refs = CALLERS.reduce((n, name) => n + (src(name).match(/PP_RD16_HR_PEOPLE_P_JOIN_SQL/g) ?? []).length, 0);
    // 11 object-key values + 1 import specifier in the sole runtime consumer;
    // the former learning/collaboration caller files no longer exist at HEAD.
    expect(refs).toBe(12);
  });

  test('the Rust JSON contract owns the literal and the TS adapter carries no copy', () => {
    const ts = src('pp-read-tail-r16-sources.ts');
    expect(ts.split(QUOTED)).toHaveLength(1);
    const json = src('pp-read-tail-r16-sources.json');
    expect(json.split(QUOTED)).toHaveLength(2);
  });

  test('exported snapshot-source keys are unchanged', () => {
    const identity = src('identity-snapshot-sources.ts');
    expect(identity).toContain('"position_gpo_hr_people_person_join": contract.positionGpoHrPeoplePersonJoin');
    const person = 'JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) person';
    const personQuoted = '"' + person.replace(/"/g, '\\"') + '"';
    expect(identity.split(personQuoted)).toHaveLength(1);
    expect(src('identity-snapshot-sources.json').split(personQuoted)).toHaveLength(2);
  });
});
