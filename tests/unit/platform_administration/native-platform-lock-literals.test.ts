import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';
vi.mock('server-only', () => ({}));

const source = (relative: string) =>
  readFileSync(new URL(`../../../modules/platform-administration/server/src/${relative}`, import.meta.url), 'utf8');

describe('platform administration native-platform-lock sole-consumer literals (lane629/lane637 P1)', () => {
  it('literalizes each sole-consumer lock kind to its exact wire literal', () => {
    expect(source('adapters/release-source-locks.ts')).toContain("runNativePlatformLock(database,'pl_lock_scheduled_release_sources')");
    expect(source('adapters/company-release-attachment-read-sources.ts')).toContain("nativePlatformLock(database,'pl_lock_release_attachment_sources')");
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id])');
    expect(source('adapters/collaboration-reply-rollout.ts')).toContain("nativePlatformLock(db,'pl_lock_engineering_reply',[company])");
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,scope===legalProductionScope.version?"pl_lock_legal_release_revision_share":"pl_lock_release_revision_share",[actor.companyId])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,scope===legalProductionScope.version?"pl_lock_legal_release_revision_share":"pl_lock_release_revision_share",[actor.companyId])');
  });

  it('deletes the sole-consumer consts from the bridge after literalizing', () => {
    const bridge = source('adapters/native-platform-lock.ts');
    for (const name of [
      'PL_LOCK_SCHEDULED_RELEASE_SOURCES',
      'PL_LOCK_RELEASE_ATTACHMENT_SOURCES',
      'PL_LOCK_RELEASE_ROW',
      'PL_LOCK_RELEASE_ACCEPTANCE_SHARE',
      'PL_LOCK_ENGINEERING_REPLY',
      'PL_LOCK_RELEASE_REVISION_SHARE',
      'PL_LOCK_LEGAL_RELEASE_REVISION_SHARE',
    ]) {
      expect(bridge).not.toContain(name);
    }
    for (const file of [
      'adapters/release-source-locks.ts',
      'adapters/company-release-attachment-read-sources.ts',
      'adapters/release-acceptance.ts',
      'adapters/pms-rollout-guards.ts',
      'adapters/collaboration-reply-rollout.ts',
    ]) {
      expect(source(file)).not.toContain('PL_LOCK_SCHEDULED_RELEASE_SOURCES');
      expect(source(file)).not.toContain('PL_LOCK_RELEASE_ATTACHMENT_SOURCES');
      expect(source(file)).not.toContain('PL_LOCK_RELEASE_ROW');
      expect(source(file)).not.toContain('PL_LOCK_RELEASE_ACCEPTANCE_SHARE');
      expect(source(file)).not.toContain('PL_LOCK_ENGINEERING_REPLY');
      expect(source(file)).not.toContain('PL_LOCK_RELEASE_REVISION_SHARE');
      expect(source(file)).not.toContain('PL_LOCK_LEGAL_RELEASE_REVISION_SHARE');
    }
  });

  it('deletes the multi-consumer revision-share consts from the bridge after literalizing both consumers', () => {
    const bridge = source('adapters/native-platform-lock.ts');
    expect(bridge).not.toContain('PL_LOCK_RELEASE_REVISION_SHARE');
    expect(bridge).not.toContain('PL_LOCK_LEGAL_RELEASE_REVISION_SHARE');
    for (const file of ['adapters/release-acceptance.ts', 'adapters/pms-rollout-guards.ts']) {
      expect(source(file)).not.toContain('PL_LOCK_RELEASE_REVISION_SHARE');
      expect(source(file)).not.toContain('PL_LOCK_LEGAL_RELEASE_REVISION_SHARE');
      expect(source(file)).toContain('"pl_lock_release_revision_share"');
      expect(source(file)).toContain('"pl_lock_legal_release_revision_share"');
    }
  });
});
