import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Exact-path native dispatcher for POST /api/v1/holdings/{holdingSlug}/talent
// (W14). The browser still posts to the exact path (command.ts
// sendTalentCommand); this pin proves the owner-local Rust dispatcher reads
// that body contract and reuses the same backend trait objects as the
// subresource routers. The lead has since mounted the dispatcher in
// composition behind the gateway entry and deleted the TS singular route
// (cdc7a1e9a0); talent-route-gone.test.ts pins the deletion.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const dispatcherPath = 'modules/talent/server/src/adapters/talent_dispatcher_http.rs';
const publicPath = 'modules/talent/server/src/public/talent_dispatcher_http.rs';

describe('talent exact-path dispatcher (owner-local Rust)', () => {
  it('registers only the exact POST path and the public re-export', () => {
    const dispatcher = read(dispatcherPath);
    expect(dispatcher).toContain('"/api/v1/holdings/{holding_slug}/talent"');
    expect(dispatcher).toContain('post(exact_talent_command)');
    expect(dispatcher).toContain('pub fn talent_dispatcher_http_router(');
    expect(read(publicPath)).toContain('talent_dispatcher_http_router');
    expect(read('modules/talent/server/src/adapters/mod.rs')).toContain(
      'pub mod talent_dispatcher_http;',
    );
    expect(read('modules/talent/server/src/public/mod.rs')).toContain(
      'pub mod talent_dispatcher_http;',
    );
    // The browser sender still targets the exact singular path.
    expect(read('modules/talent/ui/src/lib/command.ts')).toContain(
      'send(`/api/v1${base}/talent`',
    );
  });

  it('dispatches every retained kind to the same backend commands as the subresources', () => {
    const dispatcher = read(dispatcherPath);
    for (const branch of [
      '"candidate-privacy"',
      '"requisition"',
      '"candidate" | "application" | "proposal" | "offer"',
    ]) {
      expect(dispatcher).toContain(branch);
    }
    for (const command of [
      'TalentRequisitionHttpCommand::Create',
      'TalentRequisitionHttpCommand::Change',
      'TalentLifecycleHttpCommand::CandidateCreate',
      'TalentLifecycleHttpCommand::CandidatePrivacyChange',
      'TalentLifecycleHttpCommand::ApplicationCreate',
      'TalentLifecycleHttpCommand::ApplicationChange',
      'TalentLifecycleHttpCommand::ProposalCreate',
      'TalentLifecycleHttpCommand::ProposalChange',
      'TalentLifecycleHttpCommand::OfferCreate',
      'TalentLifecycleHttpCommand::OfferChange',
    ]) {
      expect(dispatcher).toContain(command);
    }
    // entity/id are stripped before forwarding; no SQL or TS writer here.
    expect(dispatcher).toContain('object.remove("entity")');
    expect(dispatcher).toContain('object.remove("id")');
    expect(dispatcher).not.toMatch(/\b(SELECT|INSERT INTO|UPDATE|DELETE FROM)\b/);
    expect(dispatcher).not.toContain('changeTalentRecord');
  });

  it('preserves origin, idempotency-key and fail-closed entity semantics', () => {
    const dispatcher = read(dispatcherPath);
    expect(dispatcher).toContain('"ORIGIN_FORBIDDEN"');
    expect(dispatcher).toContain('"Use the application origin."');
    expect(dispatcher).toContain('"COMMAND_KEY_REQUIRED"');
    expect(dispatcher).toContain('"TALENT_ENTITY_REQUIRED"');
    expect(dispatcher).toContain('"Choose a registered Recruitment record type."');
    expect(dispatcher).toContain('"VALIDATION_FAILED"');
    expect(dispatcher).toContain('"TALENT_REQUISITION_INVALID"');
    expect(dispatcher).toContain('"A new requisition does not accept a transition action."');
    expect(dispatcher).toContain('"Choose a registered requisition transition."');
    // Success keeps the native {data, context} envelope via the sibling
    // bounded response, and errors keep the {error:{code,message}} shape.
    expect(dispatcher).toContain('reply.value()');
    expect(dispatcher).toContain('"error":{"code":error.code,"message":error.message}');
  });

  it('pins the mounted composition targets and the gateway entry', () => {
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('talent_dispatcher_targets.push(');
    expect(composition).toContain(
      'erpx_talent_server::public::talent_dispatcher_http::talent_dispatcher_http_router(',
    );
    expect(composition).toContain(
      'erpx_talent_server::public::talent_http::talent_lifecycle_http_router(',
    );
    expect(composition).toContain(
      'erpx_talent_server::public::requisition_http::talent_requisition_http_router(',
    );
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(paths.holdingPaths).toContainEqual({ method: 'POST', path: 'talent' });
  });
});
