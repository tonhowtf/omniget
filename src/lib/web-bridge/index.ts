import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";

export interface WebCapabilities {
  mode: string;
  version: string;
  auth_required: boolean;
  web_frontend: string;
  features: {
    tube: boolean;
    music: boolean;
    downloads: boolean;
    rpc: boolean;
    media_proxy: boolean;
  };
  tools: {
    yt_dlp: boolean;
    ffmpeg: boolean;
  };
  rpc_commands: string[];
}

const DESKTOP_PLUGIN_RE =
  /^plugin:(window|webview|event|app|os|process|updater|clipboard-manager|notification|autostart|global-shortcut|deep-link)\|/;

let activeCapabilities: WebCapabilities | null = null;
let activeBaseUrl = "";

export function getWebCapabilities(): WebCapabilities | null {
  return activeCapabilities;
}

export function isWebServerMode(): boolean {
  return activeCapabilities !== null;
}

export function normalizeBaseUrl(raw?: string): string {
  if (!raw) return "";
  return raw.trim().replace(/\/+$/, "");
}

export async function probeWebServer(
  baseUrl?: string,
  fetchImpl: typeof fetch = fetch,
): Promise<WebCapabilities | null> {
  const base = normalizeBaseUrl(baseUrl);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 1500);
  try {
    const res = await fetchImpl(`${base}/api/v1/capabilities`, {
      credentials: "same-origin",
      signal: controller.signal,
    });
    if (!res.ok) return null;
    const data = (await res.json()) as Partial<WebCapabilities>;
    if (data?.mode !== "server" || !Array.isArray(data.rpc_commands)) {
      return null;
    }
    return data as WebCapabilities;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function dispatchRpc(
  command: string,
  args: Record<string, unknown> | undefined,
  options: {
    baseUrl?: string;
    token?: string | null;
    fetchImpl?: typeof fetch;
    onAuthRequired?: () => void;
  } = {},
): Promise<unknown> {
  if (DESKTOP_PLUGIN_RE.test(command)) {
    return null;
  }
  const base = normalizeBaseUrl(options.baseUrl ?? activeBaseUrl);
  const fetchImpl = options.fetchImpl ?? fetch;
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
  };
  if (options.token) {
    headers.Authorization = `Bearer ${options.token}`;
  }
  const res = await fetchImpl(`${base}/api/v1/rpc/${encodeURIComponent(command)}`, {
    method: "POST",
    credentials: "same-origin",
    headers,
    body: JSON.stringify(args ?? {}),
  });
  if (res.status === 401) {
    options.onAuthRequired?.();
    throw new Error("Authentication required");
  }
  const text = await res.text();
  let parsed: unknown = null;
  try {
    parsed = text ? JSON.parse(text) : null;
  } catch {
    parsed = text;
  }
  if (!res.ok) {
    const msg =
      typeof parsed === "object" && parsed !== null && "error" in parsed
        ? String((parsed as { error: unknown }).error)
        : text || `HTTP ${res.status}`;
    throw new Error(msg);
  }
  return parsed;
}

export function installWebBridge(options: {
  baseUrl?: string;
  capabilities: WebCapabilities;
}): void {
  activeBaseUrl = normalizeBaseUrl(options.baseUrl);
  activeCapabilities = options.capabilities;

  mockWindows("main");
  mockConvertFileSrc("macos");
  mockIPC((command, args) => {
    const token =
      typeof sessionStorage !== "undefined"
        ? sessionStorage.getItem("omniget_web_token")
        : null;
    return dispatchRpc(command, (args ?? {}) as Record<string, unknown>, {
      baseUrl: activeBaseUrl,
      token,
      onAuthRequired: () => {
        if (typeof window !== "undefined") {
          window.dispatchEvent(new CustomEvent("omniget:web-auth-required"));
        }
      },
    });
  });

  if (typeof EventSource !== "undefined" && typeof window !== "undefined") {
    const es = new EventSource(`${activeBaseUrl}/api/v1/events`, {
      withCredentials: true,
    });
    es.onmessage = (ev) => {
      try {
        const detail = JSON.parse(ev.data);
        window.dispatchEvent(new CustomEvent("omniget:server-event", { detail }));
      } catch {
        return;
      }
    };
  }
}
