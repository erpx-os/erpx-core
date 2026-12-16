import contract from './owner-projection-sources.json' with { type: 'json' };
import {organizationChannelAssignmentSql} from '@erpx/identity-access-server/public/organization-channel-assignment-projection';
function render(template:string,subs:readonly (readonly [string,string])[]){
 let sql=template;
 for(const [name,value] of subs)sql=sql.split(`{${name}}`).join(value);
 return sql;
}
export async function organizationChannelEngagementSql(node:string,user:string){
  return render(contract.organizationChannelEngagement,[['node',node],['user',user],['assignment',await organizationChannelAssignmentSql]]);
}
