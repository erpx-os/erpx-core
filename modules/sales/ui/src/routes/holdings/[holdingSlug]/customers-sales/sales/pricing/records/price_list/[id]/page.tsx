import Screen from '@erpx/platform-workplace/routes/holdings/[holdingSlug]/customers-sales/sales/pricing/_screen';
export default async function Page({params}:{params:Promise<{holdingSlug:string;id:string;recordSection?:string}>}){
 const p=await params;
 return <Screen params={Promise.resolve({holdingSlug:p.holdingSlug})} searchParams={Promise.resolve({})}/>;
}
