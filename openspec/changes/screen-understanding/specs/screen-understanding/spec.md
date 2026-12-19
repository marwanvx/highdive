# Spec Delta

## Purpose

Gives the agent a precise list of named, clickable elements on screen so it acts on exact targets instead of guessing from pixels.

GNOME geometry and isolated Chrome/GTK element maps have recorded tests. Element ID tools include text reading; the X11 backend does not yet number model frames. Timeline mode reporting and consent-based setup remain outstanding. See the [task ledger](../../tasks.md).

## ADDED Requirements

### Requirement: Element map with screen positions
For applications that expose accessibility, the assistant SHALL build a map of visible interactive elements with role, name and screen rectangle, correct on GNOME Wayland, KDE Wayland and X11.

#### Scenario: Chrome page on GNOME Wayland
- **WHEN** a web page with a "Save" button is open in Chrome on GNOME Wayland with accessibility enabled
- **THEN** the element map contains a button named "Save" whose rectangle matches the button on screen within 3 logical pixels

### Requirement: Numbered targets for the model
When an element map exists, frames sent to the model SHALL carry numbered marks for permitted interactive elements and the model SHALL be able to act by number.

#### Scenario: Act by number
- **WHEN** the model returns "click #7" and action-safety authorizes the current target
- **THEN** the assistant clicks the centre of element 7's rectangle

### Requirement: Element tools for the agent
The agent SHALL be able to list named elements and click, type into or read an element by its id from the current map. Every such call SHALL pass action-safety, and a name that matches several elements SHALL return the candidates instead of acting.

#### Scenario: Unique button
- **WHEN** the agent clicks the one visible button named "Send" for the request "click send"
- **THEN** the assistant previews recipient, content and effect and waits for explicit confirmation

#### Scenario: Ambiguous name
- **WHEN** two visible elements are named "Delete"
- **THEN** both are marked on screen, no click happens and the agent asks the user which one

### Requirement: Pixel fallback
When an application exposes no elements, the assistant SHALL offer policy-gated vision fallback and SHALL say in the timeline which mode was used.

#### Scenario: Game window
- **WHEN** the focused window exposes no accessibility elements and scoped vision is authorized
- **THEN** the request proceeds with pixel coordinates and the timeline records "vision"

### Requirement: Accessibility enablement with consent
The assistant SHALL detect when desktop or browser accessibility is off, explain the benefit, and enable it only after the user agrees.

#### Scenario: Chrome without accessibility
- **WHEN** Chrome exposes no page elements
- **THEN** doctor and the wizard offer to enable it and name what will change

### Requirement: Fresh scoped marks
Named, numbered and visual targets SHALL use the current desktop transform and shared policy. Screen labels SHALL NOT grant authority.

#### Scenario: Display rotated
- **WHEN** the display rotates after numbering
- **THEN** the assistant rejects the stale number and rebuilds the map
