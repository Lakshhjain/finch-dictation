# Finch

Offline English dictation for Windows x64. A Rust floating toolbar captures the default microphone and starts whisper.cpp only when you finish speaking.

## 20-second demo

![Finch demo showing the global shortcut, listening and transcription states, and text appearing at the caret](docs/finch-demo.gif)

[Play with audio or download the MP4](https://raw.githubusercontent.com/Lakshhjain/finch-dictation/main/docs/finch-demo.mp4). The walkthrough uses synthetic speech and an illustrated editor to show a verified Finch transcription and insertion.


## Run

Download [Finch for Windows](https://github.com/Lakshhjain/finch-dictation/releases/latest/download/Finch-Windows-x64.zip), extract the archive and open **Finch.exe** beside the engine folder. The build is unsigned.

1. Put your cursor in a text field.
2. Press **Ctrl + Alt + Space** and speak for up to 90 seconds.
3. Press the shortcut again. Keep the same field focused while Finch transcribes and inserts the text.

Use the waveform if the shortcut is taken. Click **×** to discard, drag the middle to reposition the toolbar, or open **•••** to switch off auto-paste, review the latest transcript or quit.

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
