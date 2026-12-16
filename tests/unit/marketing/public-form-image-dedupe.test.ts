import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

// Oracles frozen from the retired owner-local image renderer; the same bytes
// are pinned by the Rust Marketing read-plan unit test.
const form =
  "SELECT company_id,status,configuration_json,to_jsonb(form)::text image FROM marketing_assets form WHERE id=? AND kind='form'";
const content =
  "SELECT to_jsonb(content)::text image FROM marketing_assets content WHERE id=? AND company_id=? AND kind='content'";
const receipt = `SELECT jsonb_build_array(to_jsonb(receipt),to_jsonb(candidate),to_jsonb(activated),to_jsonb(submission))::text image FROM marketing_public_receipts receipt
 JOIN marketing_lead_candidates candidate ON candidate.id=receipt.candidate_id AND candidate.company_id=? AND candidate.form_id=?
 JOIN marketing_asset_events activated ON activated.asset_id=candidate.form_id AND activated.version=candidate.form_version AND activated.action='activate' AND activated.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE receipt.key=?`;

describe('marketing public-form image point-read dedupe', () => {
  it('deletes the local image renderer and routes every snapshot through the owner kinds', async () => {
    await expect(readFile(adapter('public-form-image-sql.ts'), 'utf8')).rejects.toThrow();
    const reader = await readFile(adapter('public-form-read.ts'), 'utf8');
    expect(reader).not.toContain(form);
    expect(reader).not.toContain(content);
    expect(reader).not.toContain(receipt);
    expect(reader).not.toContain('publicFormImageSql(');
    expect(reader).toContain("'public-form-image-form'");
    expect(reader).toContain("'public-form-image-content'");
    expect(reader).toContain("'public-form-image-receipt'");
  });

  it('preserves the bind order of every image point read', async () => {
    const reader = await readFile(adapter('public-form-read.ts'), 'utf8');
    expect(reader).toContain("'public-form-image-form',{assetId:id}");
    expect(reader).toContain("'public-form-image-content',{assetId:refs.contentAssetId,companyId:form.company_id}");
    expect(reader).toContain(
      "'public-form-image-receipt',{companyId:form.company_id,assetId:id,submissionKey}",
    );
  });
});
