import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('recorded attachment-set identity threading', () => {
  const application = read('modules/files/server/src/application/attachments/service.ts');
  const repository = read('modules/files/server/src/adapters/attachments/service-repository.ts');
  const adapter = read('modules/files/server/src/adapters/attachments/service.ts');

  it('recordedAttachmentSet carries user and assignment into both reads', () => {
    expect(application).toContain('db.readAttachmentSets9({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId})');
    expect(application).toContain('db.readAttachmentSetAlias({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId})');
  });

  it('create-set chain threads actor through lock, draft read, alias read and setRow', () => {
    expect(application).toContain('await tx.lock8({arg1:`attachment-set:${actor.companyId}:${actor.userId}:${idempotencyKey}`,userId:actor.userId,assignmentId:actor.assignmentId});');
    expect(application).toContain('userId:actor.userId,assignmentId:actor.assignmentId,arg9:Boolean(options.compatibilityAdapter)');
    expect(application).toContain('const saved=await tx.readAttachmentSetAlias({id,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId});');
    expect(application).toContain('return setDto(tx,(await setRow(tx,id,actor.companyId,actor)));');
  });

  it('repository forwards the actor to the native Files read transport', () => {
    expect(repository).toContain("nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID', [facts.id, facts.companyId], db, facts.companyId, {userId: facts.userId, assignmentId: facts.assignmentId})");
    expect(repository).toContain("{userId: facts.userId, assignmentId: facts.assignmentId}).first<SetRow>()");
    expect(repository).toContain('advisory(facts.arg1, {userId: facts.userId, assignmentId: facts.assignmentId})');
    expect(repository).toContain('nativeFilesReadAll<T>(kind, values, db, companyId, actor)');
  });

  it('adapter create-set entry publishes the native context like commitCommand', () => {
    expect(adapter).toContain('setNativeContext(actor, idempotencyKey); return service.createAttachmentSet(unit(db), actor, input, idempotencyKey, options);');
  });
});

describe('marketing wave2 receipt statement-cache pin', () => {
  it('pins result and authority params to text on the shared receipt insert', () => {
    const lead = read('modules/marketing/server/src/adapters/lead_candidate.rs');
    expect(lead).toContain('VALUES($1,$2,$3,$4,$5,$6::text,$7,$8::text)');
    expect(lead).toContain('.bind(entry.result_json)');
  });
});
