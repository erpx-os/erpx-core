import { expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
const src = (rel: string) => readFileSync(resolve(__dirname, `../../../modules/commercial/server/src/${rel}`), 'utf8');
it('TS package-review signer retired; Rust PackageLifecycleReviewSigner owns issue/read/assert_fresh', () => {
  expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/package-review.ts'))).toBe(false);
  expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/package-review.ts'))).toBe(false);
  const rs = src('adapters/package_review.rs');
  expect(rs).toContain('pub struct PackageLifecycleReviewSigner');
  expect(rs).toContain('pub fn issue(');
  expect(rs).toContain('pub fn read(');
  expect(rs).toContain('pub fn assert_fresh(');
  expect(rs).toContain('pub fn review_hash(');
  expect(rs).toContain('pub struct PgPackageLifecycleReview');
  expect(src('public/package_review.rs')).toContain('PgPackageLifecycleReview');
});
