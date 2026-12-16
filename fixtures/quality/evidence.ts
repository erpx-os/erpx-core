/** Declared isolated Quality evidence source for cross-owner Files oracles.
 *
 * Inspection, release and controlled disposition are owned by the native
 * Quality HTTP commands. This fixture writes the same hold/inspection/
 * disposition source rows those commands commit, seeds the matching Files
 * binding inside the locked owner unit and uses the Workflow command so the
 * Files suite retains its receipt/audit/outbox assertions. It is only a test
 * oracle; production Quality writes remain native-only.
 */
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {createHash} from 'node:crypto';
import {attachmentPolicy,authorizeAttachmentTarget} from '@erpx/files-server/public/attachments/policy';
import {nativeWorkflowCommit} from '@erpx/workflow-server/public/commands';

export type QualityEvidenceSeed = {
  companyId: string;
  holdId: string;
  actor: WorkContext;
  setId: string;
  command: string;
  purposeKey: string;
  componentRef: string;
  kind: 'inspection' | 'disposition';
  expectedVersion: number;
  reason: string;
  createdAt?: number;
};

export type QualityEvidenceSeedReceipt = {
  id: string;
  status: 'awaiting_release' | 'disposition_pending';
  version: number;
  countId?: string;
};

export async function seedNativeQualityEvidence(
  db: SqlDatabase,
  input: QualityEvidenceSeed,
): Promise<QualityEvidenceSeedReceipt> {
  if (!isTransactionalSqlDatabase(db))
    throw new Error('NATIVE_QUALITY_EVIDENCE_SEED_REQUIRES_TRANSACTION');
  const now = input.createdAt ?? Date.now();
  const inspection = input.kind === 'inspection';
  const inspectionId = `inspection-${input.command}`;
  const countId = `quality-scrap-${input.command}`;
  const status = inspection ? 'awaiting_release' : 'disposition_pending';
  return db.transaction(async tx => {
    const receipt = await tx.prepare('SELECT result_json FROM command_receipts WHERE command_id=?').bind(input.command).first<{result_json:string|null}>();
    if (receipt) return JSON.parse(receipt.result_json ?? '{}') as QualityEvidenceSeedReceipt;
    const hold = await tx.prepare(
      'SELECT id,version,branch_id,warehouse_id FROM inventory_quality_holds WHERE id=? AND company_id=? FOR UPDATE',
    ).bind(input.holdId, input.companyId).first<{id:string;version:number;branch_id:string|null;warehouse_id:string}>();
    if (!hold) throw new Error('NATIVE_QUALITY_EVIDENCE_HOLD_NOT_FOUND');
    if (Number(hold.version)!==input.expectedVersion) throw new Error('NATIVE_QUALITY_EVIDENCE_VERSION_CHANGED');
    const set = await tx.prepare(
      `SELECT target_type,required_count,policy_version FROM attachment_sets
       WHERE id=? AND company_id=? AND target_id=? AND target_type IN ('quality_hold','inventory_quality_hold')
         AND component_kind='action' AND purpose_key=? AND component_ref=? AND state='draft'
         AND expected_target_version=? FOR UPDATE`,
    ).bind(input.setId,input.companyId,input.holdId,input.purposeKey,input.componentRef,input.expectedVersion)
      .first<{target_type:string;required_count:number;policy_version:number}>();
    if (!set) throw new Error('NATIVE_QUALITY_EVIDENCE_SET_CHANGED');
    const policy = attachmentPolicy(set.target_type,input.purposeKey,'action');
    if (Number(set.policy_version)!==policy.version) throw new Error('NATIVE_QUALITY_EVIDENCE_POLICY_CHANGED');
    await authorizeAttachmentTarget(tx,input.actor,policy,input.holdId,'bind');

    const {results:links} = await tx.prepare(
      `SELECT l.id AS link_id,a.id AS attachment_id,a.checksum_sha256,a.media_type,a.bytes,a.source_state
       FROM attachment_links l LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=?
       WHERE l.set_id=? AND l.state='draft' ORDER BY l.created_at,l.id FOR UPDATE OF l`,
    ).bind(input.companyId,input.setId).all<{
      link_id:string;
      attachment_id:string|null;
      checksum_sha256:string|null;
      media_type:string|null;
      bytes:number|null;
      source_state:string|null;
    }>();
    if (links.length<Math.max(1,Number(set.required_count))) throw new Error('NATIVE_QUALITY_EVIDENCE_BINDING_REQUIRED');
    const manifest = links.map(link=>{
      if (link.source_state!=='available'||link.attachment_id===null||link.checksum_sha256===null
        ||link.media_type===null||link.bytes===null) throw new Error('NATIVE_QUALITY_EVIDENCE_SCAN_REQUIRED');
      return {
        linkId:link.link_id,sourceId:link.attachment_id,purposeKey:input.purposeKey,
        checksumSha256:link.checksum_sha256,mediaType:link.media_type,bytes:Number(link.bytes),
      };
    });
    const bindingType=inspection?'quality_inspection':'quality_disposition';
    const bindingId=inspection?inspectionId:countId;
    const effects=[];
    if (inspection) {
      effects.push(tx.prepare(
        'INSERT INTO inventory_quality_inspections(id,hold_id,reviewed_version,result,evidence,inspected_by,created_at) VALUES(?,?,?,?,?,?,?)',
      ).bind(inspectionId,input.holdId,input.expectedVersion,'pass',input.reason,input.actor.userId,now));
      effects.push(tx.prepare(
        "UPDATE inventory_quality_holds SET status='awaiting_release',last_result='pass',last_inspector=?,version=version+1,updated_at=? WHERE id=?",
      ).bind(input.actor.userId,now,input.holdId));
    } else {
      effects.push(tx.prepare(
        "INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at,quality_hold_id) VALUES(?,?,?,?,?,'2026-09-12',?,'submitted',1,-1000,?,?,?,?,?)",
      ).bind(countId,input.companyId,hold.branch_id,hold.warehouse_id,`QSCRAP-${input.command.slice(0,24)}`,input.reason,input.actor.userId,input.actor.userId,now,now,input.holdId));
      effects.push(tx.prepare(
        "INSERT INTO inventory_quality_disposition_events(id,hold_id,count_id,action,actor_id,reviewed_version,reason,created_at) VALUES(?,?,?,'request',?,?,?,?)",
      ).bind(`quality-disposition-${input.command}`,input.holdId,countId,input.actor.userId,input.expectedVersion,input.reason,now));
      effects.push(tx.prepare(
        "UPDATE inventory_quality_holds SET status='disposition_pending',disposition_kind='scrap',disposition_reason=?,disposition_requested_by=?,disposition_count_id=?,disposition_quantity_milli=1000,version=version+1,updated_at=? WHERE id=?",
      ).bind(input.reason,input.actor.userId,countId,now,input.holdId));
    }
    for (const link of manifest) effects.push(tx.prepare(
      "UPDATE attachment_links SET state='bound',bound_at=?,binding_type=?,binding_id=? WHERE id=? AND set_id=? AND state='draft'",
    ).bind(now,bindingType,bindingId,link.linkId,input.setId));
    effects.push(tx.prepare(
      "UPDATE attachment_sets SET state='bound',bound_at=?,bound_command_id=?,updated_at=? WHERE id=? AND company_id=? AND state='draft'",
    ).bind(now,input.command,now,input.setId,input.companyId));
    const eventId=`attachment-bind-${createHash('sha256').update(`${input.command}\0${input.setId}`).digest('hex').slice(0,32)}`;
    effects.push(tx.prepare(
      "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES(?,?,?,?,'set.bound',?,?)",
    ).bind(eventId,input.companyId,input.setId,input.actor.userId,JSON.stringify({bindingType,bindingId,manifest}),now));
    const result: QualityEvidenceSeedReceipt = {id:input.holdId,status,version:input.expectedVersion+1,...(inspection?{}:{countId})};
    return nativeWorkflowCommit(tx,input.actor,input.command,inspection?'quality.hold.inspect':'quality.hold.disposition.scrap',{expectedVersion:input.expectedVersion,setId:input.setId},input.holdId,input.expectedVersion+1,result,effects,{companyId:input.actor.companyId,branchId:hold.branch_id,departmentId:null});
  });
}
