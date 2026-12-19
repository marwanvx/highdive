# Design

## Context

Local execution is the fastest path (Opensky 266 ms, Freefall 876 ms vs 3,057 ms for a model task), but a growing phrase table turns Highdive into a command system with AI as fallback. Reflexes stay a short, fixed list; the agent handles meaning.

## Goals / Non-Goals

**Goals:** exact, instant, offline control for stop/cancel/pause and a few safe controls in English.
**Non-Goals:** paraphrase matching, embeddings or intent models, learned or user-defined phrases, repeat/adjust state, app resolution (an agent tool), shell access.

## Decisions

- **Exact whole-utterance grammar.** Normalise case and punctuation, then match the full transcript against the fixed list. The fixed list contains English aliases, not semantic matches. In a final transcript “she said stop” and “do not stop” are not halts; punctuation alone, e.g. quotation marks around “stop”, does not change the match. The current router also halts on an exact partial such as “stop”, before later words arrive. That trades off the specified whole-utterance guarantee; resolve and verify the conflict in task 2.1.
- **Fixed list.** Stop, cancel, pause (always). Additional fixed controls: scroll up/down, volume up/down/mute, play/pause. The grammar exposes no separate per-reflex user toggle. Adding a reflex needs a measured reason (must work offline or under 50 ms) and an entry in this list.
- **Same tools, same policy.** In the voice CLI, scroll uses `instant_scroll` on the focused target; volume and media use `instant_control` and the same control functions as the agent tools. Halts reach the supervisor instead of injecting desktop input. Typed stop also halts locally; ordinary typed requests are queued by the daemon, not parsed for every spoken desktop reflex.
- **Offline.** No network, engine or account needed; no model call is made for a reflex.

- **Stop without speech.** The stop button, a double Escape (default 600 ms apart, configurable) and the start shortcut pressed while the agent acts all call the supervisor. Double Escape is detected from the observed physical key stream used for takeover, never grabbed, so apps still get Escape. The talk-key guard asks the daemon to stop an active task first (including one waiting for approval); if idle it starts listening. For an independent stop shortcut, bind `highdive stop` in the desktop; the daemon does not register a dedicated global stop key. End-to-end latency and foreground Escape propagation remain task 1.3.

## Risks / Trade-offs

- Finalizing a longer sentence is not an undo for an earlier exact partial halt. Do not promise that every quoted or negated spoken sentence leaves a running task untouched.
- Strict matching means near-miss phrasings go to the agent and cost a round trip; accept it, the agent is the product.
