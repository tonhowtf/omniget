export const STORAGE_KEY_ENDPOINT = "bridge_endpoint";
export const STORAGE_KEY_TOKEN = "bridge_token";
const HEALTH_TIMEOUT_MS = 1500;
const ENQUEUE_TIMEOUT_MS = 8000;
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
      const token = typeof items?.[STORAGE_KEY_TOKEN] === "string" ? items[STORAGE_KEY_TOKEN].trim() : "";
      resolve({ endpoint, token });
    });
  });
}

export async function saveBridgeConfig(
  { endpoint = "", token = "" },
  { storage = globalThis.chrome?.storage?.local } = {}
) {
  if (!storage?.set) return false;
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

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  try {
    const response = await withTimeout(
      fetchImpl(`${target}/v1/health`, {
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
  if (!storage?.set) return { ok: false, reason: "storage-failed" };

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  try {
    const response = await withTimeout(
      fetchImpl(`${endpoint}/v1/pair`, { method: "GET", signal: controller?.signal }),
      timeoutMs,
      controller
    );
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
  if (!token) {
    return { ok: false, reason: "missing-token" };
  }

  const body = { ...payload, protocolVersion: PROTOCOL_VERSION };

  const attemptPost = async (targetEndpoint) => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    try {
      const response = await withTimeout(
        fetchImpl(`${targetEndpoint}/v1/enqueue`, {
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

  let { response, error } = await attemptPost(endpoint);
  if (error && !config) {
    const discovered = await discoverBridgeEndpoint({ fetchImpl }).catch(() => null);
    if (discovered?.endpoint && discovered.endpoint !== endpoint) {
      await saveBridgeConfig({ endpoint: discovered.endpoint, token }, { storage });
      ({ response, error } = await attemptPost(discovered.endpoint));
    }
  }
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
  if (!token) {
    return { ok: false, reason: "missing-token" };
  }

  const body = { cookies, protocolVersion: PROTOCOL_VERSION };
  if (sourceUrl) body.sourceUrl = sourceUrl;
  if (pageTitle) body.pageTitle = pageTitle;
  if (alias) body.alias = alias;

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  let response;
  try {
    response = await withTimeout(
      fetchImpl(`${endpoint}/v1/cookies`, {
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
  } catch (error) {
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

  let { response, error } = await attempt(endpoint);
  if (error && !config) {
    const discovered = await discoverBridgeEndpoint({ fetchImpl }).catch(() => null);
    if (discovered?.endpoint && discovered.endpoint !== endpoint) {
      await saveBridgeConfig({ endpoint: discovered.endpoint, token }, { storage });
      ({ response, error } = await attempt(discovered.endpoint));
    }
  }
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

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  try {
    const response = await withTimeout(
      fetchImpl(`${endpoint}/v1/queue/${encodeURIComponent(String(id))}/action`, {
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
    const parsed = await response.json().catch(() => null);
    return {
      ok: response.ok && Boolean(parsed?.ok),
      message: parsed?.message ?? null,
    };
  } catch (error) {
    return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  }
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

  let { response, error } = await attempt(endpoint);
  if (error && !config) {
    const discovered = await discoverBridgeEndpoint({ fetchImpl }).catch(() => null);
    if (discovered?.endpoint && discovered.endpoint !== endpoint) {
      await saveBridgeConfig({ endpoint: discovered.endpoint, token }, { storage });
      ({ response, error } = await attempt(discovered.endpoint));
    }
  }
  if (error) return { ok: false, reason: "fetch-failed", message: error?.message ?? String(error) };
  const parsed = await response.json().catch(() => null);
  if (response.status === 401 || response.status === 403) {
    return { ok: false, reason: "unauthorized", status: response.status, message: parsed?.message };
  }
  if (!response.ok) {
    return { ok: false, reason: "http-error", status: response.status, message: parsed?.message };
  }
  return parsed && typeof parsed === "object" ? parsed : { ok: true };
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
