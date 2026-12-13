import { readText } from "@tauri-apps/plugin-clipboard-manager";
import { visibleInterval } from "$lib/visibility";

const POLL_INTERVAL = 2000;
const URL_PATTERN = /^(https?:\/\/|magnet:\?|p2p:).+/;

type ClipboardCallback = (url: string) => void;

let lastDetectedUrl = "";
let stopTimer: (() => void) | null = null;
let stopWindowListeners: (() => void) | null = null;
const handlers: { cb: ClipboardCallback }[] = [];
let enabled = false;
let polling = false;

export function onClipboardUrl(cb: ClipboardCallback): () => void {
  const entry = { cb };
  handlers.push(entry);
  return () => {
    const index = handlers.indexOf(entry);
    if (index !== -1) handlers.splice(index, 1);
  };
}

async function pollClipboard() {
  if (!enabled || polling) return;
  if (typeof document !== "undefined" && typeof document.hasFocus === "function" && !document.hasFocus()) {
    return;
  }
  polling = true;
  try {
    const text = await readText();
    const trimmed = text.trim().split(/[\s\n]/)[0];

    const handler = handlers[handlers.length - 1];
    if (
      handler &&
      trimmed &&
      URL_PATTERN.test(trimmed) &&
      trimmed !== lastDetectedUrl
    ) {
      lastDetectedUrl = trimmed;
      handler.cb(trimmed);
    }
  } catch {}
  finally {
    polling = false;
  }
}

function startPollingLoop() {
  if (stopTimer) return;
  if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
    stopTimer = visibleInterval(() => { void pollClipboard(); }, POLL_INTERVAL);
  } else {
    const id = setInterval(() => { void pollClipboard(); }, POLL_INTERVAL);
    stopTimer = () => clearInterval(id);
  }
}

function stopPollingLoop() {
  stopTimer?.();
  stopTimer = null;
}

export function startClipboardMonitor() {
  if (enabled) return;
  enabled = true;

  const focused = typeof document === "undefined" || typeof document.hasFocus !== "function" || document.hasFocus();
  if (focused) startPollingLoop();

  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    const onFocus = () => {
      if (!enabled) return;
      void pollClipboard();
      startPollingLoop();
    };
    const onBlur = () => {
      stopPollingLoop();
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    stopWindowListeners = () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
    };
  }
}

export function stopClipboardMonitor() {
  enabled = false;
  stopPollingLoop();
  stopWindowListeners?.();
  stopWindowListeners = null;
}
