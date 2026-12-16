// Run from the repo root after cargo build. Keep the pointer over the fullscreen page.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

if (process.env.HIGHDIVE_LIVE_PORTAL !== "1") process.exit(0);

async function connect(profile) {
  for (let attempt = 0; attempt < 100; attempt++) {
    await sleep(100);
    const portFile = join(profile, "DevToolsActivePort");
    let port;
    try {
      port = readFileSync(portFile, "utf8").split("\n")[0];
    } catch (error) {
      if (error.code === "ENOENT") continue;
      throw error;
    }
    const response = await fetch(`http://127.0.0.1:${port}/json/list`);
    const page = (await response.json()).find(p => p.url.startsWith("data:"));
    if (!page) continue;
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    await once(socket, "open", { signal: AbortSignal.timeout(3000) });
    return socket;
  }
  throw Error("No test page in the temporary Chrome profile");
}

async function check(platform) {
  const profile = mkdtempSync(join(tmpdir(), "highdive-chrome-"));
  const chrome = spawn("google-chrome", [
    `--user-data-dir=${profile}`, `--ozone-platform=${platform}`,
    "--no-first-run", "--no-default-browser-check", "--remote-debugging-port=0",
    "--start-fullscreen", "--new-window", "data:text/html,<body style='height:50000px'>Scroll test",
  ], { stdio: "ignore" });
  const exited = once(chrome, "exit");
  try {
    const socket = await connect(profile);
    let id = 0;
    async function position() {
      const expression = "document.hasFocus() && innerHeight === screen.height && window.scrollY";
      socket.send(JSON.stringify({ id: ++id, method: "Runtime.evaluate", params: { expression } }));
      const signal = AbortSignal.timeout(3000);
      while (true) {
        const [message] = await once(socket, "message", { signal });
        const reply = JSON.parse(message.data);
        if (reply.id === id) return reply.result.result.value;
      }
    }
    await sleep(1500);
    assert.equal(await position(), 0, "Expected a focused fullscreen test page");
    for (const [direction, expected] of [["down", 360], ["up", 0]]) {
      execFileSync("target/debug/highdive", ["debug", "scroll", direction], { timeout: 5000 });
      await sleep(850);
      const y = await position();
      console.log(platform, direction, y);
      assert.equal(y, expected);
    }
  } finally {
    chrome.kill();
    await exited;
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

await check("wayland");
await check("x11");
