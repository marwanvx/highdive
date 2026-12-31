# Sources

Each file is one JSON block copied word for word from OpenAI's documents, which are not kept in this repository. Line numbers are those of the JSON lines (fences excluded). The `openai-ref-*` page is https://developers.openai.com/api/reference/resources/live/primary-websocket.md (fetched 2026-12-27).

`client.*` is what we send, `server.*` what we read. Example ids are placeholders; `audio`/`delta` are tiny dummy samples.

| fixture | source |
|---|---|
| client.session.start.json | openai-ref-live-primary-websocket.md:1525-1544 |
| client.session.start.with-history.json | openai-voice-latency-cost.md:125-144 |
| client.session.input_audio.append.json | openai-ref-live-primary-websocket.md:2620-2623 |
| client.session.input_audio.mute.json | openai-ref-live-primary-websocket.md:2651-2654 |
| client.session.input_audio.unmute.json | openai-ref-live-primary-websocket.md:2682-2685 |
| client.session.instructions.append.json | openai-ref-live-primary-websocket.md:2759-2764 |
| client.session.thinking.append.json | openai-ref-live-primary-websocket.md:2802-2807 |
| client.session.thinking.append.quiet.json | openai-live-delegation.md:847-852 |
| client.session.thinking.append.typed.json | openai-live-delegation.md:900-904 |
| client.session.commentary.append.json | openai-ref-live-primary-websocket.md:2845-2850 |
| client.session.close.json | openai-ref-live-primary-websocket.md:9496-9499 |
| server.session.started.json | openai-ref-live-primary-websocket.md:11085-11110 |
| server.session.input_audio.muted.json | openai-ref-live-primary-websocket.md:12641-12645 |
| server.session.input_audio.unmuted.json | openai-ref-live-primary-websocket.md:12675-12679 |
| server.session.instructions.appended.json | openai-ref-live-primary-websocket.md:12781-12787 |
| server.session.thinking.appended.json | openai-ref-live-primary-websocket.md:12825-12831 |
| server.session.commentary.appended.json | openai-ref-live-primary-websocket.md:12869-12875 |
| server.session.output_audio.delta.json | openai-ref-live-primary-websocket.md:12909-12914 |
| server.session.input_transcript.delta.json | openai-ref-live-primary-websocket.md:12956-12962 |
| server.session.output_transcript.delta.json | openai-ref-live-primary-websocket.md:13004-13010 |
| server.session.delegation.created.json | openai-ref-live-primary-websocket.md:13080-13089 |
| server.session.delegation.created.guide.json | openai-live-delegation.md:471-480 |
| server.session.delegation.video.delta.json | openai-ref-live-primary-websocket.md:15710-15720 |
| server.session.usage.updated.json | openai-ref-live-primary-websocket.md:13910-13919 |
| server.session.usage.updated.guide.json | openai-live-conversations.md:1082-1087 |
| server.session.closed.json | openai-ref-live-primary-websocket.md:15427-15456 |
| server.error.json | openai-ref-live-primary-websocket.md:15510-15520 |
| server.error.immutable-field.json | openai-live-conversations.md:1053-1063 |
| server.info.json | openai-ref-live-primary-websocket.md:15558-15563 |

## No maker example

| message | fields | source |
|---|---|---|
| server session.updated (we never send session.update) | type, event_id, client_event_id?, session | openai-ref-live-primary-websocket.md (section session.updated, ~l.11115; has an example, not copied: not used) |
| startup rejection (e.g. invalid_model) | type="error", error.code, error.message | openai-live-conversations.md:1122 |
| HTTP upgrade failure: bad key / no credit / rate limit / region / model | HTTP status; body shape for this endpoint not documented | openai-error-codes.md:13-27 |
| session.closed with reason other than close_requested | same shape as server.session.closed.json; reason = expired, content, remote_hangup, connection_lost | openai-ref-live-primary-websocket.md:13936-13952 |
| session.usage.updated with video_seconds / active_seconds / paused_seconds | usage.{seconds, active_seconds?, paused_seconds?, video_seconds?} | openai-ref-live-primary-websocket.md:13861-13905 |
| error with error.code null or no client_event_id | error.{type, code, message, param?, client_event_id?} | openai-live-conversations.md:1066 |

## GPT-Live over WebRTC (`rtc.rs`)

No fixtures of its own: the events are the ones above, on a data channel. Pages fetched 2026-12-28 from https://developers.openai.com: `/api/docs/guides/voice-webrtc.md?api=live`, `/api/docs/models/gpt-live-1.2.md`, `/api/docs/guides/live.md`, `/api/docs/guides/live-conversations.md`, `/api/docs/guides/live-delegation.md`, `/api/docs/guides/voice-latency-cost.md?api=live`, `/api/docs/pricing.md` and `/api/reference/resources/live.md`.

- `POST /v1/live/sessions` with `session` (no `audio.format`) and `transport: {type: "webrtc", sdp}`; 201 with `session.id` and the answer in `transport.sdp`. It bills 15 seconds, counted against the running time.
- The data channel is `oai-events`. No `session.start` and no audio events go over it. The offer must hold audio, and video with H.264 for the screen.
- `usage.video_seconds` is billed on top of `seconds`, $0.02 a minute.
- Video is sampled and resized by OpenAI. No page advises a frame rate or size.
