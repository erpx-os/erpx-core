import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Owner-parity pins for GET|POST /api/public/marketing/{holdingSlug}/{formId}
// (r16w19): the combined native ingress (native_public_marketing) owns the
// retained Forms-route guards and delegates GET to the presentation
// PgBackend and POST to the submission PgBackend, one pool per registered
// Holding via router_with_pools. Composition mount on the Forms host, the
// gateway entry and TS handler/app deletion are lead steps; the
// route-gone assertions land with that cutover.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('public marketing form native owner', () => {
  it('serves the exact public path with the retained ingress guards', () => {
    const http = read('modules/marketing/server/src/adapters/native_public_marketing/http.rs');
    expect(http).toContain('"/api/public/marketing/{holding_slug}/{form_id}"');
    expect(http).toContain('pub fn router(targets: Vec<Target>)');
    expect(http).toContain('ORIGIN_FORBIDDEN');
    expect(http).toContain('CONTENT_TYPE_UNSUPPORTED');
    expect(http).toContain('COMMAND_KEY_REQUIRED');
    expect(http).toContain('MARKETING_PUBLIC_SUBMISSION_INVALID');
    expect(http).toContain('MARKETING_PUBLIC_FORM_INVALID');
  });

  it('binds one pool per Holding for both owner backends', () => {
    const backend = read('modules/marketing/server/src/adapters/native_public_marketing/backend.rs');
    expect(backend).toContain('pub fn router_with_pools(entries: Vec<PublicPoolEntry>)');
    expect(backend).toContain('PresentationPgBackend::new(entry.pool.clone())');
    expect(backend).toContain('SubmissionPgBackend::new(entry.pool)');
    const presentation = read('modules/marketing/server/src/adapters/native_public_presentation/postgres.rs');
    expect(presentation).toContain('pub struct PgBackend');
    const submission = read('modules/marketing/server/src/adapters/native_public_submission/postgres.rs');
    expect(submission).toContain('pub struct PgBackend');
    expect(submission).toContain('submit_on_connection');
  });

  it('publishes the combined router through the public owner port', () => {
    const port = read('modules/marketing/server/src/public/native_public_marketing.rs');
    expect(port).toContain('router_with_pools');
    expect(port).toContain('PublicPoolEntry');
    const presentation = read('modules/marketing/server/src/public/public_presentation.rs');
    expect(presentation).toContain('PgBackend');
    const submission = read('modules/marketing/server/src/public/public_submission.rs');
    expect(submission).toContain('PgBackend');
    expect(submission).toContain('PublicSubmissionBackend');
  });
});
