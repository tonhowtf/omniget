import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

const STORAGE_KEY = "omniget_last_seen_version";
const CHANGELOG_BODY_KEY = "omniget_pending_changelog";

let showDialog = $state(false);
let changelogBody = $state("");
let currentVersion = $state("");

export function getChangelogVisible(): boolean {
  return showDialog;
}

export function getChangelogBody(): string {
  return changelogBody;
}

export function getCurrentVersion(): string {
  return currentVersion;
}

export function dismissChangelog(): void {
  showDialog = false;
  if (currentVersion) {
    localStorage.setItem(STORAGE_KEY, currentVersion);
  }
  localStorage.removeItem(CHANGELOG_BODY_KEY);
}

export function storeChangelogForUpdate(body: string, version: string): () => void {
  // WHY: Windows exits on successful installation, so stage the notes before the native call.
  const previous = localStorage.getItem(CHANGELOG_BODY_KEY);
  const pending = JSON.stringify({ body, version });
  localStorage.setItem(CHANGELOG_BODY_KEY, pending);
  return () => {
    if (localStorage.getItem(CHANGELOG_BODY_KEY) !== pending) return;
    if (previous === null) localStorage.removeItem(CHANGELOG_BODY_KEY);
    else localStorage.setItem(CHANGELOG_BODY_KEY, previous);
  };
}

export async function initChangelog(): Promise<void> {
  try {
    currentVersion = await getVersion();
  } catch {
    currentVersion = "1.0.6";
  }

  const lastSeen = localStorage.getItem(STORAGE_KEY);
  const pending = localStorage.getItem(CHANGELOG_BODY_KEY);

  if (pending) {
    try {
      const { body, version } = JSON.parse(pending);
      if (version === currentVersion && body) {
        changelogBody = body;
        if (lastSeen !== currentVersion) {
          showDialog = true;
          localStorage.setItem(STORAGE_KEY, currentVersion);
        }
        localStorage.removeItem(CHANGELOG_BODY_KEY);
        return;
      }
    } catch {}
    localStorage.removeItem(CHANGELOG_BODY_KEY);
  }

  if (!lastSeen) {
    localStorage.setItem(STORAGE_KEY, currentVersion);
  }
}

export async function fetchChangelog(): Promise<string> {
  if (changelogBody) return changelogBody;

  try {
    const notes = await invoke<string | null>("published_release_notes", { version: currentVersion });
    if (notes) {
      changelogBody = notes;
      return notes;
    }
  } catch {
  }
  return "";
}
