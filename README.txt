FINCH   /   Offline voice typing for Windows x64

Open Finch.exe with the engine folder beside it. No account or installer.
The small floating bar appears near the bottom of the primary screen.

1. Click in a text field. Try a blank Notepad document first.
2. Press Ctrl + Alt + Space or click the waveform. Wait for Listening.
3. Speak English. Use the same shortcut or waveform to finish.
4. Keep the caret in place until the transcript arrives. The bar will say
   Ready to copy if the original window or focus handle changed.

Drag the center of the bar to move it. Click the X to discard a recording
or pending result. Esc also cancels during recording if Windows allows
Finch to register it. Recording stops automatically after 90 seconds.
Click the three dots while idle for copy, view, clear, options and quit.
Auto-paste at cursor is on by default. Turn it off for manual review.
The filler filter drops standalone um, uh, umm and uhh and capitalizes
the first ASCII letter when it starts the transcript. Options reset on quit.

PRIVACY AND LIMITS

Audio passes through memory to a local CPU worker. Finch does not upload
or save live audio or transcripts. The last successful transcript remains
available until cleared, replaced or the app exits. Auto-paste uses direct insertion for standard edit controls. Elsewhere it
temporarily uses Ctrl+V and tries to restore prior plain text after 750 ms
unless the clipboard changed. Rich clipboard formats trigger typing instead.
Manual Copy uses the Windows
clipboard and may be subject to your clipboard history or sync settings.
Cancelling transcription discards its result when the worker finishes.

Window checks cannot detect every change within an app, e.g. browser
fields sharing a focus handle. Keep the same field selected. Sent to app
means Finch sent an edit command, Ctrl+V or Unicode input. Some apps may ignore it.
Use the menu to recover the result. Avoid password fields and terminals.
Check names, numbers and punctuation. Background noise can cause errors.
If the mic fails, check Windows microphone permissions for desktop apps
and the default recording device. If the shortcut is busy, click the wave.
If the engine fails, check the engine folder and the Microsoft Visual C++
x64 runtime. This portable build is unsigned.

BUILD

From this folder with an x64 Windows Rust toolchain and linker available
run the following command while Finch is closed.

rustc --edition 2021 -C opt-level=s -C strip=symbols -C panic=abort source/main.rs -o Finch.exe

Run tests with rustc --edition 2021 --test source/main.rs -o tests.exe
then run tests.exe. No Cargo dependencies. Built with Rust 1.100.1 GNU.
Finch.exe --measure runs the bar offscreen for five seconds without a hotkey.
Finch.exe --test-wav sample.wav writes sample.finch.txt beside that WAV,
overwriting any existing file of that name. Use mono 16 kHz 16-bit PCM.

COMPONENTS

The Rust UI uses Win32, WinMM and SendInput. The separate inference worker
uses whisper.cpp b5907 (Windows x64 CPU) and Whisper tiny.en Q5_1.
See engine/engine.txt and engine/model.txt for licenses.
https://github.com/ggml-org/whisper.cpp/releases/tag/b5907
https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-tiny.en-q5_1.bin

