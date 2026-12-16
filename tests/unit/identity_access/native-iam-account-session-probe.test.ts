import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect } from 'vitest';

const src = (rel: string) =>
  readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src', rel), 'utf8');
const srcPath = (rel: string) =>
  resolve(__dirname, '../../../modules/identity-access/server/src', rel);

describe('account IAM session probe native cutover (W284 retirement)', () => {
  it('retires the zero-consumer TypeScript probe wrapper over the mounted lane 45 read', () => {
    expect(existsSync(srcPath('adapters/native-iam-session-probe.ts'))).toBe(false);
  });

  it('keeps the live IAM reads on the direct native session-list transport', () => {
    expect(src('adapters/iam-service-reads.ts')).toContain('nativeSessionList');
    expect(src('public/native-session-list.ts')).toContain('session-list-read');
    expect(src('adapters/iam-service-reads.ts')).not.toMatch(/\bsessionByUserSql\(/);
  });
});
