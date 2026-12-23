## Context

Element and window numbers belong to one observation; they are not durable selectors and give no authority later.

## Decisions

- Learning is off by default. Saving and replacing each template need approval.
- Store app id, action type, a stable non-content control id or role, empty slots and the expected effect. Never pixels, labels, transcripts, arguments, recipients or approvals. No stable selector means no save.
- Match within the approved app and action scope; ask when ambiguous. Keep slot values in memory only.
- Stop on mismatch without editing the template. Anything sent to the provider afterwards is an ordinary request.

## Risks / Trade-offs

Labels change and controls look alike; decline rather than replay against an uncertain target.
