"""Loopback-only desktop smoke test. Run through the private Xvfb command in docs/WORKFLOW.md."""

import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import tkinter as tk
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


STEPS = ["Inspect test window", "Activate button", "Check result"]
CALLS = [
    ("plan", {"steps": STEPS, "current": 1}),
    ("screenshot", {}),
    ("plan", {"steps": STEPS, "current": 2}),
    ("click", {"at": {"x": 585, "y": 454}}),
    ("plan", {"steps": STEPS, "current": 3}),
    ("done", {"success": True, "summary": "Activated the test button."}),
    ("done", {"success": True, "summary": "Follow-up complete."}),
    ("click", {"at": {"x": 99999, "y": 450}}),
    ("done", {"success": True, "summary": "Incorrect success claim."}),
    # The first unsupported claim gets one correction; repeating it ends the task unsuccessfully.
    ("done", {"success": True, "summary": "Repeated incorrect claim."}),
]
images = []
stalled = threading.Event()
release = threading.Event()
next_round = threading.Event()
early_finish = threading.Event()


class ScriptedProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        assert not self.headers.get("authorization")
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        messages = json.dumps(body["messages"])
        assert "interrupted; result unknown" not in messages
        index = len(images)
        images.append("data:image/png" in messages)
        if index == len(CALLS):
            stalled.set()
            release.wait(7)
            return
        if index == 4:
            next_round.set()
        name, args = CALLS[index]
        call = {
            "index": 0, "id": f"test{index}", "type": "function",
            "function": {"name": name, "arguments": json.dumps(args)},
        }
        event = {"choices": [{"delta": {"tool_calls": [call]}, "finish_reason": "tool_calls"}]}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        self.wfile.write(f"data: {json.dumps(event)}\n\ndata: [DONE]\n\n".encode())

        if index == 3:
            # Hold the HTTP body open after the terminal event. Another handler
            # must receive the next request without waiting for this one to close.
            self.wfile.flush()
            if next_round.wait(5):
                early_finish.set()


def isolated_env(home, port):
    env = {k: os.environ[k] for k in ("DISPLAY", "PATH", "XAUTHORITY")}
    env.update(HOME=str(home), XDG_RUNTIME_DIR=str(home), XDG_SESSION_TYPE="x11",
               QT_QPA_PLATFORM="xcb", LANG="C.UTF-8",
               DBUS_SESSION_BUS_ADDRESS=f"unix:path={home}/unused")
    for key in ["CONFIG", "DATA", "STATE"]:
        (home / key / "highdive").mkdir(parents=True)
        env[f"XDG_{key}_HOME"] = str(home / key)
    (home / "CONFIG/highdive/config.toml").write_text(f"""
engine = "compatible"
provider_consent = true
model = "script"
base_url = "http://127.0.0.1:{port}/v1"
daily_spend_cap_usd = 100
spoken_replies = false
""")
    return env


def exercise(binary, env):
    root = tk.Tk()
    root.title("Test fixture")
    root.geometry("350x188+410+360")
    clicks = []

    def press():
        clicks.append(True)
        button.config(text="Test complete", bg="green")

    button = tk.Button(root, text="Test", command=press)
    button.pack(expand=True, fill="both")
    root.update()
    root.focus_force()
    root.update()
    for i, request in enumerate(["Activate test button", "Follow up", "Click outside", "Wait"]):
        client = subprocess.Popen([binary, "ask", request], env=env, stdin=subprocess.DEVNULL)
        try:
            deadline = time.monotonic() + 18
            while client.poll() is None:
                if time.monotonic() > deadline:
                    raise TimeoutError(request)
                root.update()
                time.sleep(0.01)
                if i == 3 and stalled.is_set():
                    start = time.monotonic()
                    subprocess.run([binary, "stop"], env=env, check=True, timeout=2)
                    assert client.wait(timeout=2) != 0
                    print(f"Stop during stalled request took {time.monotonic() - start:.3f} s")
                    release.set()
                    break
            assert client.returncode == (0 if i <= 1 else 1)
            if i == 0:
                assert early_finish.wait(1), "reader waited for EOF after [DONE]"
                trace = subprocess.check_output([binary, "timing"], env=env, text=True)
                for mark in ("send", "first_data", "stream_end", "call_validated",
                             "dispatch_finished", "capture_ok", "png_ready", "verify", "complete"):
                    assert mark in trace, trace
                assert request not in trace
                print("PASS — next round before HTTP close and private timing trace")
        finally:
            if client.poll() is None:
                client.kill()
                client.wait()
    assert len(clicks) == 1 and release.is_set()
    assert len(images) == 11 and images[2] and images[4]
    assert not images[1] and not images[6]
    print("PASS — one activation, fresh pictures, clean follow-up, false success blocked, stop")
    root.destroy()


def main():
    if not __debug__ or os.environ.get("HIGHDIVE_TEST_XVFB") != "1" or os.getenv("WAYLAND_DISPLAY"):
        raise SystemExit("Use the dedicated Xvfb command in docs/WORKFLOW.md")
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp, ThreadingHTTPServer(("127.0.0.1", 0), ScriptedProvider) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = isolated_env(Path(tmp), server.server_port)
        launcher = subprocess.Popen([binary], env=env)
        try:
            for _ in range(100):
                if (Path(tmp) / "highdive/control.sock").exists():
                    break
                time.sleep(0.05)
            time.sleep(1)
            assert launcher.poll() is None
            exercise(binary, env)
        finally:
            release.set()
            launcher.terminate()
            launcher.wait(timeout=3)
            server.shutdown()


if __name__ == "__main__":
    main()
