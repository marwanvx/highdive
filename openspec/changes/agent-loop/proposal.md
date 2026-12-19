# Agent planning and execution

## Why

A request such as “open YouTube” should work without adding a phrase-to-command rule for each site or application. Keep immediate controls like Stop local. Route other final requests to the selected, consented engine and give it a bounded set of desktop tools.

## What Changes

- Use the signed-in Codex app-server or an explicitly configured key-based provider. No shell, inherited tools, silent provider switch or desktop effects outside the shared executor.
- Use fresh focused-window observations, request-local window handles and verified effects. The bar can show a short plan, the current action, a question or the result. Teach-me shows rather than acts.
- Separate demonstrated behavior from release goals. The 30-task English harness has a fake-engine run, not an owner comparison of live models. Continuous sharing indication and filtering, global change-gated frames and complete pointer-speed coverage still need work.
- Keep standalone Sign in with ChatGPT and post-beta realtime audio/video distinct from the shipped turn-based routes. Do not treat streaming tool responses as permission to stream speech.

## Capabilities

### New Capabilities

- `agent-planning`: routing, engine adapters, fixed tools, turn limits, verification and paid-usage admission.

## Impact

`crates/agent` owns the loop, adapters, tool parsing and benchmark; core owns action policy and Codex integration. The CLI and overlay present the result. See [design](design.md) for behavior and [tasks](tasks.md) for acceptance evidence, including the owner's remaining checks.
