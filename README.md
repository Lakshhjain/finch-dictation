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

## Privacy and limits

Live audio goes to a local CPU worker through a pipe. Finch keeps the last successful transcript in memory. Auto-paste may temporarily use the Windows clipboard. The focus check cannot distinguish every field inside a browser. Review important text before sending it. See [the user guide](README.txt) for details.

## Build from source

With a Windows x64 Rust toolchain and linker, run these commands from the checkout in PowerShell. The setup script downloads the pinned engine and model, checks their SHA-256 hashes and places them under engine/.

~~~powershell
./setup-engine.ps1
rustc --edition 2021 -C opt-level=s -C strip=symbols -C panic=abort source/main.rs -o Finch.exe
rustc --edition 2021 --test source/main.rs -o tests.exe
./tests.exe
~~~

The Rust code has no external crate dependencies. The release ZIP includes the executable, engine, model, source and upstream licenses. See [whisper.cpp](engine/engine.txt) and [Whisper](engine/model.txt) for third-party terms.
