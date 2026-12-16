# Tasks

## 1. Element map

- [x] 1.1 GNOME extension D-Bus method returning window rectangles, focus and stacking; verify against a test window at a known position. Verified in a headless GNOME Shell 50.1: a 400x300 GTK4 window came back as a 400x300 frame centred on the 1280x800 monitor; non-owners get AccessDenied; a notification banner rect arrives
- [ ] 1.2 AT-SPI walker (time-boxed ≤80 ms, visible interactive roles) + versioned stream transform; verify the Chrome probe page buttons map to screen within 3 logical px
- [ ] 1.3 Coverage report command over open windows; verify it runs on the isolated test apps and record per-app element counts in the PR

## 2. Using the map

- [ ] 2.1 Set-of-marks rendering on model frames and the element-id tools (list, click, type, read text); verify a test where "click #7" hits element 7's centre
- [ ] 2.2 Test bilingual ambiguity prompts, unique Send confirmation, hostile labels, masked fields and stale marks after hotplug across all targeting modes
- [ ] 2.3 Vision fallback with timeline mode tag; verify a window with no elements records "vision"

## 3. Enablement

- [ ] 3.1 Doctor check + wizard step for desktop and browser accessibility with consent; verify enabling makes the probe page elements appear
- [ ] 3.2 Measure Chrome CPU with accessibility on vs off on the i7-2600; verify numbers are recorded and the default is set from them
