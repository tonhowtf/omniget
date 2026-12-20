import {
  loadBridgeConfig,
  saveBridgeConfig,
  isLoopbackEndpoint,
  checkBridgeHealth,
  discoverBridgeEndpoint,
  trimEndpoint,
  requestOneClickPair,
  waitForBridgeOnline,
} from "../src/bridge-client.js";
import { openOmnigetScheme } from "../src/send-via-scheme.js";
import {
  applyRegexRules,
  compileRegexRules,
  normalizeUserRules,
  parseSizeRule,
} from "../src/capture-rules.js";
import {
  defaultCaptureRules,
  loadCaptureRules,
  resetCaptureRules,
  saveCaptureRules,
} from "../src/capture-store.js";

const SIZE_UNITS = Object.freeze([
  Object.freeze({ label: "GB", bytes: 1024 * 1024 * 1024 }),
  Object.freeze({ label: "MB", bytes: 1024 * 1024 }),
  Object.freeze({ label: "KB", bytes: 1024 }),
]);

const SIZE_PHRASES = Object.freeze({
  ">=": size => `at least ${size}`,
  ">": size => `larger than ${size}`,
  "<=": size => `at most ${size}`,
  "<": size => `smaller than ${size}`,
  "=": size => `exactly ${size}`,
  "!=": size => `any size except ${size}`,
});

export const SIZE_RULE_HELP = "Not a size rule — try \">=50 KB\", \"<1 GB\" or \"500-1000 MB\".";

export function formatRuleBytes(bytes) {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes < 0) return "";
  for (const unit of SIZE_UNITS) {
    if (bytes < unit.bytes) continue;
    return `${trimNumber(bytes / unit.bytes)} ${unit.label}`;
  }
  return `${trimNumber(bytes)} ${bytes === 1 ? "byte" : "bytes"}`;
}

function trimNumber(value) {
  return String(Number(value.toFixed(2)));
}

export function describeSizeRule(input) {
  const text = input === null || input === undefined ? "" : String(input).trim();
  if (text === "") return { state: "empty", text: "No size limit" };

  const rule = parseSizeRule(text);
  if (!rule) return { state: "invalid", text: SIZE_RULE_HELP };

  if (rule.operator === "~") {
    return {
      state: "ok",
      text: `between ${formatRuleBytes(rule.min)} and ${formatRuleBytes(rule.max)}`,
    };
  }

  const phrase = SIZE_PHRASES[rule.operator];
  if (!phrase) return { state: "invalid", text: SIZE_RULE_HELP };
  return { state: "ok", text: phrase(formatRuleBytes(rule.size)) };
}

function keepSize(size) {
  const text = typeof size === "string" ? size.trim() : "";
  if (text === "") return null;
  return parseSizeRule(text) === null ? null : text;
}

function cleanKeyedRows(rows, key) {
  if (!Array.isArray(rows)) return [];
  const out = [];
  for (const row of rows) {
    if (!row || typeof row !== "object") continue;
    const value = typeof row[key] === "string" ? row[key].trim() : "";
    if (value === "") continue;
    out.push({ [key]: value, size: keepSize(row.size), enabled: row.enabled !== false });
  }
  return out;
}

function cleanRegexRows(rows) {
  if (!Array.isArray(rows)) return [];
  const out = [];
  for (const row of rows) {
    if (!row || typeof row !== "object") continue;
    const pattern = typeof row.pattern === "string" ? row.pattern.trim() : "";
    if (pattern === "") continue;
    const flags = typeof row.flags === "string" ? row.flags.trim() : "";
    out.push({
      pattern,
      flags: flags === "" ? "ig" : flags,
      action: row.action === "block" ? "block" : "accept",
      ext: typeof row.ext === "string" ? row.ext.trim() : "",
      enabled: row.enabled !== false,
    });
  }
  return out;
}

export function buildCaptureRules(draft) {
  const source = draft && typeof draft === "object" ? draft : {};
  return normalizeUserRules({
    extensions: cleanKeyedRows(source.extensions, "ext"),
    contentTypes: cleanKeyedRows(source.contentTypes, "type"),
    regex: cleanRegexRows(source.regex),
  });
}

export function normalizeRuleKey(kind, value) {
  const text = typeof value === "string" ? value.trim() : "";
  if (text === "") return "";
  const bucket = kind === "ext" ? "extensions" : "contentTypes";
  const field = kind === "ext" ? "ext" : "type";
  const normalized = normalizeUserRules({ [bucket]: [{ [field]: text }] })[bucket];
  return normalized.length > 0 ? normalized[0][field] : text;
}

export function describeRegexTest(url, rules) {
  const text = typeof url === "string" ? url.trim() : "";
  if (text === "") return { state: "empty", text: "", url: "" };

  const compiled = compileRegexRules(Array.isArray(rules) ? rules : []);
  const result = applyRegexRules(text, compiled);
  if (!result) {
    return {
      state: "no-match",
      text: "No rule matched — the extension and content-type tables decide this URL.",
      url: "",
    };
  }

  const position = compiled.indexOf(result.rule) + 1;
  const label = position > 0 ? `Rule ${position}` : "A rule";
  if (result.action === "block") {
    return { state: "blocked", text: `${label} blocks this URL — it is never captured.`, url: "" };
  }

  const ext = typeof result.ext === "string" ? result.ext.replace(/^\.+/, "") : "";
  const savedAs = ext === "" ? "" : ` (saved as .${ext})`;
  if (result.url === text) {
    return { state: "accepted", text: `${label} matches — captured as is${savedAs}.`, url: result.url };
  }
  return { state: "accepted", text: `${label} matches — captured as ${result.url}${savedAs}`, url: result.url };
}

if (typeof document !== "undefined") {
  const endpointInput = document.getElementById("endpoint");
  const tokenInput = document.getElementById("token");
  const revealBtn = document.getElementById("reveal");
  const form = document.getElementById("pair-form");
  const testBtn = document.getElementById("test");
  const pairNowBtn = document.getElementById("pair-now");
  const launchAppBtn = document.getElementById("launch-app");
  const statusEl = document.getElementById("status");
  const welcomeHeader = document.getElementById("welcome-header");
  const settingsHeader = document.getElementById("settings-header");
  const discoveryEl = document.getElementById("discovery-status");
  const discoveryMessage = document.getElementById("discovery-message");
  const endpointHint = document.getElementById("endpoint-hint");
  const advancedDetails = document.getElementById("advanced");

  const extensionBackup = document.getElementById("extension-backup");
  const optionalPermissions = globalThis.chrome?.runtime?.getManifest?.().optional_permissions ?? [];
  if (extensionBackup && !optionalPermissions.includes("management")) extensionBackup.remove();

  const FALLBACK_ENDPOINT = "http://127.0.0.1:47720";

  function resolvedEndpoint() {
    return trimEndpoint(endpointInput.value) || FALLBACK_ENDPOINT;
  }

  function setStatus(message, kind) {
    statusEl.textContent = message ?? "";
    statusEl.classList.remove("ok", "error");
    if (kind === "ok") statusEl.classList.add("ok");
    if (kind === "error") statusEl.classList.add("error");
  }

  function setDiscovery(state, message) {
    discoveryEl.classList.remove("found", "missing");
    if (state === "found") discoveryEl.classList.add("found");
    if (state === "missing") discoveryEl.classList.add("missing");
    discoveryMessage.textContent = message;
  }

  function describeApp(endpoint, version) {
    let port = "";
    try {
      port = new URL(endpoint).port;
    } catch {}
    const versionSuffix = version ? ` v${version}` : "";
    return `OmniGet${versionSuffix} on port ${port || "?"} (${endpoint})`;
  }

  async function init() {
    const { endpoint, token } = await loadBridgeConfig();
    const alreadyPaired = Boolean(token);

    if (alreadyPaired) {
      settingsHeader.hidden = false;
    } else {
      welcomeHeader.hidden = false;
    }

    endpointInput.value = endpoint || "";
    tokenInput.value = token || "";

    if (alreadyPaired) {
      const result = await checkBridgeHealth(endpoint);
      if (result.ok) {
        const versionSuffix = result.version ? ` (v${result.version})` : "";
        setDiscovery("found", `Connected to OmniGet${versionSuffix} at ${endpoint}.`);
        return;
      }
      setDiscovery(
        "missing",
        `Couldn't reach the saved endpoint ${endpoint}. Probing default ports…`
      );
    }

    const found = await discoverBridgeEndpoint();
    if (found) {
      endpointInput.value = found.endpoint;
      if (launchAppBtn) launchAppBtn.hidden = true;
      setDiscovery(
        "found",
        `Found ${describeApp(found.endpoint, found.version)}. Click "Pair in 1 click" and approve the prompt in OmniGet.`
      );
      endpointHint.textContent =
        "Auto-detected — change only if your OmniGet runs on a different host.";
      return;
    }

    if (launchAppBtn) launchAppBtn.hidden = false;
    setDiscovery(
      "missing",
      "OmniGet doesn't seem to be running. Click Launch OmniGet or start the desktop app, then pair."
    );
  }

  revealBtn.addEventListener("click", () => {
    const next = tokenInput.type === "password" ? "text" : "password";
    tokenInput.type = next;
    revealBtn.textContent = next === "password" ? "Show" : "Hide";
    revealBtn.setAttribute("aria-pressed", String(next !== "password"));
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const endpoint = resolvedEndpoint();
    const token = tokenInput.value.trim();
    if (!token) {
      setStatus("Paste the pairing token first.", "error");
      return;
    }
    if (!isLoopbackEndpoint(endpoint)) {
      setStatus("Use a local address such as http://127.0.0.1:47720.", "error");
      return;
    }
    const saved = await saveBridgeConfig({ endpoint, token }).catch(() => false);
    if (!saved) {
      setStatus("The browser could not save this pairing. Check extension storage and try again.", "error");
      return;
    }
    setStatus("Saved. The extension will use this token from now on.", "ok");
  });

  if (launchAppBtn) {
    launchAppBtn.addEventListener("click", async () => {
      launchAppBtn.disabled = true;
      setStatus("Launching OmniGet…");
      await openOmnigetScheme("omniget://wake").catch(() => {});
      const online = await waitForBridgeOnline({ maxWaitMs: 10_000 });
      launchAppBtn.disabled = false;
      if (online.ok) {
        endpointInput.value = online.endpoint;
        launchAppBtn.hidden = true;
        setDiscovery("found", `Found ${describeApp(online.endpoint, online.version)}.`);
        setStatus("OmniGet is running. Click \"Pair in 1 click\" to connect.", "ok");
      } else {
        setStatus("Could not detect OmniGet after launch. Make sure the desktop app is installed.", "error");
      }
    });
  }

  let pairAbort = null;
  if (pairNowBtn) {
    pairNowBtn.addEventListener("click", async () => {
      pairAbort?.abort();
      pairAbort = typeof AbortController !== "undefined" ? new AbortController() : null;
      pairNowBtn.disabled = true;
      try {
        let endpoint = resolvedEndpoint();
        setStatus("Checking the app…");
        let health = await checkBridgeHealth(endpoint);
        if (!health.ok) {
          const found = await discoverBridgeEndpoint();
          if (found) {
            endpoint = found.endpoint;
            endpointInput.value = found.endpoint;
            health = { ok: true, version: found.version };
            if (launchAppBtn) launchAppBtn.hidden = true;
            setDiscovery("found", `Found ${describeApp(found.endpoint, found.version)}.`);
          } else {
            if (launchAppBtn) launchAppBtn.hidden = false;
            setStatus(`Could not reach OmniGet at ${endpoint}. Launch the app first.`, "error");
            return;
          }
        }
        const app = describeApp(endpoint, health.version);
        setStatus(`Waiting for approval in ${app}…`);
        const result = await requestOneClickPair(endpoint, {
          signal: pairAbort?.signal,
          onStatus: (stage) => {
            if (stage === "waiting-approval") {
              setStatus(`Approve the connection prompt in ${app}…`);
            }
          },
        }).catch(() => ({ ok: false }));
        if (result?.ok) {
          const { token } = await loadBridgeConfig();
          tokenInput.value = token || "";
          setDiscovery("found", `Paired with ${app}.`);
          setStatus("Paired — you're all set.", "ok");
          return;
        }
        if (result?.reason === "storage-failed") {
          setStatus("The browser could not save this pairing. Check extension storage and pair again.", "error");
          return;
        }
        if (result?.reason === "unsupported") {
          setStatus(
            `${app} requires opening the pairing window in Settings → Integrations → Browser extension first, then clicking Pair again.`,
            "error"
          );
          return;
        }
        if (result?.reason === "timeout") {
          setStatus("Approval timed out. Click \"Pair in 1 click\" again or paste a token under Advanced.", "error");
          return;
        }
        setStatus("Pairing failed. Check that OmniGet is running and try again.", "error");
      } finally {
        pairNowBtn.disabled = false;
      }
    });
  }

  testBtn.addEventListener("click", async () => {
    const endpoint = resolvedEndpoint();
    setStatus("Testing connection…");
    const result = await checkBridgeHealth(endpoint);
    if (result.ok) {
      const versionSuffix = result.version ? ` (v${result.version})` : "";
      setStatus(`Connected to OmniGet${versionSuffix} at ${endpoint}.`, "ok");
    } else {
      setStatus(
        `Could not reach OmniGet at ${endpoint}. Make sure the app is running.`,
        "error"
      );
    }
  });

  init();

  const captureDetails = document.getElementById("capture-rules");
  const extBody = document.getElementById("ext-rows");
  const typeBody = document.getElementById("type-rows");
  const regexBody = document.getElementById("regex-rows");
  const rulesStatus = document.getElementById("rules-status");
  const regexTestInput = document.getElementById("regex-test");
  const regexTestResult = document.getElementById("regex-test-result");
  const resetRulesBtn = document.getElementById("rules-reset");

  const RULES_SAVE_DEBOUNCE_MS = 500;
  const RESET_ARM_MS = 5000;

  let rulesLoaded = false;
  let rulesSaveTimer = null;
  let resetArmedTimer = null;

  function setRulesStatus(message, kind) {
    if (!rulesStatus) return;
    rulesStatus.textContent = message ?? "";
    rulesStatus.classList.remove("ok", "error");
    if (kind === "ok") rulesStatus.classList.add("ok");
    if (kind === "error") rulesStatus.classList.add("error");
  }

  function ruleInput(value, placeholder, extraClass) {
    const input = document.createElement("input");
    input.type = "text";
    input.value = typeof value === "string" ? value : "";
    input.placeholder = placeholder;
    input.autocomplete = "off";
    input.spellcheck = false;
    input.className = extraClass ? `rule-input ${extraClass}` : "rule-input";
    return input;
  }

  function ruleCheckbox(checked, label) {
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = checked;
    input.className = "rule-toggle";
    input.setAttribute("aria-label", label);
    input.addEventListener("change", scheduleRulesSave);
    return input;
  }

  function removeRowButton(tr, after) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "button small ghost";
    button.textContent = "Remove";
    button.addEventListener("click", () => {
      tr.remove();
      if (after) after();
      scheduleRulesSave();
    });
    return button;
  }

  function addCell(tr, child, className) {
    const td = document.createElement("td");
    if (className) td.className = className;
    if (child) td.append(child);
    tr.append(td);
    return td;
  }

  function sizeCell(tr) {
    const wrap = document.createElement("div");
    wrap.className = "rule-stack";
    const input = ruleInput("", "no limit", "size");
    const note = document.createElement("span");
    note.className = "hint";
    wrap.append(input, note);

    function refresh() {
      const described = describeSizeRule(input.value);
      note.textContent = described.text;
      note.classList.toggle("error", described.state === "invalid");
      input.classList.toggle("invalid", described.state === "invalid");
      tr.dataset.badSize = described.state === "invalid" ? "1" : "";
    }

    input.addEventListener("input", () => {
      refresh();
      scheduleRulesSave();
    });
    return { wrap, input, refresh };
  }

  function keyedRow(kind, rule) {
    const tr = document.createElement("tr");
    const field = kind === "ext" ? "ext" : "type";
    const enabled = ruleCheckbox(rule?.enabled !== false, kind === "ext" ? "Use this extension" : "Use this content type");
    const key = ruleInput(rule?.[field] ?? "", kind === "ext" ? ".mp4" : "video/mp4");
    const size = sizeCell(tr);

    function refreshKey() {
      const text = key.value.trim();
      const bad = text !== "" && !isNormalizedKey(kind, text);
      key.classList.toggle("invalid", bad);
      tr.dataset.badKey = bad ? "1" : "";
    }

    key.addEventListener("input", () => {
      refreshKey();
      scheduleRulesSave();
    });
    key.addEventListener("blur", () => {
      const normalized = normalizeRuleKey(kind, key.value);
      if (normalized !== key.value) {
        key.value = normalized;
        scheduleRulesSave();
      }
      refreshKey();
    });

    addCell(tr, enabled, "col-on");
    addCell(tr, key);
    addCell(tr, size.wrap);
    addCell(tr, removeRowButton(tr), "col-remove");

    size.input.value = typeof rule?.size === "string" ? rule.size : "";
    size.refresh();
    refreshKey();

    tr.readRule = () => ({ [field]: key.value, size: size.input.value, enabled: enabled.checked });
    return tr;
  }

  function isNormalizedKey(kind, text) {
    const bucket = kind === "ext" ? "extensions" : "contentTypes";
    return normalizeUserRules({ [bucket]: [kind === "ext" ? { ext: text } : { type: text }] })[bucket].length > 0;
  }

  function regexRow(rule) {
    const tr = document.createElement("tr");
    const enabled = ruleCheckbox(rule?.enabled !== false, "Use this rule");
    const pattern = ruleInput(rule?.pattern ?? "", "(^https://cdn\\.example\\.com/.*)&bytestart=.*", "pattern");
    const error = document.createElement("div");
    error.className = "hint error";
    const patternWrap = document.createElement("div");
    patternWrap.className = "rule-stack";
    patternWrap.append(pattern, error);

    const flags = ruleInput(rule?.flags ?? "ig", "ig", "flags");
    const ext = ruleInput(rule?.ext ?? "", "auto", "ext");

    const action = document.createElement("select");
    action.className = "rule-input action";
    action.setAttribute("aria-label", "What this rule does");
    for (const value of ["accept", "block"]) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = value === "accept" ? "Accept" : "Block";
      action.append(option);
    }
    action.value = rule?.action === "block" ? "block" : "accept";

    function refresh() {
      const text = pattern.value.trim();
      const [compiled] = compileRegexRules([{ pattern: text, flags: flags.value, enabled: true }]);
      const message = text === "" || !compiled ? "" : compiled.error ?? "";
      error.textContent = message;
      pattern.classList.toggle("invalid", message !== "");
      tr.dataset.badPattern = message !== "" ? "1" : "";
    }

    for (const field of [pattern, flags, ext]) {
      field.addEventListener("input", () => {
        refresh();
        refreshRegexTest();
        scheduleRulesSave();
      });
    }
    action.addEventListener("change", () => {
      refreshRegexTest();
      scheduleRulesSave();
    });
    enabled.addEventListener("change", refreshRegexTest);

    addCell(tr, enabled, "col-on");
    addCell(tr, patternWrap);
    addCell(tr, flags, "col-flags");
    addCell(tr, action, "col-action");
    addCell(tr, ext, "col-ext");
    addCell(tr, removeRowButton(tr, refreshRegexTest), "col-remove");

    refresh();
    tr.readRule = () => ({
      pattern: pattern.value,
      flags: flags.value,
      action: action.value,
      ext: ext.value,
      enabled: enabled.checked,
    });
    return tr;
  }

  function readRows(body) {
    if (!body) return [];
    return Array.from(body.rows)
      .filter(tr => typeof tr.readRule === "function")
      .map(tr => tr.readRule());
  }

  function currentDraft() {
    return {
      extensions: readRows(extBody),
      contentTypes: readRows(typeBody),
      regex: readRows(regexBody),
    };
  }

  function firstBadRow() {
    for (const body of [extBody, typeBody, regexBody]) {
      if (!body) continue;
      for (const tr of body.rows) {
        if (tr.dataset.badSize === "1") return "size rule";
        if (tr.dataset.badKey === "1") return "extension or content type";
        if (tr.dataset.badPattern === "1") return "pattern";
      }
    }
    return null;
  }

  function refreshRegexTest() {
    if (!regexTestInput || !regexTestResult) return;
    const result = describeRegexTest(regexTestInput.value, readRows(regexBody));
    regexTestResult.textContent = result.text;
    regexTestResult.classList.toggle("ok", result.state === "accepted");
    regexTestResult.classList.toggle("error", result.state === "blocked");
  }

  function renderRules(rules) {
    if (!extBody || !typeBody || !regexBody) return;
    extBody.replaceChildren(...rules.extensions.map(rule => keyedRow("ext", rule)));
    typeBody.replaceChildren(...rules.contentTypes.map(rule => keyedRow("type", rule)));
    regexBody.replaceChildren(...rules.regex.map(rule => regexRow(rule)));
    refreshRegexTest();
  }

  function scheduleRulesSave() {
    disarmReset();
    if (rulesSaveTimer !== null) clearTimeout(rulesSaveTimer);
    rulesSaveTimer = setTimeout(() => {
      rulesSaveTimer = null;
      void saveRulesNow();
    }, RULES_SAVE_DEBOUNCE_MS);
  }

  async function saveRulesNow() {
    const bad = firstBadRow();
    if (bad) {
      setRulesStatus(`Fix the highlighted ${bad} — nothing was saved.`, "error");
      return;
    }
    try {
      await saveCaptureRules(buildCaptureRules(currentDraft()));
      setRulesStatus("Capture rules saved.", "ok");
    } catch {
      setRulesStatus("Couldn't save the capture rules.", "error");
    }
  }

  function addRow(body, node) {
    if (!body) return;
    body.append(node);
    const input = node.querySelector("input[type=\"text\"]");
    if (input) input.focus();
  }

  function armReset() {
    if (!resetRulesBtn) return;
    resetRulesBtn.textContent = "Are you sure?";
    resetRulesBtn.classList.add("danger");
    resetArmedTimer = setTimeout(disarmReset, RESET_ARM_MS);
  }

  function disarmReset() {
    if (resetArmedTimer !== null) {
      clearTimeout(resetArmedTimer);
      resetArmedTimer = null;
    }
    if (!resetRulesBtn) return;
    resetRulesBtn.textContent = "Restore defaults";
    resetRulesBtn.classList.remove("danger");
  }

  if (resetRulesBtn) {
    resetRulesBtn.addEventListener("click", async () => {
      if (resetArmedTimer === null) {
        armReset();
        setRulesStatus("Click again to drop every change and restore the defaults.");
        return;
      }
      disarmReset();
      if (rulesSaveTimer !== null) {
        clearTimeout(rulesSaveTimer);
        rulesSaveTimer = null;
      }
      try {
        renderRules(await resetCaptureRules());
        setRulesStatus("Capture rules restored to the defaults.", "ok");
      } catch {
        setRulesStatus("Couldn't restore the defaults.", "error");
      }
    });
    resetRulesBtn.addEventListener("blur", disarmReset);
  }

  document.getElementById("ext-add")?.addEventListener("click", () => {
    addRow(extBody, keyedRow("ext", { ext: "", size: "", enabled: true }));
  });
  document.getElementById("type-add")?.addEventListener("click", () => {
    addRow(typeBody, keyedRow("type", { type: "", size: "", enabled: true }));
  });
  document.getElementById("regex-add")?.addEventListener("click", () => {
    addRow(regexBody, regexRow({ pattern: "", flags: "ig", action: "accept", ext: "", enabled: true }));
  });

  regexTestInput?.addEventListener("input", refreshRegexTest);

  if (captureDetails) {
    captureDetails.addEventListener("toggle", async () => {
      if (!captureDetails.open || rulesLoaded) return;
      rulesLoaded = true;
      try {
        renderRules(await loadCaptureRules());
      } catch {
        renderRules(defaultCaptureRules());
      }
    });
  }

  const takeoverDetails = document.getElementById("download-takeover");
  const takeoverEnabled = document.getElementById("takeover-enabled");
  const takeoverUnknown = document.getElementById("takeover-unknown");
  const takeoverMinKb = document.getElementById("takeover-min-kb");
  const takeoverBypass = document.getElementById("takeover-bypass");
  const takeoverSkipDomains = document.getElementById("takeover-skip-domains");
  const takeoverSkipExts = document.getElementById("takeover-skip-exts");
  const takeoverMagnet = document.getElementById("takeover-magnet");
  const overlayEnabled = document.getElementById("overlay-enabled");
  const overlayHideFullscreen = document.getElementById("overlay-hide-fullscreen");
  const takeoverSaveBtn = document.getElementById("takeover-save");
  const takeoverStatus = document.getElementById("takeover-status");
  let takeoverLoaded = false;

  function setTakeoverStatus(msg, kind) {
    if (!takeoverStatus) return;
    takeoverStatus.textContent = msg ?? "";
    takeoverStatus.classList.remove("ok", "error");
    if (kind === "ok") takeoverStatus.classList.add("ok");
    if (kind === "error") takeoverStatus.classList.add("error");
  }

  function splitCsv(text) {
    return String(text || "")
      .split(/[\n,]+/)
      .map((s) => s.trim())
      .filter(Boolean);
  }

  function loadTakeoverUi() {
    globalThis.chrome?.runtime?.sendMessage?.({ type: "getTakeoverConfig" }, (res) => {
      const cfg = res?.config;
      if (!cfg) return;
      if (takeoverEnabled) takeoverEnabled.checked = Boolean(cfg.enabled);
      if (takeoverUnknown) takeoverUnknown.checked = cfg.interceptUnknownSize === true;
      if (takeoverMinKb) takeoverMinKb.value = String(Number(cfg.minSizeKb) || 0);
      if (takeoverBypass) takeoverBypass.value = cfg.bypassModifier || "alt";
      if (takeoverSkipDomains) takeoverSkipDomains.value = (cfg.skipDomains || []).join(", ");
      if (takeoverSkipExts) takeoverSkipExts.value = (cfg.skipExtensions || []).join(", ");
      if (takeoverMagnet) takeoverMagnet.checked = cfg.interceptMagnet === true;
    });
    globalThis.chrome?.runtime?.sendMessage?.({ type: "getVideoOverlay" }, (res) => {
      if (overlayEnabled) overlayEnabled.checked = Boolean(res?.enabled);
      if (overlayHideFullscreen && typeof res?.hideInFullscreen === "boolean") {
        overlayHideFullscreen.checked = res.hideInFullscreen;
      }
    });
  }

  if (takeoverDetails) {
    takeoverDetails.addEventListener("toggle", () => {
      if (!takeoverDetails.open || takeoverLoaded) return;
      takeoverLoaded = true;
      loadTakeoverUi();
    });
  }

  overlayEnabled?.addEventListener("change", () => {
    const requested = Boolean(overlayEnabled.checked);
    globalThis.chrome?.runtime?.sendMessage?.({ type: "toggleVideoOverlay", enabled: requested }, (res) => {
      if (overlayEnabled && typeof res?.enabled === "boolean") overlayEnabled.checked = res.enabled;
      if (res?.ok === false) {
        setTakeoverStatus("Permission denied for floating video overlay.", "error");
      } else {
        setTakeoverStatus("Floating video overlay updated.", "ok");
      }
    });
  });

  overlayHideFullscreen?.addEventListener("change", () => {
    globalThis.chrome?.runtime?.sendMessage?.(
      { type: "setVideoOverlayPrefs", hideInFullscreen: Boolean(overlayHideFullscreen.checked) },
      () => {
        setTakeoverStatus("Floating video overlay updated.", "ok");
      }
    );
  });

  takeoverSaveBtn?.addEventListener("click", () => {
    const minKb = Math.max(0, Number(takeoverMinKb?.value) || 0);
    const config = {
      enabled: Boolean(takeoverEnabled?.checked),
      interceptUnknownSize: Boolean(takeoverUnknown?.checked),
      interceptMagnet: Boolean(takeoverMagnet?.checked),
      minSizeKb: minKb,
      bypassModifier: takeoverBypass?.value || "alt",
      skipDomains: splitCsv(takeoverSkipDomains?.value),
      skipExtensions: splitCsv(takeoverSkipExts?.value),
    };
    globalThis.chrome?.runtime?.sendMessage?.({ type: "saveTakeoverConfig", config }, (res) => {
      if (res?.ok) {
        setTakeoverStatus("Download takeover settings saved.", "ok");
      } else if (res?.reason === "permission_denied") {
        if (takeoverEnabled) takeoverEnabled.checked = false;
        setTakeoverStatus("Downloads permission was denied.", "error");
      } else {
        setTakeoverStatus("Could not save download takeover settings.", "error");
      }
    });
  });
}
