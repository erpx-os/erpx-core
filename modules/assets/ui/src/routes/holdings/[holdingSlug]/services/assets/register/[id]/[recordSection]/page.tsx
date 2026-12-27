import Screen from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/assets/screen";
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {pageError} from '@erpx/work-projection-server/public/page-error';
import {recordSections,defaultRecordSection} from '@erpx/records-ui/lib/record-drawer';
export default async function Page({params,searchParams}:{params:Promise<{holdingSlug:string;id:string;recordSection:string}>;searchParams:Promise<Record<string,string|string[]|undefined>>}) {const p=await params;if(!(recordSections["asset"]??[defaultRecordSection("asset")]).includes(p.recordSection))return pageError(new ApiError(404,"RECORD_SECTION_NOT_FOUND","The requested record section is unavailable."),p.holdingSlug);const props={params:Promise.resolve({...p,...{}}),searchParams:Promise.resolve({...await searchParams,...{"view":"register"},detailKind:"asset",detailId:p.id})} as Parameters<typeof Screen>[0]; return (await Screen(props))??null;}
