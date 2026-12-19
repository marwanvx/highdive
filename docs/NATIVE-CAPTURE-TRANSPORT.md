# Native SHM and linear DMA-BUF diagnostic

This is a development test, not a provider benchmark or a GPU masking backend.
It runs Highdive's existing PipeWire reader in a strict transport mode and verifies
the kind of buffers it actually imports. The `linear-dma` arm maps a linear
DMA-BUF for **CPU** copying; it does not run a GPU crop, shader or encoder. A
failure in one arm is not a result from the other: fallback and stream-restart
are disabled for this diagnostic only. The production path keeps its existing
offers and fallback.

## Run on an isolated native Linux desktop

Use a disposable display/profile with a synthetic moving local window (the
same motion and display size for both arms). Static or black output may not
supply enough new, accepted frames. Close personal windows; this experiment
temporarily reads the **whole selected monitor**, not just a focused crop. Start
no Highdive daemon, provider or microphone for this test. The portal asks for an
ephemeral screen-only grant. The probe does not request keyboard or pointer
access, change saved grants, print pixels, write screenshots or send them
anywhere. Cancel the picker if it offers the wrong display. The test closes the
grant afterward.

Prebuild the test and use the `highdive_desktop` test executable printed by Cargo;
this keeps compile time out of the measurement:

```sh
cargo test --locked --release -p highdive-desktop --lib --no-run
test_bin=/absolute/path/to/highdive_desktop-TEST_HASH
for arm in shm linear-dma; do
    HIGHDIVE_LIVE_PORTAL=1 HIGHDIVE_CAPTURE_TRANSPORT="$arm" \
      /usr/bin/time -v timeout --kill-after=5s 120s "$test_bin" \
      --ignored --exact capture::transport_probe::native_capture_transport --nocapture
done
```

Repeat with the order reversed, in the same session and load. Record desktop,
portal/PipeWire versions, graphics driver and display size privately. A valid
SHM run reports MemFd/MemPtr but no DmaBuf. A valid linear-DMA run reports only
DmaBuf. If the grant is denied, the arm cannot negotiate/import, or fewer than
120 distinct fresh frames follow the first, report the arm as **not measured**
and retain its reason. A negotiator can export only tiled/compressed DMA
formats, which this CPU reader does not support; failure here does not prove
DMA hardware is absent. Also record whether revoking the grant ends the test
without reporting a completed run.

Outputs include first acceptable frame after the grant and remote FD open,
time to collect 120 additional fresh frames, source PTS-to-acquisition wall time,
and callback import/copy wall time for successful imports. The transport checks
may drop frames; these percentiles are conditional on usable samples, not
end-to-end accuracy or application timings. `time -v` measures only the test
process, not the compositor; compare its CPU time alongside the captured span
and frame counts. There are no results here for masking, encoding, network,
action verification, Stop, native X11, or end-to-end task performance.

For a real GPU work arm, first establish a native render device, a common
format/modifier and a producer/consumer lifetime and synchronization contract.
Then test rendering and readback of the same protected output against the CPU
filter on actual hardware. Do not use this diagnostic's linear-DMA result as
evidence of GPU speed or safe mask parity.

See [PipeWire DMA-BUF negotiation](https://docs.pipewire.org/devel/page_dma_buf.html)
and [Linux DMA-BUF cache and device synchronization](https://docs.kernel.org/driver-api/dma-buf.html).
