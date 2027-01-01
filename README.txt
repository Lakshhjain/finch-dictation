FINCH   /   Offline voice typing for Windows x64

Open Finch.exe with the engine folder beside it. No account or installer.
Look for a slim tab halfway down the right edge of the primary screen.

1. Place the cursor in a text field.
2. Hold left Alt while speaking English. Release to stop and paste.
3. Keep the same field focused until Finch finishes.

Hover over the tab and choose Dictate, Voice note or Library.
For hands-free dictation use Dictate or Ctrl + Alt + Space.
Click Pause to take a break and Resume to continue, or the square to finish.
Pauses do not count against the limit. Hold-to-talk finishes on release.
Right-click while recording to cancel. Pressing another key during an Alt
hold discards that recording. Maximum recording time is 90 seconds.
Release Alt to collapse the tab while text is processed. Right-click the idle tab for status, settings, clipboard actions and Quit.
Auto uses TinyASR for dictation. It uses Whisper Base if TinyASR is
unavailable or hears no words in audio that passes Finch's speech check.
Auto voice notes use Whisper Small or Base based on load.
TinyASR only uses streaming for both dictation and notes, without Whisper.
Streaming processes speech during recording and inserts only the final text.
Whisper Small, Base and Tiny remain available for both tasks.
Choose Names and corrections to add names or terms, one per line.
Use full names before the corrections section for joined-name matching.
Finch checks similar spellings, so review names before sending. For exact
whole-phrase corrections, enter a rule such as full request => pull request.
Rules apply to every matching phrase. Save the file before dictating.
The file stays next to Finch.exe. Model loading starts during speech.

Auto-paste at cursor is on by default. Turn it off for manual review.
Click Copy text on the dock when the result is ready, or choose Copy last
transcript from the menu. A focus change can also trigger manual copy.

Two optional settings start off. Live preview on dock shows recent words
while recording. TinyASR revises tentative words. Whisper updates after a
segment. Only finished text reaches the target or saved files.
Spoken punctuation and line breaks recognizes comma, full stop, question
mark, exclamation mark, exclamation point, new line and new paragraph.
Leave it off to dictate those phrases literally.
The filler filter drops standalone um, uh, umm and uhh and capitalizes
the first ASCII letter when it starts the transcript. Settings persist in %LOCALAPPDATA%\Finch.

VOICE NOTES

Choose Voice note or use the shortcut shown on hover. The default is
Win + Alt + M with Win + Alt + N as a fallback. Click stop or use the same
shortcut to finish. Esc cancels. Notes use the default microphone, with a
15-minute limit. Choose Open last note from the menu, or use Open notes
folder in the right-click menu. Voice notes never auto-paste.

NOTES AND HISTORY

Right-click Finch and select Notes and history, press Win + Alt + H if
available, or run Finch again while it is open. Finch.exe --library
opens just the library. Ctrl + F searches, F5 refreshes, Esc closes.
Search for words in any order. Press Enter in search to go to results.
Press Enter or Ctrl + C in the list to copy the selected entry.
Ctrl + P pins or unpins an entry. The Pinned tab shows just those entries.
Ctrl + N starts a note. Ctrl + E opens a copy of the current entry for
editing. Ctrl + S saves a new note and leaves the original alone. Esc
cancels editing. Save before closing. A refresh will not replace your draft.
Click History on to pause saving future dictations. Pausing preserves
existing files. Delete permanently removes the selected text file
after confirmation, including the original file for a voice note.

PRIVACY AND LIMITS

Audio passes through memory to a local CPU worker. Finch stores voice note text in
%LOCALAPPDATA%\Finch\Notes. New dictations are saved as plain text by default in
%LOCALAPPDATA%\Finch\History until you delete them. Audio is
processed locally and discarded. A separate in-memory copy of the last successful transcript remains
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
and the default recording device. If the shortcut is busy, choose Dictate on the dock.
If the engine fails, check the engine folder and the Microsoft Visual C++
x64 runtime. This portable build is unsigned.

BUILD

Use Git with sparse checkout and an x64 Windows Rust toolchain with edition
2024 support and a linker. Run ./setup-engine.ps1 once for a fresh install.
If you already have Whisper, run ./setup-tinyasr.ps1 once. Then build with

./build.ps1

It runs the tests, embeds assets/finch.ico, checks startup, and replaces
Finch.exe in place. The previous copy is kept in build/Finch.previous.bak.
If Finch was open, quit the dock and close Notes and history, then reopen
Finch.exe when convenient. Your settings, vocabulary and notes stay put.
No Cargo dependencies. Built with Rust 1.100.1 GNU.
Finch.exe --measure runs the bar offscreen for five seconds without a hotkey.
Finch.exe --test-wav sample.wav writes sample.finch.txt beside that WAV,
overwriting any existing file of that name. Use mono 16 kHz 16-bit PCM.

COMPONENTS

The Rust UI uses Win32, WinMM and SendInput. TinyASR runs in process with
en-ru-uk.tzf (English) and silero_vad.onnx. See engine/tinyasr.txt
and engine/silero.txt for licenses. The separate Whisper worker
uses whisper.cpp b5907 (Windows x64 CPU) and Whisper small.en, base.en and tiny.en Q5_1.
See engine/engine.txt and engine/model.txt for licenses.
https://github.com/ggml-org/whisper.cpp/releases/tag/b5907
https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-tiny.en-q5_1.bin


https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-base.en-q5_1.bin
