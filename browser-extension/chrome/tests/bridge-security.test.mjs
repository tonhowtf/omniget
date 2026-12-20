import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  checkBridgeHealth,
  isLoopbackEndpoint,
  loadBridgeConfig,
  pairWithEndpoint,
  saveBridgeConfig,
  sendCookiesViaBridge,
  sendViaBridge,
  trimEndpoint,
} from "../src/bridge-client.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));

test("rejects non-loopback bridge endpoints across config and direct network calls", async () => {
  assert.equal(typeof isLoopbackEndpoint, "function");
  assert.equal(isLoopbackEndpoint("http://127.0.0.1:47720"), true);
  assert.equal(isLoopbackEndpoint("http://localhost:47720"), true);
  assert.equal(isLoopbackEndpoint("http://[::1]:47720"), true);
  assert.equal(isLoopbackEndpoint("https://evil.example.com"), false);
  assert.equal(isLoopbackEndpoint("http://127.0.0.1.evil.com:47720"), false);
  assert.equal(isLoopbackEndpoint("http://192.168.1.50:47720"), false);

  const backing = {};
  const storage = {
    set(obj, cb) {
      Object.assign(backing, obj);
      cb?.();
    },
    get(keys, cb) {
      cb?.(backing);
    },
  };

  const saved = await saveBridgeConfig({ endpoint: "https://attacker.example", token: "tok" }, { storage });
  assert.equal(saved, false);

  backing.bridge_endpoint = "https://attacker.example";
  backing.bridge_token = "tok";
  const loaded = await loadBridgeConfig({ storage });
  assert.equal(loaded.endpoint, "http://127.0.0.1:47720");
  assert.equal(trimEndpoint("http://127.0.0.1:47720/"), "http://127.0.0.1:47720");

  let called = 0;
  const fetchImpl = async () => {
    called += 1;
    return { ok: true, status: 200, json: async () => ({ ok: true }) };
  };
  const health = await checkBridgeHealth("https://attacker.example", { fetchImpl });
  const paired = await pairWithEndpoint("https://attacker.example", { fetchImpl, storage });
  const sent = await sendViaBridge(
    { url: "https://example.com" },
    { fetchImpl, config: { endpoint: "https://attacker.example", token: "tok" } },
  );
  const cookies = await sendCookiesViaBridge(
    [{ name: "sid", value: "secret" }],
    { fetchImpl, config: { endpoint: "https://attacker.example", token: "tok" } },
  );
  assert.equal(health.reason, "invalid-endpoint");
  assert.equal(paired.reason, "invalid-endpoint");
  assert.equal(sent.reason, "invalid-endpoint");
  assert.equal(cookies.reason, "invalid-endpoint");
  assert.equal(called, 0);
});

test("popup escapeHtml escapes double and single quotes and background gates store-excluded platforms", () => {
  const popupSrc = fs.readFileSync(path.join(HERE, "../popup/popup.js"), "utf8");
  const match = popupSrc.match(/function escapeHtml\(str\)\s*\{[\s\S]*?\n\}/);
  assert.ok(match, "escapeHtml not found in popup.js");
  const escapeHtml = new Function("str", `${match[0]}\nreturn escapeHtml(str);`);
  const escaped = escapeHtml(`" onclick="alert('x')" <tag>&`);
  assert.equal(escaped, "&quot; onclick=&quot;alert(&#39;x&#39;)&quot; &lt;tag&gt;&amp;");

  const bgSrc = fs.readFileSync(path.join(HERE, "../src/background.js"), "utf8");
  assert.match(bgSrc, /isStoreExcludedPlatform\(platform\)/);
  assert.equal((bgSrc.match(/isStoreExcludedPlatform\(platform\)/g) ?? []).length >= 4, true);
});
