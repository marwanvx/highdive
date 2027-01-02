# Sources

Each file is one JSON block written from ModelBest's realtime protocol documents
(https://platform.modelbest.ai/console/docs, read 2027-01-02), which are not kept in this
repository. The documents are served as a console app, so the blocks are written out from the
documented protocol rather than copied with line numbers; the document's own example values are
kept where they are given. Example ids are placeholders; `audio`/`delta` are tiny dummy samples
(`AACAPw==` is one float32 sample of 1.0, little-endian).

`client.*` is what we send, `server.*` what we read.

| fixture | source |
|---|---|
| client-session-init.json | the session.init (FC duplex) example |
| client-input-append.json | input.append, `audio_base64` as documented for FC duplex |
| client-input-append.video.json | the same with `video_frames`, one JPEG per Unit (omni) |
| client-tool-result.json | the input.tool_result example |
| client-standalone-event.json | the input.standalone_event example |
| client-session-close.json | the session.close example |
| server-session-created.json | session.created: `session_id`, `mode`, `model`, `session_config`, `system_prefill` |
| server-session-queue-done.json | `session.queue_done` of older servers; ignored |
| server-unit-started.json | response.unit.started: `unit_index`, `input_id`, `tool_events`, `standalone_events` |
| server-unit-committed.json | response.unit.committed: `unit_index` |
| server-think-delta.json | response.think.delta: `steps` |
| server-think-end.json | response.think.end: `steps`, `full_text` |
| server-tool-call-begin.json | response.tool_call.begin: `tool_call_id` |
| server-tool-call-delta.json | response.tool_call.delta: `call.name`, `call.arguments` |
| server-tool-call-done.json | response.tool_call.done |
| server-tool-call-done.error.json | response.tool_call.done with `error` when the arguments do not parse |
| server-spoken-delta.json | response.spoken.delta: `steps`, `audio` (float32 LE), `sample_rate` 24000 |
| server-spoken-end.json | response.spoken.end: `reason` `turn_eos` with `full_text` |
| server-non-spoken-end.json | response.non_spoken.end: `reason` `no_action` |
| server-error-worker-busy.json | error event, `error.code` `worker_busy` (close code 1013) |
| server-error-init-timeout.json | error event, `error.code` `init_timeout` (close code 1008) |
| server-error-input-mode.json | error event, `error.code` `input_mode_error` |
| server-session-closed.json | session.closed, reason `client_closed` |

## No maker example

| message | fields | source |
|---|---|---|
| HTTP upgrade failure: bad key / no credit / rate limit / model / region | HTTP status; body shape for this endpoint not documented | ModelBest's error code list; the same shapes as the other makers |
| close codes 1013 (workers busy) and 1008 (no session.init in 30 s) | WebSocket close code; a reason sentence not documented | the connection and error section of the documents |