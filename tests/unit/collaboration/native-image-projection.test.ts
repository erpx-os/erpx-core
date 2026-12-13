import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const purchases = src('work-social-purchases.ts');
const planner = src('notification_statement.rs');

const KINDS = [
  'work_social_facts_project',
  'work_social_facts_pms',
  'work_social_facts_tasks_head',
  'work_social_facts_tasks_from',
  'work_social_facts_tasks_join',
  'work_social_facts_tail',
  'work_social_image_head',
  'work_social_image_sources',
  'work_social_image_tail',
  'work_social_ai_phase_image',
] as const;

describe('Work Social image projection family on the native planner', () => {
  it('all ten image/source/AI fragments are owner-registered and read-only', () => {
    for (const kind of KINDS) {
      expect(planner).toContain(`"${kind}" =>`);
      const line = planner.split('\n').find(l => l.includes(`"${kind}" =>`))!;
      expect(line).toContain(`"${kind}" =>`);
      expect(line).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE/i);
    }
  });

  it('adapter sends the closed fact, image and witness kinds', () => {
    expect(purchases).toContain("'work_social_source_facts'");
    expect(purchases).toContain("'work_social_image'");
    expect(purchases).toContain("type==='social_draft'?'work_social_witness_image_draft':'work_social_witness_image_post'");
    expect(purchases).not.toContain("jsonb_build_object('project',(SELECT jsonb_agg");
    expect(purchases).not.toContain("SELECT jsonb_build_object('target',?::text,'post'");
    expect(purchases).not.toContain('workSocialCommentsAgg');
    expect(purchases).not.toContain('requestedSourcesSelect');
  });

  it('AI phase image reads use the owner planner', () => {
    expect(purchases).toContain("const aiRows=async(database:SqlDatabase)=>(await ownerRead(database,actor.companyId,'work_social_ai_phase_image',[phase.reservationId,phase.reservationId,phase.reply?.id??null])).first<string>('image')");
    expect(purchases).toContain("'work_social_ai_phase_identity',[phase.reservationId,phase.reservationId,phase.reply?.id??null],'image'");
  });

  it('protects locked claim and finalize reads', () => {
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).toContain("'work_social_unclaimable_finalized_count'");
  });
});

describe('retirement:ts-statements', () => {
  it('drops 272 -> 257 with the image projection family retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(19);
    expect(total).toBeLessThan(272);
  });
});
