import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');
const srcRoot = resolve('modules/marketing/server/src');

const formRow =
  "SELECT id,company_id,version,status,configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='form'";

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(srcRoot);
  return total;
}

describe('marketing form/content asset read-head dedupe (r38)', () => {
  it('stops consuming the content head in favour of the native content-exists plan and guard', async () => {
    const publicForm = await src('public-form.ts');
    expect(publicForm).not.toContain('marketingFormContentSql');
    const registry = await readFile(
      new URL(`../../../modules/marketing/server/src/public/native_read.rs`, import.meta.url),
      'utf8',
    );
    expect(registry).toContain(
      "SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?",
    );
    expect(await src('native_guard.rs')).toContain(
      "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)",
    );
  });

  it('leaves no content projection wrapper and keeps the remaining native reads', async () => {
    await expect(src('active-form-sql.ts')).rejects.toThrow();

    const purchases = await src('purchases.ts');
    expect(purchases).not.toContain('MARKETING_RD_FORM_ASSET_ROW');
    expect(purchases).not.toContain(formRow);
    await expect(src('form-asset-read-head.ts')).rejects.toThrow();
  });

  it('preserves binds and every existing consumer of the two public helpers', async () => {
    const publicForm = await src('public-form.ts');
    expect(publicForm).toContain("'marketing_guard_form_content_exists'");
    expect(publicForm).toContain('readMarketingLane40ForCompany(LANE40_FORM_CONTENT_ROW,companyId,');
    expect(publicForm).toContain('readNativePublicFormSource(holdingSlug,id)');
    expect(publicForm).not.toContain('.bind(refs.contentAssetId!,companyId,refs.contentVersion!)');
    const marketing = await src('marketing.ts');
    expect(marketing).toContain('readMarketingLane40(LANE40_ACTIVE_FORM_SOURCE,a,');
    expect(marketing).toContain('{assetId:formId,version:formVersion}');
    const purchases = await src('purchases.ts');
    expect(purchases).not.toContain('withMarketingPublicSubmission');
  });

  it('leaves locks, settlement receipts and native read ports untouched', async () => {
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('public-submission.ts')).toContain('submitNativeMarketingPublicSubmission');
    const obligations = await src('package-obligations.ts');
    expect(obligations).toContain("command.operation='marketing.asset.activate'");
    expect(obligations).toContain("nativeMarketingLock('marketing-lock-package-obligation'");
    const purchases = await src('purchases.ts');
    expect(purchases).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(purchases).toContain("nativeMarketingLock('marketing-lock-purchase'");
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('marketing.ts')).toContain('from "./native-marketing-read"');
  });

  it('retirement:ts-statements KPI stays strictly below BEFORE=64', async () => {
    // r39 lowers the owner tail further (61); this round only pins the drop.
    expect(await selectTokens()).toBeLessThan(64);
  });
});
