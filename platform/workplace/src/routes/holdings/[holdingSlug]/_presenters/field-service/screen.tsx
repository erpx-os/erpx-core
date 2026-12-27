import {requiredNativePartsEntry,requiredNativeServiceCustomerPreparation,NativePartsSetupError} from '@erpx/field-service-ui/public/native-parts-setup';
import {nativeServiceWorkspace,NativeServiceWorkspaceError} from '@erpx/field-service-ui/public/native-workspace';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {ServiceCustomerPreparation} from '@erpx/field-service-ui/components/customer-preparation';
import {hasPermission} from "@erpx/identity-access-ui/lib/permissions";
import {ServicePartsEntryLink} from "@erpx/field-service-ui/components/parts-entry-link";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { currentSession, requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { FieldServiceConsole } from "@erpx/field-service-ui/components/field-service-console";
import { PageContent, Card } from "@erpx/platform-ui/components/foundation";
export const dynamic = "force-dynamic";
export default async function Page({
  params,
}: {
  params: Promise<{ holdingSlug: string }>;
}) {
  const { holdingSlug } = await params,
    a = await requireWorkContext(holdingSlug),
    base = workspaceBase(publicScope(a));
  const context=a.authority && a.iam ? {
    userId:a.userId,holdingId:a.holdingId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,
    branchSlug:a.scope.kind==='holding'?null:a.scope.branchSlug??null,departmentSlug:a.scope.kind==='department'?a.scope.departmentSlug:null,
    assignmentId:a.assignmentId,assignmentVersion:a.authority.assignmentVersion,revision:a.authority.revision,
    role:a.role,assignmentScopeKind:a.assignmentScope,modules:[...a.modules],permissions:[...a.iam.permissions],
  }:undefined;
  const data=await (async()=>await nativeServiceWorkspace((await currentSession()).requestHeaders,holdingSlug,context)??(()=>{throw new ApiError(503,"NATIVE_SERVICE_UNAVAILABLE","The native Service workspace is unavailable.");})())().catch(e=>{
    if(e instanceof NativeServiceWorkspaceError && [401,403,404,409].includes(e.status??0))return pageError(new ApiError(e.status!,e.code,'The Service workspace is unavailable.'),holdingSlug);
    if(e instanceof NativeServiceWorkspaceError)throw e;
    return pageError(e,holdingSlug);
  });
  const stockRole=!a.beta&&!a.departmentId&&hasPermission(a,"inventory.read")&&hasPermission(a,"inventory.prepare"),financeRole=!a.beta&&a.scope.kind==="holding"&&!a.branchId&&!a.departmentId&&hasPermission(a,"finance.read")&&["finance.write","finance.approve"].some(permission=>hasPermission(a,permission));
  const partsSetupAvailable=stockRole||financeRole?await requiredNativePartsEntry((await currentSession()).requestHeaders,holdingSlug,context,stockRole?'stock':'finance').catch(e=>pageError(e instanceof NativePartsSetupError?new ApiError(e.status,e.code,'Service parts preparation is unavailable.'):e,holdingSlug)):false;
  const customers=await requiredNativeServiceCustomerPreparation((await currentSession()).requestHeaders,holdingSlug,context).catch(e=>pageError(e instanceof NativePartsSetupError?new ApiError(e.status,e.code,'Customer preparation is unavailable.'):e,holdingSlug));
  return (
    <PageContent as="div" className="ui-page-content">
      <Link href={canonicalUiHref(`${base}/work`)}>Work</Link>
      <h1>Field service</h1>
      {a.modules.includes("collaboration")&&<Link href={canonicalUiHref(`${base}/field-service/collaboration`)}>Field collaboration</Link>}
      {a.modules.includes("operations")&&<Link href={canonicalUiHref(`${base}/field-service/operations`)}>Field operational exceptions</Link>}
      <p>
        Route customer cases through agreements, dispatch, parts, visit evidence
        and independent billing release.
      </p>
      {partsSetupAvailable&&<ServicePartsEntryLink base={base}/>}
      {(customers.available||data.customers.length===0)&&<ServiceCustomerPreparation base={base} workspaceKey={data.workspaceKey} initial={customers}/>}
      <FieldServiceConsole base={base} data={data} nativeReserve={process.env.ERPX_NATIVE_FIELD_SERVICE_REQUEST_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_ORDER_CREATE_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_AGREEMENT_REVIEW_CONFIG === undefined && process.env.ERPX_NATIVE_FIELD_SERVICE_AGREEMENT_CREATE_CONFIG === undefined ? undefined : {agreementCreate:process.env.ERPX_NATIVE_FIELD_SERVICE_AGREEMENT_CREATE_CONFIG !== undefined,agreementReview:process.env.ERPX_NATIVE_FIELD_SERVICE_AGREEMENT_REVIEW_CONFIG !== undefined,request:process.env.ERPX_NATIVE_FIELD_SERVICE_REQUEST_CONFIG !== undefined,create:process.env.ERPX_NATIVE_FIELD_SERVICE_ORDER_CREATE_CONFIG !== undefined,reserve:false,context}} />
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Service orders</h2>
        {data.orders.map((x) => (
          <Link
            className="ui-record-item"
            key={String(x.id)}
            href={canonicalUiHref(`${base}/field-service/${x.id}`)}
          >
            {String(x.ticket_title)} · {String(x.customer_name)} ·{" "}
            {String(x.status)}
          </Link>
        ))}
        {!data.orders.length && <p>No service orders in this scope.</p>}
      </Card>
    </PageContent>
  );
}
