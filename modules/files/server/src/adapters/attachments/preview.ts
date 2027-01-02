import "server-only";

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { access, mkdtemp, readFile, realpath, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { promisify } from "node:util";

const execute = promisify(execFile);

// Mirrors the Rust preview provider (erpx-files-server preview-provider):
// the child process owns decoding/encoding and self-applies resource limits;
// this adapter only supplies the bounded private request directory, parses
// the child's bounded JSON response, and verifies the artifact checksum.
const PREVIEW_OUTPUT_LIMIT = 32 * 1024 * 1024;
const PREVIEW_DEADLINE_MS = 40_000;
const SOURCE_MEDIA: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpeg",
  "image/webp": "webp",
  "image/heic": "heic",
  "image/heif": "heif",
  "application/pdf": "pdf",
  "text/csv": "csv",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document": "docx",
};
const FAILURE_CODES: Record<string, string> = {
  source_size: "ATTACHMENT_SCAN_OVERSIZE",
  source_checksum: "ATTACHMENT_CHECKSUM_MISMATCH",
  source_media: "ATTACHMENT_MEDIA_MISMATCH",
  pixel_limit: "ATTACHMENT_PREVIEW_PIXEL_LIMIT",
  decoder_rejected: "ATTACHMENT_PREVIEW_DECODER_REJECTED",
  decoded_size: "ATTACHMENT_PREVIEW_DECODED_SIZE",
  output_size: "ATTACHMENT_PREVIEW_OUTPUT_SIZE",
  output_format: "ATTACHMENT_PREVIEW_OUTPUT_FORMAT",
  output_metadata: "ATTACHMENT_PREVIEW_OUTPUT_METADATA",
  tool_configuration: "ATTACHMENT_PREVIEW_TOOL_CONFIGURATION",
  worker_unavailable: "ATTACHMENT_PREVIEW_WORKER_UNAVAILABLE",
  worker_cancelled: "ATTACHMENT_PREVIEW_WORKER_CANCELLED",
  deadline: "ATTACHMENT_SCAN_DEADLINE",
  worker_memory: "ATTACHMENT_PREVIEW_WORKER_MEMORY",
  worker_output: "ATTACHMENT_PREVIEW_WORKER_OUTPUT",
  worker_cleanup: "ATTACHMENT_PREVIEW_WORKER_CLEANUP",
  worker_protocol: "ATTACHMENT_PREVIEW_WORKER_PROTOCOL",
  resource_limit: "ATTACHMENT_PREVIEW_RESOURCE_LIMIT",
};

function executable(name: "heif" | "pdf" | "preview", environment: NodeJS.ProcessEnv = process.env) {
  const value =
    name === "heif"
      ? (environment.ERPX_HEIF_CONVERT ?? "/opt/homebrew/opt/libheif/bin/heif-convert")
      : name === "pdf"
        ? (environment.ERPX_PDFTOPPM_BIN ?? "/opt/homebrew/bin/pdftoppm")
        : environment.ERPX_FILES_PREVIEW_BIN;
  if (!value || !isAbsolute(value))
    throw new Error(
      name === "heif"
        ? "ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED"
        : name === "pdf"
          ? "ERPX_PDFTOPPM_BIN_ABSOLUTE_REQUIRED"
          : "ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED",
    );
  return value;
}

export async function attachmentPreviewReadiness(environment: NodeJS.ProcessEnv = process.env) {
  try {
    const heifConvert = executable("heif", environment),
      pdftoppm = executable("pdf", environment),
      previewBinary = executable("preview", environment);
    await Promise.all([
      access(heifConvert, constants.X_OK),
      access(pdftoppm, constants.X_OK),
      access(previewBinary, constants.X_OK),
    ]);
    return { ready: true, heifConvert, pdftoppm, previewBinary, error: null };
  } catch (error) {
    return {
      ready: false,
      heifConvert: null,
      pdftoppm: null,
      previewBinary: null,
      error: error instanceof Error ? error.message : "ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE",
    };
  }
}

export async function sanitizedAttachmentPreview(
  bytes: Uint8Array,
  mediaType: string,
): Promise<{ bytes: Uint8Array; mediaType: "image/webp" | "image/jpeg" } | null> {
  const media = SOURCE_MEDIA[mediaType];
  if (!media) {
    if (mediaType.startsWith("image/") || mediaType === "application/pdf")
      throw new Error("ATTACHMENT_MEDIA_MISMATCH");
    return null;
  }
  if (media === "csv" || media === "docx") return null;
  const checksum = createHash("sha256").update(bytes).digest("hex");
  const directory = await realpath(await mkdtemp(join(tmpdir(), "erpx-attachment-preview-")));
  try {
    await writeFile(join(directory, "input"), bytes, { mode: 0o600 });
    // The child requires tool paths to already be canonical
    // (PreviewToolConfiguration::validate), unlike the Rust parent which
    // canonicalizes at construction. Homebrew defaults are symlinks.
    const tools = {
      heif_convert: await realpath(executable("heif")),
      pdftoppm: await realpath(executable("pdf")),
    };
    await writeFile(
      join(directory, "request.json"),
      JSON.stringify({ schema: 1, media, checksum_sha256: checksum, tools }),
      { mode: 0o600 },
    );
    let stdout: string;
    try {
      const result = await execute(
        executable("preview"),
        [join(directory, "input"), join(directory, "request.json")],
        {
          cwd: directory,
          timeout: PREVIEW_DEADLINE_MS,
          maxBuffer: 1024 * 1024,
          env: {
            NODE_ENV: process.env.NODE_ENV ?? "production",
            TMPDIR: directory,
            LANG: "C",
            TZ: "UTC",
            VIPS_CONCURRENCY: "1",
            OMP_NUM_THREADS: "1",
            OMP_THREAD_LIMIT: "1",
          },
        },
      );
      stdout = result.stdout;
    } catch (error) {
      const code = (error as { code?: unknown })?.code;
      if (code === "ENOENT") throw new Error("ATTACHMENT_PREVIEW_WORKER_UNAVAILABLE");
      if ((error as { killed?: boolean })?.killed) throw new Error("ATTACHMENT_SCAN_DEADLINE");
      throw new Error("ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    }
    const response = JSON.parse(stdout) as {
      kind?: string;
      failure?: string;
      source_checksum_sha256?: string;
      checksum_sha256?: string;
      media?: string;
      width?: number;
      height?: number;
      libvips?: string;
    };
    if (response.kind === "failed")
      throw new Error(FAILURE_CODES[response.failure ?? ""] ?? "ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    if (response.kind === "no_preview") throw new Error("ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    if (response.kind !== "rendered") throw new Error("ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    const expectedMedia = media === "pdf" ? "jpeg" : "webp";
    if (
      response.source_checksum_sha256 !== checksum ||
      response.libvips !== "8.19.0" ||
      response.media !== expectedMedia ||
      typeof response.checksum_sha256 !== "string" ||
      (response.width ?? 0) < 1 ||
      (response.width ?? 0) > 2400 ||
      (response.height ?? 0) < 1 ||
      (response.height ?? 0) > 2400
    )
      throw new Error("ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    const output = join(directory, expectedMedia === "jpeg" ? "preview.jpg" : "preview.webp");
    const outputStat = await stat(output).catch(() => null);
    if (!outputStat?.isFile() || outputStat.size < 1 || outputStat.size > PREVIEW_OUTPUT_LIMIT)
      throw new Error("ATTACHMENT_PREVIEW_OUTPUT_SIZE");
    const rendered = await readFile(output);
    if (createHash("sha256").update(rendered).digest("hex") !== response.checksum_sha256)
      throw new Error("ATTACHMENT_PREVIEW_WORKER_PROTOCOL");
    return {
      bytes: new Uint8Array(rendered),
      mediaType: expectedMedia === "jpeg" ? "image/jpeg" : "image/webp",
    };
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}

export { detectedAttachmentMediaType } from "@erpx/files-server/domain/attachments/media-signature";
