# Try Highdive on a Windows PC

About an hour, no developer knowledge needed. Highdive for Windows is an **untested preview**: it has only run on a server copy of Windows. It uses your mouse and keyboard, so close anything private, do not try it on work that matters, and watch it while it works.

You need a Windows 11 or Windows 10 PC and an account or API key with an AI provider (the provider may charge you). A microphone, a second screen and a laptop help; skip what you do not have and write "skipped".

For each step write what happened in the box: **OK**, or what you saw instead.

Windows version (Start, type `winver`): `[                    ]` PC maker and model: `[                    ]`

| # | Do this | This should happen | What happened |
|---|---|---|---|
| 1 | Right-click the downloaded zip, **Extract All**, open the new folder, double-click **Start Highdive**. | A small black bar appears at the top; Settings opens. No black console window. Write down every warning Windows or your antivirus shows, word for word. | [ ] |
| 2 | In Settings, choose your AI provider. Close Settings with its X. | The bar stays. | [ ] |
| 3 | Open Notepad. Point at the bar, click the keyboard button, type `write a short hello in three languages`, press Enter. Then try opening the box with Ctrl+Alt+Enter. | The text appears in Notepad, nothing missing or doubled. You can keep typing in Notepad afterwards without clicking. | [ ] |
| 4 | In Settings, Voice: choose speech on this computer, press **Download**, choose **Hold keys**. Hold the shortcut shown (usually Windows key+Alt+Space), say `scroll down` over a long web page, release. | The download ends, and the page scrolls. Windows may ask about the microphone. | [ ] |
| 5 | Ask: `open Calculator and work out 37 times 89`. | Calculator opens and shows 3293. | [ ] |
| 6 | In your web browser, ask: `search for the weather in Cairo`. | The search results appear. | [ ] |
| 7 | In File Explorer, open an empty folder and ask: `make a new folder called Test 1 here`. | The folder appears. | [ ] |
| 8 | In Word, Outlook or another program you use, ask for something small and harmless. | It does it, or says clearly why not. Note the program. | [ ] |
| 9 | Ask it to send an email or delete a file (use a test file). | It asks you first. Answer No: nothing is sent or deleted. | [ ] |
| 10 | While it is doing something longer, press **Escape twice**. Do it again with the round **Stop** button. | It stops at once both times. | [ ] |
| 11 | While it is doing something, move your mouse and type. | It pauses or stops and does not fight you. | [ ] |
| 12 | Press Ctrl+Shift+Esc for Task Manager, then **File**, **Run new task**, tick **administrative privileges**, run `notepad`, say Yes. With that window in front, ask Highdive to type something. | It says it cannot act in an administrator window. Nothing is typed. | [ ] |
| 13 | Repeat that **Run new task** step, and while the blue Windows permission prompt is up, wait 10 seconds, then choose No. | Highdive does nothing to the prompt and keeps working afterwards. | [ ] |
| 14 | Start a longer task, press Windows key+L, wait 10 seconds, sign in again. | Nothing was done while locked; it says so or carries on sensibly. | [ ] |
| 15 | Two screens: set different scaling for each (Settings, System, Display, **Scale**). Put Notepad on the second screen and ask it to click something there, for example `open the Edit menu`. | It clicks exactly the right place. The bar is sharp, not blurry. | [ ] |
| 16 | Put the PC to sleep, wait a minute, wake it. Ask something again. | The bar is still there and works. | [ ] |
| 17 | Open a graphics overlay if you have one (Windows key+G, Steam, NVIDIA or AMD), then ask something. | It works, and the bar stays visible and clickable. | [ ] |
| 18 | On a laptop, do step 5 again while resting a finger or palm on the touchpad, then without touching it. | Accidental small touches are noted here: did it stop when it should not have? | [ ] |
| 19 | Switch on a dark or high-contrast theme, and set text size to 150% (Settings, Accessibility). | The bar and Settings stay readable and nothing is cut off. | [ ] |
| 20 | In Settings, press **Quit Highdive**. Open Task Manager, Details, and look for `highdive`. | Nothing called highdive is left. | [ ] |
| 21 | Start it again and time it until the bar shows. | Roughly how many seconds: | [ ] |
| 22 | Remove it, following "How to remove everything" in README.txt. | The folder deletes with no "file in use" message. | [ ] |

## What to send back

1. This page with the boxes filled in, and the version and PC line.
2. The text of `highdive doctor`: before step 20, open the Highdive folder, click the address bar, type `cmd`, press Enter, and run `highdive doctor`. Copy everything it prints.
3. If the bar failed to start, the file `%LOCALAPPDATA%\highdive\highdive-ui.log`.

Do not send screenshots or anything that shows your screen, documents or keys.
