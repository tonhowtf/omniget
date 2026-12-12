import test from "node:test";
import assert from "node:assert/strict";
import * as bridge from "../src/bridge-client.js";

function memoryStorage(initial = {}) {
  const data = { ...initial };
  return {
    data,
    get(keys, cb) {
      const out = {};
      for (const k of keys) out[k] = data[k];
      cb(out);
    },
    set(items, cb) {
      Object.assign(data, items);
      cb?.();
    },
  };
}

function json(status, body) {
  return { ok: status >= 200 && status < 300, status, json: async () => body };
}

function memorySession() {
  const data = {};
  return {
    data,
    async get(key) {
      return { [key]: structuredClone(data[key]) };
    },
    async set(items) {
      Object.assign(data, structuredClone(items));
    },
  };
}

test("there is no pairing that discovers its own endpoint", () => {
  assert.equal(bridge.autoPair, undefined);
  assert.equal(bridge.AUTOPAIR_ALARM_NAME, undefined);
});

test("pairing asks only the endpoint the user confirmed", async () => {
  const storage = memoryStorage();
  const calls = [];
  const fetchImpl = async (url) => {
    calls.push(url);
    return json(200, { ok: true, token: " tok " });
  };
  const result = await bridge.pairWithEndpoint("http://127.0.0.1:47723/", { fetchImpl, storage });
  assert.deepEqual(calls, ["http://127.0.0.1:47723/v1/pair"]);
  assert.equal(result.ok, true);
  assert.equal(storage.data.bridge_endpoint, "http://127.0.0.1:47723");
  assert.equal(storage.data.bridge_token, "tok");
});

test("pairing without an endpoint asks nobody", async () => {
  const storage = memoryStorage();
  const calls = [];
  const fetchImpl = async (url) => {
    calls.push(url);
    return json(200, { ok: true, token: "tok" });
  };
  const result = await bridge.pairWithEndpoint("", { fetchImpl, storage });
  assert.deepEqual(calls, []);
  assert.deepEqual(result, { ok: false, reason: "no-endpoint" });
  assert.equal(storage.data.bridge_token, undefined);
});

test("a closed pairing window stores nothing", async () => {
  const storage = memoryStorage();
  const fetchImpl = async () => json(403, { ok: false });
  const result = await bridge.pairWithEndpoint("http://127.0.0.1:47720", { fetchImpl, storage });
  assert.deepEqual(result, { ok: false, reason: "window-closed" });
  assert.equal(storage.data.bridge_token, undefined);
});

test("a browser storage failure cannot appear as successful pairing", async () => {
  const fetchImpl = async () => json(200, { ok: true, token: "fixture" });
  const previous = globalThis.chrome;
  globalThis.chrome = { runtime: { lastError: { message: "Failed to save" } } };
  try {
    for (const storage of [null, memoryStorage()]) {
      const result = await bridge.pairWithEndpoint("http://127.0.0.1:47720", { fetchImpl, storage });
      assert.deepEqual(result, { ok: false, reason: "storage-failed" });
    }
  } finally {
    globalThis.chrome = previous;
  }
});

test("a rejected token is cleared without scheduling a background pairing", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "old" });
  const created = [];
  const previous = globalThis.chrome;
  globalThis.chrome = { alarms: { get: async () => null, create: (...a) => created.push(a) } };
  try {
    const fetchImpl = async () => json(401, { message: "no" });
    const result = await bridge.sendCookiesViaBridge([{ name: "a" }], { fetchImpl, storage });
    assert.equal(result.reason, "unauthorized");
  } finally {
    globalThis.chrome = previous;
  }
  assert.equal(storage.data.bridge_token, "");
  assert.deepEqual(created, []);
});

test("cookies are not sent before a pairing exists", async () => {
  const storage = memoryStorage();
  const calls = [];
  const fetchImpl = async (url) => {
    calls.push(url);
    return json(200, { ok: true });
  };
  const result = await bridge.sendCookiesViaBridge([{ name: "a" }], { fetchImpl, storage });
  assert.deepEqual(result, { ok: false, reason: "missing-token" });
  assert.deepEqual(calls, []);
});

test("offline payloads buffer and flush once bridge returns", async () => {
  const session = memorySession();
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  await bridge.bufferOfflinePayload({ type: "enqueue", url: "https://example.com/a.mp4" }, { session, now: 1000 });
  await bridge.bufferOfflinePayload({ type: "enqueue", url: "https://example.com/b.mp4" }, { session, now: 2000 });

  const sent = [];
  const fetchImpl = async (url, init) => {
    sent.push(JSON.parse(init.body).url);
    return json(200, { ok: true });
  };
  const res = await bridge.flushOfflinePayloads({ session, fetchImpl, storage, now: 3000 });
  assert.deepEqual(res, { flushed: 2, remaining: 0 });
  assert.deepEqual(sent, ["https://example.com/a.mp4", "https://example.com/b.mp4"]);
});

test("simultaneous sends keep the last 20 buffered links in order", async () => {
  const session = memorySession();
  const storage = memoryStorage({ bridge_token: "fixture" });
  const ids = Array.from({ length: 24 }, (_, i) => i);
  await Promise.all(ids.map((id) => bridge.bufferOfflinePayload({ id }, { session, now: 1000 })));
  const sent = [];
  const fetchImpl = async (_, init) => {
    sent.push(JSON.parse(init.body).id);
    return json(200, { ok: true });
  };
  await bridge.flushOfflinePayloads({ session, storage, fetchImpl, now: 2000 });
  assert.deepEqual(sent, ids.slice(-20));
});

test("overlapping retries send each link once and keep new arrivals", async () => {
  const session = memorySession();
  const storage = memoryStorage({ bridge_token: "fixture" });
  await bridge.bufferOfflinePayload({ id: 1 }, { session, now: 1000 });
  const sent = [];
  const fetchImpl = async (_, init) => {
    const { id } = JSON.parse(init.body);
    sent.push(id);
    if (id === 1) await bridge.bufferOfflinePayload({ id: 2 }, { session, now: 1000 });
    return json(200, { ok: true });
  };
  const flush = () => bridge.flushOfflinePayloads({ session, storage, fetchImpl, now: 2000 });
  await Promise.all([flush(), flush()]);
  await flush();
  assert.deepEqual(sent, [1, 2]);
});

test("expired links are removed even if the whole queue is stale", async () => {
  const session = memorySession();
  await bridge.bufferOfflinePayload({ id: 1 }, { session, now: 1000 });
  const result = await bridge.flushOfflinePayloads({ session, now: 302000 });
  assert.deepEqual(result, { flushed: 0, remaining: 0 });
  assert.deepEqual(session.data.omniget_offline_enqueue_buffer, []);
});

test("fetchQueueViaBridge rediscovers moved port without changing pairing token", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  const fetchImpl = async (url) => {
    if (url.startsWith("http://127.0.0.1:47720/")) throw new Error("ECONNREFUSED");
    if (url === "http://127.0.0.1:47721/v1/health") return json(200, { ok: true, app: "omniget", version: "1.0.2" });
    if (url === "http://127.0.0.1:47721/v1/queue") return json(200, [{ id: 1, title: "Demo" }]);
    throw new Error("ECONNREFUSED");
  };
  const res = await bridge.fetchQueueViaBridge({ fetchImpl, storage });
  assert.equal(res.ok, true);
  assert.equal(res.items.length, 1);
  assert.equal(storage.data.bridge_endpoint, "http://127.0.0.1:47721");
  assert.equal(storage.data.bridge_token, "tok");
});
