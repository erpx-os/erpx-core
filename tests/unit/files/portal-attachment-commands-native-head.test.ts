import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const read = (rel: string) => readFileSync(resolve(rootDir, rel), 'utf8');

describe('Files portal attachment commands are native-owned', () => {
  test('the Files-side PortalAttachmentCommands port and PG impl exist', () => {
    const port = src('application/portal_attachment_commands.rs');
    expect(port).toContain('pub trait PortalAttachmentCommands: Send + Sync');
    expect(port).toContain('pub struct PortalAttachmentWorkActor');
    expect(port).toContain('pub struct UnavailablePortalAttachmentCommands');
    expect(port).toContain('CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE');
    expect(port).toContain('pub fn upload_preflight');

    const pg = src('adapters/portal_attachment_commands.rs');
    expect(pg).toContain('pub struct PgPortalAttachmentCommands');
    expect(pg).toContain('SET TRANSACTION ISOLATION LEVEL SERIALIZABLE');
    expect(pg).toContain("owner_type='customer_access_binding'");
    expect(pg).toContain('attachment-reserve:');
    expect(pg).toContain('attachment-upload:');
    expect(pg).toContain('file.reserved');
    expect(pg).toContain('file.quarantined');

    const pub = src('public/portal_attachment_commands.rs');
    expect(pub).toContain('PgPortalAttachmentCommands');
    expect(pub).toContain('PortalAttachmentAuthority');
    expect(pub).toContain('LocalPortalAttachmentQuarantineWriter');
    expect(src('public/mod.rs')).toContain('pub mod portal_attachment_commands;');
    expect(src('adapters/mod.rs')).toContain('pub mod portal_attachment_commands;');
    expect(src('application/mod.rs')).toContain('pub mod portal_attachment_commands;');
  });

  test('zero-production-consumer TS exports stay deleted', () => {
    expect(src('adapters/private-attachment-reads.ts')).not.toContain(
      'withRemainingAttachmentContentRead',
    );
    expect(src('public/private-attachment-reads.ts')).not.toContain(
      'withRemainingAttachmentContentRead',
    );
    expect(src('adapters/attachments/service.ts')).not.toContain(
      'export function attachmentDestructionEligibility',
    );
    expect(src('public/attachments/service.ts')).not.toContain(
      'attachmentDestructionEligibility',
    );
  });

  test('larger TS clusters stay blocked on live operator scripts', () => {
    // scripts/local are non-production but live (package.json files:audit:dev);
    // deleting the migration/adjudication clusters needs a Rust successor
    // plus a scripts migration in the lead scope, not a silent break.
    expect(read('scripts/local/audit-file-provenance.ts')).toContain(
      'reconcileAttachmentStorage',
    );
    expect(read('scripts/local/reconcile-attachments.ts')).toContain(
      'backfillLegacyAttachments',
    );
    expect(read('package.json')).toContain('files:audit:dev');
  });
});
