# Changelog

Highdive follows [Semantic Versioning](https://semver.org/). Before 1.0, a minor version may change settings or behavior.

## [Unreleased]

- **MiniCPM-o 5.5 is a live model.** Pick it under **Settings → Model**; it needs a ModelBest API key. It hears you, answers aloud, watches the screen and works while it talks, like the other live models. Tried only against a local imitation of its service; the real one has never been tried.

## [0.6.0] - 2027-01-02

- **Use your Google plan, without an API key.** Choose **Google plan** under **Settings → AI provider and key**. It runs the Antigravity CLI you are signed in to, on its free quota or a paid plan. Tried on Linux only, with the free quota. [Read Google's rules first](https://github.com/marwanvx/highdive/blob/main/docs/CONFIGURATION.md#the-google-plan).
- **On Windows, Highdive can now control apps that run as administrator.** With such an app in front, the bar offers **Restart as administrator**; before, the installed version never showed it. Starting Highdive with **Run as administrator** now also works while it is already running; before, that only opened the text box of the one without the rights. Nobody has tried it on a real Windows PC yet.
- **Providers you have used stay in the main list.** One you picked under **More providers** now stands beside ChatGPT, Claude and the others, so you can switch back in one click.
- **Replies stand close under the bar.** Before, there was a wide gap between "Done" and the words, kept for buttons that show only when you point at the bar.
- The Claude plan and Anthropic have their logo in the list of providers.

## [0.5.0] - 2027-01-01

- **Use your Claude plan, without an API key.** Choose **Claude plan** under **Settings → AI provider and key**. It runs the Claude Code you are signed in to, on Linux and Windows. Nobody has tried it on a real Windows PC yet.
- **The bar has a new look**: a small drop of water with two eyes that shows what Highdive is doing and reacts when you carry or poke it, over a pill only as wide as its words.
- **On Linux, the AI now sees the buttons and fields of web pages in Chrome** without starting it with a special option. Before, it had only the picture and had to guess positions.
- **Surer clicks, typing and drawing.** Clicks land closer to where the AI aims, also on rotated screens. Lines and drags keep every corner; before, mountains turned into a flat hill. Enter goes to the field the AI just filled in; before, it could press another button.
- **Your mouse stays yours.** Your pointer no longer sits on top of Highdive's orange one: it is hidden while Highdive uses the mouse and back as soon as you move, click or scroll, or when the task ends. On GNOME, moving it while Highdive is clicking, scrolling or dragging now stops the task over app windows too.
- **Chats are saved on your computer**, so you can see what was asked, what the AI said and did when something goes wrong. On unless you switch off **Settings → Save chats**; never pictures, sound, keys or what goes into a password box. [What is saved](https://github.com/marwanvx/highdive/blob/main/docs/PRIVACY.md#saved-chats).
- **Quieter and shorter.** Replies sound more like a person, and Gemini Live and Gemini 4 Live no longer comment on every step.

### The AI at work

- When you name an app, the AI does the work in that app instead of making the result in code. The error for a script it wrote wrongly now shows where and how to write it.
- It no longer stops at a button because a list in the window, such as the last actions, repeats its name, and a button it aims at by number is no longer skipped because the picture changed.
- It is no longer told that a click changed nothing when it was not watched long enough or a window opened, and after a wait it always gets the new picture. It is also reminded less pushily to finish a task.
- A step written slightly differently, such as Enter as a step of its own or a plan line that is too long, now runs instead of failing.
- On 4K and wide screens, Codex and OpenAI models no longer click beside things on the right, and the numbers drawn on the AI's picture no longer hide the buttons they belong to.
- Opening a web address now waits up to 3 seconds for a slow page to show, so the AI less often takes an empty window for a broken site.
- Gemini Live and Gemini 4 Live now get the names of a window's buttons, with a request you type and in each window they open. They press the wrong button less often and give up less.
- With ChatGPT through Codex, the first request starts about a second and a half sooner, because Codex starts when you open the text box or hold the talk key. A new thinking level now begins a new conversation; before, GPT-6 Luna could give up early after such a change.

### Linux

- Rows in side lists and on web pages can now be clicked by their text. Before, asking for "Archive" could press a button such as "Archive all" instead.
- Icon buttons, menu items and fields without a name of their own now get the name of their label or tooltip, so the AI can press "Save" or "Undo" and fill in "Hex" by name.
- Menu items in GTK apps are pressed directly. Before, the click could land on the item above.
- On GNOME, the text box no longer stays invisible after a request of two lines or more, and the first request after you change the provider no longer fails with "Another Highdive instance is using the GNOME bridge".
- On GNOME, allowing the screen in Settings now counts for every task. Before, the next task asked again. After this update it asks one last time.
- On X11, GTK 3 apps that keep the keyboard focus on a hidden window of their own can be seen by the AI, and on scaled screens the bar keeps clear of the panel and the dock.

### Windows and X11

- A scroll by many pages in a large window no longer fails.
- With several scaled monitors the bar goes to the one the AI draws on, and an arrow on a monitor left of or above the main one starts beside its target.

### Voice

- A live voice sounds clean on a headset that plays only 16 kHz, very short words are less often dropped, and long news in Chinese or Japanese reaches GPT-Live.
- The start of a live model's sentence no longer disappears when it pauses while speaking, and the report of a failed step can no longer appear on the screen.

### Settings and the bar

- New models and current prices from [models.dev](https://models.dev), among them Claude Opus 5.6, Sonnet 5.6, Haiku 5.5 and Fable 5.2.
- Settings show the thinking level that is really used for models without "Low". The daily limit now counts the thinking of xAI's models too.
- The text box takes 8,000 characters of any kind, also emoji, and a dragged reply or bar no longer runs past the pointer on a busy PC.
- The guides were checked against the app, corrected and rewritten in plainer words.

## [0.4.0] - 2026-12-30

- **More than 200 more providers**, such as Mistral, Groq, xAI, Together AI, Fireworks, NVIDIA, Hugging Face, Ollama Cloud and Z.AI. Open **More providers** in Settings and search for yours; each shows the address your key goes to. They come from [models.dev](https://models.dev) and have not been tried with real accounts.
- Prices, thinking levels and what each model can do now come from [models.dev](https://models.dev), so many more models offer the **Thinking** choice, and models that cannot see pictures or use tools are left out of the list even when the provider does not say so.
- With OpenCode Go and Zen and some gateways, the Claude, GPT and Gemini models are asked in their own protocol.
- The mouse wheel scrolls Settings evenly: every notch counts in full, also when you turn it fast, and the same on every system. The page has no scroll bar of its own any more.
- Settings always answer: a provider or language that could not be saved says why, turning on "See buttons and text in apps" shows that it is working, a speech model you pick comes into view, and choosing another one takes the mark off **My own file**.
- Settings know about each other: the first page no longer says "Ready" while a permission is missing or hides that your instructions are not saved, the two shortcuts cannot be the same, and hints about Escape, the talk key and GPT-6.3 Astra fit what you have turned on.
- The daily limit now also counts OpenCode Zen and Databricks, and OpenAI's "pro" models at their real price.

## [0.3.1] - 2026-12-30

- **Google Cloud is a provider.** Choose it in Settings and paste an API key of your Google Cloud account to use Gemini.
- Gemini models work through Google's OpenAI-compatible address, OpenRouter and Vercel: tasks no longer end with "Function call is missing a thought_signature".

## [0.3.0] - 2026-12-30

- **Live models are normal models now.** Pick Gemini Live, Gemini 4 Live, Gemini Live Duplex or GPT-Live under **Model**; the separate Live conversation page is gone. One model listens, answers and does the whole job: it can drag and draw, copy and paste, work with files, run scripts and choose between windows, with the same questions before risky actions. It no longer hands work to another provider.
- **The AI gives up less.** When it stops with work left that it can still do, Highdive asks it to go on. Before, one sentence such as "the sky is done" ended the whole task.
- The AI is told when a click or a drag changed nothing on the screen, so it notices a miss.
- When a name does not match any control, every model gets the names that are there.
- Choosing a tool, filling an area and drawing go through in one go more often: a large change on the screen no longer stops the steps that aim at an unchanged button.
- With Codex, the **Thinking** level you choose applies from the start of a conversation.
- **Changed:** with a live model picked, what you type and long work go to its maker too, not to the provider you had before. Gemini Live and Gemini 4 Live answer typed requests themselves, with the microphone closed. GPT-Live cannot use a computer, so OpenAI's usual model does its work with the same key; that model and Google's also take what you type for GPT-Live and Gemini Live Duplex.
- The bar shows the live model's name and the step it is on.
- Live models follow your custom instructions and know your memories.
- A live model no longer gets stuck when an app has two windows open. The AI is told how many windows each open app has.
- A live model presses the keys of a calculator or another number pad by name, and is told why a step failed and what did not run.
- When the connection is lost during a job, the live model goes on with the job in the new conversation.
- On X11, the bar no longer hides a large part of the window from the AI. The AI saw a black box there and could not click in it.
- Renaming files with a script works at the first try: changing a name no longer changes the old one too.
- An app can be opened by the name its open window has, such as "gnome-text-editor".
- Highdive no longer starts Codex in the background when a live model does the work.
- **Changed:** the mouse pointer no longer jumps to each click and back. It travels to each place at your **Pointer speed** and stays there.
- On GNOME Wayland, pressing Escape twice stops Highdive again. It was not heard while an app window was in front.
- A live model waits for a long drawing to finish and then sees the result. After 10 seconds it was told "still running" and went on blind.
- Gemini Live gets a sharper picture, so small buttons and colors are easier to hit.
- With a slower **Pointer speed**, short moves take less time.
- Live models work in silence and speak when the job is done, instead of telling every step.
- A live model picks a tool or button by its name and no longer by a number on the picture, which often hit the wrong one.
- Asking to open an app that is already open and in front no longer starts it again.
- A drawing of several lines or shapes is no longer stopped halfway because the picture under it changed.
- On Linux and Windows, a button whose name also holds its shortcut or tooltip is found by its name alone.

## [0.2.7] - 2026-12-30

- Setup is shorter: one step on Windows and X11, two on GNOME Wayland. It shows the four most used AI providers first, **Get a key** opens the page where you make the key, and **Try it now** runs a first task. Voice moved out of the guide; it is in Settings.
- On GNOME Wayland, Highdive opens by itself after the log-out its extension needs, and the guide goes on where it was.
- New AI provider: Databricks. Paste your workspace's address and a token. Not yet tried with a real workspace.
- Settings shows the marks of OpenAI, Gemini and Deepgram beside their names, also on the voice, live and home pages.
- **Permissions** says for each part whether it is allowed.
- Deepgram has a **Get a key** button too. New accounts start with $200 of free credit.
- On Linux, Highdive finds the window of a Markdown, CSV or source code file it has opened. It waited 10 seconds and told the AI that nothing had appeared, which could end the task.
- Highdive works on company networks and beside antivirus programs that check encrypted traffic: it trusts the certificates your computer trusts. On Windows it also uses the proxy from Windows Settings, except for voice.
- A model on your own computer gets ten times longer to answer and is never asked through a proxy. A slow computer was cut off after 90 seconds.
- Pressing a single key gives the right character on every keyboard layout. With a Russian layout, "y" typed "н"; with a French one on Windows, "3" typed a quotation mark.
- On Linux, a button that answers late, for example because it opened a dialog, is no longer pressed a second time.
- On Linux desktops without a compositor, a drawing no longer puts a black box over what it points at.
- When Codex is broken, the message says which copy.
- Before a command is typed into a terminal, the question shows the command instead of its length.
- On Linux, the terminals of VS Code and other editors built on xterm.js, Warp, Tabby and Hyper are known as terminals, so typing there asks first.
- A key saved in Settings is used for live conversation before one from the environment, as it already was for typed tasks.

## [0.2.6] - 2026-12-29

- Highdive's instructions to the AI no longer contradict each other, such as finishing in few replies against finishing everything, and several error messages now say what to do next. After a pause because nothing changed, "continue" tells the AI to try a different way.
- A live conversation that loses its connection comes back. It tries for longer, and if the old conversation cannot be joined again, it goes on in a new one that is told what was said before. Until then the bar says that it is connecting, and whether your internet is too slow.
- The live model's words are now on the screen, and **Read replies aloud** also turns its voice off, so it can answer in text only.
- A live model that sees the screen is told which apps are open behind the window in front, so it can switch to one instead of saying it is not there. Settings moves out of the way when such a talk starts.
- The bar no longer says that the microphone gives no sound when it has already heard you.
- Gemini models click where they mean to. Gemini 3.5 Flash-Lite missed whenever it aimed at a place on the picture instead of a control's name.
- On Windows, the bar comes back by itself when Windows leaves it under other windows, and the text box has a second way to get the keyboard. Both are untested on a real PC.
- Security: `zbus` is updated, because another program on the same Linux computer could cut Highdive off from the desktop (RUSTSEC-2026-0724).

## [0.2.5] - 2026-12-29

- The bar can be dragged again in the Linux package. Dragging it did nothing.
- A drawing or another long run of steps is no longer refused as a whole for having more than 20: Highdive does the first 20, shows the model the result and lets it go on.
- Highdive's scripts can change text in a file and save it in one go. That failed every time, and some long tasks were given up because of it.
- While Highdive works and has no step to show, the bar says something playful that changes now and then, such as "Diving in…", instead of only its light.
- A message sent while a task runs is confirmed with "Got it", with room for it. Your words were drawn over the bar's buttons.
- Live conversation with the screen shared now works on a slow upload line: your voice goes first, and the pictures adapt.
- In a live conversation the bar's light moves with your voice, and the bar says if the microphone gives no sound.
- On Windows, moving your mouse no longer makes Highdive's next click or typing fail. Only moving it during a drag stops it.
- Live conversation works on Windows. It crashed as soon as the model was ready, and the bar stayed on "Connecting…".
- Live conversation no longer stays on "Connecting…": after 45 seconds it says that it could not start.
- When a live conversation fails, the bar gives the company's error code, and a usage limit is named as one.
- Settings now says which AI does typed tasks, which one answers the microphone, and when Live is running.
- Switching off "Let it see your screen" now takes effect at once, and choosing another Live model no longer turns it back on.
- In Settings, a row's value now lines up with its arrow.
- A long task pauses after 1000 steps instead of 200. Every key press is a step, so a game or a long form reached 200 quickly.
- Long sessions cost less: when the conversation has grown long, a new task keeps only the one before it, and Codex shortens its own sooner.
- Highdive waits 60 seconds instead of 30 before it asks a silent Codex again, so a long answer is no longer thrown away.
- The text box no longer disappears before you type, when another window takes the keyboard for a moment, such as an app that a stopped task had opened, or when you double-click to open it. Left empty and unused, it closes after five seconds.
- On Windows, the text box tries again for the keyboard when Windows does not give it at once.
- The note about a new conversation now says that the task began one. It read as if the conversation had just been lost.

## [0.2.4] - 2026-12-28

- On Windows, **Install** now updates Highdive instead of closing it. The update from 0.2.3 cannot be fixed from here: download the installer and run it yourself.
- On Windows, Highdive no longer closes by itself when a new task starts while it is still speaking. Windows' own voice crashed and took Highdive with it.
- While it works, the bar shows what it is doing, such as "Opening Discord", or only its light, instead of "Thinking…", "Working" or "Clicking". It no longer repeats your words back to you, and it is only as wide as what it says.
- Replies stand on plain black and are readable at once; each word lights up as it is spoken. They leave a little sooner. A colour you chose stays.
- A new live model, Gemini 4 Live, which you choose like the others. It is not yet tested against Google's service.
- GPT-Live can now see the screen while it is shared, as video, at $0.07 a minute instead of $0.05. Highdive downloads the video library it needs by itself the first time (OpenH264 Video Codec provided by Cisco Systems, Inc.). It is not yet tested against OpenAI's service.
- Live conversation is turned on in one place: pick the model, paste its key if none is saved and press **Turn on**. It has its own row on the first page of Settings and is in the setup guide.
- Settings says which live models can see your screen. Turning such a model on also shows it your screen; the switch for that is in the same place.
- A live model can no longer be saved as the model for typed tasks, which failed with "only available through the Interactions API". If one is saved, Settings leads you to Live conversation.
- A refused key or an unavailable live model is said on the same page, with what to do.
- Live conversation can click, hover and scroll at a place on the screen, not only at a control it can name.
- With the screen shared, Gemini Live also gets a full-size picture when you start to speak and after each step it takes.
- Gemini Live Duplex takes one step at a time, is told to check the screen before it says something worked, and no longer shows as speaking while it is silent.
- Live conversation no longer reports a task as finished when the agent only answered in words.
- Gemini Live can look at the screen while it is shared; the video no longer takes the picture it asked for.
- Gemini Live no longer counts its cost several times over, which stopped it at the daily limit far too early.
- Far fewer safety questions. Highdive asks only at a sign of danger: a word for sending, paying, deleting or installing, a destructive button or an alert. A language or script it has no words for, a plain Delete key, Ctrl+Enter in an ordinary field, the default button of a form and typing into the Start menu, a search or an address bar no longer ask. Shift+Delete, terminals and the Run box still do. Dutch, Polish, Korean, Hebrew, Thai and Persian now have words of their own.
- Highdive no longer stops at a field because it is named like a password or a card: it fills in what you gave it and asks when it lacks it. Typing into a field your system marks as a hidden password asks first; **Full access** skips the question.
- A slow or failed search for password fields no longer costs the screenshot: after half a second the picture goes without the masks not found yet, and the assistant is told.
- A typed request no longer starts blind because Highdive still had the keyboard when it first looked at the screen.
- **Stop** now closes a paused task instead of leaving the bar stuck on **Carry on**.
- **Record problems** now says why a look or an action failed, when Highdive ended normally, and where or how it crashed.
- Removed reading text in pictures with Tesseract, including `highdive setup ocr`: the model sees the picture and can zoom. Language data Highdive downloaded for it is deleted.
- With the desktop, the taskbar or a panel focused, a look now shows the whole screen instead of only that.
- Shorter replies: a few words when a task is done, the answer first for a question, and one sentence when something failed.
- One choice, **Thinking**, replaces Faster and Smarter: Low, Medium or High, for every provider whose models allow it, now also OpenRouter and Vercel. Low is the default, and Highdive no longer turns thinking off for some models. Your old choice is kept.
- On Windows and X11, your mouse pointer no longer stays where Highdive clicked or scrolled: it goes back at once, and moving your mouse stops a task only during a drag.
- **Pointer speed** now changes only Highdive's arrow. Clicks no longer wait up to 1.5 s for the pointer to travel.

## [0.2.3] - 2026-12-27

- Talk to Highdive live with Gemini Live or GPT-Live, and interrupt it whenever you want. Off until you turn it on, and paid per minute with your own key.
- Live can do small things right away, and works on long tasks while you keep talking.
- Live conversation is new and not yet tested with real accounts, so tell us what breaks.
- Moonshine is gone, as it got too many words wrong. If you used it, choose a speech model again in **Settings → Voice and microphone**.
- Highdive uses the speech models other apps already put on your computer, such as Handy, Buzz or Vibe.
- No speech model yet? It suggests one to download and tries it on your computer first.
- Words now appear while you speak only with Deepgram.
- Ask a question while a task is running and get the answer without stopping it.
- Highdive has its own orange pointer, so you can see where it is working. GNOME on Wayland needs the updated extension.
- The "Teach me" switch is gone. Ask to be shown how to do something and Highdive points it out.
- Settings are easier to find your way in, and you can change the model from the first page.
- Highdive remembers the conversation for 2 hours, up from 15 minutes, also after a stop or a lost connection.
- Stopping to think no longer sends half a sentence.
- Replies no longer go missing.
- Your messages can be longer, up to 8000 characters, and keep their line breaks.
- The bar is smaller, no longer stretches, and says **Waiting for you** when only you can go on.
- On Windows, Highdive tells you when a permission window, an administrator window or the lock screen is blocking it.
- On Windows, the bar's log no longer fills with harmless clipboard warnings from Qt.
- Tasks scroll at a normal speed: one scroll step now moves most of a page.
- Turn on **Record problems** in Settings to make a file you can send us when something goes wrong. It never holds what you said, typed or had on screen.
- Drawings are in the right place on scaled screens on X11 and Windows.
- The model list says which models it leaves out and why.
- Opening Settings again brings back a minimized window.
- The bar no longer stays plain until a restart after a moment of heavy load.
- Turning off the GNOME extension no longer leaves anything running.

## [0.2.2] - 2026-12-26

- Tasks finish sooner: an action and its closing answer now come in one reply of the AI model.
- On Linux, buttons and fields on a page with many links are found by name.
- Highdive is told which apps are open, and finds a window by the name people use for its app.
- The very first start opens with a short logo animation, then the setup guide.
- On Linux, Settings opens in the middle of the screen instead of where the desktop puts it.
- Highdive checks that a file it saved or an item it added is really there before it says so.
- When Codex does not answer, Highdive asks again after 30 seconds instead of 90.
- Highdive looks again before it says "done" when typed text may not have reached a text field.
- When several controls share a name, Highdive picks among them at once instead of waiting.
- On X11, the picture sent to the AI model is only the window, without the black area around it.
- Highdive is told which field you are in when you ask, so "write it here" needs no hunting.
- Highdive is told which text you have selected when you ask, so "translate this" or "shorten this" means the selection.
- The AI model is told your computer's date, time and UTC offset with each request, so "today" or "next Friday" mean what you mean.
- The AI model is told where your Documents and Downloads folders are, also when their names are translated or you moved them. Your account name is not sent.
- With more than one screen, the AI model is told their sizes and which one the window it sees is on.
- The AI model is told your operating system and desktop, so it need not guess their shortcuts and app names from the picture.
- On GNOME, an update no longer needs you to log out and in. **This one still does, once**, because the extension from 0.2.1 or older cannot replace itself.
- Drag the bar anywhere on the screen. It stays there after a restart, and near the bottom its text box, replies and questions open upward.
- **Check** under Settings → Pointer and shortcuts says when GNOME still runs an older extension and a log out is needed. Before, it said all was well.
- Waiting for something slow, such as a long installation, no longer counts as being stuck.
- No terminal needed for setup: a button turns on the GNOME extension, or opens the log out dialog when GNOME has to load it first, and **Sign in** opens Codex's sign-in in the browser.
- **See buttons and text in apps**, a new switch in the setup guide on GNOME and in Settings → Pointer and shortcuts on Linux: Firefox and other apps then tell Highdive their buttons, links and text. A new install turns it on; after an update from an older version, turn it on yourself.
- Reading a long page or list no longer jumps over parts of it, and a scroll that moves nothing says so instead of looking like a frozen page.

## [0.2.1] - 2026-12-26

- What you say or type while a task runs now joins that task, with Codex too. The end of a sentence after a short pause no longer starts a new request.
- Highdive takes the likeliest meaning of misheard words, keeps going until the request is done, and answers in a sentence or two.
- Your personal Codex instructions (`AGENTS.md`) no longer reach Highdive on Linux when Codex keeps its sign-in in a file, your Codex skills are no longer listed to it, and your Codex `notify` program no longer runs after its replies. Codex itself is unchanged.
- Several key presses in a row are faster.
- On GNOME, a window that is still opening no longer interrupts the task.
- On GNOME, Highdive types text in any language, whichever keyboard layout is active. Log out and in once after the update.
- GNOME no longer asks for Highdive's shortcuts at every start: it asks once for each, and Cancel is remembered until you choose another shortcut.
- Clicking a row of a list or sidebar opens it where a click does, such as a folder in the file manager. Before, it was only marked.
- The bar folds again when the pointer leaves it.
- Ask Highdive to highlight or circle something and it draws on the screen, also round a whole paragraph.
- A locked keyring now asks for its password when you click the microphone or start a task. Before, Highdive kept listening without a word when a key was in a keyring that your login does not open.
- When cloud speech recognition fails, the bar says so at your first pause.

## [0.2.0] - 2026-12-26

- **GPT-6.3 Astra hears you directly**: choose it under Voice, and your voice goes to the model that does the task, with no transcription step before it. It works with a ChatGPT plan that offers an audio model or with an OpenAI key. Models that take audio are marked **Audio**.
- The microphone button works on its own: click to talk, click again to stop. The talk key works beside it, always.
- Speech is no longer cut off at a short pause or after 20 seconds. Highdive waits longer when a sentence sounds unfinished.
- Better speech recognition on your computer: choosing it now starts with the most accurate model instead of the smallest, and Whisper uses up to four processor cores instead of one. **If you chose the small English model in 0.1.0, pick "Most accurate" under Settings → Voice → Speech model.**
- No daily spending limit unless you turn one on in Settings → AI. A file from 0.1.0 keeps its limit until you turn it off.
- Clearer sound for speech recognition, and Deepgram now works in every language Highdive knows.
- The bar has an **X** that closes Highdive, words on every button when you rest on it, and an icon in the system tray with a menu.
- Closing Highdive stops a running task.
- Windows: screen recordings and shared screens show the bar.
- Updates: Highdive finds and downloads a new version, and **Install** in Settings installs it and starts Highdive again.
- One `.deb` per processor type, for Ubuntu 24.04 and every later version.

## [0.1.0] - 2026-12-26

The first release.

- Carries out typed or spoken requests in any app, with the mouse, keyboard, accessibility controls and small sandboxed scripts for files.
- Works with a ChatGPT plan through Codex, API keys for several providers, or your own OpenAI- or Anthropic-compatible server.
- Asks before risky actions, hands password and payment fields back to you, and stops on Escape twice, the Stop button or a spoken "stop".
- Recognizes speech on your computer with Moonshine or Whisper, or in the cloud with Deepgram Flux, and can speak its replies.
- Offers custom instructions, a memory you control, a daily spending cap and a setup guide.
- Runs on X11 and GNOME Wayland, with a `.deb` for Ubuntu 24.04 and 26.04 on Intel, AMD and ARM.
- Includes an untested preview for Windows 10 and 11, as an installer.

[Unreleased]: https://github.com/marwanvx/highdive/compare/v0.6.0...HEAD
[0.6.0]: https://github.com/marwanvx/highdive/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/marwanvx/highdive/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/marwanvx/highdive/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/marwanvx/highdive/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/marwanvx/highdive/compare/v0.2.7...v0.3.0
[0.2.7]: https://github.com/marwanvx/highdive/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/marwanvx/highdive/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/marwanvx/highdive/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/marwanvx/highdive/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/marwanvx/highdive/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/marwanvx/highdive/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/marwanvx/highdive/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/marwanvx/highdive/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/marwanvx/highdive/releases/tag/v0.1.0
