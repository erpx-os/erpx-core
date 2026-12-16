import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, f), 'utf8');

const presentation = src('adapters/presentation-queries.ts');
const transport = src('public/native-inbox-page.ts');
const pgSummary = src('adapters/inbox_pg.rs');
const httpSummary = src('adapters/inbox_http.rs');

describe('native-only inbox summary cutover', () => {
  it('switches the in-scope presentation caller to the native owner path', () => {
    expect(presentation).toContain('import { nativeInboxSummarySSR } from "@erpx/collaboration-server/public/native-inbox-page"');
    expect(presentation).not.toContain('inboxSummary(write');
    expect(presentation).toContain('inboxSummary: async (actor: WorkContext) => nativeInboxSummarySSR(actor)');
  });

  it('uses the native SSR export directly', () => {
    expect(transport).toContain('export async function nativeInboxSummarySSR(actor: WorkContext): Promise<NativeInboxSummary>');
    expect(transport).toContain("NATIVE_COLLABORATION_UNAVAILABLE");
    expect(transport).toContain('NATIVE_COLLABORATION_CONFIGURATION_INVALID');
  });

  it('keeps Inbox Summary aggregation in the native owner, out of the TypeScript application', () => {
    const count = (text: string, re: RegExp) => (text.match(re) ?? []).length;
    expect(count(presentation, /inboxSummary\(write/g)).toBe(0);
    expect(pgSummary).toContain('pub async fn summary(&mut self) -> Result<InboxSummaryData, Error>');
    expect(httpSummary).toContain('"/api/v1/holdings/{holding_slug}/inbox/summary"');
    expect(httpSummary).toContain('pub async fn read_summary(');
  });
});
