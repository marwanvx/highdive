# Design

## Context

Local execution is the fastest path (Opensky 266 ms, Freefall 876 ms vs 3,057 ms for a model task), but a growing phrase table turns Highdive into a command system with AI as fallback. Reflexes stay a short, fixed list; the agent handles meaning.

## Goals / Non-Goals

**Goals:** exact, instant, offline control for stop/cancel/pause and a few safe controls in EN/AR.
**Non-Goals:** paraphrase matching, embeddings or intent models, learned or user-defined phrases, repeat/adjust state, app resolution (an agent tool), shell access.

## Decisions

- **Exact whole-utterance grammar.** Normalise case, punctuation and Arabic vowel marks, then match the full transcript against the fixed list. Anything else, including quoted, negated or longer sentences, goes to the agent. Stop, cancel and pause also work while the agent is running.
- **Fixed list.** Stop, cancel, pause (always). Optional: scroll up/down, volume up/down/mute, play/pause. Adding a reflex needs a measured reason (must work offline or under 50 ms) and an entry in this list.
- **Same tools, same policy.** A reflex invokes the agent-loop tool (scroll, volume, media) through the one action-safety executor.
- **Offline.** No network, engine or account needed; no model call is made for a reflex.

- **Stop without speech.** The stop button, a double Escape (default 600 ms apart, configurable) and the start shortcut pressed while the agent acts all call the supervisor. Double Escape is detected from the observed physical key stream used for takeover, never grabbed, so apps still get Escape. The start shortcut only stops while the agent is acting; while idle it starts listening.

## Risks / Trade-offs

- A spoken "stop" inside a longer sentence reaches the agent, not the reflex. The stop hotkey remains the independent path.
- Strict matching means near-miss phrasings go to the agent and cost a round trip; accept it, the agent is the product.
