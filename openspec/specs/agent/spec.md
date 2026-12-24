# agent

## Purpose

Turns a request that is not a local control into actions on the desktop, through the provider the user chose.

## Requirements

### Requirement: Every other request goes to the agent
Every final request that is not a local control or an answer to a prompt SHALL go to the agent. No local phrase table SHALL decide its meaning.

#### Scenario: Open a site
- **WHEN** the user says "open youtube"
- **THEN** the agent chooses and calls a tool

#### Scenario: No provider
- **WHEN** no provider is chosen and the request is not a local control
- **THEN** nothing is sent and the user is told how to set one up

### Requirement: Choosing a provider is the consent
Highdive SHALL send context only to the provider the user chose, and none is preselected. The user SHALL be able to choose the installed, signed-in Codex, or OpenAI, Claude, Gemini or an OpenAI-compatible endpoint with their own key. There SHALL be no silent fallback to another provider. Changing the provider or endpoint SHALL stop the running task and drop its session. A changed key SHALL drop the session before the next request.

#### Scenario: Existing Codex login
- **WHEN** Codex is installed and signed in but not chosen
- **THEN** no request is made to it

#### Scenario: Switch provider
- **WHEN** the user selects Claude and enters a key
- **THEN** the next request uses Claude without a restart

### Requirement: Codex credentials and tools stay separate
With Codex, Highdive SHALL NOT read or copy its credentials and the model SHALL get only the Highdive tools, not Codex's shell, MCP or file-write tools.

#### Scenario: Inherited tool
- **WHEN** the Codex session attempts a tool of its own
- **THEN** the turn is cancelled

### Requirement: Fixed tools and no shell
The model SHALL get a fixed set of tools with fixed schemas. Unknown names and wrong arguments SHALL be rejected, and no tool SHALL accept shell input.

#### Scenario: Unknown call
- **WHEN** the model calls a tool outside the set or passes a command line
- **THEN** the call is rejected and nothing runs

### Requirement: App-independent behaviour
The agent SHALL NOT contain tools, state or instructions that apply to one task, application or dialog.

#### Scenario: Saving a file
- **WHEN** the user asks to save text from an app
- **THEN** the agent uses the app's own interface with the generic tools

### Requirement: Grouped steps
The model SHALL be able to send up to 20 ordered steps in one call. Each step SHALL pass the same checks as a single action, one view SHALL follow the last step that ran unless `done` ends the task with it, and the group SHALL end at a failure, refusal, unexpected window, private field or Stop, releasing held input and reporting what ran.

#### Scenario: A step fails
- **WHEN** the second of three steps fails
- **THEN** the third does not run and the result says what ran, failed and was skipped

#### Scenario: The view moved
- **WHEN** an earlier step changes the view and a later step is aimed by position or element number
- **THEN** that step does not run

### Requirement: The next view is the evidence
After input the agent SHALL wait briefly for the window to hold still and give the model a current view, unless `done` ends the task with it. A call SHALL report failure only when its input was not sent or was refused, when Stop or pause arrived, or when a set value or selection reads back wrong. A plain text reply SHALL end the request as finished.

#### Scenario: Input that changes nothing
- **WHEN** a click leaves the window as it was
- **THEN** the call succeeds and the model gets the view

#### Scenario: Window changed
- **WHEN** the focused window changed since the view the model saw
- **THEN** nothing is sent and the reply carries a fresh view

### Requirement: Done with its steps
A `done` in the same reply as steps that all succeeded SHALL end the task without another model turn. It SHALL NOT count after a failed, refused or skipped call, a launch that never took focus, a correction or Stop.

#### Scenario: Every step succeeds
- **WHEN** one reply holds steps and `done`, and every step succeeds
- **THEN** the task ends with no further model turn

#### Scenario: A step fails before done
- **WHEN** one reply holds steps and `done`, and a step fails
- **THEN** `done` does not count and the model gets the result and a view

### Requirement: Opened windows
A window that takes focus because of the agent's own input SHALL receive input only after the model has been given a view of it.

#### Scenario: A dialog opens
- **WHEN** the agent presses a shortcut and a dialog takes focus
- **THEN** the next input follows a view of the dialog

### Requirement: Reading text
The agent SHALL be able to read accessibility text, and OCR a region in the voice language plus English when asked to.

#### Scenario: Field without a value
- **WHEN** the model asks for OCR of a region
- **THEN** the text recognised in that region is returned

### Requirement: Script tool for many items
One generic tool SHALL run a short program written for the task and discarded afterwards. It SHALL reach no shell, process, network or environment variable, and its effects SHALL pass the same authorization as every other effect.

#### Scenario: Renaming many files
- **WHEN** the user asks to rename many files to free names
- **THEN** one script call does it without a question

#### Scenario: Deleting many files
- **WHEN** a script call overwrites or deletes files
- **THEN** the user is asked once, with the count and first names, and deleted files go to the trash

#### Scenario: Stop
- **WHEN** the user stops while a script loops
- **THEN** the script ends

### Requirement: Progress limits
A request SHALL continue while the screen, window or results change, and SHALL pause with its context kept after repeated turns that change nothing or repeat an action with no effect. A ceiling on actions and model turns SHALL apply.

#### Scenario: Stuck task
- **WHEN** the same action is repeated with no effect
- **THEN** the task pauses and says how to continue

### Requirement: Daily spend cap
Paid requests SHALL stop when the day's estimated spend reaches the user's cap. Rounds already admitted may still add cost, and loopback endpoints and local controls are free.

#### Scenario: Cap reached
- **WHEN** the estimate reaches the cap
- **THEN** new model rounds are refused with a message and local controls still work

### Requirement: Speed tier
Every provider SHALL offer Faster (default) and Smarter for the chosen model. Faster asks for the least thinking the provider documents.

#### Scenario: Smarter
- **WHEN** the user selects Smarter
- **THEN** the next request keeps the same model and uses more reasoning effort

### Requirement: Teach me
With Teach me on, the agent SHALL only look, draw on the screen, restyle its subtitles, read the clipboard with approval and read files from a script; it SHALL refuse input, opening, window switching, clipboard writes, volume, media and file writes. Spoken local controls such as scroll and volume are not covered.

#### Scenario: Click while teaching
- **WHEN** the model asks to click
- **THEN** the call is rejected and no input is sent

### Requirement: Request timing for the model
A wait step SHALL end once the changed window holds still, be capped at ten seconds and report the elapsed time. An identical explicit screenshot SHALL be marked unchanged or not sent twice.

#### Scenario: Unchanged window
- **WHEN** the model asks for a screenshot of an unchanged window
- **THEN** the result says the screen is unchanged
