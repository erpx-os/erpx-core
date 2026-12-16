import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

const scope = '(SELECT ?::text company_id,?::text branch_id,?::text department_id)';

describe('marketing actor-scope subquery dedupe', () => {
  it('keeps one canonical scope literal and no inline copies in consumers', async () => {
    // Lane 210: the canonical TS scope head is retired.
    await expect(readFile(adapter('marketing-actor-scope-sql.ts'), 'utf8')).rejects.toThrow();

    // r68 retires the purchase, metric and attachment actor-scope guards to
    // closed owner read kinds; the remaining attachment-read witness and the
    // shared guard renderer keep their canonical scope reference.
    const purchases = await readFile(adapter('purchases.ts'), 'utf8');
    const attachments = await readFile(adapter('attachment-purchases.ts'), 'utf8');
    const metric = await readFile(adapter('metric-purchases.ts'), 'utf8');
    for (const source of [purchases, attachments, metric]) {
      expect(source).not.toContain(scope);
      expect(source).not.toContain('marketingActorScopeSql');
      expect(source).not.toContain('actorScopeAssignmentSql');
    }
    expect(purchases).toContain("'marketing-scope-records-read'");
    expect(attachments).toContain("'marketing_guard_file_authority'");
    expect(attachments).toContain("'marketing-attachment-reviewer'");
    expect(metric).toContain("'marketing-metric-scope'");
    await expect(readFile(adapter('marketing-actor-scope-guard.ts'), 'utf8')).rejects.toThrow();

    // The private attachment witness left this owner: the actor-scope head is
    // now an Identity Access owner port and the image reads are native
    // Marketing read kinds, so no canonical scope reference remains here.
    const read = await readFile(adapter('attachment-read.ts'), 'utf8');
    expect(read).not.toContain(scope);
    expect(read).not.toContain('marketingActorScopeSql');
    expect(read).not.toContain('marketingPointExistsSql');
    expect(read).toContain("import {identityAccessWorkforceActorScope} from '@erpx/identity-access-server/public/record-source-authority';");
    expect(read).toContain('(await identityAccessWorkforceActorScope(database,actor)).first()');
  });

  it('emits the original byte-identical scope for the canonical const', async () => {
    await expect(readFile(adapter('marketing-actor-scope-sql.ts'), 'utf8')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review');
  });

  it('preserves the original emitted reviewer-guard suffix and alias spacing', async () => {
    await expect(readFile(adapter('attachment-reviewer-guard.ts'), 'utf8')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('marketing_file_review');
    expect(registry).toContain('FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review');
  });

  it('preserves every bind site next to the shared scope', async () => {
    const purchases = await readFile(adapter('purchases.ts'), 'utf8');
    const attachments = await readFile(adapter('attachment-purchases.ts'), 'utf8');
    const metric = await readFile(adapter('metric-purchases.ts'), 'utf8');
    const read = await readFile(adapter('attachment-read.ts'), 'utf8');
    expect(purchases).toContain('nativeMarketingReadFirst<{allowed:boolean}>(kind,{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database)');
    expect(attachments).toContain("'marketing_guard_file_authority',[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]");
    expect(attachments).toContain("'marketing-attachment-reviewer',{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId}");
    expect(attachments).toContain("'marketing_guard_attachment_reviewer',[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]");
    expect(metric).toContain("'marketing-metric-scope',{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId}");
    // The witness bind sites moved with the head: the actor scope is read
    // through the Identity Access port and the image bytes through the two
    // native Marketing read kinds, each carrying its own closed value list.
    expect(read).toContain("nativeMarketingReadFirst<{image:string}>(target==='marketing_asset'?'marketing-attachment-image-asset':'marketing-attachment-image-campaign',{recordId:id,companyId},database)");
    expect(read).toContain("nativeMarketingLock('marketing-lock-attachment-read',{},database)");
    expect(read).not.toContain('.bind(');
  });
});
