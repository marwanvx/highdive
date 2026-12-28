# Try Highdive on a Windows PC

About an hour, no developer knowledge needed. Highdive for Windows is a **preview**: it has been used far less than on Linux. It uses your mouse and keyboard, so close anything private, do not try it on work that matters, and watch it while it works.

You need a Windows 11 or Windows 10 PC and an account or API key with an AI provider (the provider may charge you). A microphone, a second screen and a laptop help; skip what you do not have and write "skipped".

For each step write what happened in the box: **OK**, or what you saw instead.

Windows version (Start, type `winver`): `[                    ]` PC maker and model: `[                    ]`

| # | Do this | This should happen | What happened |
|---|---|---|---|
| 1 | Run the downloaded `setup.exe` and let it start Highdive. | A small black bar appears at the top; Settings opens. No black console window. Write down every warning Windows or your antivirus shows, word for word. | [ ] |
| 2 | In Settings, **AI provider and key**, choose your provider. Close Settings with its X. | The bar stays. | [ ] |
| 3 | Open Notepad. Point at the bar, click the keyboard button, type `write a short hello in three languages`, press Enter. Then click in Notepad and open the box with Ctrl+Alt+Enter. | The text appears in Notepad, nothing missing or doubled. You can keep typing in Notepad afterwards without clicking. | [ ] |
| 4 | In Settings, **Voice and microphone**: choose **On this computer**, press **Download** and close Settings when it ends. Press the bar's microphone button and wait for "Mic on". Click in a long web page, hold Windows key+Alt+Space, say `scroll down`, release. | After a moment your provider scrolls the page. Windows may ask about the microphone. | [ ] |
| 5 | Ask: `open Calculator and work out 37 times 89`. | Calculator opens and shows 3293. | [ ] |
| 6 | In your web browser, ask: `search for the weather in Cairo`. | The search results appear. | [ ] |
| 7 | In File Explorer, open an empty folder and ask: `make a new folder called Test 1 here`. | The folder appears. | [ ] |
| 8 | In Word, Outlook or another program you use, ask for something small and harmless. | It does it, or says clearly why not. Note the program. | [ ] |
| 9 | Ask it to send an email, or to delete a test file for good with Shift+Delete. | It asks you first. Answer No: nothing is sent or deleted. | [ ] |
| 10 | While it is doing something longer, press **Escape twice**. Do it again with the round **Stop** button. | It stops at once both times, with Notepad or your browser in front. | [ ] |
| 11 | Rest your mouse in a corner and ask it to click something on a web page. Then ask it to drag a file to another folder and move your mouse while it drags. In another task, type in the window it is working in. | After the click your mouse pointer is back in the corner. Moving the mouse during the drag stops the task. Your typing is not mixed with Highdive's. | [ ] |
| 12 | Press Ctrl+Shift+Esc for Task Manager, then **File**, **Run new task**, tick **administrative privileges**, run `notepad`, say Yes. Then click in that window, press Ctrl+Alt+Enter, ask `type hello here` and press Enter. While it waits, press Escape twice, then the **Stop** button. | The bar says it is waiting because an administrator window is in front, and nothing is typed. Escape does nothing there; Stop ends the task. | [ ] |
| 12b | If your account is an administrator: repeat step 12 up to the wait, press **Restart as administrator** and answer No. Press it again and answer Yes. Then ask `type hello here` in that window again, and `open Notepad`. | No changes nothing. After Yes the bar comes back, the text is typed, and the Notepad that Highdive opens does not say it runs as administrator (Task Manager, Details, **Elevated** column). | [ ] |
| 13 | Start a longer task, then repeat that **Run new task** step. While the blue Windows permission prompt is up, wait 10 seconds, then choose No. | Highdive does nothing to the prompt and goes on, or says why not, afterwards. | [ ] |
| 14 | Start a longer task, press Windows key+L, wait 10 seconds, sign in again. | Nothing was done while locked; after signing in it goes on, or says why not. | [ ] |
| 15 | Two screens: set different scaling for each (Settings, System, Display, **Scale**). Put Notepad on the second screen and ask it to click something there, for example `open the Edit menu`. | It clicks exactly the right place. The bar is sharp, not blurry. | [ ] |
| 16 | Put the PC to sleep, wait a minute, wake it. Ask something again. | The bar is still there and works. | [ ] |
| 17 | Open a graphics overlay if you have one (Windows key+G, Steam, NVIDIA or AMD), then ask something. | It works, and the bar stays visible and clickable. | [ ] |
| 18 | On a laptop, do step 5 again while resting a finger or palm on the touchpad, then without touching it. | Accidental small touches are noted here: did it stop when it should not have? | [ ] |
| 19 | Switch on a dark or high-contrast theme, and set text size to 150% (Settings, Accessibility). | The bar and Settings stay readable and nothing is cut off. | [ ] |
| 20 | In Settings, press **Quit Highdive**. Open Task Manager, Details, and look for `highdive`. | Nothing called highdive is left. | [ ] |
| 21 | Start it again and time it until the bar shows. | Roughly how many seconds: | [ ] |
| 22 | Before uninstalling: record the whole screen (Windows key+Alt+R with Xbox Game Bar records one window only, so use Snipping Tool's **Record**), and share the screen in a video call if you have one. Ask something while recording. | The recording and the shared screen show the bar, and the task works as before. | [ ] |
| 23 | Uninstall it: Settings, Apps, Installed apps, Highdive, Uninstall. | It asks about your settings and keys, and leaves no "file in use" message. | [ ] |

## What to send back

1. This page with the boxes filled in, and the version and PC line.
2. The text of `highdive doctor`: before step 20, open `%LOCALAPPDATA%\Programs\Highdive` in File Explorer, click the address bar, type `cmd`, press Enter, and run `highdive doctor`. Copy everything it prints.
3. If the bar failed to start, the file `%LOCALAPPDATA%\highdive\highdive-ui.log`.

Do not send screenshots or anything that shows your screen, documents or keys.
