import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

// Owner-local witness: the bare-path generic POST create now has a native
// transport handler in the Files crate. Composition mount + gateway arm and
// the TS route deletion stay with the lead (see attachment-sets-route-gone).
describe('native generic attachment-set create handler', () => {
  const http = read('modules/files/server/src/adapters/attachment_http.rs');
  const pub = read('modules/files/server/src/public/attachment_http.rs');

  it('registers POST on the bare attachment-sets path', () => {
    expect(http).toContain('pub fn attachment_create_set_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/attachment-sets",\n            post(create_attachment_set),');
    expect(pub).toContain('attachment_create_set_router');
    expect(pub).toContain('AttachmentCreateSetHttpRequest');
  });

  it('mirrors the retained route contract at the transport', () => {
    // Origin: present-but-foreign Origin is 403 ORIGIN_FORBIDDEN.
    expect(http).toContain('"ORIGIN_FORBIDDEN", "Use the application origin."');
    // Validation: zod createSchema bounds, VALIDATION_FAILED.
    expect(http).toContain('"VALIDATION_FAILED", "Invalid file set."');
    expect(http).toContain('COMPONENT_KINDS');
    // Idempotency-Key via the shared command-key validator (422).
    expect(http).toContain('let key = command_key(&headers)?;');
    // Success is 201 Created with the {data, context} reply envelope.
    expect(http).toContain('StatusCode::CREATED');
    // The backend seam stays fail-closed until composition mounts a writer.
    expect(http).toContain('Err(content_unavailable())');
  });

  it('ships the owner-local create use-case behind the seam', () => {
    const uc = read(
      'modules/files/server/src/adapters/attachment_create_set_use_cases.rs',
    );
    const pg = read(
      'modules/files/server/src/adapters/attachment_create_set_postgres.rs',
    );
    const pub = read(
      'modules/files/server/src/public/attachment_create_set.rs',
    );
    // Stable identity recipe (TS stableId) and the advisory lock key.
    expect(uc).toContain('stable_id("attachment-set", company_id, user_id, idempotency_key)');
    expect(uc).toContain(
      'format!("attachment-set:{company_id}:{user_id}:{idempotency_key}")',
    );
    // Exact retained error codes, in gate order.
    for (const code of [
      'NATIVE_PROJECT_FILES_REQUIRED',
      'ATTACHMENTS_DISABLED',
      'ATTACHMENTS_READ_ONLY',
      'FIELD_FILES_NATIVE_REQUIRED',
      'ATTACHMENT_UPLOAD_FREEZE',
      'ATTACHMENT_CROSS_COMPANY',
      'ATTACHMENT_TARGET_CHANGED',
      'ATTACHMENT_COMPONENT_REF',
      'ATTACHMENT_SCANNER_UNAVAILABLE',
      'IDEMPOTENCY_CONFLICT',
      'ATTACHMENT_SET_CHANGED',
      'LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE',
    ]) {
      expect(uc).toContain(code);
    }
    // Files-owned SQL stays in the Postgres adapter (SR_002/SR_003/SR_001).
    expect(pg).toContain('PostgresAttachmentCreateSet');
    expect(pg).toContain('pg_advisory_xact_lock(hashtextextended($1,0))');
    expect(pub).toContain('create_attachment_set');
    expect(pub).toContain('PostgresAttachmentCreateSet');
  });

  it('exports the link router and request on the public surface', () => {
    expect(http).toContain('pub fn attachment_link_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/links",\n            post(link_existing_attachment),');
    expect(pub).toContain('attachment_link_router');
    expect(pub).toContain('AttachmentLinkHttpRequest');
    const pg = read('modules/files/server/src/adapters/attachment_link_postgres.rs');
    const lpub = read('modules/files/server/src/public/attachment_link.rs');
    expect(pg).toContain('PostgresAttachmentLink');
    expect(pg).toContain('pg_advisory_xact_lock(hashtextextended($1,0))');
    expect(lpub).toContain('link_existing_attachment');
    expect(lpub).toContain('PostgresAttachmentLink');
  });

  it('mirrors the full TS policy registry as Rust data', () => {
    const registry = read(
      'modules/files/server/src/domain/attachment_policy.rs',
    );
    // 102 seeds + 27 sensitive + 4 portal + 60 finance + 29 remaining.
    expect(registry.match(/purpose_key: "/g)).toHaveLength(222);
    expect(registry).toContain('ATTACHMENT_POLICY_UNKNOWN');
    expect(registry).toContain('ATTACHMENT_RETENTION_POLICY_UNKNOWN');
    expect(registry).toContain('"legal-managed"');
  });

  it('keeps the TS fallback route until the lead mounts and deletes it', () => {
    const ts = read(
      'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/route.ts',
    );
    expect(ts).toContain('createAttachmentSet(write,actor,parsed.data,key)');
  });
});
