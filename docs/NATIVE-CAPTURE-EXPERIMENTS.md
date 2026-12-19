# Native capture decision

**Keep Latest for ordinary capture.** The trials did not justify adding a mode or changing the default.

Three paired GNOME/Wayland runs on one machine compared Latest and Demand at 1920×1080. All six runs accepted 30 of 30 frames, with no import errors. Demand copied 48–55% fewer bytes and used 43–45% less capture-process CPU time: 59–65 ms saved in a roughly 1.5-second run, about half a percentage point of aggregate CPU utilization normalized to eight logical CPUs. Total elapsed time was nearly unchanged, while p95 frame request wait rose by 1.7–19.9 ms. This measured capture only, not compositor CPU or task completion.

Event pacing was also rejected: in a synthetic sparse-redraw fixture, both arms clicked correctly, but Latest confirmed the click in 90 ms while Event reached the four-second timeout without verification. Window-only capture and linear DMA-BUF import were separate diagnostics, not evidence for window-based input, GPU masking, or faster tasks. None of those experimental paths ships.

The [archived benchmark and run instructions](https://github.com/marwanvx/highdive/blob/0076352a73f906039854b2065052f4fef131f6d9/docs/NATIVE-CAPTURE-EXPERIMENTS.md) remain available in a preserved diagnostic revision.
