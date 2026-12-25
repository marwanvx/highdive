# Multi-app task suite

`highdive bench --apps` measures whether the agent can operate ordinary desktop apps. Its tasks cover a text editor, a file manager, a calculator, a browser, Settings, an office suite, and two jobs over many files (renaming by a pattern, totalling a column) that need no app. Each task is a plain request ("rename old-name.txt to report-2026.txt") and a check of the real outcome: a file with the right text, a file moved or gone, a setting, or the answer the agent reported. The check never looks at which tools were used, so any engine, and any way of working, is scored the same. A pass also needs the run to end as an answer: `done` with success, or a text reply. A change to the agent is judged by this pass rate, not by one app.

## Run it

Build first (`cargo build --locked -p highdive-cli`), then from the checkout:

```sh
target/debug/highdive bench --apps --engine fake --strict      # proves the harness; no app, no model
target/debug/highdive bench --apps --engine codex              # the full suite on the signed-in Codex CLI
target/debug/highdive bench --apps --engine codex --only calc-power  # one task, by its exact id
target/debug/highdive bench --apps --engine compatible --model <id>   # your compatible endpoint
target/debug/highdive bench --apps --list                             # prints the tasks
```

Output is one line per task (PASS, FAIL or SKIP with a short reason, and what its replies cost), then the total pass rate, the skipped count and the wall time. The same data is written as JSON to `target/bench-apps.json` (`--json <file>` changes the path; `target/` is not committed). The pass rate counts tasks that ran. With a real engine, a task is skipped, not failed, when a program it needs is not installed (the SKIP line names it); the fake engine needs no apps. `HIGHDIVE_BENCH_TRACE=1` prints every tool call and result; set to an existing folder it also saves each screenshot there.

**A real run costs money or quota**: `codex` uses your ChatGPT plan, `compatible` bills your endpoint account. Every task is a full conversation with screenshots and may run up to 5 minutes. Try `--only` on one or two tasks first. The fake engine costs nothing and is what CI runs (`--engine fake --strict`).

## Tasks on public sites

Ten more tasks, category `real`, are longer (about 5 to 20 steps) and use public websites in the browser, with the text editor and calculator, one of them asked in Arabic. They need the network, so a plain `bench --apps` and CI do not run them:

```sh
target/debug/highdive bench --apps --engine codex --only real            # all ten
target/debug/highdive bench --apps --engine codex --only real-book-find  # one
```

They only read and search: no account, login, posting or purchase. The sites are sandboxes made for automation (toscrape.com, scrapethissite.com) or reference pages whose answers do not move (RFC 9110, python.org release dates, gov.uk 2027 holidays, NASA's fact sheet, Arabic Wikipedia), so the checks are fixed and make no requests. A failure after a site changed is a stale task: check the page first. Numbers may be spelled either way (7:45 or 07:45, 12,756 or 12756, Arabic digits).

## What each reply cost

Each line shows the model replies, actions per reply (tool calls, a `do` call counted as its steps), look-only replies (every action only looked or waited), input tokens, the share of them the provider served from its cache, and output tokens. The JSON has the same totals per row and, under `per_reply`, each reply's milliseconds to first output and to the end and its input, cached, output and thinking tokens. For Codex the end is the reply's first tool call or finished message: it reports tokens only after the calls have run. A number the engine did not give is `?` (null), never zero; the fake engine gives no tokens.

`--repeat <n>` runs each task n times and adds the median and range per task (`tasks` in the JSON). `--speed faster|smarter` sets a real engine's thinking level (default faster): Codex low or high; key engines ask for the least thinking on faster and leave the provider's default on smarter. To compare them, each command below is 3 real runs:

```sh
target/debug/highdive bench --apps --engine codex --only editor-replace-word --repeat 3 --speed faster --json target/faster.json
target/debug/highdive bench --apps --engine codex --only editor-replace-word --repeat 3 --speed smarter --json target/smarter.json
```

The live app records the same numbers in its timing log: `highdive timing` prints one `reply ...` line per model reply.

## What a session is

Every task runs alone, in a fresh session that `bench --apps` makes and removes:

- its own Xvfb display (`xvfb-run -a` picks a free number, so worktrees never share one), 1280x720, and its own D-Bus session;
- a temporary HOME with fresh XDG config, data, cache, state and runtime folders, and the task's fixture files (Documents, Downloads, Desktop, ...);
- GSettings in a key file inside that HOME, so a Settings task changes nothing on the user's desktop and the check reads the same file the app wrote;
- no Wayland display, session manager, keyring or ssh agent of the user, and the default XDG data directories only;
- a bare window manager inside the harness (`crates/agent/src/suite/wm.rs`), because Xvfb has none and the X11 backend lists, focuses and raises windows through EWMH;
- for a real engine, the user's own home folder is hidden under an empty one with bubblewrap (`bwrap`), keeping only this program and, for Codex, its login folder and the tree Codex is installed in, so an absolute path the model remembers cannot reach the user's files. Chrome's own sandbox cannot start inside bubblewrap, so `web` and `real` tasks run without this cover and can read your home folder. Every request ends with "(Your home folder is ...)" so the model does not guess;
- the environment is set before the D-Bus session starts, so services the bus activates (many apps are D-Bus activated) inherit the session's HOME, X display and runtime folder, never the user's;
- GTK portals off (`GTK_USE_PORTAL=0`), so a GTK app opens its own file dialog in-process. A GNOME desktop with a portal opens the dialog in another process; that path needs a real session and is not measured here;
- after the task, every process that still carries the session's marker is killed.

There are two real engines, and the `--engine` flag is the consent. `codex` uses your signed-in Codex CLI: the session config names it and `CODEX_HOME` points at your login. `compatible --model <id>` uses the `base_url` from your own `config.toml` and your stored key, passed on standard input. The session also takes your default browser (`mimeapps.list`), the `codex` found on your `PATH` (not your `codex_path`), and every environment variable not listed above.

## Limits to know before reading a number

- A suite session has no compositor, so GTK4 and libadwaita apps can be captured there. A desktop X11 session with a compositor refuses them; see [compatibility](COMPATIBILITY.md).
- Tasks that ask for an answer (calculator, page title, largest file) can be answered without the app. The numbers are chosen to be hard to guess, but a correct answer is evidence of the answer, not of the app's use.
- The two office tasks need LibreOffice. Firefox on Ubuntu is a snap and will not start in a private HOME.
- Chrome starts from a profile that has finished its first run; the terms dialog is not part of the measure.
- Approval requests are granted, like an attentive user in a throwaway session, and counted in the row ("2 approvals granted"). Tasks avoid deletion and similar actions.
- `browser-collect-facts` shows one fact per local page and checks that all of them reach one file. It does not check that the model used `note`.
- The fake engine writes the expected outcome directly, except for the two many-file tasks, which it does with a `script` call so the tool runs on real files. It proves the session, the fixtures, the checks and the scoring, not any app.

## Add a task

Add an `AppTask` to `APP_TASKS` in `crates/agent/src/suite/apps.rs`: the files the session starts with, the request, and the `Want`s that must hold afterwards. A unit test requires that doing nothing fails every task and that the reference solution passes it. Do not name an app's menus, buttons or dialogs in the request, and do not add code for one app: the request is what a person would say.
