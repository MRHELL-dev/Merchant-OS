/**
 * Cross-platform offline backup portability helper.
 *
 * - Android: Uses native Storage Access Framework (ACTION_CREATE_DOCUMENT / ACTION_OPEN_DOCUMENT)
 *   exposed via `window.MerchantOsSaf` with write, sync, close, and read-back SHA-256 verification.
 *   Requires zero broad storage permissions and works 100% offline.
 * - Windows / WebView2: Uses the File System Access API (`showSaveFilePicker` / `showOpenFilePicker`)
 *   with write, close, and read-back SHA-256 verification.
 * - Fallback: Explicitly reports `DOWNLOAD_INITIATED` rather than falsely claiming verified disk persistence.
 */

export type ExportOutcome =
  | {
      status: "SAVED";
      fileName: string;
      bytesWritten: number;
      archiveSha256: string;
      verified: boolean;
      uri?: string;
    }
  | { status: "CANCELLED" }
  | { status: "DOWNLOAD_INITIATED"; fileName: string }
  | { status: "UNSUPPORTED"; error: string }
  | { status: "PERMISSION_DENIED"; error: string }
  | { status: "INSUFFICIENT_STORAGE"; error: string }
  | { status: "FAILED"; error: string };

export type ImportOutcome =
  | {
      status: "SELECTED";
      fileName: string;
      sizeBytes: number;
      archiveSha256: string;
      contentJson: string;
    }
  | { status: "CANCELLED" }
  | { status: "UNSUPPORTED"; error: string }
  | { status: "PERMISSION_DENIED"; error: string }
  | { status: "FAILED"; error: string };

interface NativeSafBridge {
  isAvailable(): boolean;
  exportBackup(requestId: string, fileName: string, contentJson: string): void;
  importBackup(requestId: string): void;
}

declare global {
  interface Window {
    MerchantOsSaf?: NativeSafBridge;
    __MOS_SAF_CALLBACK__?: (requestId: string, payload: unknown) => void;
    showSaveFilePicker?: (options?: unknown) => Promise<{
      name?: string;
      createWritable: () => Promise<{
        write: (data: Blob | BufferSource | string) => Promise<void>;
        close: () => Promise<void>;
      }>;
      getFile: () => Promise<File>;
    }>;
    showOpenFilePicker?: (options?: unknown) => Promise<
      Array<{
        getFile: () => Promise<File>;
      }>
    >;
  }
}

let safSeq = 1;
const pendingSaf = new Map<string, (payload: unknown) => void>();

function ensureSafCallbackInstalled() {
  if (typeof window === "undefined") return;
  window.__MOS_SAF_CALLBACK__ = (requestId: string, payload: unknown) => {
    const resolve = pendingSaf.get(requestId);
    if (resolve) {
      pendingSaf.delete(requestId);
      resolve(payload);
    }
  };
}

export function isAndroidSafAvailable(): boolean {
  return (
    typeof window !== "undefined" &&
    Boolean(window.MerchantOsSaf && window.MerchantOsSaf.isAvailable?.())
  );
}

export async function sha256HexBytes(bytes: Uint8Array): Promise<string> {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const hashBuf = await crypto.subtle.digest("SHA-256", copy);
  return Array.from(new Uint8Array(hashBuf))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

export async function exportBackupExternally(
  fileName: string,
  contentJson: string
): Promise<ExportOutcome> {
  // 1. Android native SAF ACTION_CREATE_DOCUMENT with read-back SHA-256 verification
  if (isAndroidSafAvailable()) {
    ensureSafCallbackInstalled();
    const requestId = `saf_exp_${Date.now()}_${safSeq++}`;
    return new Promise<ExportOutcome>((resolve) => {
      pendingSaf.set(requestId, (payload) => {
        const res = payload as ExportOutcome;
        resolve(res);
      });
      try {
        window.MerchantOsSaf!.exportBackup(requestId, fileName, contentJson);
      } catch (err: unknown) {
        pendingSaf.delete(requestId);
        resolve({
          status: "FAILED",
          error: err instanceof Error ? err.message : String(err),
        });
      }
    });
  }

  // 2. Windows WebView2 / Chromium File System Access API with write + close + read-back verification
  if (typeof window !== "undefined" && typeof window.showSaveFilePicker === "function") {
    try {
      const handle = await window.showSaveFilePicker({
        suggestedName: fileName,
        types: [
          {
            description: "Merchant OS Backup Archive",
            accept: {
              "application/octet-stream": [".mosbackup"],
              "application/json": [".json"],
            },
          },
        ],
      });
      const encoder = new TextEncoder();
      const expectedBytes = encoder.encode(contentJson);
      const expectedSha = await sha256HexBytes(expectedBytes);
      const writable = await handle.createWritable();
      await writable.write(expectedBytes);
      await writable.close();

      // Read back and verify persisted file bytes via SHA-256
      const savedFile = await handle.getFile();
      const savedBytes = new Uint8Array(await savedFile.arrayBuffer());
      const actualSha = await sha256HexBytes(savedBytes);
      if (savedBytes.byteLength !== expectedBytes.byteLength || actualSha !== expectedSha) {
        return {
          status: "FAILED",
          error: `Saved backup failed read-back integrity verification (expected ${expectedSha}, got ${actualSha}).`,
        };
      }
      return {
        status: "SAVED",
        fileName: savedFile.name || handle.name || fileName,
        bytesWritten: savedBytes.byteLength,
        archiveSha256: actualSha,
        verified: true,
      };
    } catch (err: unknown) {
      const domErr = err as { name?: string; message?: string };
      if (domErr?.name === "AbortError") return { status: "CANCELLED" };
      if (domErr?.name === "NotAllowedError" || domErr?.name === "SecurityError") {
        return {
          status: "PERMISSION_DENIED",
          error: domErr.message || "Permission denied while saving backup file.",
        };
      }
      if (domErr?.name === "QuotaExceededError") {
        return {
          status: "INSUFFICIENT_STORAGE",
          error: domErr.message || "Insufficient storage space to save backup file.",
        };
      }
      return {
        status: "FAILED",
        error: domErr?.message || String(err),
      };
    }
  }

  // 3. Honest fallback: browser download anchor cannot prove the file was written to disk
  try {
    const blob = new Blob([contentJson], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = fileName;
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return { status: "DOWNLOAD_INITIATED", fileName };
  } catch (err: unknown) {
    return {
      status: "FAILED",
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

export async function pickBackupExternally(): Promise<ImportOutcome> {
  // 1. Android native SAF ACTION_OPEN_DOCUMENT
  if (isAndroidSafAvailable()) {
    ensureSafCallbackInstalled();
    const requestId = `saf_imp_${Date.now()}_${safSeq++}`;
    return new Promise<ImportOutcome>((resolve) => {
      pendingSaf.set(requestId, (payload) => {
        resolve(payload as ImportOutcome);
      });
      try {
        window.MerchantOsSaf!.importBackup(requestId);
      } catch (err: unknown) {
        pendingSaf.delete(requestId);
        resolve({
          status: "FAILED",
          error: err instanceof Error ? err.message : String(err),
        });
      }
    });
  }

  // 2. Windows WebView2 / Chromium File System Access API
  if (typeof window !== "undefined" && typeof window.showOpenFilePicker === "function") {
    try {
      const [handle] = await window.showOpenFilePicker({
        multiple: false,
        types: [
          {
            description: "Merchant OS Backup Archive",
            accept: {
              "application/octet-stream": [".mosbackup"],
              "application/json": [".json"],
            },
          },
        ],
      });
      if (!handle) return { status: "CANCELLED" };
      const file = await handle.getFile();
      if (file.size === 0) {
        return { status: "FAILED", error: "Selected backup file is empty." };
      }
      if (file.size > 100 * 1024 * 1024) {
        return { status: "FAILED", error: "Selected backup file exceeds the 100 MB limit." };
      }
      const bytes = new Uint8Array(await file.arrayBuffer());
      const archiveSha256 = await sha256HexBytes(bytes);
      const contentJson = new TextDecoder().decode(bytes);
      return {
        status: "SELECTED",
        fileName: file.name,
        sizeBytes: bytes.byteLength,
        archiveSha256,
        contentJson,
      };
    } catch (err: unknown) {
      const domErr = err as { name?: string; message?: string };
      if (domErr?.name === "AbortError") return { status: "CANCELLED" };
      if (domErr?.name === "NotAllowedError" || domErr?.name === "SecurityError") {
        return {
          status: "PERMISSION_DENIED",
          error: domErr.message || "Permission denied while opening backup file.",
        };
      }
      return {
        status: "FAILED",
        error: domErr?.message || String(err),
      };
    }
  }

  return {
    status: "UNSUPPORTED",
    error: "Native file picker is unavailable; falling back to standard file selector.",
  };
}
