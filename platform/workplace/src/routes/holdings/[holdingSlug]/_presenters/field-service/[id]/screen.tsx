import {AttachmentFeatureProvider} from '@erpx/files-ui/components/attachment-feature-context';
import {nativeFieldFamilyVisible} from '../../../../../../lib/native-field-family';
import {serviceDetailRouteId} from '@erpx/field-service-ui/lib/workspace';
import {nativeServiceDetail,NativeServiceWorkspaceError} from '@erpx/field-service-ui/public/native-workspace';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { currentSession, requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { FieldServiceConsole } from "@erpx/records-ui/components/loaders/modules--field-service-console";
import { RecordDocumentPanel } from "@erpx/records-ui/components/loaders/attachments--record-document-panel";
import { minorToDecimal } from "@erpx/finance-ui/lib/finance-money";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { PageContent, Card } from "@erpx/platform-ui/components/foundation";
export const dynamic = "force-dynamic";
export default async function Page({
  params,
}: {
  params: Promise<{ holdingSlug: string; id: string }>;
}) {
  const { holdingSlug, id: routeId } = await params,
    id = serviceDetailRouteId(routeId),
    a = await requireWorkContext(holdingSlug),
    base = workspaceBase(publicScope(a));
  const context=a.authority && a.iam ? {
    userId:a.userId,holdingId:a.holdingId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,
    branchSlug:a.scope.kind==='holding'?null:a.scope.branchSlug??null,departmentSlug:a.scope.kind==='department'?a.scope.departmentSlug:null,
    assignmentId:a.assignmentId,assignmentVersion:a.authority.assignmentVersion,revision:a.authority.revision,
    role:a.role,assignmentScopeKind:a.assignmentScope,modules:[...a.modules],permissions:[...a.iam.permissions],
  }:undefined;
  const data=await (async()=>await nativeServiceDetail((await currentSession()).requestHeaders,holdingSlug,id,context)??(()=>{throw new ApiError(503,"NATIVE_SERVICE_UNAVAILABLE","The native Service workspace is unavailable.");})())().catch(e=>{
    if(e instanceof NativeServiceWorkspaceError && [401,403,404,409].includes(e.status??0))return pageError(new ApiError(e.status!,e.code,'The Service order is unavailable.'),holdingSlug);
    if(e instanceof NativeServiceWorkspaceError)throw e;
    return pageError(e,holdingSlug);
  });
  const x=data.order;
  const nativeFiles=nativeFieldFamilyVisible(holdingSlug,a.holdingId,((await currentSession()).requestHeaders).get('host'));
  const panel=(<RecordDocumentPanel appearance="standard"
        base={base}
        targetType="field_service_visit"
        targetId={String(x.id)}
        expectedTargetVersion={Number(x.version)}
        editable={data.canEditVisitFiles??data.canWrite}
        title="Field visit files"
        purposes={[
          {key:"site_photo",label:"Site photo",description:"Attach arrival, site-condition, or completed-work photos."},
          {key:"technician_report",label:"Technician report",description:"Attach the technician's service report or checklist."},
          {key:"signed_job_sheet",label:"Signed job sheet",description:"Attach the customer-confirmed or signed job sheet."},
          {key:"exception_evidence",label:"Exception evidence",description:"Attach evidence supporting an access, safety, scope, or service exception."},
        ]}
      />);
  return (
    <PageContent as="div" className="ui-page-content">
      <Link href={canonicalUiHref(`${base}/field-service`)}>Field service</Link>
      <h1>{String(x.ticket_title)}</h1>
      <p>
        {String(x.customer_name)} · {String(x.site)} · {String(x.status)} ·
        technician {String(x.technician_name ?? x.technician_id)}
      </p>
      <FieldServiceConsole base={base} detail={data} nativeReserve={process.env.ERPX_NATIVE_FIELD_SERVICE_RESERVE_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_ISSUE_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_COMPLETION_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_RECOVERY_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_CANCEL_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_BILLING_CONFIG === undefined ? undefined : {billing:process.env.ERPX_NATIVE_FIELD_SERVICE_BILLING_CONFIG !== undefined,cancel:process.env.ERPX_NATIVE_FIELD_SERVICE_CANCEL_CONFIG !== undefined,visitRecovery:process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_RECOVERY_CONFIG !== undefined,visitCompletion:process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_COMPLETION_CONFIG !== undefined,visit:process.env.ERPX_NATIVE_FIELD_SERVICE_VISIT_CONFIG !== undefined,reserve:process.env.ERPX_NATIVE_FIELD_SERVICE_RESERVE_CONFIG !== undefined,issue:process.env.ERPX_NATIVE_FIELD_SERVICE_ISSUE_CONFIG !== undefined,context}} />
      {nativeFiles?<AttachmentFeatureProvider mode="enabled">{panel}</AttachmentFeatureProvider>:panel}
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Parts</h2>
        {data.parts.map((p) => (
          <p key={String(p.id)}>
            {String(p.sku)} · reserved {minorToDecimal(Number(p.quantity_milli),3)} · issued{" "}
            {minorToDecimal(Number(p.consumed_milli),3)} · released {minorToDecimal(Number(p.released_milli),3)}
          </p>
        ))}
        {!data.parts.length && <p>No reserved parts.</p>}
      </Card>
      {data.consumptions.length>0 && <Card as="section" appearance="standard" className="ui-panel"><h2>Issued spare costs</h2>
        {data.consumptions.map(cost => <p key={String(cost.id)}>{String(cost.product_name)} · {minorToDecimal(Number(cost.quantity_milli),3)} · {String(cost.currency)} {minorToDecimal(Number(cost.value_minor))} · {String(cost.journal_status)}
          {hasPermission(a,"finance.read") && <> · <Link href={canonicalUiHref(`${base}/finance/journals/${cost.journal_id}`)}>Review accounting</Link></>}
        </p>)}
      </Card>}
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Immutable visit history</h2>
        {data.history.map((e) => (
          <p key={String(e.id)}>
            Version {String(e.version)} · {String(e.action)} ·{" "}
            {String(e.reason)}
          </p>
        ))}
      </Card>
      {data.billing && (
        <Card as="section" appearance="standard" className="ui-panel">
          <h2>Billing release</h2>
          <p>
            {String(data.billing.currency)} {minorToDecimal(Number(data.billing.amount_minor))}{" "}
            · {String(data.billing.status)}
          </p>
          {data.billing.invoice_id&&hasPermission(a,"finance.read")&&<Link href={canonicalUiHref(`${base}/finance/invoices/${data.billing.invoice_id}`)}>Review the source invoice</Link>}
        </Card>
      )}
    </PageContent>
  );
}
