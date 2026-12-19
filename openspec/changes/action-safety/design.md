# Action safety design

## Context

Only trusted user input establishes intent. Page text, accessibility names, OCR, tool results and the model's proposed next step are data. The model cannot mint approvals or cancel supervision.

## Goals / Non-Goals

Keep ordinary attended work responsive. Before a consequential or disclosing action, present what will happen and to what target. Physical takeover, Stop and manual handling of sensitive fields remain mandatory in every approval mode. A passing policy unit test alone cannot certify an entire desktop.

## Decisions

1. **Scope and dispatch.** Normalize an effect, check current focus/target, risk, mode and cancellation, then pass an authorized effect to the adapter. Core binds an approval to one request and checks it again before dispatch; stale, denied, changed or consumed approvals cannot be reused. A trusted, task-wide scope covering allowed apps, destinations and content remains a goal. A per-effect target check alone does not prove it.
2. **Default approvals.** Ordinary reversible input, opens and plain-text clipboard writes can proceed in their allowed context. Show risky actions, including a clipboard read that discloses content, in the trusted prompt and wait for an affirmative response. Full access announces a risky effect and records a content-free attempt before it can proceed; it never converts a forbidden or manual action into an allowed one. Never enter credentials or card details. See the [policy table](../../../docs/SAFETY.md).
3. **Prompt binding.** Bind the decision to the exact action, observed target/context and task; expire it on change, timeout, Stop or pause. Exact recipient, attachments and content are requirements for high-impact sends, not properties inferred from a single field test. The bar's Allow/Deny and typed English replies work. A push-to-talk spoken answer is still outstanding; do not accept a hands-free affirmative as approval.
4. **Stop and supervision.** Stop can originate from the bar, global hotkey, double Escape, or starting push-to-talk again during a task. The supervisor invalidates pending work without waiting for the model. Independent capture release, held-key release, bar loss/recovery, explicit resume, and end-to-end timing for all four sources require the measurements in [tasks](tasks.md).

## Risks / Trade-offs

An adapter that can inject input has not necessarily demonstrated physical-input provenance. Require comparable per-session evidence before allowing unattended work; fall back to individually supervised steps when provenance is inconclusive. Without an independent stop, refuse automation. Simulated input and a read-only GNOME probe do not establish hardware timings.
