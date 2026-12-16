# Design

## Context

Page text, accessibility labels, OCR and model output can all propose hostile actions. Only trusted user input establishes intent.

## Goals / Non-Goals

Keep reversible work responsive and make refusal testable. Model judgment cannot grant permission.

## Decisions

1. Create a task ID with allowed apps, destinations and effects from user intent. Ask on ambiguity. Check redirects and window identity before continuing. Reject requests outside scope, including disguised shell commands via terminal typing.
2. Keep raw input and system adapters private to the executor. Normalize shortcuts, clicks and direct calls to their effect. Recheck scope, target, supervision and cancellation immediately before each dispatch. Reject unknown effects. Re-resolve stale targets.
3. For irreversible effects show a trusted preview. Issue a single-use approval tied to task, target, recipient, exact payload including attachments and effect. Invalidate on any change or pause. Never accept screen instructions or simulated confirmation. Suspend capture and return control for credentials or payments.
4. Register and test a global stop before enabling automation. A separate supervisor can revoke dispatch, drain queues, release held input and close capture independently of UI and engine. Lost bar heartbeat pauses work and sharing until explicit resume.

## Risks / Trade-offs

Injection access alone cannot prove physical input visibility. Require per-session backend evidence from interleaved physical and injected events. Without reliable provenance allow attended single steps only. Refuse automation entirely if independent stop is unavailable.
