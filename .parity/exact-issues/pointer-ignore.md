# After a tap on a SwiftUI button, no pan begins on that screen again

exact2 cc6cd760, UIKit host. New since `48fdabb1aa` (2026-12-02, multi-touch); not in 1fe690b4.

## Where

`host/apple/Sources/ExactKit/IOS/PointerIOS.swift`, `PointerRecognizer.touchesBegan`: the two
`ignore(t, for: event)` of a touch that no pointer handler wants (no node, or one that is disabled).

The mount's own observer (`MountRelay`) sees every touch. For one that lands on a SwiftUI button
(the `glass-button` module) it finds no node that hears pointers, ignores the touch and stays
`.possible`. UIKit sends nothing more of an ignored touch, so `touchesEnded` → `lift` →
`state = .failed` never runs. Alone that does no harm; but once ANOTHER recognizer of the same touch
has recognized it (SwiftUI's button), UIKit keeps the touch's recognizers together until all of them
have ended, and never resets the rest: the scrollers' pans, the back swipe and the app's own pans stay
in state 5 (failed) and none begins again, on that screen, until it is taken down. `ScrollIOS`'s
observer has the same rule written above its `finish`: "UIKit needs this observer to fail before it can
reset the pan after a Home gesture."

In the demos: tap ⓘ, close the Inspiration sheet by its grabber, pull the demo down: it does not
close (only the X does). The same after the glass "Back" of a demo's inner page.

## Minimal repro

```
use module "glass-button" as glass
component Repro
  state y = 0
  view
    view position="absolute" inset=0 drag=(e => y = e.dy)
      text `${y}`
    glass-button …            // any SwiftUI control beside a pan
```

Drag: the number moves. Tap the SwiftUI button once. Drag again: nothing, for good.

How it was read: `[[UIApplication sharedApplication] _gestureEnvironment]` in lldb: every node of the touch
is `failed` or `recognized` but one, `ExactKit.PointerRecognizer` on `ExactKit.PresentationMount`, `possible`.

## Fix

Do not ignore the touch, in either place: its end then reaches `lift`, which fails the recognizer
(`contacts` and `observed` are empty). `pointer-ignore.patch`. With it, after the tap no recognizer is
left failed, and the pull closes the demo as at 1fe690b4.

Not filed upstream yet (the owner decides).
