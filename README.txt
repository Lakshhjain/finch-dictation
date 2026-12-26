FINCH   /   Offline voice typing for Windows x64

Open Finch.exe with the engine folder beside it. No account or installer.
Look for a slim tab halfway down the right edge of the primary screen.

1. Place the cursor in a text field.
2. Hold left Alt while speaking English. Release to stop and paste.
3. Keep the same field focused until Finch finishes.

Hover over the tab to reveal the microphone and voice note buttons. Click to toggle, or use Ctrl + Alt + Space.
Right-click while recording to cancel. Pressing another key during an Alt
hold discards that recording. Maximum recording time is 90 seconds.
Release Alt to collapse the tab while text is processed. Right-click the idle tab for status, settings, clipboard actions and Quit.
Auto starts with Small English under light CPU load and uses Base when
the PC is busy or transcription falls behind. Pick Small for accuracy,
Base for balance or Tiny for speed. Finch starts processing at pauses.
Choose Names and corrections to add names or terms, one per line.
Use full names before the corrections section for joined-name matching.
Finch checks similar spellings, so review names before sending. For exact
whole-phrase corrections, enter a rule such as full request => pull request.
Rules apply to every matching phrase. Save the file before dictating.
The file stays next to Finch.exe. Model loading starts during speech.

Auto-paste at cursor is on by default. Turn it off for manual review.
The filler filter drops standalone um, uh, umm and uhh and capitalizes
the first ASCII letter when it starts the transcript. Settings persist in %LOCALAPPDATA%\Finch.

VOICE NOTES

Click the lower button or use the shortcut shown on hover. The default is
Win + Alt + M with Win + Alt + N as a fallback. Click stop or use the same
shortcut to finish. Esc cancels. Notes use the default microphone, with a
15-minute limit. Choose Open last note from the menu, or use Open notes
folder in the right-click menu. Voice notes never auto-paste.

PRIVACY AND LIMITS

Audio passes through memory to a local CPU worker. Finch stores voice note text in
%LOCALAPPDATA%\Finch\Notes. Regular dictation stays in memory. Audio is
processed locally and discarded. The last successful transcript remains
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
and the default recording device. If the shortcut is busy, click the microphone.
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
uses whisper.cpp b5907 (Windows x64 CPU) and Whisper small.en, base.en and tiny.en Q5_1.
See engine/engine.txt and engine/model.txt for licenses.
https://github.com/ggml-org/whisper.cpp/releases/tag/b5907
https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-tiny.en-q5_1.bin


https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-base.en-q5_1.bin
