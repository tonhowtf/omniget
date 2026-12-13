import { describe, expect, it } from "vitest";
import { clientTokenHint } from "./mcp-servers";

describe("MCP setup credentials", () => {
  it("explains how to enter a separate token for each interactive command", () => {
    expect(clientTokenHint("Hermes Agent")).toBe("mcp_connections.hermes_hint");
    expect(clientTokenHint("Claude Code")).toBe("mcp_connections.claude_code_hint");
  });

  it("does not ask for a separate token when the configuration already has it", () => {
    expect(clientTokenHint("Cursor")).toBeNull();
    expect(clientTokenHint(undefined)).toBeNull();
  });
});
