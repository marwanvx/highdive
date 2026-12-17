# Tasks

## 1. Element map

- [x] 1.1 GNOME extension D-Bus method returning window rectangles, focus and stacking; verify against a test window at a known position. Verified in a headless GNOME Shell 50.1: a 400x300 GTK4 window came back as a 400x300 frame centred on the 1280x800 monitor; non-owners get AccessDenied; a notification banner rect arrives
- [x] 1.2 AT-SPI walker (time-boxed ≤80 ms, visible interactive roles) + versioned stream transform; verify the Chrome probe page buttons map to screen within 3 logical px. Verified with `tests/manual/elements.mjs` (Chrome 159 on a data: page and a GTK4 window under Xvfb, both within 3 px, password field absent); 14 Chrome elements in 10 ms, 60 on a 5000-control page in 40 ms. Not run on a live GNOME Wayland session (needs the extension installed); the size check refuses a window whose accessible size differs from the Shell's
- [x] 1.3 Coverage report command over open windows; verify it runs on the isolated test apps and record per-app element counts in the PR. `highdive debug elements [--list]`; `tests/manual/elements.mjs` runs it on the isolated Chrome and GTK4 apps: chrome 14 elements (button=10 link=1 tab=1 textbox=2, 15 ms), GTK4 3 (button=1 link=1 textbox=1, 12 ms); the counts-only report prints no names

## 2. Using the map

- [x] 2.1 Set-of-marks rendering on model frames and the element-id tools (list, click, type, read text); verify a test where "click #7" hits element 7's centre. `Elements::{list, click, type_text, marks}` and `Scene::marks`; tests: click #7 is the centre of element 7, ids go stale after a map change until shown again, marks only on the model copy and under the masks. The agent registry wires them: `elements`, and `click`, `move`, `scroll` and `type_text` by element number (the map is re-read on every use, so a changed window rejects the id), numbers drawn on Portal frames (X11 frames stay unnumbered); `read_text` (agent-loop 2.5) is not wired yet
- [ ] 2.2 Test bilingual ambiguity prompts, unique Send confirmation, hostile labels, masked fields and stale marks after hotplug across all targeting modes
- [ ] 2.3 Vision fallback with timeline mode tag; verify a window with no elements records "vision"

## 3. Enablement

- [ ] 3.1 Doctor check + wizard step for desktop and browser accessibility with consent; verify enabling makes the probe page elements appear
- [ ] 3.2 Measure Chrome CPU with accessibility on vs off on the i7-2600; verify numbers are recorded and the default is set from them
