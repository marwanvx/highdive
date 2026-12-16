// Run: cargo build -p highdive-cli && dbus-run-session -- node crates/desktop/tests/manual/elements.mjs
// Private Xvfb, AT-SPI bus, GTK4 window and throwaway Chrome profile; never touches the live session or
// the portal. Checks that `highdive debug elements --list` puts a button, link and input within 3 px
// of where DevTools (Chrome) and the known layout (GTK4) say they are, and that password fields are absent.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const root = process.cwd();
const profile = mkdtempSync(join(tmpdir(), "highdive-elements-"));
const kids = [];
const start = (cmd, args, env = {}) => {
  const child = spawn(cmd, args, { stdio: ["ignore", "pipe", "ignore"], env: { ...process.env, ...env } });
  kids.push(child);
  return child;
};

const page = `<body style="margin:0">
<button style="position:absolute;left:100px;top:150px;width:120px;height:40px">Save</button>
<a href="https://example.org/" style="position:absolute;left:100px;top:220px">Docs link</a>
<input aria-label="Search box" style="position:absolute;left:100px;top:260px;width:200px">
<input type="password" aria-label="Secret" style="position:absolute;left:100px;top:300px"></body>`;

async function cdp(port) {
  for (let i = 0; i < 100; i++) {
    await sleep(100);
    try {
      const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const p = pages.find((p) => p.url.startsWith("data:"));
      if (p) return new WebSocket(p.webSocketDebuggerUrl);
    } catch {}
  }
  throw Error("no test page");
}

const near = (a, b) => Math.abs(a - b) <= 3;
function parse(output) {
  const rows = [];
  for (const line of output.split("\n")) {
    const m = line.match(/^ {4}(\w+) (-?\d+),(-?\d+) (\d+)x(\d+) (".*")$/);
    if (m) rows.push({ role: m[1], x: +m[2], y: +m[3], w: +m[4], h: +m[5], name: JSON.parse(m[6]) });
  }
  return rows;
}

try {
  const xvfb = start("Xvfb", ["-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp"]);
  const [display] = await new Promise((resolve) => xvfb.stdout.once("data", (d) => resolve(String(d).trim().split("\n"))));
  const env = { DISPLAY: `:${display}`, GDK_BACKEND: "x11", WAYLAND_DISPLAY: "", GTK_A11Y: "atspi" };
  Object.assign(process.env, env);
  delete process.env.WAYLAND_DISPLAY;
  start("/usr/libexec/at-spi-bus-launcher", ["--launch-immediately"]);
  await sleep(1000);
  start("python3", [join(root, "crates/desktop/tests/manual/elements_gtk.py"), "137", "83"]);
  await sleep(2500);
  start("google-chrome", [
    `--user-data-dir=${profile}`, "--ozone-platform=x11", "--force-renderer-accessibility", "--no-first-run",
    "--no-default-browser-check", "--disable-gpu", "--remote-debugging-port=0", "--window-position=500,60",
    "--window-size=700,600", "--new-window", "data:text/html," + encodeURIComponent(page),
  ]);
  let port;
  for (let i = 0; i < 100 && !port; i++) {
    await sleep(100);
    try { port = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n")[0]; } catch {}
  }
  const socket = await cdp(port);
  await sleep(3000);
  const evaluate = (expression) =>
    new Promise((resolve) => {
      const id = Math.floor(Math.random() * 1e9);
      socket.addEventListener("message", function once(m) {
        const r = JSON.parse(m.data);
        if (r.id === id) { socket.removeEventListener("message", once); resolve(r.result.result.value); }
      });
      socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
    });
  const truth = await evaluate(`(() => {
    const at = (s) => { const r = document.querySelector(s).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; };
    return { sx: screenX, sy: screenY, bar: outerHeight - innerHeight,
      save: at("button"), link: at("a"), input: at("input") };
  })()`);

  const run = () => execFileSync(process.env.HIGHDIVE_BIN ?? join(root, "target/debug/highdive"), ["debug", "elements", "--list"], { timeout: 10000, encoding: "utf8" });
  let out = run();
  console.log(out.replace(/ ".*"$/gm, ' "…"'));
  const rows = parse(out);
  const chrome = (name, role, [x, y, w, h]) => {
    const at = { x: truth.sx + x, y: truth.sy + truth.bar + y, w, h };
    const hit = rows.find((r) => r.name === name && r.role === role && near(r.x, at.x) && near(r.y, at.y));
    assert.ok(hit, `chrome ${role} "${name}" not within 3px of ${JSON.stringify(at)}`);
    assert.ok(near(hit.w, Math.round(w)) && near(hit.h, Math.round(h)), `size of ${name}`);
  };
  chrome("Save", "button", truth.save);
  chrome("Docs link", "link", truth.link);
  chrome("Search box", "textbox", truth.input);
  assert.ok(!rows.some((r) => r.name === "Secret"), "password field must not be listed");
  const gtk = (role, name, y) => {
    const hit = rows.find((r) => r.role === role && r.name === name && near(r.x, 137 + 20) && near(r.y, 83 + y));
    assert.ok(hit, `gtk ${role} "${name}" not at ${137 + 20},${83 + y}`);
  };
  gtk("button", "Save", 20);
  gtk("link", "Docs", 66);
  gtk("textbox", "", 112);
  assert.ok(!rows.some((r) => r.name === "just a label"), "labels are not interactive");
  const counts = execFileSync(process.env.HIGHDIVE_BIN ?? join(root, "target/debug/highdive"), ["debug", "elements"], { timeout: 10000, encoding: "utf8" });
  console.log(counts);
  assert.ok(!/Save|Docs|Search/.test(counts), "the coverage report prints no names");
  console.log("elements.mjs: ok");
} finally {
  for (const k of kids) k.kill();
  try { execFileSync("pkill", ["-f", `user-data-dir=${profile}`], { stdio: "ignore" }); } catch {}
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
