import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {planIdentityStatement} from './native-control-read-plan';
export function createFlowRoutingSourceRepository(database:SqlDatabase){return {readReadFlowMembers(companyId:string,now:number,now2:number){return planIdentityStatement(database,'pc_flow_routing_members',[companyId,now,now2]).all<{user_id:string;name:string}>();}};}
