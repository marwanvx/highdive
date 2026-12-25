## MODIFIED Requirements

### Requirement: Hard refusals
Highdive SHALL refuse system run or window-menu shortcuts, on Windows including Win+R and Win+X, input without a known target window, and script writes to its own configuration and state, whatever the approval setting.

#### Scenario: Run shortcut
- **WHEN** the next input would press Alt+F2
- **THEN** it is refused

#### Scenario: Windows run shortcut
- **WHEN** the next input would press Win+R
- **THEN** it is refused

#### Scenario: Another spelling of the same file
- **WHEN** a script writes to Highdive's configuration through a short name, a link or different letter case
- **THEN** it is refused

## ADDED Requirements

### Requirement: Windows terminals and programs
Command Prompt, PowerShell, Windows Terminal and any other console window SHALL be recognised as terminals. Opening a file that Windows would run, including scripts, installers, shortcuts and registry files, SHALL count as launching a program.

#### Scenario: PowerShell
- **WHEN** the next input would type into a PowerShell window
- **THEN** the task waits for approval, or under Full access the input is sent and shown

#### Scenario: Script file
- **WHEN** the agent opens a file that Windows would run
- **THEN** the task waits for approval

### Requirement: Input the system blocks
On Windows, Highdive SHALL NOT send input to windows running with higher rights, to permission prompts or to the lock screen. It SHALL pause, say what blocks it and leave that step to the user. It SHALL NOT raise its own rights.

#### Scenario: Administrator window
- **WHEN** the focused window runs as administrator
- **THEN** the task pauses with that reason and no input is sent

#### Scenario: Permission prompt
- **WHEN** Windows shows its permission prompt during a task
- **THEN** the task pauses until the user has answered it

### Requirement: Takeover on Windows
On Windows, pointer motion that is not Highdive's own, while Highdive holds the pointer, SHALL stop the task. Input from remote-control programs SHALL count as the user's.

#### Scenario: Mouse moved
- **WHEN** the user moves the mouse during a pointer action
- **THEN** the task stops

### Requirement: Lost key watch
If watching for Escape stops working during a task, Highdive SHALL pause the task and say so. The other stop controls SHALL remain.

#### Scenario: Watch removed
- **WHEN** Windows removes the key watch during a task
- **THEN** the task pauses with a notice before any further input
