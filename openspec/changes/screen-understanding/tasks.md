# Tasks

## 1. Element map

- [x] 1.1 Expose GNOME Shell window rectangles, focus and stacking over D-Bus. [PR #28](https://github.com/marwanvx/highdive/pull/28) records a headless GNOME 50.1 run: a centered 400×300 GTK4 window on a 1280×800 monitor, a notification rectangle and a refused non-owner. See `gnome-extension/extension.js` and `crates/desktop/src/capture/filter/gnome.rs`.
- [x] 1.2 Walk visible controls with an 80 ms per-window traversal budget; bind the result to the current transform. The isolated Chrome/GTK4 probe in [PR #32](https://github.com/marwanvx/highdive/pull/32) matched controls within 3 logical pixels, excluded password fields and returned 60 visible controls from a 5,000-control Chrome page in about 40 ms. `crates/desktop/src/elements/atspi.rs` caps results at 150; the traversal budget is not an end-to-end latency guarantee or a live GNOME/KDE result.
- [x] 1.3 Report counts by app without names using `highdive debug elements` (`--list` requests details). [PR #32](https://github.com/marwanvx/highdive/pull/32) reported Chrome: 14 (10 buttons, one link, one tab, two textboxes); GTK4: three (one button, one link, one textbox). Reproduction: `crates/desktop/tests/manual/elements.mjs` with a private Xvfb and AT-SPI bus. Daily-app coverage is not implied.

## 2. Using the map

- [ ] 2.1 Finish numbered model frames on every supported backend and use current map IDs for list, click, type and read. `crates/desktop/src/elements.rs::click_seven_hits_the_centre_of_element_seven` checks targeting. `crates/agent/src/tools.rs` and `run.rs` wire the tools, **including** `read_text`; [PR #37](https://github.com/marwanvx/highdive/pull/37) checked reading a real GTK entry via AT-SPI with a scripted engine. Portal draws marks on the filtered model copy; `crates/agent/src/x11.rs::capture` ignores its marks argument. Render and verify X11 marks under masks before closing.
- [ ] 2.2 Verify English ambiguity prompts, unique Send confirmation, untrusted label handling, exclusion of masked fields and refusal of stale marks after hotplug across element, numbered and pixel targeting. `crates/agent/src/run/tests.rs` covers Send and stale elements; `crates/desktop/src/capture/filter/` covers masking. Run the complete combinations, including two same-name controls where nothing is clicked.
- [ ] 2.3 Record the targeting mode in the timeline when policy permits vision fallback on a window without accessible elements. Visual targets exist in `crates/agent/src/run.rs`; `crates/core/src/timeline.rs` records time stages, not a vision-mode tag. Test that the fallback emits that tag.

## 3. Enablement

- [ ] 3.1 Add an accessibility probe to doctor and a consent-based wizard step for desktop and browser accessibility. Demonstrate a disabled browser probe gaining elements **after** consent. `debug elements` inspects current coverage; it does not enable accessibility or provide that workflow.
- [ ] 3.2 Measure Chrome CPU with its accessibility tree enabled and disabled on the i7-2600; record the comparison and choose the recommendation from it. The isolated walker counts and timings in 1.2/1.3 do not measure Chrome CPU overhead.
