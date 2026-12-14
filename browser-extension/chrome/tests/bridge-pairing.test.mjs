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
  const fetchImpl = async (url, init) => {
    calls.push(`${init.method} ${url}`);
    return json(200, { ok: true, token: " tok " });
  };
  const result = await bridge.pairWithEndpoint("http://127.0.0.1:47723/", { fetchImpl, storage });
  assert.deepEqual(calls, ["POST http://127.0.0.1:47723/v1/pair"]);
  assert.equal(result.ok, true);
  assert.equal(storage.data.bridge_endpoint, "http://127.0.0.1:47723");
  assert.equal(storage.data.bridge_token, "tok");
});

test("pairing falls back to GET on an OmniGet that has no POST", async () => {
  const methods = [];
  const fetchImpl = async (_url, init) => {
    methods.push(init.method);
    return init.method === "POST" ? json(405, {}) : json(200, { ok: true, token: "tok" });
  };
  const result = await bridge.pairWithEndpoint("http://127.0.0.1:47720", { fetchImpl, storage: memoryStorage() });
  assert.deepEqual(methods, ["POST", "GET"]);
  assert.equal(result.ok, true);
});

test("a refused pairing is not retried with GET", async () => {
  const methods = [];
  const fetchImpl = async (_url, init) => {
    methods.push(init.method);
    return json(403, { ok: false });
  };
  const result = await bridge.pairWithEndpoint("http://127.0.0.1:47720", { fetchImpl, storage: memoryStorage() });
  assert.deepEqual(methods, ["POST"]);
  assert.equal(result.reason, "window-closed");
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

test("sendCookiesViaBridge and sendQueueActionViaBridge rediscover moved port", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  const fetchImpl = async (url) => {
    if (url.startsWith("http://127.0.0.1:47720/")) throw new Error("ECONNREFUSED");
    if (url === "http://127.0.0.1:47722/v1/health") return json(200, { ok: true, version: "1.0.5" });
    if (url === "http://127.0.0.1:47722/v1/cookies") return json(200, { ok: true });
    if (url === "http://127.0.0.1:47722/v1/queue/42/action") return json(200, { ok: true, message: "Opened" });
    throw new Error("ECONNREFUSED");
  };
  const ckRes = await bridge.sendCookiesViaBridge([{ name: "sid", value: "1" }], { fetchImpl, storage });
  assert.equal(ckRes.ok, true);
  assert.equal(storage.data.bridge_endpoint, "http://127.0.0.1:47722");

  storage.data.bridge_endpoint = "http://127.0.0.1:47720";
  const actRes = await bridge.sendQueueActionViaBridge(42, "open_file", { fetchImpl, storage });
  assert.equal(actRes.ok, true);
  assert.equal(storage.data.bridge_endpoint, "http://127.0.0.1:47722");
  assert.equal(storage.data.bridge_token, "tok");
});

test("requestOneClickPair posts /v1/pair/request and polls /v1/pair until approved", async () => {
  const storage = memoryStorage();
  let pairPolls = 0;
  const statuses = [];
  const fetchImpl = async (url, init) => {
    if (url === "http://127.0.0.1:47720/v1/pair/request") {
      assert.equal(init.method, "POST");
      return json(202, { ok: true, pending: true, windowSecs: 120, pollMs: 100, cooldownSecs: 15 });
    }
    if (url === "http://127.0.0.1:47720/v1/pair") {
      pairPolls++;
      if (pairPolls < 3) return json(403, { ok: false });
      return json(200, { ok: true, token: "approved-secret" });
    }
    throw new Error(`unexpected url ${url}`);
  };
  const res = await bridge.requestOneClickPair("http://127.0.0.1:47720", {
    fetchImpl,
    storage,
    sleepImpl: async () => {},
    onStatus: (stage) => statuses.push(stage),
  });
  assert.equal(res.ok, true);
  assert.equal(res.reason, "paired");
  assert.equal(pairPolls, 3);
  assert.deepEqual(statuses, ["waiting-approval"]);
  assert.equal(storage.data.bridge_token, "approved-secret");
});

test("requestOneClickPair returns unsupported on 404 when window is closed", async () => {
  const storage = memoryStorage();
  const fetchImpl = async (url) => {
    if (url.endsWith("/v1/pair/request")) return json(404, { ok: false });
    if (url.endsWith("/v1/pair")) return json(403, { ok: false });
    throw new Error("unexpected");
  };
  const res = await bridge.requestOneClickPair("http://127.0.0.1:47720", {
    fetchImpl,
    storage,
    sleepImpl: async () => {},
  });
  assert.equal(res.ok, false);
  assert.equal(res.reason, "unsupported");
});

test("fetchExtensionRules, lookupVideoFormats, and openCourseViaBridge match bridge contracts", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  let lookupPolls = 0;
  const fetchImpl = async (url, init) => {
    assert.equal(init.headers.Authorization, "Bearer tok");
    if (url.endsWith("/v1/extension/rules")) {
      return json(200, { ok: true, version: 1, capture: true, minKb: 1024, excludedSites: [] });
    }
    if (url.endsWith("/v1/video/lookup")) {
      return json(202, { ok: true, token: "job-7", state: "pending", choices: [], subtitles: [] });
    }
    if (url.includes("/v1/video/lookup/job-7")) {
      lookupPolls++;
      return json(200, {
        ok: true,
        token: "job-7",
        state: "ready",
        choices: [{ id: "137", label: "1080p", ext: "mp4", height: 1080, size: 50_000_000, approx: false, audio: false, silent: false }],
        subtitles: [{ lang: "en", name: "English", auto: false }],
      });
    }
    if (url.endsWith("/v1/course")) {
      return json(200, { ok: true, action: "course" });
    }
    throw new Error(`unexpected ${url}`);
  };

  const rules = await bridge.fetchExtensionRules({ fetchImpl, storage });
  assert.equal(rules.ok, true);
  assert.equal(rules.minKb, 1024);

  const lookup = await bridge.lookupVideoFormats({ url: "https://example.com/watch" }, { fetchImpl, storage });
  assert.equal(lookup.ok, true);
  assert.equal(lookup.state, "ready");
  assert.equal(lookupPolls, 1);
  assert.equal(lookup.choices[0].label, "1080p");

  const course = await bridge.openCourseViaBridge({ url: "https://www.udemy.com/course/rust/" }, { fetchImpl, storage });
  assert.equal(course.ok, true);
  assert.equal(course.action, "course");
});

test("subscribeQueueStream parses SSE queue events over Bearer fetch stream", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  const encoder = new TextEncoder();
  const chunks = [
    encoder.encode(": keepalive\n\nevent: queue\ndata: [{\"id\":1,\"title\":\"A\",\"speed_bytes_per_sec\":1048576}]\n\n"),
    encoder.encode("event: queue\ndata: [{\"id\":1,\"title\":\"A\",\"speed_bytes_per_sec\":2097152}]\n\n"),
  ];
  let idx = 0;
  const fetchImpl = async (url, init) => {
    assert.equal(url, "http://127.0.0.1:47720/v1/queue/stream");
    assert.equal(init.headers.Authorization, "Bearer tok");
    return {
      ok: true,
      status: 200,
      body: {
        getReader() {
          return {
            async read() {
              if (idx < chunks.length) return { done: false, value: chunks[idx++] };
              return { done: true, value: undefined };
            },
          };
        },
      },
    };
  };

  const received = [];
  let closedReason = null;
  await new Promise((resolve) => {
    bridge.subscribeQueueStream({
      fetchImpl,
      storage,
      onQueue: (items) => received.push(items),
      onError: (reason) => {
        closedReason = reason;
        resolve();
      },
    });
  });
  assert.equal(received.length, 2);
  assert.equal(received[0][0].speed_bytes_per_sec, 1048576);
  assert.equal(received[1][0].speed_bytes_per_sec, 2097152);
  assert.equal(closedReason, "stream-closed");
});

test("waitForBridgeOnline retries until health succeeds on any local port", async () => {
  const storage = memoryStorage({ bridge_endpoint: "http://127.0.0.1:47720", bridge_token: "tok" });
  let round = 0;
  const fetchImpl = async (url) => {
    if (url === "http://127.0.0.1:47720/v1/health") {
      round++;
      if (round >= 3) return json(200, { ok: true, version: "1.0.5" });
    }
    throw new Error("ECONNREFUSED");
  };
  const online = await bridge.waitForBridgeOnline({
    fetchImpl,
    storage,
    ports: [47720, 47721],
    sleepImpl: async () => {},
  });
  assert.equal(online.ok, true);
  assert.equal(online.running, true);
  assert.equal(online.version, "1.0.5");
  assert.ok(round >= 3);
});
