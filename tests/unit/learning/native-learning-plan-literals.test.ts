import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Lane 622 census: every former exported kind const in native-learning-plan.ts
// had exactly one production consumer; each consumer now carries the exact
// wire literal and the bridge exports no such consts. The 24 scheduled kinds
// remain private bridge consts for the eng/built sets and are pinned by literal.
// Consumers migrated to the native HTTP route (executive-metric-projections.ts,
// learning.ts) carry no TS kind literals; their kinds stay in the Rust
// registry/JSON contract. attachment-purchases.ts and purchases.ts no longer
// carry the *_owned / purchase-target literals (native-route consumers).
const literals: Readonly<Record<string, readonly string[]>> = {
  'attachment-purchases.ts': ['learning_guard_attachment_purchase_assignment_source', 'learning_guard_attachment_purchase_course_source', 'learning_lock_attachment_purchase_sources', 'learning_rd_attachment_purchase_assignment_source', 'learning_rd_attachment_purchase_course_source'],
  'attachment-read.ts': ['learning_lock_attachment_read_sources', 'learning_rd_attachment_current_authority', 'learning_rd_attachment_current_authority_hr', 'learning_rd_attachment_current_hr', 'learning_rd_attachment_current_plain', 'learning_rd_attachment_read_image'],
  'attachments-sensitive-facts.ts': ['learning_guard_sensitive_attachment_assignment_version', 'learning_guard_sensitive_attachment_course_version', 'learning_rd_sensitive_learning_assignment', 'learning_rd_sensitive_learning_course', 'learning_wr_sensitive_attachment_assignment_version', 'learning_wr_sensitive_attachment_course_version'],
  'benefit-source-facts.ts': ['learning_lock_benefit_eligibility_settlement', 'learning_lock_benefit_eligibility_sources', 'learning_rd_benefit_eligibility_witness'],
  'metric-purchases.ts': ['learning_rd_metric_current_assignment'],
  'package-obligations.ts': ['learning_lock_package_obligation_sources', 'learning_rd_package_obligations'],
  'people-evaluation-facts.ts': ['learning_lock_people_evaluation_sources', 'learning_rd_people_evaluation_image_enforced_denied', 'learning_rd_people_evaluation_image_enforced_permitted', 'learning_rd_people_evaluation_image_enforced_prod_denied', 'learning_rd_people_evaluation_image_enforced_prod_permitted', 'learning_rd_people_evaluation_image_open', 'learning_rd_people_evaluation_image_scheduled_built_denied', 'learning_rd_people_evaluation_image_scheduled_built_permitted', 'learning_rd_people_evaluation_image_scheduled_eng_denied', 'learning_rd_people_evaluation_image_scheduled_eng_permitted', 'learning_rd_people_evaluation_rows_enforced_denied', 'learning_rd_people_evaluation_rows_enforced_permitted', 'learning_rd_people_evaluation_rows_enforced_prod_denied', 'learning_rd_people_evaluation_rows_enforced_prod_permitted', 'learning_rd_people_evaluation_rows_open', 'learning_rd_people_evaluation_rows_scheduled_built_denied', 'learning_rd_people_evaluation_rows_scheduled_built_permitted', 'learning_rd_people_evaluation_rows_scheduled_eng_denied', 'learning_rd_people_evaluation_rows_scheduled_eng_permitted'],
  'purchases.ts': ['learning_rd_current_assignment_records_any_permission', 'learning_rd_current_assignment_records_read', 'learning_rd_current_assignment_records_review', 'learning_rd_current_assignment_records_write'],
};
// record-purchases.ts formerly carried the retired workspace-record gate
// kinds below; the gate is deleted, so none may reappear there.
const retiredRecordKinds = ['learning_rd_native_source_identity', 'learning_rd_record_read_dev_denied', 'learning_rd_record_read_dev_permitted', 'learning_rd_record_read_prod_denied', 'learning_rd_record_read_prod_permitted', 'learning_rd_record_read_scheduled_eng_denied', 'learning_rd_record_read_scheduled_eng_permitted'] as const;

describe('native Learning plan kind literals (lane 622)', () => {
  test('the bridge exports no kind const and every sole consumer carries its exact literals', () => {
    const bridge = src('native-learning-plan.ts');
    expect(bridge).not.toContain('export const');
    expect(src('native-lane-31/client.ts')).not.toContain('export const');
    for (const [file, kinds] of Object.entries(literals)) {
      const text = src(file);
      expect(text).not.toMatch(/LEARNING_(RD|GUARD|WR|LOCK)_[A-Z_]+/);
      for (const kind of kinds) expect(text).toContain(`'${kind}'`);
    }
    const recordPurchases = src('record-purchases.ts');
    for (const kind of retiredRecordKinds) expect(recordPurchases).not.toContain(`'${kind}'`);
  });
});
