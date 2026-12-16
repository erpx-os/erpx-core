import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { audit } from '../../../scripts/testing/ts-sql-execution-audit';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (file: string) => readFileSync(resolve(root, 'adapters', file), 'utf8');
const planner = src('notification_statement.rs');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const literal = (kind: string) => {
  const match = new RegExp(`^\\s+"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),$`, 'm').exec(planner);
  if (!match) throw new Error(`MISSING_KIND:${kind}`);
  return JSON.parse(match[1]) as string;
};

/** Exact retired bytes for family 3, verified against the pre-cutover adapter
 * templates. Dynamic-width IN reads are pinned by the Rust plan test. */
const PINNED: Record<string, readonly [sha: string, length: number]> = {
  profile_posts_department_assignment: ['ca0710ef4ed130bc103580d04dfaf1b6dab401b5691b16e22d108613a45045e7', 7608],
  profile_posts_department: ['1de3e806eeff10a602036affca23399340bf9d94e2a23c405e510fadcf7951fc', 7484],
  profile_posts_branch_assignment: ['3f1db8243ddae6913c8c45f345cdcaba8d085bf89c20163817b2082f6ebff9be', 7574],
  profile_posts_branch: ['c90c53040587f3eaea4b0584f839474423c64a35c20d6e4c5de2766674e993de', 7450],
  messaging_attachment_witness: ['9a7b5f03308284886ca0b47ea682b3d821dfbfdab50304a57af119a219028a3a', 505],
  messaging_purchase_image_team: ['2ef418d0a34a8dacf531494f82746ce338f5d18b2c278d83c8f78dee9b0ad8d3', 698],
  messaging_purchase_image_company: ['c930b1eb94e165cf7dc45ae014b26f1d02275f0b49f2548c9d8868e7121b09d2', 795],
  messaging_purchase_image_room: ['c1daab40eac07204e3f65d955d0e9a47fc814d5e41154358e05d2bdabc64fb45', 787],
  work_social_source_facts: ['bd25fe40657b39025aed2031de4709aa4a6ae4b4e41da7997549732b971d4702', 6753],
  work_social_image: ['b1e1d5f2bdb3a6e33940fa421d9dcda98e1cc6e7853a6eee6ae53f1115a34270', 1454],
  work_social_witness_image_draft: ['c5fc4bfe230ba12ae405fcfef9f6f20446446e5c5496f2755b10d416d6a9ef54', 2245],
  work_social_witness_image_post: ['4de3f3a4ae6a2388c1ee1ef915103cef6346856e3d049df9ca07ae3ed39a75d0', 2239],
  work_social_capability_sources: ['9144592d8ba6d2a0bbc5a9d041a7f477bd600e1e0b9ef9ad56327c2e4f6a90d2', 1970],
  work_package_obligation_facts: ['bc161b7b27895f2821379e648da2934386a3a4924e21451a590620842fcc0c9c', 23051],
};

describe('Collaboration native read family 3 registry', () => {
  it('registers every fixed read byte for byte', () => {
    for (const [kind, [hash, length]] of Object.entries(PINNED)) {
      const sql = literal(kind);
      expect([kind, sha(sql), sql.length]).toEqual([kind, hash, length]);
      expect(sql).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('renders closed variable-width IN lists in the owner', () => {
    expect(planner).toContain('if kind == "operations_handover_view_versions"');
    expect(planner).toContain('let ids = values.len() - 1;');
    expect(planner).toContain('AND t.id IN ({placeholders})');
    expect(planner).toContain('if kind == "pms_home_readable_posts"');
    expect(planner).toContain('let ids = values.len() - 7;');
    expect(planner).toContain('WHERE p.id IN ({placeholders})');
    expect(planner).toContain('const PMS_HOME_SOURCE_ACCESS: &str =');
  });
});

describe('Collaboration native read family 3 callers', () => {
  it('uses the Identity Access actor-scope helper for attachment currency', () => {
    const current = src('attachment-current.ts');
    expect(current).toContain("identityAccessWorkforceActorScope(database,actor)");
    expect(current).not.toContain('currentAssignmentReadScope');
    expect(current).not.toContain('database.prepare');
  });

  it('routes Profile post ids through four closed scope variants', () => {
    const profile = src('profile-posts.ts');
    expect(profile).toContain('`profile_posts_${socialScopeKind(actor)}${actor.assignmentId?\'_assignment\':\'\'}`');
    expect(profile).toContain("nativeOwnerReadAll<{id:string}>(write,actor.companyId,kind,[userId,...postScope.bindings,before??null,before??null,before??null,beforeId??null,beforeId??null])");
    expect(profile).not.toContain('socialPostIdHead');
  });

  it('moves the cross-owner handover, PMS Home and Work facts reads to owner kinds', () => {
    expect(src('operations-handover-facts.ts')).toContain("nativeOwnerReadAll<{\n                id: string;\n                version: number;\n            }>(database, companyId, 'operations_handover_view_versions', [companyId, ...ids])");
    expect(src('pms-home-read-facts.ts')).toContain("nativeOwnerReadAll<{\n        id: string;\n    }>(db, actor.companyId, 'pms_home_readable_posts', [...loadedIds, actor.companyId, actor.branchId, actor.branchId, actor.userId, now, now, actor.assignmentId])");
    expect(src('work-social-draft-policy.ts')).toContain("nativeOwnerReadAll<{kind:string;id:string;project_id:string|null;pms:boolean;task_id:string|null;template_id:string|null}>(database,actor.companyId,'work_social_capability_sources',[JSON.stringify(sources),actor.companyId,actor.companyId,actor.companyId])");
    expect(src('work-package-obligations.ts')).toContain("nativeOwnerReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>(database,input.companyId,'work_package_obligation_facts',[input.companyId,input.packageId,input.now,input.now])");
  });

  it('moves the Messaging witness and purchase images to owner kinds', () => {
    expect(src('messaging-attachment-purchases.ts')).toContain("nativeOwnerReadFirst<{id:string;company_id:string;witness:string}>(database,actor.companyId,'messaging_attachment_witness',[id,actor.companyId])");
    expect(src('messaging-purchases.ts')).toContain("const kind=team?'messaging_purchase_image_team':companyScope?'messaging_purchase_image_company':'messaging_purchase_image_room';");
    expect(src('messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
  });

  it('moves Work Social source facts, private image and witness images to owner kinds', () => {
    const purchases = src('work-social-purchases.ts');
    expect(purchases).toContain("nativeOwnerReadFirst<string>(database,companyId,'work_social_source_facts',[JSON.stringify(sources),companyId,companyId,companyId],'image')");
    expect(purchases).toContain("nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_image',[await target(database,actor,{...command,id:sourceId}),postId,actor.companyId,postId,postId,postId,postId,postId,postId,actor.companyId,postId,postId,postId,postId,postId,postId,postId],'image')");
    expect(purchases).toContain("const kind=type==='social_draft'?'work_social_witness_image_draft':'work_social_witness_image_post';");
    expect(purchases).toContain("nativeOwnerReadFirst<{image:string;sources:string}>(database,companyId,kind,[id,companyId,id,companyId,type,id,type,companyId,companyId])");
    for (const retired of ['workSocialPostsAgg', 'workSocialCommentsAgg', 'workSocialSourcesAgg', 'socialPostRevisionsAgg', 'socialPostRevisionsFileAgg', 'socialTargetImage', 'requestedSourcesSelect']) {
      expect(purchases).not.toContain(retired);
    }
  });

  it('leaves only the exact dynamic purchase/scope/queue/lock residuals', () => {
    const findings = audit().filter(finding => finding.path.startsWith('modules/collaboration/'));
    expect(findings).toHaveLength(0);
    const counts = Object.fromEntries([...new Set(findings.map(finding => finding.path))].sort().map(path => [
      path.replace('modules/collaboration/server/src/adapters/', ''),
      findings.filter(finding => finding.path === path).length,
    ]));
    expect(counts).toEqual({});
    const locked = findings.filter(finding => /LOCK TABLE|FOR UPDATE/.test(finding.snippet));
    expect(locked.map(finding => finding.line).sort((left, right) => left - right)).toEqual([]);
  }, 180_000);
});
