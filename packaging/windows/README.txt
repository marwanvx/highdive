Highdive @VERSION@ for Windows
==============================

Highdive is a desktop assistant. You type or say what you want, and it does it with your mouse
and keyboard, using an AI provider that you choose.

Watch it while it works: an AI can make mistakes.

Needs: Windows 10 (version 2004 or newer) or Windows 11, on a 64-bit Intel or AMD processor.
It needs no administrator rights.


HOW TO START
  Run the installer (Highdive-@VERSION@-windows-x64-setup.exe). It installs for your account only,
  adds Highdive to the Start menu and starts it. Starting with Windows is off unless you tick it.
  Running a newer installer upgrades Highdive and keeps your settings.

  The first time, a short setup guide opens. Choose an AI provider. You need your own account or
  key, and the provider may charge you. Speaking to it is optional.
  A small drop with two eyes appears at the top of the screen. Point at it for its buttons:
  microphone, type and Settings. Ctrl+Alt+Enter opens the text box from anywhere.
  To talk: choose how it hears you in Settings > Voice, then press the microphone button, or hold
  Windows+Alt+Space while you speak.


WHAT WINDOWS MAY WARN ABOUT
  * "Windows protected your PC" or "unknown publisher": neither the installer nor the programs are
    signed, so Windows SmartScreen warns. First check that the download is whole and unchanged:
    compare what this prints in PowerShell with the .sha256 file published beside it
        Get-FileHash .\Highdive-@VERSION@-windows-x64-setup.exe
    If it matches and came from where you meant to, choose "More info", then "Run anyway".
  * "Smart App Control blocked an app" (some Windows 11 PCs): Windows then runs no unsigned program
    it does not know, and has no way to allow just one. Highdive cannot run on that PC for now. Do
    not turn this protection off only to try it. Windows in S mode cannot run it either.
  * Antivirus software may warn about or block it: it is unsigned and it moves the mouse and types,
    which is its job. If you are not comfortable with that, do not run it.
  * Speaking to it needs the microphone: Settings, Privacy & security, Microphone.


WHAT IT SENDS
  With a provider chosen, what you ask, pictures of the window you are working in and what the
  task reads go to that provider. A live model also hears you while you talk to it. If you choose
  Deepgram, what you say goes to Deepgram. With neither chosen, nothing you do is sent.
  Once a day Highdive asks GitHub for a new version; Settings can turn that off.


HOW TO STOP IT
  * Stop a task: the round Stop button beside the words, or press Escape twice, or move the mouse
    while Highdive is dragging. Double Escape does not work while an administrator window is in
    front: use the Stop button.
  * Close Highdive completely: right-click the bar, then "Quit Highdive".


WHAT IT CANNOT DO
  It cannot act on permission prompts or on the lock screen, and in programs run as administrator
  only after you press "Restart as administrator" on the bar and Windows asks you.
  On Windows 10 it gets no picture of some windows that have see-through parts.
  It may not recognise a terminal that a program draws itself, and then types there without asking.


WHERE YOUR FILES ARE   (paste a line into the File Explorer address bar)
  Settings:                 %APPDATA%\highdive
  Log, usage, downloads:    %LOCALAPPDATA%\highdive      (log: highdive-ui.log)
  Speech models:            %LOCALAPPDATA%\highdive (other apps' stay where they are)
  API keys:                 Control Panel, Credential Manager, Windows Credentials,
                            entries whose name starts with "highdive/"


HOW TO REMOVE IT
  Installed: Windows Settings, Apps, Installed apps, Highdive, Uninstall. It closes Highdive and
  asks whether to remove your settings, downloads and saved keys too; "No" keeps them.

  Highdive adds no service. It starts with Windows only if you ticked that in the installer.


LICENCES
  Highdive is free software under Apache-2.0. It includes Qt (LGPL-3.0),
  Rust libraries and the Microsoft Visual C++ runtime. See the "licenses" folder.
