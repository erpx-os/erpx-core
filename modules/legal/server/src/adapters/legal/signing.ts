import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {access,guards} from "@erpx/legal-server/adapters/legal/access";
import {createLegalSigningApplication,type LegalEnvelopeView} from "@erpx/legal-server/application/signing";
import { legalSigningReferences } from '@erpx/collaboration-server/public/native/native-legal-signing-references';
import {nativeLegalGuard,nativeLegalReadFirst} from '../native-legal-read';
function application(db:SqlDatabase,a:WorkContext){const native=legalSigningReferences(db,a.companyId,a.userId);return createLegalSigningApplication({access:(id,p)=>access(db,a,id,p),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},error:(status,code,message)=>new ApiError(status,code,message),repository:{
 envelope:(envelopeId,itemId)=>nativeLegalReadFirst<LegalEnvelopeView>('legal_rd_signing_envelope',[envelopeId,itemId,a.userId],db),
 replay:(key,operation,id,input)=>replayCommand(db,a,key,operation,id,input),
 view:async (item,e,key,x,times,eventId)=>nativeLegalCommandCommit(db,a,key,"legal.signing.view",x,item.id,item.version+1,{id:item.id,version:item.version+1,state:item.state},[
 ...guards(db,a,item.id,item.version,key,false),nativeLegalGuard('legal_guard_signing_envelope',key,"legal-envelope",[e.id,times.envelope],db),
 await native.signerView({ viewed: times.viewed, envelopeId: e.id }),
 await native.itemStateAdvance({ state: item.state, updated: times.updated, itemId: item.id }),
 await native.event({ id: eventId, action: "signing.view", note: e.document_hash, version: item.version+1, identifier: item.id, now: times.event }),
 ]),}});}
export function sendEnvelope(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).sendEnvelope(raw,key);}
export function signingAction(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).signingAction(raw,key);}
