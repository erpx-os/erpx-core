import { createHash } from "node:crypto";
import { chmod,mkdir,mkdtemp,readFile,rm,utimes,writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "node:net";
import sharp from "sharp";
import { describe,expect,it } from "vitest";
import { attachmentScannerReadiness,scanAttachmentBytes } from "@erpx/files-server/public/attachments/scanner";
import { detectedAttachmentMediaType,sanitizedAttachmentPreview } from "@erpx/files-server/public/attachments/preview";
import { ATTACHMENT_UPLOAD_MAX_BYTES,readBoundedUploadBody } from "@erpx/files-server/public/attachments/upload";
import { validMessagingSignature } from "@erpx/collaboration-server/public/messaging-files";

const repository=process.cwd();
const scannerSocket=process.env.ERPX_CLAMD_SOCKET??join(repository,".scratch/dev/clamav/clamd.sock");
const clamscanBin=process.env.ERPX_CLAMSCAN_BIN??"/opt/homebrew/bin/clamscan";
const scannerDatabase=process.env.ERPX_CLAMAV_DATABASE_DIR??join(repository,".scratch/dev/clamav/db");
const heifConverter=process.env.ERPX_HEIF_CONVERT??"/opt/homebrew/opt/libheif/bin/heif-convert";

async function ownedHeicFixture(){
  const directory=join(repository,"fixtures/files/attachment-formats"),manifest=JSON.parse(await readFile(join(directory,"manifest.json"),"utf8"));
  const source=new Uint8Array(await readFile(join(directory,"rotated-non-square.heic")));
  expect(source.byteLength).toBeLessThan(64*1024);
  expect(source.byteLength).toBe(manifest.files["rotated-non-square.heic"].bytes);
  expect(createHash("sha256").update(source).digest("hex")).toBe(manifest.files["rotated-non-square.heic"].sha256);
  return source;
}

describe("real attachment scanner",()=>{
  const environment={...process.env,ERPX_ATTACHMENTS_V2:"true",ERPX_CLAMAV_PROVIDER:process.env.ERPX_CLAMAV_PROVIDER||"clamscan",ERPX_CLAMSCAN_BIN:clamscanBin,ERPX_CLAMD_SOCKET:scannerSocket,ERPX_CLAMAV_DATABASE_DIR:scannerDatabase};

  it("reports current ClamAV readiness and distinguishes clean bytes from EICAR",async()=>{
    const readiness=await attachmentScannerReadiness(environment);
    expect(readiness).toMatchObject({enabled:true,ready:true,error:null});
    expect(readiness.engine).toMatch(/ClamAV/i);
    expect(Number.isSafeInteger(readiness.definitionUpdatedAt)).toBe(true);
    await expect(scanAttachmentBytes(new TextEncoder().encode("clean ERPX attachment"),environment)).resolves.toMatchObject({clean:true,signature:null});
    const eicar=["X5O!P%@AP[4\\PZX54(P^)","7CC)7}$EICAR-STANDARD-","ANTIVIRUS-TEST-FILE!$H+H*"] .join("");
    await expect(scanAttachmentBytes(new TextEncoder().encode(eicar),environment)).resolves.toMatchObject({clean:false,signature:expect.stringMatching(/Eicar/i)});
  });

  it("fails closed when clamd is unavailable or its signatures are stale",async()=>{
    await expect(attachmentScannerReadiness({...environment,ERPX_CLAMAV_PROVIDER:"clamd",ERPX_CLAMD_SOCKET:join(repository,".scratch/dev/clamav/missing.sock")}))
      .resolves.toMatchObject({enabled:true,ready:false});
    const directory=await mkdtemp(join(tmpdir(),"erpx-stale-clamav-"));
    const socket=join(directory,"clamd.sock"),database=join(directory,"db");
    await mkdir(database);
    const server=createServer(connection=>connection.on("data",chunk=>{
      const command=chunk.toString("utf8");
      if(command.startsWith("zPING"))connection.write("PONG\0");
      else if(command.startsWith("zVERSION"))connection.write("ClamAV test/1.0\0");
    }));
    try{
      const definition=join(database,"daily.cvd"),old=new Date(Date.now()-2*24*60*60_000);
      await writeFile(definition,`ClamAV-VDB:synthetic:27001:${Math.floor(old.getTime()/1000)}\n`);await utimes(definition,old,old);
      await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(socket,resolve);});
      await expect(attachmentScannerReadiness({...environment,ERPX_CLAMAV_PROVIDER:"clamd",ERPX_CLAMD_SOCKET:socket,ERPX_CLAMAV_DATABASE_DIR:database,ERPX_CLAMAV_MAX_DEFINITION_AGE_MS:"60000"}))
        .resolves.toMatchObject({enabled:true,ready:false,error:"CLAMAV_DEFINITIONS_STALE"});
    }finally{
      await new Promise<void>(resolve=>server.close(()=>resolve()));
      await rm(directory,{recursive:true,force:true});
    }
  });
});

describe("HEIC preview sanitization",()=>{
  it("decodes a real rotated non-square HEIC and strips source metadata",async()=>{
    const prior=process.env.ERPX_HEIF_CONVERT;
    try{
      const source=await ownedHeicFixture();
      const original=await sharp(source).metadata();
      expect(original.exif?.includes(Buffer.from("private metadata"))).toBe(true);
      expect(detectedAttachmentMediaType(source,"application/octet-stream")).toBe("image/heic");
      expect(validMessagingSignature("image/heic",source)).toBe(true);
      process.env.ERPX_HEIF_CONVERT=heifConverter;
      const preview=await sanitizedAttachmentPreview(source,"image/heic");
      expect(preview?.mediaType).toBe("image/webp");
      const metadata=await sharp(preview!.bytes).metadata();
      expect(metadata.width).toBe(40);
      expect(metadata.height).toBe(80);
      expect(metadata.space).toBe("srgb");
      expect(metadata.exif).toBeUndefined();
      expect(metadata.iptc).toBeUndefined();
      expect(metadata.xmp).toBeUndefined();
    }finally{
      if(prior===undefined)delete process.env.ERPX_HEIF_CONVERT;else process.env.ERPX_HEIF_CONVERT=prior;
    }
  });
});

describe("bounded upload reader",()=>{
  it("cancels an oversized stream without calling Request.arrayBuffer",async()=>{
    let cancelReason:unknown=null,emitted=0;
    const body=new ReadableStream<Uint8Array>({
      pull(controller){
        emitted+=1;
        controller.enqueue(new Uint8Array(emitted===1?ATTACHMENT_UPLOAD_MAX_BYTES:1));
      },
      cancel(reason){cancelReason=reason;},
    });
    const request=new Request("http://erpx.test/upload",{method:"PUT",headers:{"content-length":String(ATTACHMENT_UPLOAD_MAX_BYTES)},body,duplex:"half"} as RequestInit&{duplex:"half"});
    Object.defineProperty(request,"arrayBuffer",{value:()=>{throw new Error("arrayBuffer must not be used");}});
    await expect(readBoundedUploadBody(request,ATTACHMENT_UPLOAD_MAX_BYTES)).rejects.toMatchObject({status:422,code:"UPLOAD_SIZE"});
    expect(emitted).toBe(2);
    expect(cancelReason).toBe("UPLOAD_SIZE");
  });
});

describe("fail-closed scanner protocol",()=>{
  it("times out a clamd scan that accepts INSTREAM but never returns a result",async()=>{
    const directory=await mkdtemp(join(tmpdir(),"erpx-clamd-timeout-")),socket=join(directory,"clamd.sock"),database=join(directory,"db");
    await mkdir(database);
    await writeFile(join(database,"daily.cvd"),`ClamAV-VDB:synthetic:27001:${Math.floor(Date.now()/1000)}\n`);
    const server=createServer(connection=>connection.on("data",chunk=>{
      const command=chunk.toString("utf8");
      if(command.startsWith("zPING"))connection.write("PONG\0");
      else if(command.startsWith("zVERSION"))connection.write("ClamAV test/1.0\0");
      // INSTREAM deliberately remains open and silent.
    }));
    try{
      await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(socket,resolve);});
      const environment={...process.env,ERPX_ATTACHMENTS_V2:"true",ERPX_CLAMAV_PROVIDER:"clamd",ERPX_CLAMD_SOCKET:socket,ERPX_CLAMAV_DATABASE_DIR:database,ERPX_CLAMD_SCAN_TIMEOUT_MS:"50"};
      await expect(scanAttachmentBytes(new TextEncoder().encode("bounded timeout fixture"),environment)).rejects.toThrow("CLAMD_SCAN_TIMEOUT");
    }finally{
      await new Promise<void>(resolve=>server.close(()=>resolve()));
      await rm(directory,{recursive:true,force:true});
    }
  });
});

describe("clamscan provider scanner protocol",()=>{
  const dailyHeader=(seconds:number)=>`ClamAV-VDB:synthetic:27001:${seconds}\n`;
  const clamscanStub=[
    "#!/bin/sh",
    "dir=$(dirname \"$0\")",
    "mode=$(cat \"$dir/mode\")",
    "target=\"$dir/argv-scan\"",
    "for arg in \"$@\"; do if [ \"$arg\" = \"--version\" ]; then target=\"$dir/argv-version\"; fi; done",
    "printf '%s\\n' \"$@\" > \"$target\"",
    "for arg in \"$@\"; do",
    "  if [ \"$arg\" = \"--version\" ]; then",
    "    case \"$mode\" in",
    "      version-timeout) exec sleep 5 ;;",
    "      version-bad-format) printf 'ClamAV nightly\\n' ;;",
    "      version-no-newline) printf 'ClamAV 1.5.4/27001/20260101000000' ;;",
    "      version-two-lines) printf 'ClamAV 1.5.4/27001/20260101000000\\nextra\\n' ;;",
    "      version-stderr) printf 'ClamAV 1.5.4/27001/20260101000000\\n'; printf 'warn\\n' >&2 ;;",
    "      version-exit2) printf 'ClamAV 1.5.4/27001/20260101000000\\n'; exit 2 ;;",
    "      version-overflow) printf '%5000s' '' | tr ' ' x; printf '\\n' ;;",
    "      *) printf 'ClamAV 1.5.4/27001/20260101000000\\n' ;;",
    "    esac",
    "    exit 0",
    "  fi",
    "done",
    "cat > \"$dir/stdin\"",
    "printf 'x\\n' >> \"$dir/scan-count\"",
    "case \"$mode\" in",
    "  scan-timeout) exec sleep 5 ;;",
    "  rotate-definition) printf 'ClamAV-VDB:synthetic:27001:%s\\n' \"$(date +%s)\" > \"$dir/db/daily.cvd\"; printf 'stdin: OK\\n' ;;",
    "  infected) printf 'stdin: Synthetic.TestSignature FOUND\\n'; exit 1 ;;",
    "  limits-found) printf 'stdin: Heuristics.Limits.Exceeded.MaxFiles FOUND\\n'; exit 1 ;;",
    "  sig-ok) printf 'stdin: OK FOUND\\n'; exit 1 ;;",
    "  sig-untrimmed) printf 'stdin:  Synthetic.TestSignature  FOUND\\n'; exit 1 ;;",
    "  found-no-newline) printf 'stdin: Synthetic.TestSignature FOUND'; exit 1 ;;",
    "  clean-wrong-prefix) printf '<stdin>: OK\\n' ;;",
    "  clean-no-newline) printf 'stdin: OK' ;;",
    "  clean-extra-line) printf 'stdin: OK\\nextra\\n' ;;",
    "  exit2) exit 2 ;;",
    "  stderr) printf 'stdin: OK\\n'; printf 'warn\\n' >&2 ;;",
    "  scan-overflow) printf '%5000s' '' | tr ' ' x; printf '\\n' ;;",
    "  stderr-overflow) printf '%5000s' '' | tr ' ' x >&2 ;;",
    "  *) printf 'stdin: OK\\n' ;;",
    "esac",
  ].join("\n")+"\n";
  async function clamscanFixture(mode:string,header:string|null=dailyHeader(Math.floor(Date.now()/1000))){
    const directory=await mkdtemp(join(tmpdir(),"erpx-clamscan-")),bin=join(directory,"clamscan"),database=join(directory,"db");
    await mkdir(database);
    if(header!==null)await writeFile(join(database,"daily.cvd"),header);
    await writeFile(join(directory,"mode"),mode);
    await writeFile(bin,clamscanStub);
    await chmod(bin,0o755);
    const environment:NodeJS.ProcessEnv={...process.env,ERPX_ATTACHMENTS_V2:"true",ERPX_CLAMAV_PROVIDER:"clamscan",ERPX_CLAMSCAN_BIN:bin,ERPX_CLAMAV_DATABASE_DIR:database,ERPX_CLAMAV_MAX_DEFINITION_AGE_MS:"60000"};
    for(const key of ["ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS","ERPX_CLAMSCAN_SCAN_TIMEOUT_MS","ERPX_CLAMD_COMMAND_TIMEOUT_MS","ERPX_CLAMD_SCAN_TIMEOUT_MS","ERPX_CLAMD_SOCKET"])delete (environment as Record<string,string|undefined>)[key];
    return {directory,database,bin,environment,setMode:async(next:string)=>{await writeFile(join(directory,"mode"),next);}};
  }
  const cleanup=async(directory:string)=>{await rm(directory,{recursive:true,force:true});};
  const payload=()=>new TextEncoder().encode("synthetic scanner payload");

  it("returns clean and infected verdicts only for exact clamscan responses",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      const readiness=await attachmentScannerReadiness(fixture.environment);
      expect(readiness).toMatchObject({enabled:true,ready:true,engine:"ClamAV 1.5.4/27001/20260101000000",error:null});
      expect(await readFile(join(fixture.directory,"argv-version"),"utf8")).toBe(["-d",fixture.database,"--version",""].join("\n"));
      await expect(scanAttachmentBytes(payload(),fixture.environment)).resolves.toMatchObject({clean:true,signature:null,engine:readiness.engine,definitionUpdatedAt:readiness.definitionUpdatedAt});
      expect(await readFile(join(fixture.directory,"stdin"),"utf8")).toBe("synthetic scanner payload");
      expect(await readFile(join(fixture.directory,"argv-scan"),"utf8")).toBe(["-d",fixture.database,"--no-summary","--official-db-only=yes","--alert-exceeds-max=yes","--max-scantime=60000",`--max-scansize=${10*1024*1024}`,`--max-filesize=${10*1024*1024}`,"--max-recursion=2","--max-files=100","-",""].join("\n"));
      await fixture.setMode("infected");
      await expect(scanAttachmentBytes(payload(),fixture.environment)).resolves.toMatchObject({clean:false,signature:"Synthetic.TestSignature"});
    }finally{await cleanup(fixture.directory);}
  });

  it("fails closed on malformed scan responses",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      for(const mode of ["clean-wrong-prefix","clean-no-newline","clean-extra-line","found-no-newline","sig-ok","sig-untrimmed","exit2","stderr"]){
        await fixture.setMode(mode);
        await expect(scanAttachmentBytes(payload(),fixture.environment)).rejects.toThrow("CLAMSCAN_SCAN_RESPONSE");
      }
    }finally{await cleanup(fixture.directory);}
  });

  it("fails closed on malformed version responses and a missing binary",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      for(const mode of ["version-bad-format","version-no-newline","version-two-lines","version-stderr","version-exit2"]){
        await fixture.setMode(mode);
        await expect(attachmentScannerReadiness(fixture.environment)).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_VERSION_INVALID"});
      }
      await fixture.setMode("version-overflow");
      await expect(attachmentScannerReadiness(fixture.environment)).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_OUTPUT_LIMIT"});
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMSCAN_BIN:join(fixture.directory,"missing-clamscan")})).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_UNAVAILABLE"});
    }finally{await cleanup(fixture.directory);}
  });

  it("times out clamscan version and scan commands via clamscan or legacy timeout keys",async()=>{
    const fixture=await clamscanFixture("scan-timeout");
    try{
      await expect(scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"50"})).rejects.toThrow("CLAMSCAN_SCAN_TIMEOUT");
      const legacy:NodeJS.ProcessEnv={...fixture.environment,ERPX_CLAMD_SCAN_TIMEOUT_MS:"50"};
      delete legacy.ERPX_CLAMSCAN_SCAN_TIMEOUT_MS;
      await expect(scanAttachmentBytes(payload(),legacy)).rejects.toThrow("CLAMSCAN_SCAN_TIMEOUT");
      await expect(scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"1"})).rejects.toThrow("CLAMSCAN_CONFIGURATION");
      await fixture.setMode("version-timeout");
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS:"50"})).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_COMMAND_TIMEOUT"});
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS:"1"})).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_CONFIGURATION"});
    }finally{await cleanup(fixture.directory);}
  });

  it("deadlines a scan queued behind another scan without spawning it",async()=>{
    const fixture=await clamscanFixture("scan-timeout");
    try{
      const first=scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"200"});
      const firstOutcome=first.then(()=>null,(error:Error)=>error);
      let scans=0;
      for(let attempt=0;attempt<200&&scans===0;attempt++){
        try{scans=(await readFile(join(fixture.directory,"scan-count"),"utf8")).split("\n").filter(Boolean).length;}catch{await new Promise(resolve=>setTimeout(resolve,10));}
      }
      expect(scans).toBe(1);
      await expect(scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"50"})).rejects.toThrow("CLAMSCAN_SCAN_TIMEOUT");
      await expect(firstOutcome).resolves.toMatchObject({message:"CLAMSCAN_SCAN_TIMEOUT"});
      expect((await readFile(join(fixture.directory,"scan-count"),"utf8")).split("\n").filter(Boolean)).toHaveLength(1);
    }finally{await cleanup(fixture.directory);}
  });

  it("fails closed when the definition rotates during a clamscan scan",async()=>{
    const fixture=await clamscanFixture("rotate-definition",dailyHeader(Math.floor(Date.now()/1000)-30));
    try{
      await expect(scanAttachmentBytes(payload(),fixture.environment)).rejects.toThrow("CLAMSCAN_SCAN_RESPONSE");
    }finally{await cleanup(fixture.directory);}
  });

  it("prefers a configured clamd socket over the clamscan binary when provider is unset",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      const socketFirst:NodeJS.ProcessEnv={...fixture.environment,ERPX_CLAMD_SOCKET:join(fixture.directory,"missing.sock")};
      delete socketFirst.ERPX_CLAMAV_PROVIDER;
      const readiness=await attachmentScannerReadiness(socketFirst);
      expect(readiness).toMatchObject({enabled:true,ready:false});
      expect(readiness.error).toMatch(/ENOENT/);
      await expect(readFile(join(fixture.directory,"argv-version"),"utf8")).rejects.toMatchObject({code:"ENOENT"});
    }finally{await cleanup(fixture.directory);}
  });

  it("enforces scan size and output limits without treating limits as a verdict",async()=>{
    const fixture=await clamscanFixture("limits-found");
    try{
      await fixture.setMode("clean");
      await expect(scanAttachmentBytes(new Uint8Array(10*1024*1024),fixture.environment)).resolves.toMatchObject({clean:true,signature:null});
      expect((await readFile(join(fixture.directory,"stdin"))).byteLength).toBe(10*1024*1024);
      await fixture.setMode("limits-found");
      await expect(scanAttachmentBytes(new Uint8Array(0),fixture.environment)).rejects.toThrow("CLAMSCAN_STREAM_LIMIT");
      await expect(scanAttachmentBytes(new Uint8Array(10*1024*1024+1),fixture.environment)).rejects.toThrow("CLAMSCAN_STREAM_LIMIT");
      await expect(scanAttachmentBytes(payload(),fixture.environment)).rejects.toThrow("CLAMSCAN_SCAN_RESPONSE");
      await fixture.setMode("scan-overflow");
      await expect(scanAttachmentBytes(payload(),fixture.environment)).rejects.toThrow("CLAMSCAN_OUTPUT_LIMIT");
      await fixture.setMode("stderr-overflow");
      await expect(scanAttachmentBytes(payload(),fixture.environment)).rejects.toThrow("CLAMSCAN_OUTPUT_LIMIT");
    }finally{await cleanup(fixture.directory);}
  });

  it("reports missing, invalid, stale and future definition headers",async()=>{
    const nowSeconds=Math.floor(Date.now()/1000);
    const cases:[string|null,string][]=[[null,"CLAMAV_DEFINITIONS_MISSING"],["not-a-definition\n","CLAMAV_DEFINITIONS_INVALID"],[`ClamAV-VDB:synthetic:27001x:${nowSeconds}\n`,"CLAMAV_DEFINITIONS_INVALID"],["ClamAV-VDB:synthetic:27001:not-a-token\n","CLAMAV_DEFINITIONS_INVALID"],["ClamAV-VDB:synthetic:27001:0\n","CLAMAV_DEFINITIONS_INVALID"],[`ClamAV-VDB:synthetic:99999:${nowSeconds}\n`,"CLAMSCAN_VERSION_INVALID"],[dailyHeader(nowSeconds-3600),"CLAMAV_DEFINITIONS_STALE"],[dailyHeader(nowSeconds+3600),"CLAMAV_DEFINITIONS_FUTURE"]];
    for(const [header,error] of cases){
      const fixture=await clamscanFixture("clean",header);
      try{
        await expect(attachmentScannerReadiness(fixture.environment)).resolves.toMatchObject({enabled:true,ready:false,error});
      }finally{await cleanup(fixture.directory);}
    }
  });

  it("fails closed on invalid provider and non-absolute clamscan configuration",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMAV_PROVIDER:"bogus"})).resolves.toMatchObject({enabled:true,ready:false,error:"ERPX_CLAMAV_PROVIDER_INVALID"});
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMSCAN_BIN:"relative/clamscan"})).resolves.toMatchObject({enabled:true,ready:false,error:"ERPX_CLAMSCAN_BIN_REQUIRED"});
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMAV_DATABASE_DIR:"relative/db"})).resolves.toMatchObject({enabled:true,ready:false,error:"ERPX_CLAMAV_DATABASE_DIR_REQUIRED"});
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMAV_MAX_DEFINITION_AGE_MS:"1"})).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_CONFIGURATION"});
      const implicit={...fixture.environment};
      delete implicit.ERPX_CLAMAV_PROVIDER;delete implicit.ERPX_CLAMD_SOCKET;
      await expect(attachmentScannerReadiness(implicit)).resolves.toMatchObject({enabled:true,ready:true,error:null});
    }finally{await cleanup(fixture.directory);}
  });

  it("honors an explicit clamscan provider over a configured socket",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      const explicit={...fixture.environment,ERPX_CLAMD_SOCKET:join(fixture.directory,"missing.sock")};
      await expect(attachmentScannerReadiness(explicit)).resolves.toMatchObject({enabled:true,ready:true,engine:"ClamAV 1.5.4/27001/20260101000000",error:null});
      expect(await readFile(join(fixture.directory,"argv-version"),"utf8")).toBe(["-d",fixture.database,"--version",""].join("\n"));
    }finally{await cleanup(fixture.directory);}
  });

  it("honors an explicit clamd provider over the clamscan binary",async()=>{
    const fixture=await clamscanFixture("clean");
    try{
      const readiness=await attachmentScannerReadiness({...fixture.environment,ERPX_CLAMAV_PROVIDER:"clamd",ERPX_CLAMD_SOCKET:join(fixture.directory,"missing.sock")});
      expect(readiness).toMatchObject({enabled:true,ready:false});
      expect(readiness.error).toMatch(/ENOENT/);
      await expect(readFile(join(fixture.directory,"argv-version"),"utf8")).rejects.toMatchObject({code:"ENOENT"});
    }finally{await cleanup(fixture.directory);}
  });

  it("applies the legacy clamd command timeout to clamscan version checks and rejects non-numeric timeouts",async()=>{
    const fixture=await clamscanFixture("version-timeout");
    try{
      const legacyVersion:NodeJS.ProcessEnv={...fixture.environment,ERPX_CLAMD_COMMAND_TIMEOUT_MS:"50"};
      delete legacyVersion.ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS;
      await expect(attachmentScannerReadiness(legacyVersion)).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_COMMAND_TIMEOUT"});
      await fixture.setMode("clean");
      await expect(attachmentScannerReadiness({...fixture.environment,ERPX_CLAMSCAN_COMMAND_TIMEOUT_MS:"abc"})).resolves.toMatchObject({enabled:true,ready:false,error:"CLAMSCAN_CONFIGURATION"});
      await expect(scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"abc"})).rejects.toThrow("CLAMSCAN_CONFIGURATION");
      await expect(scanAttachmentBytes(payload(),{...fixture.environment,ERPX_CLAMSCAN_SCAN_TIMEOUT_MS:"30001"})).rejects.toThrow("CLAMSCAN_CONFIGURATION");
    }finally{await cleanup(fixture.directory);}
  });
});

describe("attachment media detection",()=>{
  it("rejects malformed files and conflicting appended containers",async()=>{
    const append=(left:Uint8Array,right:Uint8Array)=>{const value=new Uint8Array(left.byteLength+right.byteLength);value.set(left);value.set(right,left.byteLength);return value;};
    const zipTail=new Uint8Array([0x50,0x4b,0x05,0x06,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]);
    const pdf=new TextEncoder().encode("%PDF-1.7\n1 0 obj<<>>endobj\nstartxref\n0\n%%EOF\n");
    expect(detectedAttachmentMediaType(pdf,"application/pdf")).toBe("application/pdf");
    expect(detectedAttachmentMediaType(append(pdf,zipTail),"application/pdf")).toBeNull();
    const pngBytes=new Uint8Array(await sharp({create:{width:2,height:2,channels:3,background:"red"}}).png().toBuffer());
    const jpegBytes=new Uint8Array(await sharp({create:{width:2,height:2,channels:3,background:"red"}}).jpeg().toBuffer());
    const webpBytes=new Uint8Array(await sharp({create:{width:2,height:2,channels:3,background:"red"}}).webp().toBuffer());
    expect(detectedAttachmentMediaType(pngBytes,"image/png")).toBe("image/png");
    expect(detectedAttachmentMediaType(jpegBytes,"image/jpeg")).toBe("image/jpeg");
    expect(detectedAttachmentMediaType(webpBytes,"image/webp")).toBe("image/webp");
    expect(detectedAttachmentMediaType(append(pngBytes,zipTail),"image/png")).toBeNull();
    expect(detectedAttachmentMediaType(append(jpegBytes,zipTail),"image/jpeg")).toBeNull();
    expect(detectedAttachmentMediaType(append(webpBytes,zipTail),"image/webp")).toBeNull();
    expect(detectedAttachmentMediaType(pngBytes.slice(0,-4),"image/png")).toBeNull();
  });

  it("rejects truncated and appended HEIC containers",async()=>{
    const source=await ownedHeicFixture(),zipTail=new Uint8Array([0x50,0x4b,0x03,0x04,0,0,0,0]);
    const appended=new Uint8Array(source.byteLength+zipTail.byteLength);appended.set(source);appended.set(zipTail,source.byteLength);
    expect(detectedAttachmentMediaType(source,"image/heic")).toBe("image/heic");
    expect(detectedAttachmentMediaType(source.slice(0,-1),"image/heic")).toBeNull();
    expect(detectedAttachmentMediaType(appended,"image/heic")).toBeNull();
  });

  it("rejects an image whose declared dimensions exceed the decode pixel limit",async()=>{
    const source=new Uint8Array(await sharp({create:{width:2,height:2,channels:3,background:"red"}}).png().toBuffer());
    const crc32=(value:Uint8Array)=>{
      let crc=0xffffffff;
      for(const byte of value){crc^=byte;for(let bit=0;bit<8;bit++)crc=(crc>>>1)^((crc&1)?0xedb88320:0);}
      return (crc^0xffffffff)>>>0;
    };
    const bomb=source.slice(),view=new DataView(bomb.buffer,bomb.byteOffset,bomb.byteLength);
    view.setUint32(16,100_000,false);view.setUint32(20,100_000,false);
    view.setUint32(29,crc32(bomb.subarray(12,29)),false);
    expect(detectedAttachmentMediaType(bomb,"image/png")).toBe("image/png");
    await expect(sanitizedAttachmentPreview(bomb,"image/png")).rejects.toThrow();
  });
});
