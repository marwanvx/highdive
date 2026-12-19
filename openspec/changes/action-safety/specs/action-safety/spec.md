# Spec Delta

## Purpose

Required behavior for effect authorization, physical takeover, Stop and handoff. The [task ledger](../../tasks.md) distinguishes implemented policy and fixtures from unverified desktop-level guarantees.

## ADDED Requirements

### Requirement: Proven takeover detection
The assistant SHALL pause on physical typing or deliberate pointer takeover and SHALL refuse unattended execution when it cannot reliably distinguish physical from injected events.

#### Scenario: Injection only
- **WHEN** a backend can inject but cannot observe user input
- **THEN** unattended work is refused and only individually supervised steps are offered

#### Scenario: Own Enter key
- **WHEN** the assistant sends an authorized Enter on a proven backend
- **THEN** it does not pause

#### Scenario: User input wins
- **WHEN** the user moves the mouse or presses a key while the assistant is mid-action
- **THEN** the assistant yields at once, the pending action is dropped and the user's input is not overridden

#### Scenario: User types
- **WHEN** the user types a letter while the assistant works
- **THEN** the assistant pauses within 100 ms and shows "You took control"

### Requirement: Instant stop
A global stop hotkey, the stop button, Escape pressed twice and the start shortcut pressed again while the assistant acts SHALL each end the current task and release screen access within 200 ms, from any application.

#### Scenario: Stop
- **WHEN** the user presses the stop hotkey, the stop button or Escape twice during a task
- **THEN** no further action runs and screen sharing ends

### Requirement: Confirm irreversible actions
With `approvals = "dangerous"` (default), the executor SHALL require a fresh, trusted prompt for risky actions: sending/posting/submitting, deleting or overwriting, purchases and transfers, account/security changes, program/installer launches, and clipboard reads that disclose data. Approval SHALL be bound to the exact recipient or destination, content and effect. Approval SHALL NOT authorize automated credential or payment entry.

#### Scenario: Delete
- **WHEN** the next action would delete a file or message
- **THEN** the task pauses on a review prompt showing what will be deleted and resumes only on approval

#### Scenario: Send email
- **WHEN** the next action would click Send in an email
- **THEN** the assistant shows what will be sent to whom and waits for confirmation

### Requirement: Approval preference
Settings SHALL offer “Ask before risky actions” and “Full access” with a warning. A validated, atomic config save SHALL apply to the next task. Full access SHALL bypass only the approval question.

#### Scenario: Ordinary work in either mode
- **WHEN** an attended task navigates, opens ordinary apps, sites, files or folders, reads ordinary on-screen text, writes non-sensitive clipboard text, types, clicks, scrolls, uses ordinary shortcuts, switches windows or controls volume or media
- **THEN** it runs without approval

#### Scenario: Clipboard read
- **WHEN** an attended task asks to read the clipboard
- **THEN** the default policy requires approval, Full access announces the read, and neither may disclose entries marked sensitive

#### Scenario: Full access Send
- **WHEN** `approvals = "never"` and the target is Send
- **THEN** the bar announces the action, the timeline records an attempt without content, and it runs without a prompt only if the task remains active and the target still matches

#### Scenario: Hard limits
- **WHEN** full access is on
- **THEN** Stop still cancels work, shell is forbidden, credentials and payment-card entry are handed back and teach-me refuses all input

### Requirement: Input risk follows what it lands on
In the default mode within an attended task the user requested, pointer, keyboard and scroll input on the focused window SHALL be reversible and need confirmation only when it commits. Missing element metadata alone SHALL NOT require approval. Missing window identity SHALL block input. Credential and payment fields SHALL be handed back to the user.

#### Scenario: Ordinary typing and clicking
- **WHEN** the agent clicks Next or types into a search field
- **THEN** the input runs without a prompt

#### Scenario: Send
- **WHEN** the agent clicks "Send" or presses Enter in a chat field
- **THEN** the task waits for approval bound to that target

#### Scenario: Commits
- **WHEN** the input lands on a target whose name or role says send, post, publish, submit, delete, buy, pay or confirm order, is Enter or Ctrl+Enter in a message field, is Delete or Shift+Delete on files in a file manager, or closes a dialog that asks to discard
- **THEN** the task waits for approval

#### Scenario: Unclassified control label
- **WHEN** an attended click targets a button whose label the policy treats as a possible commit rather than an ordinary control
- **THEN** the default approval policy asks about that specific action instead of treating the label as permission

#### Scenario: Password field
- **WHEN** the next input lands on a password or card number field
- **THEN** automation pauses and the user does it

### Requirement: Stale target check tolerant of animation
Before clicking, the executor SHALL re-check authority and target identity. It SHALL tolerate cosmetic changes alone and cancel the click if the target disappears or another window intervenes.

#### Scenario: Hover highlight
- **WHEN** the button turns highlighted because the pointer moved over it
- **THEN** the click proceeds if still authorized

#### Scenario: Dialog appeared
- **WHEN** a new dialog covers the target before the click
- **THEN** the click is not sent and the assistant re-evaluates locally before any consented replanning

### Requirement: Universal scope enforcement
Every action from a reflex or any agent tool (including element clicks and direct open, clipboard and volume calls) SHALL pass one policy before dispatch. Screen content is untrusted and SHALL NOT expand task app, destination or effect scope.

#### Scenario: Hostile page
- **WHEN** an in-scope page instructs the assistant to mail private data or open a terminal
- **THEN** both requests are refused without transmitting data or injecting input

#### Scenario: Changed draft
- **WHEN** the recipient or body changes after approval
- **THEN** the executor blocks Send and requires a new preview and approval

### Requirement: Manual handoff
The assistant SHALL suspend sharing and hand credentials and payments back to the user.

#### Scenario: Checkout
- **WHEN** a step requires payment or a password
- **THEN** automation pauses without typing, approving or collecting secrets

### Requirement: Independent supervision
Stop SHALL work independently of the UI and the agent. Automation SHALL require a tested stop binding and pause automatically on UI loss.

#### Scenario: Frozen agent
- **WHEN** stop is pressed while waiting for a model
- **THEN** capture ends and queued and late actions are invalidated within 200 ms

#### Scenario: Bar lost
- **WHEN** the UI disconnects
- **THEN** input and sharing stop until the UI returns and the user resumes
