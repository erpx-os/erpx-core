import { describe, expect, it } from 'vitest';
import { readFile } from 'node:fs/promises';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');
const admin = (name: string) =>
  readFile(new URL(`../../../modules/platform-administration/server/src/${name}`, import.meta.url), 'utf8');

describe('Agent feature invocation evidence', () => {
  it('retains one invocation-evidence row per turn with company user and governance stamps', async () => {
    const registry = await src('domain/owner_write_registry.rs');
    const write = await src('adapters/owner_write_postgres.rs');
    const gov = await src('adapters/agent-governance.ts');
    const intake = await src('adapters/guided_intake_ports.rs');
    expect(registry).toContain('pub const AG_INVOCATION_EVIDENCE_INSERT: &str = "ag_invocation_evidence_insert";');
    expect(registry).toContain('(AG_INVOCATION_EVIDENCE_INSERT, 16),');
    expect(write).toContain('INSERT INTO ai_invocation_evidence(id,session_id,turn_id,company_id,user_id,agent_version_id,question_digest,sources_digest,authority_snapshot_json,provider_snapshot_json,outcome,input_tokens,output_tokens,error,created_at,governance_snapshot_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(turn_id) DO NOTHING');
    expect(write).toContain('AG_INVOCATION_EVIDENCE_INSERT =>');
    expect(gov).toContain("nativeOwnerWrite('ag_invocation_evidence_insert',[");
    expect(gov).toContain('value,sessionId,turnId,companyId,userId,agentVersionId,value2,value3,value4,value5,');
    expect(gov).toContain('outcome,value6,value7,value8,now,value9,');
    expect(gov).toContain('`ag-invocation:${turnId}`');
    expect(gov).toContain('{companyId,now}');
    expect(gov).not.toContain('INSERT INTO ai_invocation_evidence');
    expect(intake).toContain('let id = format!("ai-evidence-{}", turn.turn_id);');
    expect(intake).toContain('json!(actor.company_id),');
    expect(intake).toContain('json!(actor.user_id),');
    expect(intake).toContain('json!(policy.agent_version_id),');
    expect(intake).toContain('json!(turn.outcome.as_str()),');
    expect(intake).toContain('kind: AG_INVOCATION_EVIDENCE_INSERT,');
    expect(intake).toContain('company_id: &actor.company_id,');
    expect(intake).toContain('actor_id: &actor.user_id,');
    expect(intake).toContain('&format!("ag-invocation:{}", turn.turn_id),');
  });

  it('stores digests and snapshots only, never question or prompt text', async () => {
    const intake = await src('adapters/guided_intake_ports.rs');
    expect(intake).toContain('let question_digest = sha256_hex(connection, &turn.question).await?;');
    expect(intake).toContain('let sources_digest = sha256_hex(connection, &turn.sources.to_string()).await?;');
    expect(intake).toContain('Some(prompt) => json!(sha256_hex(connection, prompt).await?),');
    expect(intake).toContain('question_digest.into(),');
    expect(intake).toContain('sources_digest.into(),');
    expect(intake).toContain('"assignmentId": actor.assignment_id,');
    expect(intake).toContain('"companyId": actor.company_id,');
    expect(intake).toContain('"branchId": actor.branch_id,');
    expect(intake).toContain('"departmentId": actor.department_id,');
    expect(intake).toContain('"assignmentVersion": policy.assignment_version,');
    expect(intake).toContain('"agentVersionId": policy.agent_version_id,');
    expect(intake).toContain('"agentVersionRevision": policy.agent_version_revision,');
    expect(intake).toContain('"catalogVersion": policy.catalog_version,');
    expect(intake).toContain('"poolId": policy.pool_id,');
    expect(intake).toContain('"poolVersion": policy.pool_version,');
    expect(intake).toContain('"promptDigest": prompt_digest,');
    expect(intake).toContain('"allowedSources": policy.allowed_sources,');
    expect(intake).toContain('Self::Succeeded { .. } => "succeeded",');
    expect(intake).toContain('Self::Failed { .. } => "failed",');
    expect(intake).toContain('pub enum AssistantInvocationOutcome {');
    expect(intake).not.toContain('json!(turn.question)');
    expect(intake).not.toContain('json!(turn.sources)');
  });

  it('reads invocation evidence company-bound newest-first within the retained projection', async () => {
    const port = await src('adapters/workspace_read_postgres.rs');
    const gov = await src('adapters/agent-governance.ts');
    expect(port).toContain('SELECT e.id,e.turn_id,e.company_id,e.user_id,e.agent_version_id,e.question_digest,e.sources_digest,e.outcome,e.input_tokens,e.output_tokens,e.error,e.created_at FROM ai_invocation_evidence e');
    expect(port).toContain('WHERE e.company_id=$1 AND (e.agent_version_id IS NULL OR a.company_id=$1) ORDER BY e.created_at DESC,e.id ASC LIMIT 50');
    expect(port).toContain('AND e.id=$2) t LIMIT 1');
    expect(gov).not.toContain('FROM ai_invocation_evidence');
  });

  it('fails closed on foreign company, bad digests, unknown outcomes and oversized evidence', async () => {
    const domain = await admin('domain/agent_evidence.rs');
    expect(domain).toContain('pub const INVOCATION_LIMIT: usize = 50;');
    expect(domain).toContain('pub question_digest: String,');
    expect(domain).toContain('pub sources_digest: String,');
    expect(domain).toContain('pub outcome: String,');
    expect(domain).toContain('pub agent_version_id: Option<String>,');
    expect(domain).toContain('value.chars().count() == DIGEST_LIMIT');
    expect(domain).toContain("b'0'..=b'9' | b'a'..=b'f'");
    expect(domain).toContain('if row.company_id != actor.company_id');
    expect(domain).toContain('!digest(&row.question_digest)');
    expect(domain).toContain('!digest(&row.sources_digest)');
    expect(domain).toContain('!matches!(row.outcome.as_str(), "succeeded" | "failed")');
    expect(domain).toContain('invocations.len() > INVOCATION_LIMIT');
    expect(domain).toContain('!unique(invocations.iter().map(|row| row.id.as_str()))');
    expect(domain).toContain('return Err(source_invalid());');
  });
});
