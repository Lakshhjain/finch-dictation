<img src="assets/finch.png" width="80" alt="Finch logo">

# Finch

Offline English dictation for Windows x64. Finch records from the default microphone and transcribes on your CPU with TinyASR or whisper.cpp.

## 15-second demo

[![Finch v0.3.1 showing Left Alt dictation, text insertion and the collapsed dock](docs/finch-demo.gif)](docs/finch-demo.mp4)

[Watch with sound or download the MP4](https://raw.githubusercontent.com/Lakshhjain/finch-dictation/main/docs/finch-demo.mp4). This illustrated v0.3.1 walkthrough uses synthetic speech and the Finch dock. Timing is illustrative.

## Run

Download [Finch for Windows](https://github.com/Lakshhjain/finch-dictation/releases/latest/download/Finch-Windows-x64.zip), extract the archive and open **Finch.exe** beside the engine folder. The build is unsigned.

### Windows will warn you

Finch isn't code-signed, so Windows will likely show "Windows protected your PC" the first time you run it. Click **More info**, then **Run anyway**. Your browser may also warn when you download it, in which case click **Keep**. Code signing costs money and this is free, so the warnings stay for now.

For ZIP installs, follow **Watch → Custom → Releases** on GitHub for notifications. Keep your custom `vocabulary.txt` when upgrading. For a source checkout, use the in-place update below. Finch does not poll GitHub.

1. Put your cursor in a text field.
2. Hold **left Alt** while speaking. Release it to stop and paste.
3. Keep the same field focused while Finch transcribes.

Hover over the slim right tab to choose **Dictate**, **Voice note**, or **Library**. For hands-free dictation, click **Dictate** or press **Ctrl + Alt + Space**. Use the pause button to take a break and the square to finish. Paused time does not count toward the recording limit. Right-click to cancel during recording or open settings while idle. Settings persist across restarts. If you previously chose a Whisper model, select Auto to try streaming.

### Recording controls in the source build

- Right-click and enable **Live preview on dock** to see recent words while speaking. TinyASR revises its preview as it listens. Whisper updates after a segment finishes. Only the finished transcript is inserted or saved.
- Enable **Spoken punctuation and line breaks** to say “comma”, “full stop”, “question mark”, “exclamation mark”, “exclamation point”, “new line”, or “new paragraph”. For example, “First item new line second item” becomes two lines. Leave it off when discussing those phrases literally.
- Both settings start off. If auto-paste is off or your focus changes, click **Copy text** on the dock. The right-click menu also keeps **Copy last transcript** available.

### Choose an engine

| Speech engine menu | Dictation | Voice notes |
| --- | --- | --- |
| **Auto · TinyASR + Whisper** (default) | TinyASR, with Whisper Base as backup | Whisper Small or Base based on CPU load |
| **TinyASR only · streaming** | TinyASR | TinyASR |
| **Whisper Small**, **Whisper Base**, **Whisper Tiny** | Selected Whisper model | Selected Whisper model |

TinyASR processes audio while you speak and reviews the final phrase when you release Alt. Finch inserts only the finished text. Auto falls back to Whisper if TinyASR is unavailable or returns no words for audio that passes Finch's speech check. It does not run both engines on every phrase. The English pack stays warm for up to a minute after the last recording starts.

Use **Names and corrections** to save names or terms, one per line. Add a rule like **full request => pull request** to replace recurring errors. Save before dictating.

## Voice notes

Choose **Voice note** or press **Win + Alt + M**. If that shortcut is busy, hover for the available shortcut. Record up to 15 minutes from the default microphone. Stop to save a text note, or press Esc to discard. Use **Open notes folder** to find saved text under %LOCALAPPDATA%\Finch\Notes.

## Notes and history

Right-click the tab and choose **Notes and history**, press **Win + Alt + H** if available, or run Finch again while the dock is open. You can also start only the library with `Finch.exe --library`. Browse notes and dictations newest first. Search with **Ctrl + F** using words in any order, including the date. Press **Enter** in the search box to move to the results, then **Enter** again to copy the selected text. Closing the library releases its memory and leaves the dock running.

| In the library | Shortcut |
| --- | --- |
| Pin or unpin the selected entry | **Ctrl + P** |
| Write a new note | **Ctrl + N** |
| Edit the selected transcript as a new note | **Ctrl + E** |
| Save the draft | **Ctrl + S** |
| Cancel editing | **Esc** |

The **Pinned** tab keeps your shortcuts together. Pins are empty markers on this PC. **Edit copy** preserves the original, and incoming dictations leave an open draft alone. Save before closing.

New dictations are saved by default as plain text in `%LOCALAPPDATA%\Finch\History`. Click **History on** to pause saving. This setting persists and leaves existing files and voice notes alone. Deleting a voice note removes its original text file. Earlier versions did not save ordinary dictations.

## Privacy and limits

TinyASR runs inside Finch. Whisper receives audio through a local pipe. Finch keeps the last successful transcript in memory. Auto-paste may temporarily use the Windows clipboard. The focus check cannot distinguish every field inside a browser. Review important text before sending it. See [the user guide](README.txt) for details.

## Build from source

Use Git with sparse checkout support, Rust with edition 2024 support and a Windows x64 linker. Run these commands in PowerShell. Setup fetches pinned TinyASR sources and verifies the model downloads. If you already have Whisper installed, run just `./setup-tinyasr.ps1` before the first build of this version.

~~~powershell
./setup-engine.ps1
./build.ps1
~~~

### Update in place

After updating the source, run `./build.ps1` again. It runs the tests, embeds the Windows icon and checks startup before replacing the root `Finch.exe`. It verifies the installed file and keeps the previous build at `build/Finch.previous.bak`. Existing shortcuts still work. If Finch was open, finish dictating, close Notes and history, quit the dock and reopen Finch to use the new build.

The build compiles [TinyASR](https://github.com/dkaraush/tinyasr) directly with rustc. Keep the licenses for [TinyASR and its English pack](engine/tinyasr.txt), [Silero VAD](engine/silero.txt), [whisper.cpp](engine/engine.txt) and [Whisper](engine/model.txt) with the app.
