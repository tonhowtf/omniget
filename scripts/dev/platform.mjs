import { spawnSync } from "node:child_process";

export const isBuildOutput = (file) => /(^|[\\/])(target|binaries)([\\/]|$)/.test(file);

export const executable = (name, platform = process.platform) => (platform === "win32" ? `${name}.exe` : name);

// WHY: a Windows DLL exports at most 65535 symbols and the shared crates have more, so the linker refuses it there.
export const wantsDylib = (env, argv, platform = process.platform) =>
  platform !== "win32" && (env.OMNIGET_DEV_DYLIB === "1" || argv.includes("--dylib"));

export function stopTree(child, signal) {
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
    return;
  }
  try {
    process.kill(-child.pid, signal);
  } catch (error) {
    if (error.code !== "ESRCH") throw error;
  }
}
