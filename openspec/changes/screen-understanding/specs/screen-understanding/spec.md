# Spec Delta

## Purpose

Gives the assistant a precise list of named, clickable elements on screen so it acts on exact targets instead of guessing from pixels.

## ADDED Requirements

### Requirement: Element map with screen positions
For applications that expose accessibility, the assistant SHALL build a map of visible interactive elements with role, name and screen rectangle, correct on GNOME Wayland, KDE Wayland and X11.

#### Scenario: Chrome page on GNOME Wayland
- **WHEN** a web page with a "Save" button is open in Chrome on GNOME Wayland with accessibility enabled
- **THEN** the element map contains a button named "Save" whose rectangle matches the button on screen within 3 pixels

### Requirement: Numbered targets for the model
When an element map exists, frames sent to the model SHALL carry numbered marks for interactive elements and the model SHALL be able to act by number.

#### Scenario: Act by number
- **WHEN** the model returns "click #7"
- **THEN** the assistant clicks the centre of element 7's rectangle

### Requirement: Local click by name
A request "click <name>" (or Arabic equivalent) SHALL be executed without a model when exactly one visible element matches the name.

#### Scenario: Unique button
- **WHEN** the user says "click send" and one visible button is named "Send"
- **THEN** it is clicked without a model request

#### Scenario: Ambiguous name
- **WHEN** two visible elements are named "Delete"
- **THEN** both are marked on screen and the assistant asks which one

### Requirement: Pixel fallback
When an application exposes no elements, the assistant SHALL fall back to vision and SHALL say in the timeline which mode was used.

#### Scenario: Game window
- **WHEN** the focused window exposes no accessibility elements
- **THEN** the request proceeds with pixel coordinates and the timeline records "vision"

### Requirement: Accessibility enablement with consent
The assistant SHALL detect when desktop or browser accessibility is off, explain the benefit, and enable it only after the user agrees.

#### Scenario: Chrome without accessibility
- **WHEN** Chrome exposes no page elements
- **THEN** doctor and the wizard offer to enable it and name what will change
