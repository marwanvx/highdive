Highdive @VERSION@ for Windows: untested preview
=============================================

Highdive is a desktop assistant. You type or say what you want, and it does it with your mouse
and keyboard, using an AI provider that you choose.

UNTESTED PREVIEW. Never run on a Windows 10 or 11 PC: it has been built and checked only on a
server copy of Windows. Do not use it for anything that matters, and
watch it while it works.

Needs: Windows 10 (version 2004 or newer) or Windows 11, on a 64-bit Intel or AMD processor.
It needs no administrator rights.


HOW TO START
  Installer (Highdive-@VERSION@-windows-x64-setup.exe): run it. It installs for your account only,
  adds Highdive to the Start menu and starts it. Starting with Windows is off unless you tick it.
  Running a newer installer upgrades Highdive and keeps your settings.

  Zip (installs nothing): extract the whole zip first (right-click it, "Extract All"; running it
  from inside the zip does not work), then open the new folder and double-click "Start Highdive".

  The first time, Settings opens. Choose an AI provider. You need your own account or key, and the
  provider may charge you. Speaking to it is optional.
  A small black bar appears at the top of the screen. Point at it for its buttons: microphone,
  type and Settings. Ctrl+Alt+Enter opens the text box from anywhere.
  To talk: choose speech in Settings > Voice, download it, and press the microphone button.
  With "Hold keys" chosen, hold Windows+Alt+Space while you speak.
  Reading text inside pictures needs Tesseract (winget install UB-Mannheim.TesseractOCR).


WHAT WINDOWS MAY WARN ABOUT
  * "Windows protected your PC" or "unknown publisher": neither the installer nor the programs are
    signed, so Windows SmartScreen warns. First check that the download is whole and unchanged:
    compare what this prints in PowerShell with the .sha256 file published beside it
        Get-FileHash .\Highdive-@VERSION@-windows-x64-setup.exe     (or the .zip)
    If it matches and came from where you meant to, choose "More info", then "Run anyway".
  * "Smart App Control blocked an app" (some Windows 11 PCs): Windows then runs no unsigned program
    it does not know, and has no way to allow just one. Highdive cannot run on that PC for now. Do
    not turn this protection off only to try it. Windows in S mode cannot run it either.
  * Antivirus software may warn about or block it: it is unsigned and it moves the mouse and types,
    which is its job. If you are not comfortable with that, do not run it.
  * Speaking to it needs the microphone: Settings, Privacy & security, Microphone.


WHAT IT SENDS
  With a provider chosen, what you ask and pictures of the window you are working in go to that
  provider. If you choose Deepgram for speech, what you say while holding the keys goes to
  Deepgram. With neither chosen, nothing is sent. Downloads of speech or text-reading files
  happen only when you press Download.


HOW TO STOP IT
  * Stop a task: the round Stop button beside the bar, or press Escape twice, or move the mouse
    while Highdive is using it. Double Escape does not work while an administrator window is in
    front: use the Stop button.
  * Close Highdive completely: point at the bar, open Settings, then "Quit Highdive".


WHAT IT CANNOT DO
  It cannot act in programs run as administrator, on permission prompts or on the lock screen.
  It waits until you are back in another window.
  On Windows 10 it gets no picture of some windows that have see-through parts.
  It may not recognise a terminal that a program draws itself, and then types there without asking.


WHERE YOUR FILES ARE   (paste a line into the File Explorer address bar)
  Settings:                 %APPDATA%\highdive
  Log, usage, downloads:    %LOCALAPPDATA%\highdive      (log: highdive-ui.log)
  Speech models:            %LOCALAPPDATA%\moonshine_voice
  API keys:                 Control Panel, Credential Manager, Windows Credentials,
                            entries whose name starts with "highdive/"


HOW TO REMOVE IT
  Installed: Windows Settings, Apps, Installed apps, Highdive, Uninstall. It closes Highdive and
  asks whether to remove your settings, downloads and saved keys too; "No" keeps them.

  Zip:
  1. Quit Highdive (above).
  2. Delete the folder you extracted, and the zip.
  3. To remove your data too: delete the three folders under "Where your files are", and the
     "highdive/" entries in Credential Manager.

  Highdive adds no service. It starts with Windows only if you ticked that in the installer.


LICENCES
  Highdive is free software under Apache-2.0 or MIT, at your choice. It includes Qt (LGPL-3.0),
  Rust libraries and the Microsoft Visual C++ runtime. See the "licenses" folder.
