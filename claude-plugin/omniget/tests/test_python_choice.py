import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CHOOSER = ROOT / "scripts" / "python.sh"


@unittest.skipUnless(shutil.which("bash"), "bash is not installed")
class PythonChoice(unittest.TestCase):
    def run_with(self, names, **options):
        with tempfile.TemporaryDirectory() as folder:
            for name, body in names.items():
                path = Path(folder) / name
                path.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
                path.chmod(0o755)
            env = {**os.environ, "PATH": folder}
            code = "import sys; print(sys.stdin.read())"
            return subprocess.run(
                [shutil.which("bash"), str(CHOOSER), "-c", code],
                env=env, capture_output=True, text=True, **options,
            )

    @unittest.skipIf(os.name == "nt", "the fake programs are shell scripts")
    def test_a_python3_that_only_opens_a_store_is_skipped(self):
        real = f'exec "{sys.executable}" "$@"'
        done = self.run_with({"python3": "exit 49", "python": real}, input="hello")
        self.assertEqual((done.returncode, done.stdout.strip()), (0, "hello"))

    @unittest.skipIf(os.name == "nt", "the fake programs are shell scripts")
    def test_no_python_says_so(self):
        done = self.run_with({"python3": "exit 49"}, input="")
        self.assertEqual(done.returncode, 127)
        self.assertIn("Python 3.9", done.stderr)

    def test_both_hooks_go_through_the_choice(self):
        hooks = json.loads((ROOT / "hooks" / "hooks.json").read_text(encoding="utf-8"))["hooks"]
        for event, verb in (("UserPromptSubmit", "recall"), ("Stop", "retain")):
            command = hooks[event][0]["hooks"][0]["command"]
            self.assertIn("scripts/python.sh", command)
            self.assertTrue(command.endswith(f" {verb}"), command)


class HookInput(unittest.TestCase):
    def test_accents_reach_omniget_whatever_the_system_encoding_is(self):
        asked = []

        class Memory(BaseHTTPRequestHandler):
            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                asked.append(body["params"]["arguments"]["query"])
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"{}")

            def log_message(self, *args):
                pass

        server = HTTPServer(("127.0.0.1", 0), Memory)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.handle_request, daemon=True).start()
        prompt = "qual é a canção?"
        env = {
            **os.environ,
            "OMNIGET_MCP_URL": f"http://127.0.0.1:{server.server_port}/mcp",
            "OMNIGET_MEMORY_TOKEN": "test",
            "PYTHONIOENCODING": "cp1252",
        }
        subprocess.run(
            [sys.executable, str(ROOT / "scripts" / "memory_hook.py"), "recall"],
            env=env, input=json.dumps({"prompt": prompt}, ensure_ascii=False).encode("utf-8"),
            capture_output=True, timeout=30,
        )
        self.assertEqual(asked, [prompt])


if __name__ == "__main__":
    unittest.main()
