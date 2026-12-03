import { describe, expect, it, vi } from "vitest";
import { dispatchRpc, normalizeBaseUrl, probeWebServer } from "./index";

describe("web-bridge", () => {
  it("normalizes trailing slashes from base URLs", () => {
    expect(normalizeBaseUrl("http://127.0.0.1:47740///")).toBe("http://127.0.0.1:47740");
    expect(normalizeBaseUrl("")).toBe("");
    expect(normalizeBaseUrl(undefined)).toBe("");
  });

  it("probes capabilities and validates server mode", async () => {
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(
        JSON.stringify({
          mode: "server",
          version: "1.0.2",
          auth_required: false,
          web_frontend: "svelte",
          features: { tube: true, music: true, downloads: true, rpc: true, media_proxy: true },
          tools: { yt_dlp: true, ffmpeg: true },
          rpc_commands: ["tube_search", "get_queue"],
        }),
        { status: 200 },
      ),
    );
    const caps = await probeWebServer("http://127.0.0.1:47740", mockFetch as unknown as typeof fetch);
    expect(caps?.mode).toBe("server");
    expect(caps?.rpc_commands).toContain("tube_search");
  });

  it("returns null when capabilities endpoint is not an OmniGet server", async () => {
    const mockFetch = vi.fn().mockResolvedValue(new Response("not found", { status: 404 }));
    const caps = await probeWebServer("http://127.0.0.1:47740", mockFetch as unknown as typeof fetch);
    expect(caps).toBeNull();
  });

  it("short-circuits desktop-only Tauri plugin commands", async () => {
    const mockFetch = vi.fn();
    const res = await dispatchRpc("plugin:window|set_title", {}, { fetchImpl: mockFetch as unknown as typeof fetch });
    expect(res).toBeNull();
    expect(mockFetch).not.toHaveBeenCalled();
  });

  it("forwards RPC calls with bearer token and parses JSON", async () => {
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify([{ id: "job-1" }]), { status: 200 }),
    );
    const res = await dispatchRpc(
      "get_queue",
      {},
      {
        baseUrl: "http://127.0.0.1:47740",
        token: "tok-123",
        fetchImpl: mockFetch as unknown as typeof fetch,
      },
    );
    expect(res).toEqual([{ id: "job-1" }]);
    expect(mockFetch).toHaveBeenCalledWith(
      "http://127.0.0.1:47740/api/v1/rpc/get_queue",
      expect.objectContaining({
        method: "POST",
        headers: expect.objectContaining({
          Authorization: "Bearer tok-123",
        }),
      }),
    );
  });

  it("invokes onAuthRequired on 401 responses", async () => {
    const onAuthRequired = vi.fn();
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ error: "authentication required" }), { status: 401 }),
    );
    await expect(
      dispatchRpc(
        "get_queue",
        {},
        {
          baseUrl: "http://127.0.0.1:47740",
          fetchImpl: mockFetch as unknown as typeof fetch,
          onAuthRequired,
        },
      ),
    ).rejects.toThrow("Authentication required");
    expect(onAuthRequired).toHaveBeenCalledTimes(1);
  });
});
