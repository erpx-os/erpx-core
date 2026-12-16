import 'server-only';
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { randomUUID } from 'node:crypto';
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import {createHospitalityTaxDocuments,type TaxDocumentRepository} from "@erpx/finance-server/application/hospitality-tax-documents";
import type {Invoice,Document,TaxDocumentCommand} from "@erpx/finance-server/domain/hospitality-tax-documents";
export {taxDocumentCommandSchema,type TaxDocumentCommand} from "@erpx/finance-server/domain/hospitality-tax-documents";
function nativeTaxDocuments(){let pending:Promise<SqlDatabase>|undefined;const ready=(actor:WorkContext)=>pending??=holdingResources(actor.holdingId).then(r=>r.write);
 const repository:TaxDocumentRepository={
 invoice:async(actor,invoiceId)=>{const db=await ready(actor);  return nativeFinanceReadFirst<Invoice>('finance_rd_hospitality_tax_invoice_view',[invoiceId,actor.companyId],db);
},
 document:async(invoiceId,documentId)=>nativeFinanceReadFirst<Document>('finance_rd_hospitality_tax_document',[documentId,invoiceId],await pending!),
 documents:async(companyId,invoiceId)=>(await nativeFinanceReadAll<Document>('finance_rd_hospitality_tax_documents',[companyId,invoiceId],await pending!)).results,
 replay:async(actor,key,operation,recordId,command)=>replayCommand(await ready(actor),actor,key,operation,recordId,command),
 commitRecord:async(facts)=>{const {actor,key,operation,command,recordId,invoice,documentId,now,result}=facts;const db=await ready(actor);    return nativeFinanceCommit(db,actor,key,operation,command,recordId,1,result,'collab_hospitality_tax_doc_record',[
      documentId,actor.companyId,invoice.id,invoice.source_type,command.issuer,command.externalReference,command.issuedOn,
      invoice.currency,invoice.total_minor,invoice.tax_minor,command.documentTotalMinor,command.documentTaxMinor,
      actor.userId,command.reason,now,now,
    ],[
      nativeFinanceGuard('finance_guard_hospitality_tax_invoice_current',key,'invoice-current',[invoice.id,actor.companyId,invoice.source_type,invoice.currency,invoice.total_minor,invoice.tax_minor]),
    ]);},
 commitDecision:async(facts)=>{const {actor,key,operation,command,recordId,invoice,doc,next,now,state,result}=facts;const db=await ready(actor);  return nativeFinanceCommit(db,actor,key,operation,command,recordId,next,result,
    command.action==='verify'?'collab_hospitality_tax_doc_decide_verified':'collab_hospitality_tax_doc_decide_voided',
    [state,next,actor.userId,command.action==='void'?command.reason:doc.reason,now,doc.id,actor.companyId,doc.version],[
    nativeFinanceGuard('finance_guard_hospitality_tax_invoice_current',key,'invoice-current',[invoice.id,actor.companyId,invoice.source_type,invoice.currency,invoice.total_minor,invoice.tax_minor]),
    nativeFinanceGuard('finance_guard_hospitality_tax_document_current',key,'document-current',[doc.id,actor.companyId,invoice.id,doc.version,doc.state,invoice.currency,invoice.total_minor,invoice.tax_minor]),
  ]);},
 };return createHospitalityTaxDocuments({repository,ready:async actor=>{await ready(actor);},assertEnabled:async(actor,source)=>assertProductionModuleEnabled(await ready(actor),actor.companyId,source),hasPermission,now:Date.now,id:randomUUID,error:(...args)=>new ApiError(...args)});}
export async function taxDocumentView(actor:WorkContext,invoiceId:string){return nativeTaxDocuments().taxDocumentView(actor,invoiceId);}
export async function frontTaxDocumentView(actor:WorkContext,invoiceId:string,app:'pos'|'pms'){return nativeTaxDocuments().frontTaxDocumentView(actor,invoiceId,app);}
export async function frontTaxDocumentCommand(actor:WorkContext,command:TaxDocumentCommand,key:string,app:'pos'|'pms'){return nativeTaxDocuments().frontTaxDocumentCommand(actor,command,key,app);}
export async function taxDocumentCommand(actor:WorkContext,command:TaxDocumentCommand,key:string){return nativeTaxDocuments().taxDocumentCommand(actor,command,key);}
