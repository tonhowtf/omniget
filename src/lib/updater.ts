import { check, type DownloadEvent } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { storeChangelogForUpdate } from "$lib/stores/changelog-store.svelte";
import { invoke } from "@tauri-apps/api/core";

export interface InstallInfo {
  kind: string;
  self_update: boolean;
  download_url: string;
}

export interface UpdateInfo {
  available: boolean;
  signatureBlocked?: boolean;
  version?: string;
  body?: string;
  selfUpdate?: boolean;
  installKind?: string;
  downloadUrl?: string;
}

const CHECK_TIMEOUT_MS = 30_000;
export const DOWNLOAD_PAGE = "https://getomniget.com/download";

export function isUpdateSignatureError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return /\b(?:signatures?|minisign)\b|\bsigned for version\b/i.test(message.replace(/https?:\/\/\S+/gi, ""))
    || /^Invalid (?:padding|input length: \d+|(?:last )?symbol \d+, offset \d+\.)$/i.test(message);
}

export function blockedUpdate(downloadUrl?: string): UpdateInfo {
  return { available: false, signatureBlocked: true, selfUpdate: false, downloadUrl: downloadUrl ?? DOWNLOAD_PAGE };
}

async function proxyUrl(): Promise<string | undefined> {
  const url = await invoke<string | null>("get_updater_proxy_url");
  return url ?? undefined;
}

export async function getInstallInfo(): Promise<InstallInfo> {
  try {
    const info = await invoke<InstallInfo>("get_install_info");
    const official = ["windows", "macos", "linux"].some((os) => info.download_url === `${DOWNLOAD_PAGE}/${os}`);
    return { ...info, self_update: info.self_update === true, download_url: official ? info.download_url : DOWNLOAD_PAGE };
  } catch {
    return {
      kind: "unknown",
      self_update: false,
      download_url: DOWNLOAD_PAGE,
    };
  }
}

function withTimeout<T>(promise: Promise<T>, ms: number, label: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(label)), ms);
    promise.then(
      (value) => { clearTimeout(timer); resolve(value); },
      (err) => { clearTimeout(timer); reject(err); },
    );
  });
}

function hasMatchingPackage(info: InstallInfo, raw?: Record<string, unknown>): boolean {
  if (!info.self_update || info.kind !== "msi") return info.self_update;
  const targets = raw?.platforms;
  if (!targets || typeof targets !== "object" || !("windows-x86_64-msi" in targets)) return false;
  const msi = targets["windows-x86_64-msi"];
  return !!msi && typeof msi === "object"
    && "url" in msi && typeof msi.url === "string" && msi.url.endsWith(".msi")
    && "signature" in msi && typeof msi.signature === "string" && msi.signature.trim().length > 0;
}

export async function checkForUpdate(): Promise<UpdateInfo> {
  const info = await getInstallInfo();
  try {
    const update = await check({ proxy: await proxyUrl() });
    await update?.close().catch(() => {});
    return {
      available: !!update,
      version: update?.version,
      body: update?.body,
      selfUpdate: hasMatchingPackage(info, update?.rawJson),
      installKind: info.kind,
      downloadUrl: info.download_url,
    };
  } catch (error) {
    if (isUpdateSignatureError(error)) return blockedUpdate(info.download_url);
    void invoke("log_update_check_failure", { message: String(error) }).catch(() => {});
    return { available: false };
  }
}

export async function installUpdate(onProgress?: (percent: number | null) => void): Promise<InstallInfo | void> {
  const info = await getInstallInfo();
  if (!info.self_update) return info;
  const update = await withTimeout(
    check({ proxy: await proxyUrl() }),
    CHECK_TIMEOUT_MS,
    "Timed out checking for the update.",
  );
  if (!update) {
    throw new Error("The update is no longer available from the update server.");
  }
  if (!hasMatchingPackage(info, update.rawJson)) {
    await update.close().catch(() => {});
    return { ...info, self_update: false };
  }
  let downloaded = 0;
  let total: number | null = null;
  const progress = (event: DownloadEvent) => {
    if (event.event === "Started") {
      total = event.data.contentLength ?? null;
      downloaded = 0;
      onProgress?.(total && total > 0 ? 0 : null);
    } else if (event.event === "Progress") {
      downloaded += event.data.chunkLength;
      if (total && total > 0) {
        onProgress?.(Math.min(99, Math.round((downloaded / total) * 100)));
      }
    } else if (event.event === "Finished") {
      onProgress?.(100);
    }
  };
  let undoChangelog: (() => void) | undefined;
  try {
    if (update.body && update.version) {
      undoChangelog = storeChangelogForUpdate(update.body, update.version);
    }
    await update.downloadAndInstall(progress);
  } catch (error) {
    try { undoChangelog?.(); } catch {}
    throw error;
  } finally {
    await update.close().catch(() => {});
  }
  await relaunch();
}
