import { describe, it, expect, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
vi.mock('server-only', () => ({}));

const src = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);
const source = (relative: string) => readFileSync(new URL(relative, src), 'utf8');
const callers = [
  'adapters/attachments-finance-facts.ts',
  'adapters/beta-api.ts',
  'adapters/beta-onboarding.ts',
  'adapters/beta-team.ts',
];
const tsSources = (dir: URL): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory()
      ? tsSources(new URL(`${entry.name}/`, dir))
      : entry.name.endsWith('.ts') ? [readFileSync(new URL(entry.name, dir), 'utf8')] : [],
  );

describe('manage_erpx native owner-write no-op dedupe', () => {
  it('keeps the inert no-op statement text only in the Rust registry', () => {
    const transport = source('adapters/native-owner-write.ts');
    expect(transport).not.toContain('SELECT 1');
    expect(transport).not.toContain('NATIVE_OWNER_WRITE_NOOP_SQL');
    const rust = source('adapters/native_owner_read_sql.rs');
    expect(rust).toContain('pub const ME_RD_NOOP: &str = "manage_rd_noop"');
    expect(rust).toContain('const SQL_NOOP: &str = "SELECT 1"');
    expect(rust).toContain('READ_NOOP');
  });

  it('plans the placeholder through the native owner read transport before the write', () => {
    const transport = source('adapters/native-owner-write.ts');
    expect(transport).toContain(
      "import { nativeManageOwnerNoopStatement } from './native-owner-read';",
    );
    expect(transport).toContain('noop = await nativeManageOwnerNoopStatement(db)');
    expect(transport).not.toMatch(/\.prepare\(/);
    const client = source('adapters/native-owner-read.ts');
    expect(client).toContain("const ME_RD_NOOP = 'manage_rd_noop'");
    expect(client).toContain('[ME_RD_NOOP, 0]');
    expect(client).toContain("plan('command-plan', ME_RD_NOOP, [])");
    expect(client).not.toContain('SELECT ');
    for (const file of callers) {
      const text = source(file);
      expect(text).toContain('nativeOwnerWrite(');
      expect(text).not.toContain('NATIVE_OWNER_WRITE_NOOP_SQL');
      expect(text).not.toContain('db.prepare("SELECT 1")');
    }
  });

  it('lowers the owner TS SELECT count from the recorded BEFORE=23 baseline to 0', () => {
    const total = tsSources(src).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(0);
    expect(total).toBeLessThan(1);
  });
});
