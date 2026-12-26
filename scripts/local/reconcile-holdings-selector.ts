const flags=new Set(["--apply","--checksum","--final","--scan"]);

export function selectedHoldingIds(slots:Array<{id:string}>,argv:string[]){
  let option:string|undefined;
  for(const value of argv){
    if(value==="--"||flags.has(value))continue;
    if(!value.startsWith("--holdings=")||option!==undefined)throw new Error("RECONCILIATION_HOLDINGS_INVALID");
    option=value;
  }
  if(option===undefined)return slots.map(slot=>slot.id);
  const ids=option.slice("--holdings=".length).split(",").map(value=>value.trim());
  if(ids.some(id=>!id||/[\s=;]/.test(id))||new Set(ids).size!==ids.length)throw new Error("RECONCILIATION_HOLDINGS_INVALID");
  for(const id of ids)if(!slots.some(slot=>slot.id===id))throw new Error(`RECONCILIATION_HOLDING_UNKNOWN:${id}`);
  return ids;
}
