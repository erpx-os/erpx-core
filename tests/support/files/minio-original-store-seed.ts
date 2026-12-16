import {
  CreateBucketCommand,
  GetObjectCommand,
  HeadObjectCommand,
  PutObjectCommand,
  S3Client,
} from "@aws-sdk/client-s3";
import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";

function required(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`Missing fixture setting ${name}`);
  return value;
}

function digest(body: string): string {
  return createHash("sha256").update(body).digest("hex");
}

const client = new S3Client({
  endpoint: required("ERPX_MINIO_PROOF_ENDPOINT"),
  forcePathStyle: true,
  region: "us-east-1",
  credentials: {
    accessKeyId: required("ERPX_MINIO_PROOF_ACCESS_KEY"),
    secretAccessKey: required("ERPX_MINIO_PROOF_SECRET_KEY"),
  },
});
const bucket = required("ERPX_MINIO_PROOF_BUCKET");
const localRoot = required("ERPX_MINIO_PROOF_LOCAL_ROOT");
const version = "00000000-0000-0000-0000-000000000001";
const original = "MinIO Holding h001 original bytes\n";
const preview = "MinIO Holding h001 preview bytes\n";
const foreign = "MinIO Holding h002 original bytes\n";
const missing = "MinIO Holding h001 fallback bytes\n";
const digestExpected = "MinIO Holding h001 digest good\n";
const digestCorrupt = "MinIO Holding h001 digest bad!\n";

const remoteKey = (holding: string, logicalKey: string) =>
  `environments/local/holdings/${holding}/${digest(logicalKey)}`;
const encodedKey = (value: string) => Buffer.from(value).toString("base64url");
const metadata = (key: string, body: string) => ({
  "erpx-key": encodedKey(key),
  "erpx-sha256": digest(body),
  "erpx-http": JSON.stringify({ contentType: "application/octet-stream" }),
  "erpx-custom": "{}",
});

async function put(
  holding: string,
  key: string,
  body: string,
  custom = metadata(key, body),
): Promise<void> {
  await client.send(new PutObjectCommand({
    Bucket: bucket,
    Key: remoteKey(holding, key),
    Body: body,
    ContentType: "application/octet-stream",
    Metadata: custom,
  }));
}

async function putLocal(key: string, body: string): Promise<void> {
  const directory = join(localRoot, digest(key));
  await mkdir(directory, { mode: 0o700 });
  await writeFile(join(directory, version), body, { mode: 0o600 });
  await writeFile(
    join(directory, "current.json"),
    JSON.stringify({ key, version, size: Buffer.byteLength(body), etag: digest(body) }),
    { mode: 0o600 },
  );
}

const mode = Bun.argv[2];
const replaced = "proof/replaced";
if (mode === "replace") {
  await put("h001", replaced, "MinIO Holding h001 replaced bytes\n");
  process.exit(0);
}
if (mode === "verify-replacement") {
  const proxied = new S3Client({
    endpoint: required("ERPX_MINIO_PROOF_REPLACE_ENDPOINT"),
    forcePathStyle: true,
    region: "us-east-1",
    credentials: {
      accessKeyId: required("ERPX_MINIO_PROOF_ACCESS_KEY"),
      secretAccessKey: required("ERPX_MINIO_PROOF_SECRET_KEY"),
    },
  });
  const request = { Bucket: bucket, Key: remoteKey("h001", replaced) };
  const prior = await proxied.send(new HeadObjectCommand(request));
  assert.ok(prior.ETag);
  await assert.rejects(
    proxied.send(new GetObjectCommand({ ...request, IfMatch: prior.ETag })),
    (error: { $metadata?: { httpStatusCode?: number } }) => error.$metadata?.httpStatusCode === 412,
  );
  await put("h001", replaced, original);
  console.log("Verified a real MinIO object replacement yields HTTP 412 between HEAD and GET.");
  process.exit(0);
}

await client.send(new CreateBucketCommand({ Bucket: bucket }));
await put("h001", "proof/original", original);
await put("h001", "proof/preview", preview);
await put("h002", "proof/original", foreign);
await put("h001", "proof/bad-metadata", original, metadata("proof/original", original));
assert.equal(Buffer.byteLength(digestExpected), Buffer.byteLength(digestCorrupt));
await put("h001", "proof/bad-digest", digestCorrupt, metadata("proof/bad-digest", digestExpected));
await put("h001", replaced, original);
await putLocal(replaced, original);
await putLocal("proof/missing", missing);
await putLocal("proof/bad-metadata", original);
await putLocal("proof/bad-digest", digestExpected);

const object = { Bucket: bucket, Key: remoteKey("h001", "proof/original") };
const head = await client.send(new HeadObjectCommand(object));
assert.equal(head.Metadata?.["erpx-key"], encodedKey("proof/original"));
assert.equal(head.Metadata?.["erpx-sha256"], digest(original));
assert.ok(head.ETag);
const fetched = await client.send(new GetObjectCommand({ ...object, IfMatch: head.ETag }));
assert.equal(await fetched.Body?.transformToString(), original);
await assert.rejects(
  client.send(new HeadObjectCommand({ Bucket: bucket, Key: remoteKey("h001", "proof/missing") })),
  (error: { $metadata?: { httpStatusCode?: number } }) => error.$metadata?.httpStatusCode === 404,
);
await assert.rejects(
  client.send(new GetObjectCommand({ ...object, IfMatch: '"stale-minio-proof-etag"' })),
  (error: { $metadata?: { httpStatusCode?: number } }) => error.$metadata?.httpStatusCode === 412,
);
console.log("Seeded two MinIO Holding prefixes and local fixtures; checked wire metadata, 404, and If-Match 412.");
