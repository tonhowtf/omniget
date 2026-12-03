import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { lexRust, lexSvelte, lexScript, runIpcCheck } from "./check-ipc.mjs";

test("lexRust masks raw strings, nested block comments, and char literals preserving lines", () => {
  const src = [
    'const A: &str = r#"emit("fake_in_raw")"#;',
    'const B: &str = br##"quote "# still raw"##;',
    "/* outer /* inner emit(\"fake_in_comment\") */ still comment */",
    "let c = '\"'; // trailing comment \"unclosed",
    'app.emit("real-event", ());',
  ].join("\n");
  const { code, mask } = lexRust(src);
  assert.equal(code.split("\n").length, src.split("\n").length);
  assert.equal(mask.split("\n").length, src.split("\n").length);
  assert.ok(!code.includes("fake_in_comment"));
  assert.ok(!mask.includes("fake_in_raw"));
  assert.ok(!mask.includes("still raw"));
  assert.ok(code.includes("fake_in_raw"));
  assert.ok(mask.includes("app.emit("));
  assert.ok(code.includes('"real-event"'));
});

test("lexSvelte extracts script blocks and template expressions while skipping HTML comments and styles", () => {
  const src = [
    '<script lang="ts">',
    '  import { invoke } from "@tauri-apps/api/core";',
    "  // invoke(\"commented\")",
    '  const x = `tpl ${invoke("from_tpl")}`;',
    "</script>",
    "<!-- {invoke('in_html_comment')} -->",
    "<style>.foo { content: '{invoke(\"in_style\")}'; }</style>",
    '<button onclick={() => invoke("from_markup")}>Go</button>',
  ].join("\n");
  const { code, mask } = lexSvelte(src);
  assert.equal(code.split("\n").length, src.split("\n").length);
  assert.ok(!code.includes("commented"));
  assert.ok(!code.includes("in_html_comment"));
  assert.ok(!code.includes("in_style"));
  assert.ok(mask.includes("invoke("));
  assert.ok(code.includes('"from_tpl"'));
  assert.ok(code.includes('"from_markup"'));
});

test("lexScript masks template strings and regex literals with slashes", () => {
  const src = [
    'const re = /"not a string"\\//g;',
    'const msg = `prefix ${call("inside_tpl")} suffix`;',
  ].join("\n");
  const { code, mask } = lexScript(src);
  assert.ok(!mask.includes("not a string"));
  assert.ok(mask.includes("call("));
  assert.ok(code.includes('"inside_tpl"'));
});

test("runIpcCheck validates commands/events on fixture project and skips vendor/", async () => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-check-ipc-"));
  try {
    mkdirSync(join(dir, "src"), { recursive: true });
    mkdirSync(join(dir, "src-tauri", "src"), { recursive: true });
    mkdirSync(join(dir, "src-tauri", "vendor", "thirdparty"), { recursive: true });
    mkdirSync(join(dir, "scripts"), { recursive: true });

    writeFileSync(
      join(dir, "src-tauri", "src", "handlers.rs"),
      `pub fn handler() {\n  tauri::generate_handler![\n    cmd_ok,\n    cmd_multiline,\n  ];\n}\n`,
    );
    writeFileSync(
      join(dir, "src-tauri", "src", "events.rs"),
      `const EVT_NAME: &str = "good-event";\npub fn fire(app: &App) {\n  app.emit(\n    EVT_NAME,\n    (),\n  );\n}\n`,
    );
    writeFileSync(
      join(dir, "src-tauri", "vendor", "thirdparty", "lib.rs"),
      `pub const VENDOR_CONST: &str = "vendor-only-event";\npub fn f(a: &A) { a.emit(VENDOR_CONST, 1); }\n`,
    );
    writeFileSync(
      join(dir, "src", "app.ts"),
      [
        'import { invoke } from "@tauri-apps/api/core";',
        'import { listen } from "@tauri-apps/api/event";',
        'invoke("cmd_ok");',
        "invoke(\n  \"cmd_multiline\"\n);",
        'invoke("cmd_missing");',
        'listen("good-event", () => {});',
        'listen("vendor-only-event", () => {});',
      ].join("\n"),
    );

    const { result, exitCode } = await runIpcCheck(dir);
    assert.equal(exitCode, 1);
    assert.equal(result.ok, false);
    assert.equal(result.registered, 2);
    assert.equal(result.invokeSites, 3);
    assert.equal(result.listenSites, 2);
    assert.ok(result.errors.some((e) => e.includes('invoke("cmd_missing")')));
    assert.ok(result.errors.some((e) => e.includes('listen("vendor-only-event")')));
    assert.equal(result.errors.length, 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
