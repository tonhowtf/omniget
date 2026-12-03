export async function init() {
  if (!("__TAURI_INTERNALS__" in window)) {
    const { probeWebServer, installWebBridge } = await import("$lib/web-bridge");
    const serverBase = import.meta.env.VITE_OMNIGET_SERVER ?? "";
    const capabilities = await probeWebServer(serverBase);
    if (capabilities) {
      installWebBridge({ baseUrl: serverBase, capabilities });
      return;
    }
    if (import.meta.env.DEV) {
      const { installBrowserPreview } = await import("$lib/dev/browser-preview");
      installBrowserPreview();
    }
  }
}
