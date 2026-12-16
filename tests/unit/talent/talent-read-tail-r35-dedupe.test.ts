import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/talent.ts', import.meta.url);
const registry = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r35 application-projection head family dedupe', () => {
  it('registers both application reads with the owner-eligibility projection', async () => {
    const native = await readFile(registry, 'utf8');
    for (const kind of ['talent_rd_workspace_applications', 'talent_rd_work_applications']) {
      expect(native).toContain(`pub const ${kind.replace('talent_rd_', 'RD_').toUpperCase()}: &str = "${kind}"`);
    }
    expect(native).toContain('a.*,r.job_title,c.legal_name candidate_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \\"id\\", \\"user_id\\"');
    expect(native).toContain("'ownerEligible'");
  });

  it('retires the TypeScript workspace and work reads to the native transport', async () => {
    await expect(readFile(file, 'utf8')).rejects.toThrow();
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('talent_rd_workspace_applications');
    expect(native).toContain('talent_rd_work_applications');
  });

  it('keeps native requisition and candidate reads unchanged', async () => {
    await expect(readFile(file, 'utf8')).rejects.toThrow();
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('pub const RD_WORKSPACE_REQUISITIONS: &str = "talent_rd_workspace_requisitions"');
    expect(native).toContain('pub const RD_WORKSPACE_CANDIDATES: &str = "talent_rd_workspace_candidates"');
    expect(native).toContain('talent_rd_recruiter_references');
  });

  it('lowers the talent owner SELECT KPI strictly below BEFORE=46 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
