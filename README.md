<img src="assets/finch.png" width="80" alt="Finch logo">

# Finch

Offline English dictation for Windows x64. A Rust floating toolbar captures the default microphone and loads whisper.cpp while you speak.

## 15-second demo

[![Finch v0.3.1 showing Left Alt dictation, text insertion and the collapsed dock](docs/finch-demo.gif)](docs/finch-demo.mp4)

[Watch with sound or download the MP4](https://raw.githubusercontent.com/Lakshhjain/finch-dictation/main/docs/finch-demo.mp4). This illustrated v0.3.1 walkthrough uses synthetic speech and the Finch dock. Timing is illustrative.

## Run

Download [Finch for Windows](https://github.com/Lakshhjain/finch-dictation/releases/latest/download/Finch-Windows-x64.zip), extract the archive and open **Finch.exe** beside the engine folder. The build is unsigned.

Updates are manual. Choose **Watch → Custom → Releases** on GitHub for notifications. Exit Finch before upgrading and copy your custom `vocabulary.txt` into the new folder if needed.

1. Put your cursor in a text field.
2. Hold **left Alt** while speaking. Release it to stop and paste.
3. Keep the same field focused while Finch transcribes.

Hover over the slim right tab to reveal the microphone. Click to toggle recording or use **Ctrl + Alt + Space**. Right-click to cancel during recording or open settings while idle. Auto uses Whisper Base for fast dictation and chooses Small or Base for voice notes based on CPU load. You can also choose Small, Base or Tiny manually. Settings persist across restarts.

Use **Names and corrections** to save names or terms, one per line. Add a rule like **full request => pull request** to replace recurring errors. Save before dictating.

## Voice notes

Click the lower button or press **Win + Alt + M**. If that shortcut is busy, hover for the available shortcut. Record up to 15 minutes from the default microphone. Stop to save a text note, or press Esc to discard. Use **Open notes folder** to find saved text under %LOCALAPPDATA%\Finch\Notes.

## Notes and history

Right-click the tab and choose **Notes and history**, press **Win + Alt + H** if available, or run Finch again while the dock is open. You can also start only the library with `Finch.exe --library`. Browse notes and dictations newest first, search with **Ctrl + F**, or select an entry to copy or delete it. Closing the library releases its memory and leaves the dock running.

New dictations are saved by default as plain text in `%LOCALAPPDATA%\Finch\History`. Click **History on** to pause saving. This setting persists and leaves existing files and voice notes alone. Deleting a voice note removes its original text file. Earlier versions did not save ordinary dictations.

## Privacy and limits

Live audio goes to a local CPU worker through a pipe. Finch keeps the last successful transcript in memory. Auto-paste may temporarily use the Windows clipboard. The focus check cannot distinguish every field inside a browser. Review important text before sending it. See [the user guide](README.txt) for details.

## Build from source

With a Windows x64 Rust toolchain and linker, run these commands from the checkout in PowerShell. The setup script downloads the pinned engine and model, checks their SHA-256 hashes and places them under engine/.

~~~powershell
./setup-engine.ps1
./build.ps1
rustc --edition 2021 --test source/main.rs -o tests.exe
./tests.exe
~~~

The build script embeds the multi-size Windows icon from `assets/finch.ico` and writes `Finch.exe` beside the engine folder. The Rust code has no external crate dependencies. The release ZIP includes the executable, engine, model, source and upstream licenses. See [whisper.cpp](engine/engine.txt) and [Whisper](engine/model.txt) for third-party terms.
