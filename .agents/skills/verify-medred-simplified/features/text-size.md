# Text size

A reader makes everything in the window larger or smaller, from 100% to 300%. The app remembers the size.

## Sub-features

- `size-buttons`: changes the size with two buttons.
- `size-keys`: changes the size with the shortcuts of a web browser.
- `size-limits`: turns a button off at each end.
- `size-saved`: keeps the size for the next start.

## How to get to it (user POV)

- Press `Larger text` or `Smaller text` at the top of the window.
- Press Cmd and `+`, `-` or `0`.

## Driving it with verify.sh

Preconditions: no document is open.

- **Before.** Run `$V capture text-size/before`. `Smaller text` is `disabled` in the text.
- **Larger.** Run `$V ui press "Larger text"`, then `$V capture text-size/larger`. The picture has larger text, and `Smaller text` is no longer `disabled`.
- **Smaller.** Run `$V ui press "Smaller text"`, then `$V capture text-size/smaller`. It looks as before.
- **Keys.** Run `$V ui key cmd,+`, `$V ui key cmd,+`, `$V ui key cmd,-`, then `$V capture text-size/keys`. It looks the same as `larger`.
- **Normal size.** Run `$V ui key cmd,0`, then `$V capture text-size/normal`. `Smaller text` is `disabled` again.
- **Largest.** Press `Larger text` six times with `$V ui press "Larger text"`, then run `$V capture text-size/largest`. `Larger text` is `disabled`, and the disclaimer does not cover the whole window.

## Gotchas

- `size-saved` has no command, because `launch` always removes the settings. Report it as not driven.
- A button that is off still accepts a press, and does nothing.
