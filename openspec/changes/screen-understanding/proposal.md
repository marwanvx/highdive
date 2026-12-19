# Proposal

## Why

Named and numbered controls are more precise than a model guessing from pixels, provided accessibility data and trusted window geometry agree. When they do not, do not reuse an old target.

## What changes

- Build a bounded map of the authorized window's visible controls (role, name and rectangle) from AT-SPI and session-specific geometry. The GNOME extension and X11 paths exist; KDE geometry remains a target.
- Let the agent list controls and click, type or read by current element ID. Add numbered marks to model frames and support policy-gated visual fallback when the map is empty. `read_text` is available; X11 mark rendering and the fallback timeline tag are outstanding.
- Submit element, numbered and visual targets to the same action policy. Offer consent-based accessibility setup rather than silently changing a browser or desktop preference.

## Capabilities and impact

`screen-understanding` supplies precise, named targets to the [agent loop](../agent-loop/proposal.md). It spans the desktop Tree adapter, GNOME Shell extension and agent tools. [Tasks](tasks.md) records which observations came from a nested desktop or isolated apps and what the wizard still needs to do.
