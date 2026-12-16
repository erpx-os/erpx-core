import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect } from 'vitest';

/** migrate.legal.ai-history-authority (OCW712): the TypeScript AI-history
 * repository read is retired. `jobs.ts` delegates the history read to the
 * native Legal auxiliary port (`ai` resource); the owner derives the
 * enabled/purchase witness in its own transaction. The retired SELECT
 * (`SELECT id,source_version,question,proposal,state,error,created_at FROM
 * legal_ai_proposals WHERE item_id=? AND created_by=? ...`) must not return
 * in any TypeScript adapter. */

const jobsPath = resolve(
  __dirname,
  '../../../modules/legal/server/src/adapters/legal/jobs.ts',
);

describe('legal AI history authority (jobs.ts read retirement)', () => {
  it('delegates the history read to the native auxiliary port', async () => {
    const source = await readFile(jobsPath, 'utf8');
    expect(source).toContain(
      "nativeLegalAuxiliaryRead<Record<string,unknown>[]>(actor(),'ai',facts.id)",
    );
    expect(source).toContain('export function legalAiHistory');
  });

  it('keeps no TypeScript SELECT over legal_ai_proposals', async () => {
    const source = await readFile(jobsPath, 'utf8');
    expect(source).not.toMatch(/SELECT[\s\S]{0,200}FROM legal_ai_proposals/i);
    expect(source).not.toContain('source_version,question,proposal,state,error,created_at');
  });
});
