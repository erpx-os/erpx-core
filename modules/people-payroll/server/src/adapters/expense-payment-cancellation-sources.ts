import 'server-only';
import contract from './expense-payment-cancellation-sources.json' with { type: 'json' };
import {hospitalityOwnerProjectionSources as identitySources} from '@erpx/identity-access-server/public/hospitality-owner-projection-sources';
import {hospitalityOwnerProjectionSources as workflowSources} from '@erpx/workflow-server/public/hospitality-owner-projection-sources';
import {recordAttachmentVersionSteps} from '@erpx/files-server/public/record-version-receipts';
function render(template:string,subs:readonly (readonly [string,string])[]){
 let sql=template;
 for(const [name,value] of subs)sql=sql.split(`{${name}}`).join(value);
 return sql;
}
/** Exact native closure, including later authorized Files-only revisions. This
 * query grants no record visibility and is used only inside owner readers. */
export const expensePaymentCancellations=render(contract.expensePaymentCancellations,[['steps',recordAttachmentVersionSteps]]);
/** Current Treasury permission/scope and original independence, correlated to
 * one owner Expense row. The two bind arguments are assignmentId and userId. */
export async function expensePaymentTreasurySql(alias:'x'|'e'){
 if(alias!=='x'&&alias!=='e')throw Error('EXPENSE_OWNER_ALIAS_REQUIRED');
 const [assignments,workflow]=await Promise.all([identitySources.assignments(),workflowSources()]);
 return render(contract.expensePaymentTreasury,[['alias',alias],['assignments',assignments],['instances',workflow.approval_instances],['steps',workflow.approval_steps]]);
}
