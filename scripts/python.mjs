import { spawnSync } from "node:child_process";

const probe = ["-c", "import sys; sys.exit(sys.version_info < (3, 9))"];
const name = ["python3", "python", "py"].find((n) => spawnSync(n, probe, { stdio: "ignore" }).status === 0);
if (!name) {
  console.error("Python 3.9 or newer was not found.");
  process.exit(127);
}
process.exit(spawnSync(name, process.argv.slice(2), { stdio: "inherit" }).status ?? 1);
