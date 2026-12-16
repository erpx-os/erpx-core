import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

describe('marketing FOR SHARE form-asset lock native read family', () => {
  it('plans both FOR SHARE locks on the native owner lock port', async () => {
    await expect(readFile(adapter('form-asset-lock-sql.ts'), 'utf8')).rejects.toThrow();
    const form = await readFile(adapter('public-form.ts'), 'utf8');
    const submission = await readFile(adapter('public-submission.ts'), 'utf8');
    expect(form).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(submission).toContain('submitNativeMarketingPublicSubmission');
    expect(form).not.toContain('FOR SHARE');
    expect(submission).not.toContain('FOR SHARE');
    expect(form).not.toMatch(/FROM marketing_assets WHERE id=\? AND company_id=\?/);
    expect(submission).not.toMatch(/AND version=\? AND status='active' FOR SHARE/);
  });

  it('registers the form-content lock on the transport and the versioned lock in Rust', async () => {
    const transport = await readFile(adapter('native-marketing-read.ts'), 'utf8');
    expect(transport).not.toContain('MARKETING_LK_FORM_CONTENT');
    expect(transport).toContain("'marketing-lock-form-content',");
    // Lane 331: the versioned lock kind retired from the TS transport; the
    // Rust registry owns its wire value.
    expect(transport).not.toContain('MARKETING_LK_FORM_VERSIONED');
    expect(transport).not.toContain('marketing-lock-form-versioned');
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('pub const LK_FORM_VERSIONED: &str = "marketing-lock-form-versioned";');
    expect(registry).toContain('pub const RD_FORM_LOCK_VERSIONED: &str = "form-asset-lock-versioned";');
  });

  it('preserves the form lock bind order and delegates submission to the native route', async () => {
    const form = await readFile(adapter('public-form.ts'), 'utf8');
    const submission = await readFile(adapter('public-submission.ts'), 'utf8');
    expect(form).toContain("nativeMarketingLock('marketing-lock-form-content',{assetId:refs.contentAssetId,companyId},db)");
    expect(submission).toContain('submitNativeMarketingPublicSubmission({');
  });
});
