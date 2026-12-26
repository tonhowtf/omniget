import { readText } from "@tauri-apps/plugin-clipboard-manager";

// WHY: navigator.clipboard.readText() makes WKWebView open a paste menu that stops the whole app until it is clicked.
export async function clipboardText(): Promise<string> {
  try {
    return (await readText()) ?? "";
  } catch {
    return "";
  }
}
