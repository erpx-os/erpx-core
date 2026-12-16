import type {ApprovalInstance} from '@erpx/workflow-server/public/approvals';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {LegalItem} from "@erpx/legal-server/domain/model";
import type {LegalRows} from "@erpx/legal-server/application/service";

/** Native Legal owns every approval write. The retained TS application is read-only. */
type LegalApprovalReadRepository={
routeSteps(facts:{instanceId:string;}):Promise<LegalRows<Record<string, unknown>>>;
decisionHistory(facts:{id:string;companyId:string;}):Promise<LegalRows<Record<string, unknown>>>;
currentApproval(id:string,companyId:string):Promise<ApprovalInstance|null>;
};

export function createLegalApprovalReadApplication(ports:{actor:WorkContext;repository:LegalApprovalReadRepository;hash(value:string):string;access(id:string,permission?:string):Promise<LegalItem>;error(status:number,code:string,message:string):Error}){const a=ports.actor;
function approvalDigest(
  item: LegalItem,
  documentId: string,
  checksum: string,
  signers: string[],
) {
  const { version: _version, updated_at: _updated, ...source } = item;
  void _version;
  void _updated;
  return ports.hash(JSON.stringify({ source, documentId, checksum, signers }));
}
async function legalApprovalView(
  id: string,
) {
  await ports.access(id);
  const instance = await ports.repository.currentApproval(id,a.companyId);
  return {
    instance,
    steps: instance
      ? (
          await ports.repository.routeSteps({instanceId:instance.id})
        ).results
      : [],
    history: (
      await ports.repository.decisionHistory({id:id,companyId:a.companyId})
    ).results,
  };
}
return {approvalDigest,legalApprovalView};}
