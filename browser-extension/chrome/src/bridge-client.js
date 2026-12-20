export const STORAGE_KEY_ENDPOINT = "bridge_endpoint";
export const STORAGE_KEY_TOKEN = "bridge_token";
const HEALTH_TIMEOUT_MS = 1500;
const ENQUEUE_TIMEOUT_MS = 8000;
const LOOKUP_TIMEOUT_MS = 10000;
const PROTOCOL_VERSION = 1;
const DEFAULT_ENDPOINT = "http://127.0.0.1:47720";
export const DEFAULT_PORT_RANGE = [
  47720, 47721, 47722, 47723, 47724, 47725, 47726, 47727, 47728, 47729,
];

export function trimEndpoint(value) {
  if (typeof value !== "string") return "";
  let trimmed = value.trim();
  if (!trimmed) return "";
  while (trimmed.endsWith("/")) {
    trimmed = trimmed.slice(0, -1);
  }
  return trimmed;
}

export function isLoopbackEndpoint(value) {
  try {
    const url = new URL(trimEndpoint(value));
    return (url.protocol === "http:" || url.protocol === "https:") &&
      ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname) &&
      !url.username && !url.password && url.pathname === "/" && !url.search && !url.hash;
  } catch {
    return false;
  }
}

export function bridgeFailureMessageKey(reason) {
  switch (reason) {
    case "missing-token":
      return "popup_ckerr_missing_token";
    case "missing-endpoint":
    case "no-endpoint":
      return "popup_ckerr_missing_endpoint";
    case "unauthorized":
      return "popup_ckerr_unauthorized";
    case "http-error":
      return "popup_bridge_refused";
    case "tabs-create-failed":
    case "tabs-api-unavailable":
      return "popup_link_handler_failed";
    default:
      return "popup_not_running";
  }
}

export async function loadBridgeConfig({ storage = globalThis.chrome?.storage?.local } = {}) {
  if (!storage?.get) {
    return { endpoint: "", token: "" };
  }
  return new Promise((resolve) => {
    storage.get([STORAGE_KEY_ENDPOINT, STORAGE_KEY_TOKEN], (items) => {
      const endpoint = trimEndpoint(items?.[STORAGE_KEY_ENDPOINT]) || DEFAULT_ENDPOINT;
      if (!isLoopbackEndpoint(endpoint)) return resolve({ endpoint: DEFAULT_ENDPOINT, token: "" });
      const token = typeof items?.[STORAGE_KEY_TOKEN] === "string" ? items[STORAGE_KEY_TOKEN].trim() : "";
      resolve({ endpoint, token });
    });
  });
}

export async function saveBridgeConfig(
  { endpoint = "", token = "" },
  { storage = globalThis.chrome?.storage?.local } = {}
) {
  if (!storage?.set || (trimEndpoint(endpoint) && !isLoopbackEndpoint(endpoint))) return false;
  return new Promise((resolve) => {
    storage.set(
      {
        [STORAGE_KEY_ENDPOINT]: trimEndpoint(endpoint),
        [STORAGE_KEY_TOKEN]: typeof token === "string" ? token.trim() : "",
      },
      () => resolve(!globalThis.chrome?.runtime?.lastError)
    );
  });
}

export async function clearStoredToken({ storage = globalThis.chrome?.storage?.local } = {}) {
  if (!storage?.set) return false;
  return new Promise((resolve) => {
    storage.set({ [STORAGE_KEY_TOKEN]: "" }, () => resolve(true));
  });
}

async function handleUnauthorized(storage) {
  try {
    await clearStoredToken({ storage });
  } catch {}
}

function withTimeout(promise, ms, controller) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      try {
        controller?.abort();
      } catch {}
      reject(new Error(`bridge timed out after ${ms}ms`));
    }, ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      }
    );
  });
}

function defaultSleep(ms, signal) {
  return new Promise((resolve) => {
    if (signal?.aborted) {
      resolve();
      return;
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener?.("abort", onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      resolve();
    };
    signal?.addEventListener?.("abort", onAbort, { once: true });
  });
}

function detectBrowserName() {
  try {
    const ua = String(globalThis.navigator?.userAgent || "");
    if (ua.includes("Firefox/")) return "Firefox";
    if (ua.includes("Edg/")) return "Edge";
    if (ua.includes("OPR/") || ua.includes("Opera")) return "Opera";
    if (globalThis.navigator?.brave) return "Brave";
    if (ua.includes("Vivaldi/")) return "Vivaldi";
    if (ua.includes("Chrome/")) return "Chrome";
  } catch {}
  return "Browser";
}

function currentExtensionVersion() {
  try {
    return globalThis.chrome?.runtime?.getManifest?.()?.version || null;
  } catch {
    return null;
  }
}

export async function discoverBridgeEndpoint({
  fetchImpl = typeof fetch !== "undefined" ? fetch : null,
  ports = DEFAULT_PORT_RANGE,
  host = "127.0.0.1",
  timeoutMs = HEALTH_TIMEOUT_MS,
} = {}) {
  if (!fetchImpl) return null;
  const probes = ports.map(async (port) => {
    const endpoint = `http://${host}:${port}`;
    const result = await checkBridgeHealth(endpoint, { fetchImpl, timeoutMs });
    return result.ok ? { endpoint, version: result.version ?? null } : null;
  });

  const settled = await Promise.allSettled(probes);
  for (const result of settled) {
    if (result.status === "fulfilled" && result.value) {
      return result.value;
    }
  }
  return null;
}

export async function checkBridgeHealth(
  endpoint,
  { fetchImpl = (typeof fetch !== "undefined" ? fetch : null), timeoutMs = HEALTH_TIMEOUT_MS } = {}
) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  const target = trimEndpoint(endpoint);
  if (!target) return { ok: false, reason: "no-endpoint" };
  if (!isLoopbackEndpoint(target)) return { ok: false, reason: "invalid-endpoint" };

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  try {
    const response = await withTimeout(
      fetchImpl(`${target}/v1/health`, {
        redirect: "error",
        method: "GET",
        signal: controller?.signal,
      }),
      timeoutMs,
      controller
    );
    if (!response.ok) {
      return { ok: false, reason: "http-error", status: response.status };
    }
    const body = await response.json().catch(() => null);
    return { ok: Boolean(body?.ok), version: body?.version ?? null };
  } catch (error) {
    return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  }
}

// WHY: Retry once across the local port range when OmniGet restarts on another port, preserving any existing token.
export async function withPortRediscovery(
  attemptFn,
  {
    endpoint,
    token = "",
    config = null,
    fetchImpl = typeof fetch !== "undefined" ? fetch : null,
    storage = globalThis.chrome?.storage?.local,
    ports = DEFAULT_PORT_RANGE,
  } = {}
) {
  let usedEndpoint = trimEndpoint(endpoint);
  if (!isLoopbackEndpoint(usedEndpoint)) return { error: new Error("invalid-endpoint") };
  let result = await attemptFn(usedEndpoint);
  if (result?.error && !config && fetchImpl) {
    const discovered = await discoverBridgeEndpoint({ fetchImpl, ports }).catch(() => null);
    if (discovered?.endpoint && discovered.endpoint !== usedEndpoint) {
      usedEndpoint = discovered.endpoint;
      if (storage?.set) {
        await saveBridgeConfig({ endpoint: usedEndpoint, token }, { storage }).catch(() => false);
      }
      result = await attemptFn(usedEndpoint);
    }
  }
  return { ...result, endpoint: usedEndpoint };
}

export async function getBridgeStatus({
  fetchImpl = typeof fetch !== "undefined" ? fetch : null,
  storage = globalThis.chrome?.storage?.local,
  timeoutMs = HEALTH_TIMEOUT_MS,
  ports = DEFAULT_PORT_RANGE,
} = {}) {
  const { endpoint, token } = await loadBridgeConfig({ storage });
  const paired = Boolean(token);
  if (!fetchImpl) {
    return { running: false, paired, endpoint, version: null, reason: "no-fetch" };
  }

  const health = await checkBridgeHealth(endpoint, { fetchImpl, timeoutMs });
  if (health.ok) {
    return { running: true, paired, endpoint, version: health.version ?? null };
  }

  const discovered = await discoverBridgeEndpoint({ fetchImpl, ports, timeoutMs }).catch(() => null);
  if (discovered?.endpoint) {
    if (discovered.endpoint !== endpoint && storage?.set) {
      await saveBridgeConfig({ endpoint: discovered.endpoint, token }, { storage }).catch(() => false);
    }
    return {
      running: true,
      paired,
      endpoint: discovered.endpoint,
      version: discovered.version ?? null,
    };
  }

  return { running: false, paired, endpoint, version: null, reason: health.reason || "fetch-failed" };
}

export async function pairWithEndpoint(
  confirmedEndpoint,
  {
    fetchImpl = typeof fetch !== "undefined" ? fetch : null,
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = HEALTH_TIMEOUT_MS,
  } = {}
) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  const endpoint = trimEndpoint(confirmedEndpoint);
  if (!endpoint) return { ok: false, reason: "no-endpoint" };
  if (!isLoopbackEndpoint(endpoint)) return { ok: false, reason: "invalid-endpoint" };
  if (!storage?.set) return { ok: false, reason: "storage-failed" };

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  // Browsers leave the extension ID out of GET requests, so OmniGet can only check it on a POST.
  const ask = (method) =>
    withTimeout(fetchImpl(`${endpoint}/v1/pair`, { method, redirect: "error", signal: controller?.signal }), timeoutMs, controller);
  try {
    let response = await ask("POST");
    // OmniGet 1.0.4 and older only answer GET here.
    if (response.status === 405) response = await ask("GET");
    if (!response.ok) return { ok: false, reason: "window-closed" };
    const parsed = await response.json().catch(() => null);
    const token = typeof parsed?.token === "string" ? parsed.token.trim() : "";
    if (!parsed?.ok || !token) return { ok: false, reason: "no-token" };
    const saved = await saveBridgeConfig({ endpoint, token }, { storage }).catch(() => false);
    if (!saved) return { ok: false, reason: "storage-failed" };
    return { ok: true, reason: "paired", endpoint };
  } catch (error) {
    return { ok: false, reason: "error", message: error?.message ?? String(error) };
  }
}

export async function requestOneClickPair(
  confirmedEndpoint = "",
  {
    fetchImpl = typeof fetch !== "undefined" ? fetch : null,
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = HEALTH_TIMEOUT_MS,
    pollIntervalMs = 500,
    maxWaitMs = 30_000,
    signal = null,
    sleepImpl = defaultSleep,
    onStatus = null,
    browser = detectBrowserName(),
    extensionVersion = currentExtensionVersion(),
    ports = DEFAULT_PORT_RANGE,
  } = {}
) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  if (!storage?.set) return { ok: false, reason: "storage-failed" };

  const stored = await loadBridgeConfig({ storage }).catch(() => ({ endpoint: DEFAULT_ENDPOINT, token: "" }));
  const targetEndpoint = trimEndpoint(confirmedEndpoint) || trimEndpoint(stored.endpoint) || DEFAULT_ENDPOINT;
  if (!isLoopbackEndpoint(targetEndpoint)) return { ok: false, reason: "invalid-endpoint" };

  const attemptPairRequest = async (ep) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const payload = {};
      if (browser) payload.browser = browser;
      if (extensionVersion) payload.extensionVersion = extensionVersion;
      const response = await withTimeout(
        fetchImpl(`${ep}/v1/pair/request`, {
          redirect: "error",
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error, endpoint } = await withPortRediscovery(attemptPairRequest, {
    endpoint: targetEndpoint,
    token: stored.token || "",
    config: confirmedEndpoint ? { endpoint: targetEndpoint, token: stored.token || "" } : null,
    fetchImpl,
    storage,
    ports,
  });

  if (error) {
    return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  }

  const parsed = await response.json().catch(() => null);

  if (response.status === 404 || response.status === 405) {
    const direct = await pairWithEndpoint(endpoint, { fetchImpl, storage, timeoutMs });
    if (direct.ok) return direct;
    return { ok: false, reason: direct.reason === "window-closed" ? "unsupported" : direct.reason, endpoint };
  }

  if (response.status === 403) {
    return { ok: false, reason: "forbidden", code: parsed?.code ?? "FORBIDDEN", endpoint };
  }

  if (response.status === 429 && !parsed?.pending) {
    return {
      ok: false,
      reason: "cooldown",
      cooldownSecs: parsed?.cooldownSecs ?? 15,
      endpoint,
    };
  }

  if (!response.ok && response.status !== 202 && response.status !== 429) {
    return { ok: false, reason: "http-error", status: response.status, endpoint };
  }

  if (parsed?.alreadyOpen) {
    const immediate = await pairWithEndpoint(endpoint, { fetchImpl, storage, timeoutMs });
    if (immediate.ok) return immediate;
  }

  onStatus?.("waiting-approval", {
    endpoint,
    windowSecs: parsed?.windowSecs ?? 120,
    cooldownSecs: parsed?.cooldownSecs ?? null,
  });

  const interval = Math.max(100, Number(parsed?.pollMs) || pollIntervalMs);
  const deadline = Date.now() + Math.max(interval, maxWaitMs);

  while (!signal?.aborted) {
    const res = await pairWithEndpoint(endpoint, { fetchImpl, storage, timeoutMs });
    if (res.ok) return res;
    if (res.reason === "storage-failed") return res;
    if (Date.now() >= deadline) break;
    await sleepImpl(interval, signal);
  }

  if (signal?.aborted) {
    return { ok: false, reason: "aborted", endpoint };
  }
  return { ok: false, reason: "timeout", endpoint };
}

export async function waitForBridgeOnline({
  fetchImpl = typeof fetch !== "undefined" ? fetch : null,
  storage = globalThis.chrome?.storage?.local,
  maxWaitMs = 10_000,
  ports = DEFAULT_PORT_RANGE,
  signal = null,
  sleepImpl = defaultSleep,
} = {}) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  const delays = [300, 500, 800, 1200, 1500, 2000];
  const deadline = Date.now() + maxWaitMs;
  let attempt = 0;

  while (!signal?.aborted) {
    const status = await getBridgeStatus({ fetchImpl, storage, ports, timeoutMs: 1200 });
    if (status.running) {
      return { ok: true, ...status };
    }
    if (Date.now() >= deadline) break;
    const wait = delays[Math.min(attempt, delays.length - 1)];
    attempt++;
    await sleepImpl(Math.min(wait, Math.max(50, deadline - Date.now())), signal);
  }

  return { ok: false, reason: signal?.aborted ? "aborted" : "timeout" };
}

export async function sendViaBridge(
  payload,
  {
    fetchImpl = (typeof fetch !== "undefined" ? fetch : null),
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = ENQUEUE_TIMEOUT_MS,
    config = null,
  } = {}
) {
  if (!fetchImpl) {
    return { ok: false, reason: "no-fetch" };
  }

  const resolved = config ?? (await loadBridgeConfig({ storage }));
  const endpoint = trimEndpoint(resolved.endpoint);
  const token = typeof resolved.token === "string" ? resolved.token.trim() : "";

  if (!endpoint) {
    return { ok: false, reason: "missing-endpoint" };
  }
  if (!isLoopbackEndpoint(endpoint)) return { ok: false, reason: "invalid-endpoint" };
  if (!token) {
    return { ok: false, reason: "missing-token" };
  }

  const body = { ...payload, protocolVersion: PROTOCOL_VERSION };

  const attemptPost = async (targetEndpoint) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const response = await withTimeout(
        fetchImpl(`${targetEndpoint}/v1/enqueue`, {
          redirect: "error",
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            Authorization: `Bearer ${token}`,
          },
          body: JSON.stringify(body),
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error } = await withPortRediscovery(attemptPost, {
    endpoint,
    token,
    config,
    fetchImpl,
    storage,
  });

  if (error) {
    return {
      ok: false,
      reason: "fetch-failed",
      message: error?.message ?? String(error),
    };
  }

  let parsed = null;
  try {
    parsed = await response.json();
  } catch {
    parsed = null;
  }

  const optedOut = parsed?.code === "PLATFORM_OPTED_OUT";
  if (response.status === 401 || (response.status === 403 && !optedOut)) {
    await handleUnauthorized(storage);
    return {
      ok: false,
      reason: "unauthorized",
      status: response.status,
      message: parsed?.message ?? "Bridge rejected the bearer token",
    };
  }
  if (!response.ok) {
    return {
      ok: false,
      reason: "http-error",
      status: response.status,
      code: parsed?.code ?? null,
      message: parsed?.message ?? `HTTP ${response.status}`,
    };
  }

  return {
    ok: Boolean(parsed?.ok ?? false),
    code: parsed?.code ?? null,
    message: parsed?.message ?? null,
    action: parsed?.action ?? null,
    downloadId: parsed?.downloadId ?? null,
  };
}

export async function sendCookiesViaBridge(
  cookies,
  {
    fetchImpl = (typeof fetch !== "undefined" ? fetch : null),
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = ENQUEUE_TIMEOUT_MS,
    config = null,
    sourceUrl = null,
    pageTitle = null,
    alias = null,
  } = {}
) {
  if (!fetchImpl) {
    return { ok: false, reason: "no-fetch" };
  }

  const resolved = config ?? (await loadBridgeConfig({ storage }));
  const endpoint = trimEndpoint(resolved.endpoint);
  const token = typeof resolved.token === "string" ? resolved.token.trim() : "";

  if (!endpoint) {
    return { ok: false, reason: "missing-endpoint" };
  }
  if (!isLoopbackEndpoint(endpoint)) return { ok: false, reason: "invalid-endpoint" };
  if (!token) {
    return { ok: false, reason: "missing-token" };
  }

  const body = { cookies, protocolVersion: PROTOCOL_VERSION };
  if (sourceUrl) body.sourceUrl = sourceUrl;
  if (pageTitle) body.pageTitle = pageTitle;
  if (alias) body.alias = alias;

  const attemptPost = async (targetEndpoint) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const response = await withTimeout(
        fetchImpl(`${targetEndpoint}/v1/cookies`, {
          redirect: "error",
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            Authorization: `Bearer ${token}`,
          },
          body: JSON.stringify(body),
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error } = await withPortRediscovery(attemptPost, {
    endpoint,
    token,
    config,
    fetchImpl,
    storage,
  });

  if (error) {
    return {
      ok: false,
      reason: "fetch-failed",
      message: error?.message ?? String(error),
    };
  }

  let parsed = null;
  try {
    parsed = await response.json();
  } catch {
    parsed = null;
  }

  if (response.status === 401 || response.status === 403) {
    await handleUnauthorized(storage);
    return {
      ok: false,
      reason: "unauthorized",
      status: response.status,
      message: parsed?.message ?? "Bridge rejected the bearer token",
    };
  }
  if (!response.ok) {
    return {
      ok: false,
      reason: "http-error",
      status: response.status,
      code: parsed?.code ?? null,
      message: parsed?.message ?? `HTTP ${response.status}`,
    };
  }

  return {
    ok: Boolean(parsed?.ok ?? false),
    code: parsed?.code ?? null,
    message: parsed?.message ?? null,
  };
}

export async function fetchQueueViaBridge({
  fetchImpl = (typeof fetch !== "undefined" ? fetch : null),
  storage = globalThis.chrome?.storage?.local,
  timeoutMs = HEALTH_TIMEOUT_MS,
  config = null,
} = {}) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch", items: [] };
  const resolved = config ?? (await loadBridgeConfig({ storage }));
  const endpoint = trimEndpoint(resolved.endpoint);
  const token = typeof resolved.token === "string" ? resolved.token.trim() : "";
  if (!endpoint) return { ok: false, reason: "missing-endpoint", items: [] };
  if (!token) return { ok: false, reason: "missing-token", items: [] };

  const attempt = async (target) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const response = await withTimeout(
        fetchImpl(`${target}/v1/queue`, {
          redirect: "error",
          method: "GET",
          headers: { Authorization: `Bearer ${token}` },
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error } = await withPortRediscovery(attempt, {
    endpoint,
    token,
    config,
    fetchImpl,
    storage,
  });

  if (error) return { ok: false, reason: "fetch-failed", items: [] };
  if (response.status === 401 || response.status === 403) {
    return { ok: false, reason: "unauthorized", items: [] };
  }
  if (!response.ok) return { ok: false, reason: "http-error", items: [] };
  const items = await response.json().catch(() => []);
  return { ok: true, items: Array.isArray(items) ? items : [] };
}

export async function sendQueueActionViaBridge(
  id,
  action,
  {
    deleteFile = false,
    fetchImpl = (typeof fetch !== "undefined" ? fetch : null),
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = ENQUEUE_TIMEOUT_MS,
    config = null,
  } = {}
) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  const resolved = config ?? (await loadBridgeConfig({ storage }));
  const endpoint = trimEndpoint(resolved.endpoint);
  const token = typeof resolved.token === "string" ? resolved.token.trim() : "";
  if (!endpoint) return { ok: false, reason: "missing-endpoint" };
  if (!token) return { ok: false, reason: "missing-token" };

  const attempt = async (target) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const response = await withTimeout(
        fetchImpl(`${target}/v1/queue/${encodeURIComponent(String(id))}/action`, {
          redirect: "error",
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            Authorization: `Bearer ${token}`,
          },
          body: JSON.stringify({ action, delete_file: deleteFile }),
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error } = await withPortRediscovery(attempt, {
    endpoint,
    token,
    config,
    fetchImpl,
    storage,
  });

  if (error) {
    return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  }
  if (response.status === 401 || response.status === 403) {
    await handleUnauthorized(storage);
    return { ok: false, reason: "unauthorized", status: response.status };
  }
  const parsed = await response.json().catch(() => null);
  return {
    ok: response.ok && Boolean(parsed?.ok),
    message: parsed?.message ?? null,
    status: response.status,
  };
}

export function subscribeQueueStream({
  onQueue,
  onError,
  onOpen,
  fetchImpl = typeof fetch !== "undefined" ? fetch : null,
  storage = globalThis.chrome?.storage?.local,
  config = null,
  signal: externalSignal = null,
} = {}) {
  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  let closed = false;

  const close = () => {
    if (closed) return;
    closed = true;
    try {
      controller?.abort();
    } catch {}
  };

  if (externalSignal) {
    if (externalSignal.aborted) {
      close();
      return { close };
    }
    externalSignal.addEventListener("abort", close, { once: true });
  }

  (async () => {
    if (!fetchImpl) {
      onError?.("no-fetch");
      return;
    }
    const resolved = config ?? (await loadBridgeConfig({ storage }));
    const endpoint = trimEndpoint(resolved.endpoint);
    const token = typeof resolved.token === "string" ? resolved.token.trim() : "";
    if (!endpoint) {
      onError?.("missing-endpoint");
      return;
    }
    if (!token) {
      onError?.("missing-token");
      return;
    }

    const attempt = async (target) => {
      try {
        const response = await fetchImpl(`${target}/v1/queue/stream`, {
          redirect: "error",
          method: "GET",
          headers: {
            Authorization: `Bearer ${token}`,
            Accept: "text/event-stream",
          },
          signal: controller?.signal,
        });
        return { response };
      } catch (error) {
        return { error };
      }
    };

    const { response, error } = await withPortRediscovery(attempt, {
      endpoint,
      token,
      config,
      fetchImpl,
      storage,
    });

    if (closed) return;
    if (error) {
      onError?.("fetch-failed", error);
      return;
    }
    if (response.status === 401 || response.status === 403) {
      await handleUnauthorized(storage);
      onError?.("unauthorized");
      return;
    }
    if (!response.ok || !response.body?.getReader) {
      onError?.("http-error");
      return;
    }

    onOpen?.();

    const reader = response.body.getReader();
    const decoder = new TextDecoder("utf-8");
    let buffer = "";

    const dispatchBlock = (block) => {
      if (!block) return;
      let eventType = "message";
      const dataLines = [];
      for (const line of block.split(/\r?\n/)) {
        if (!line || line.startsWith(":")) continue;
        const colon = line.indexOf(":");
        const field = colon === -1 ? line : line.slice(0, colon);
        let value = colon === -1 ? "" : line.slice(colon + 1);
        if (value.startsWith(" ")) value = value.slice(1);
        if (field === "event") eventType = value;
        else if (field === "data") dataLines.push(value);
      }
      if (dataLines.length === 0) return;
      if (eventType !== "queue" && eventType !== "message") return;
      try {
        const parsed = JSON.parse(dataLines.join("\n"));
        if (Array.isArray(parsed)) onQueue?.(parsed);
      } catch {}
    };

    try {
      while (!closed) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let sepIdx;
        while ((sepIdx = buffer.search(/\r?\n\r?\n/)) !== -1) {
          const block = buffer.slice(0, sepIdx);
          const sepMatch = buffer.slice(sepIdx).match(/^\r?\n\r?\n/);
          buffer = buffer.slice(sepIdx + (sepMatch ? sepMatch[0].length : 2));
          dispatchBlock(block);
        }
      }
      if (!closed && buffer.trim()) {
        dispatchBlock(buffer);
      }
      if (!closed) {
        onError?.("stream-closed");
      }
    } catch (err) {
      if (!closed) {
        onError?.("stream-error", err);
      }
    }
  })();

  return { close };
}

const OFFLINE_QUEUE_KEY = "omniget_offline_enqueue_buffer";
const OFFLINE_TTL_MS = 5 * 60 * 1000;
const OFFLINE_MAX_ITEMS = 20;

const offlineFlushes = new WeakMap();
let offlineWrites = Promise.resolve();

function editOfflineQueue(session, now, edit) {
  const update = offlineWrites.then(async () => {
    const data = await session.get(OFFLINE_QUEUE_KEY);
    const list = Array.isArray(data?.[OFFLINE_QUEUE_KEY]) ? data[OFFLINE_QUEUE_KEY] : [];
    const fresh = list
      .filter((entry) => entry && now - (entry.queuedAt || 0) <= OFFLINE_TTL_MS)
      .map((entry) => entry.id ? entry : { ...entry, id: crypto.randomUUID() });
    const next = edit(fresh).slice(-OFFLINE_MAX_ITEMS);
    if (list.length !== next.length || list.some((item, i) => item !== next[i])) {
      await session.set({ [OFFLINE_QUEUE_KEY]: next });
    }
    return next;
  });
  offlineWrites = update.catch(() => {});
  return update;
}

export async function bufferOfflinePayload(
  payload,
  { session = globalThis.chrome?.storage?.session, now = Date.now() } = {}
) {
  if (!session?.get || !session?.set) return false;
  try {
    await editOfflineQueue(session, now, (list) => [
      ...list, { id: crypto.randomUUID(), payload, queuedAt: now },
    ]);
    return true;
  } catch {
    return false;
  }
}

async function retryOfflinePayloads(session, now, fetchImpl, storage) {
  const pending = await editOfflineQueue(session, now, (list) => list);
  if (!pending.length) return { flushed: 0, remaining: 0 };

  const sent = new Set();
  for (const item of pending) {
    const res = await sendViaBridge(item.payload, { fetchImpl, storage }).catch(() => null);
    if (res?.ok) sent.add(item.id);
    else if (!res || res.reason === "fetch-failed") break;
  }

  const remaining = await editOfflineQueue(session, now, (list) =>
    list.filter((item) => !sent.has(item.id))
  );
  return { flushed: sent.size, remaining: remaining.length };
}

export async function flushOfflinePayloads({
  session = globalThis.chrome?.storage?.session,
  fetchImpl = (typeof fetch !== "undefined" ? fetch : null),
  storage = globalThis.chrome?.storage?.local,
  now = Date.now(),
} = {}) {
  if (!session?.get || !session?.set) return { flushed: 0, remaining: 0 };
  const current = offlineFlushes.get(session);
  if (current) return current;
  const flush = retryOfflinePayloads(session, now, fetchImpl, storage)
    .catch(() => ({ flushed: 0, remaining: 0 }))
    .finally(() => offlineFlushes.delete(session));
  offlineFlushes.set(session, flush);
  return flush;
}

async function bridgeJsonRequest(
  path,
  {
    method = "GET",
    body = undefined,
    fetchImpl = typeof fetch !== "undefined" ? fetch : null,
    storage = globalThis.chrome?.storage?.local,
    timeoutMs = ENQUEUE_TIMEOUT_MS,
    config = null,
  } = {}
) {
  if (!fetchImpl) return { ok: false, reason: "no-fetch" };
  const resolved = config ?? (await loadBridgeConfig({ storage }));
  const endpoint = trimEndpoint(resolved.endpoint);
  const token = typeof resolved.token === "string" ? resolved.token.trim() : "";
  if (!endpoint) return { ok: false, reason: "missing-endpoint" };
  if (!token) return { ok: false, reason: "missing-token" };

  const attempt = async (target) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const headers = { Authorization: `Bearer ${token}` };
      if (body !== undefined) headers["Content-Type"] = "application/json";
      const response = await withTimeout(
        fetchImpl(`${target}${path}`, {
          redirect: "error",
          method,
          headers,
          body: body !== undefined ? JSON.stringify(body) : undefined,
          signal: controller?.signal,
        }),
        timeoutMs,
        controller
      );
      return { response };
    } catch (error) {
      return { error };
    }
  };

  const { response, error } = await withPortRediscovery(attempt, {
    endpoint,
    token,
    config,
    fetchImpl,
    storage,
  });

  if (error) return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  const parsed = await response.json().catch(() => null);
  if (response.status === 401 || response.status === 403) {
    return { ok: false, reason: "unauthorized", status: response.status, message: parsed?.message };
  }
  if (!response.ok) {
    return { ok: false, reason: "http-error", status: response.status, code: parsed?.code ?? null, message: parsed?.message };
  }
  return parsed && typeof parsed === "object" ? parsed : { ok: true };
}

export async function fetchExtensionRules(opts = {}) {
  return bridgeJsonRequest("/v1/extension/rules", {
    method: "GET",
    timeoutMs: HEALTH_TIMEOUT_MS,
    ...opts,
  });
}

export async function lookupVideoFormats(payload, opts = {}) {
  const initial = await bridgeJsonRequest("/v1/video/lookup", {
    method: "POST",
    body: payload,
    timeoutMs: LOOKUP_TIMEOUT_MS,
    ...opts,
  });
  if (!initial?.ok || initial.state !== "pending" || !initial.token || opts.poll === false) {
    return initial;
  }

  const maxWaitMs = Number.isFinite(opts.maxWaitMs) ? opts.maxWaitMs : 12_000;
  const deadline = Date.now() + maxWaitMs;
  let current = initial;

  while (current?.ok && current.state === "pending" && current.token && Date.now() < deadline) {
    if (opts.signal?.aborted) break;
    const waitMs = Math.min(1500, Math.max(250, deadline - Date.now()));
    current = await pollVideoLookup(current.token, {
      ...opts,
      waitMs,
      timeoutMs: waitMs + 2500,
    });
  }
  return current;
}

export async function pollVideoLookup(token, { waitMs = 1500, ...opts } = {}) {
  const q = waitMs > 0 ? `?waitMs=${Math.min(5000, Math.max(0, Math.floor(waitMs)))}` : "";
  return bridgeJsonRequest(`/v1/video/lookup/${encodeURIComponent(String(token))}${q}`, {
    method: "GET",
    timeoutMs: Math.max(HEALTH_TIMEOUT_MS, waitMs + 2000),
    ...opts,
  });
}

export async function openCourseViaBridge(payload, opts = {}) {
  const res = await bridgeJsonRequest("/v1/course", {
    method: "POST",
    body: payload,
    timeoutMs: ENQUEUE_TIMEOUT_MS,
    ...opts,
  });
  if (res?.status === 404 || res?.status === 405) {
    return sendViaBridge({ type: "enqueue", ...payload, action: "course", waitForResult: true }, opts);
  }
  return res;
}

export async function checkDownloadedViaBridge(url, opts = {}) {
  return bridgeJsonRequest(`/v1/library/check?url=${encodeURIComponent(url)}`, {
    method: "GET",
    timeoutMs: HEALTH_TIMEOUT_MS,
    ...opts,
  });
}

export async function savePageViaBridge({ url, title, html }, opts = {}) {
  return bridgeJsonRequest("/v1/library/page", {
    method: "POST",
    body: { url, title, html },
    timeoutMs: 30000,
    ...opts,
  });
}

export async function saveSiteViaBridge({ url, title, resources }, opts = {}) {
  return bridgeJsonRequest("/v1/library/site", {
    method: "POST",
    body: { url, title, resources },
    timeoutMs: 60000,
    ...opts,
  });
}

export async function shareToAiViaBridge(payload, opts = {}) {
  return bridgeJsonRequest("/v1/library/share-ai", {
    method: "POST",
    body: payload,
    timeoutMs: 60000,
    ...opts,
  });
}

export async function fetchLoginSessionViaBridge(token, opts = {}) {
  return bridgeJsonRequest(`/v1/login/session?token=${encodeURIComponent(token)}`, {
    method: "GET",
    ...opts,
  });
}

export async function submitLoginCookiesViaBridge({ token, cookies, sourceUrl }, opts = {}) {
  return bridgeJsonRequest("/v1/login/cookies", {
    method: "POST",
    body: { token, cookies, sourceUrl },
    ...opts,
  });
}
