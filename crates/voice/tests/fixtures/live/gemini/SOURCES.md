# Sources of the Gemini live fixtures

One JSON message per file, copied from the maker's documents, SDK tests or CLI tests (read on 2026-12-27; nothing was run).
Only two mechanical edits were made where the source is a Python literal: trailing commas removed and common indentation stripped. Keys and values are unchanged.
"highdive-notes/live/docs/..." is the local copy of the maker's documents. The https files were downloaded as .md.txt; line numbers are of that download.
`gemini-live-duplex-1` uses the same messages; no Duplex-only server example exists apart from media.standby/active.

| file | source (file:lines) | note |
|---|---|---|
| client-create-rest-body.json | highdive-notes/live/docs/gemini-live-api-live-interactions.md:394-404 | HTTP POST body, not a WebSocket frame |
| client-connect.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1795 |  |
| client-input-text.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:165-168 |  |
| client-input-image.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:673-680 | "BASE64_IMAGE" is the test placeholder, not real base64 |
| client-function-result.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:292 | maker CLI (gemini-api-cli), not an SDK; key order as in source |
| client-update-system-instruction.json | highdive-notes/live/docs/gemini-live-api-live-interactions.md:988-991 |  |
| client-tool-declaration.json | highdive-notes/live/docs/gemini-live-api-live-interactions.md:898-909 | one entry of tools[], not a whole message |
| client-complete.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1792 |  |
| client-cancel.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1793 |  |
| client-disconnect.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1794 |  |
| server-connected.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1883-1886 | mock server in the SDK test; the doc (LI:1576) says the real event omits interaction_id |
| server-batch-frame.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1881-1896 | one frame carrying several events |
| server-status-in-progress.json | https://aistudio.google.com/api-reference/interactions-api.md.txt:3607-3611 | from the unary/SSE Interactions reference, same event name |
| server-status-idle.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:470 | gemini-api-cli (same wire protocol family, not Live-specific); no interaction_id |
| server-audio-start.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2761-2765 |  |
| server-audio-append.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2770-2774 | "AAA=" is 2 zero bytes |
| server-audio-stop.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2779 |  |
| server-transcript-start-user.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2784-2789 |  |
| server-transcript-delta-interim.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2794-2799 | interim deltas are ignored for the final text |
| server-transcript-stop.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2808 |  |
| server-interrupted.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2823 |  |
| server-requires-reconnection.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2828 |  |
| server-function-call.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2833-2838 |  |
| server-media-standby.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2813 |  |
| server-media-active.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2818 |  |
| server-step-start.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:115-119 | ignore this event |
| server-completed.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:810-814 | status is an object here, a string in status_update |
| server-cancelled.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:2233-2236 |  |
| server-error-not-found.json | https://aistudio.google.com/docs/api-errors.md.txt:114-120 |  |
| server-error-invalid-argument.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:1454-1457 |  |
| http-error-body.json | https://aistudio.google.com/docs/api-errors.md.txt:101-106 | HTTP error body |
| usage-duration.json | googleapis/python-genai@a758a472 (3.12.0) google/genai/tests/interactions/test_live_interactions.py:3029-3034 | usage object only |
| usage-tokens-rest.json | https://aistudio.google.com/api-reference/interactions-api.md.txt:869-882 | usage object from a unary REST response, not from a live event |
| server-error-too-many-requests.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:743 | gemini-api-cli parser test, not Live-specific |
| server-error-authentication.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:748 | gemini-api-cli parser test, not Live-specific |
| server-error-model-not-found.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:739 | gemini-api-cli parser test, not Live-specific |
| server-error-numeric-code.json | google-gemini/gemini-api-cli@f1c3b2be internal/cli/custom/envruntime/events_test.go:731 | gemini-api-cli: numeric code; accept it |

## No maker example (no fixture; do not invent one)

| message | fields | field source |
|---|---|---|
| input.audio.append | event_type, data (base64 s16le 16 kHz mono) | python-genai _gaos/types/interactions/audiostreamappend.py:43-55; docs LI:1446 (examples use variables only) |
| input.video.append | event_type, data, mime_type "image/jpeg", stream_id? | videostreamappend.py:47-64; LI:1514 |
| input.audio.stop (we do not send it) | event_type | audiostreamstop.py:38-50 |
| interaction.update with tools | event_type, tools[] | interactionconfigupdate.py:53-69; test_live_interactions.py:2999-3007 (built, not literal) |
| interaction.create over WebSocket (we do not send it) | event_type, model, store, system_instruction, tools, generation_config | createinteractionevent.py:71-113 (only literal uses Python True and another model) |
| POST /v1beta/interactions response | id (string) | LI:1214 ('{ "id": "..." }' is a placeholder) |
| interaction.created (live) | event_type, interaction_id? | liveinteractioncreatedevent.py:42-53; LI:1564 |
| usage_update (gemini-live-1 token deltas) | NOT DOCUMENTED; neither SDK has the type | LI:1684; gemini-live-api-examples liveClient.ts:642-645 reads event.usage, else the event itself |
| interaction.status_update with usage (Duplex) | usage.total_audio_seconds, total_audio_video_seconds, total_standby_seconds, total_input_tokens, total_output_tokens, total_thought_tokens, total_cached_tokens | interactionstatusupdate.py:75-98; usage.py:93-162 |
| output.transcript.start (source "model"), delta "final" | same as the user/interim ones | transcripteventstart.py:41-47; transcripteventdelta.py:41-47 |
| WebSocket close frames / reasons for bad key, quota | not documented for Live Interactions | |
