import { blockedUpdate, checkForUpdate, installUpdate, isUpdateSignatureError, type UpdateInfo } from "$lib/updater";

type UpdateState = UpdateInfo & { updating?: boolean; progress?: number | null };
let updateInfo: UpdateState = $state({ available: false });
let checkId = 0;

export function getUpdateInfo(): UpdateState {
  return updateInfo;
}

export async function refreshUpdateInfo(): Promise<void> {
  if (updateInfo.updating || updateInfo.signatureBlocked) return;
  const id = ++checkId;
  const info = await checkForUpdate();
  if (id === checkId) updateInfo = info;
}

export async function installAvailableUpdate(): Promise<void> {
  const current = updateInfo;
  if (!current.available || !current.selfUpdate || current.updating || current.signatureBlocked) return;
  checkId++;
  current.updating = true;
  current.progress = null;
  try {
    const manual = await installUpdate((percent) => { current.progress = percent; });
    if (manual) {
      current.installKind = manual.kind;
      current.selfUpdate = false;
      if (manual.kind !== "unknown" || !current.downloadUrl) current.downloadUrl = manual.download_url;
    }
  } catch (error) {
    if (!isUpdateSignatureError(error)) throw error;
    updateInfo = blockedUpdate(current.downloadUrl);
  } finally {
    current.updating = false;
    current.progress = null;
  }
}
