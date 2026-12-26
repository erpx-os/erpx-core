import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

describe('finance journal post native fallback', () => {
  it('has no legacy Next posting branch when native posting is not supplied', () => {
    const source = readFileSync(resolve(__dirname, '../../../modules/finance/ui/src/components/ledger-controls.tsx'), 'utf8');
    expect(source).not.toContain('void send(`journals/${journal.id}/post`');
    expect(source).toContain('<NativeJournalPost');
    expect(source).not.toContain('Approve and post journal');
  });
  it('preserves post permission/status gates and explicit-context refusal in JournalAction', () => {
    const source = readFileSync(resolve(__dirname, '../../../modules/finance/ui/src/components/ledger-controls.tsx'), 'utf8');
    expect(source).toContain('nativePost ? nativePost.context ? <NativeJournalPost');
    expect(source).toContain('allowed={canPost && canPostSend && ["draft", "in_review"].includes(String(journal.status))}');
  });
  it('preserves reverse permission/posted/source gates and explicit context while refusing legacy fallback', () => {
    const source = readFileSync(resolve(__dirname, '../../../modules/finance/ui/src/components/ledger-controls.tsx'), 'utf8');
    expect(source).toContain('nativeReverse ? nativeReverse.context ? <NativeJournalReverse');
    expect(source).toContain('allowed={canPost && canSend && journal.status === "posted" && ["manual", "opening_import", "reversal"].includes(String(journal.source_type))}');
    expect(source.split('The current work context cannot be confirmed.').length - 1).toBe(2);
    expect(source).not.toContain('void send(`journals/${journal.id}/reverse`');
    expect(source).not.toContain('Post reversing journal');
  });
});
