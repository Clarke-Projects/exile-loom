# Optional SDL3 planner controller input

This is a native Linux input utility, not Steam Input emulation. It reads
only the eight needed mapped SDL gamepad button states and produces
planner actions. It never pumps or dequeues SDL keyboard, mouse or
touch events, opens no raw Linux input path itself, retains no names or
serials, and injects no input into GTK, the OS or a game. The pure
`ActionMapper` can build with `--no-default-features`.

## Host contract

Call `Gamepad::open()` from the process main thread only after explicit
controller opt-in. The optional ABI requires SDL 3.2+ and loads only
`libSDL3.so.0` from the fixed system locations in `src/sdl.rs`. There is
no SDL link-time dependency in the normal utility. If unavailable, busy,
or without a controller, ordinary GTK keyboard, pointer and touch
controls can continue unchanged.

On the main-thread UI timer, call `poll(engaged, monotonic_elapsed)`,
then drain `pop_action()` into the app's own navigation handlers. Call
`poll(false, …)` immediately on focus loss or when entering a context in
which gamepad A/B should not activate/dismiss anything. Disabled
controller input should not poll at all; drop the utility when disabling
the feature. Never route Activate to a destructive or external action
without its normal user-visible confirmation.

Mappings: D-pad moves focus; the bottom/south button (Xbox/Deck A)
activates, right/east (Xbox/Deck B) backs out; L/R shoulders switch
pages. Face labels may differ on other controllers. Directions repeat
after 350 ms, then at 110 ms. No bursts after a slow tick, contradictory
directions cancel, and only the D-pad repeats. The queue is capped at
16 actions. A held button across connection/focus changes is sampled
as a baseline rather than firing a stale action. The first openable
device in SDL instance-ID order is selected until it is disconnected.

## ABI and QA

Checked against the official SDL docs for
[initialization](https://wiki.libsdl.org/SDL3/SDL_InitSubSystem),
[mapped device enumeration](https://wiki.libsdl.org/SDL3/SDL_GetGamepads),
[button numbering](https://wiki.libsdl.org/SDL3/SDL_GamepadButton),
[button state](https://wiki.libsdl.org/SDL3/SDL_GetGamepadButton),
[manual polling](https://wiki.libsdl.org/SDL3/SDL_UpdateGamepads), and
[gamepad](https://wiki.libsdl.org/SDL3/SDL_SetGamepadEventsEnabled) /
[joystick](https://wiki.libsdl.org/SDL3/SDL_SetJoystickEventsEnabled)
event switches. The implementation uses only the Linux C ABI and
does not declare an SDL_Event layout.

The optional local fixture uses the official SDL headers and
[virtual joystick API](https://wiki.libsdl.org/SDL3/SDL_AttachVirtualJoystick):

```sh
cargo test --locked --offline -p gamepad
cargo test --locked --offline -p gamepad --no-default-features
sh crates/gamepad/tests/smoke_virtual.sh
```

The SDL smoke requires an already installed C compiler, pkg-config
and SDL3 SDK/runtime. It creates a virtual controller **inside the test
process only**, and skips if another mapped controller is present.
Verified locally against SDL3 3.4.22. Steam Deck hardware, Steam Input,
Gaming Mode, touch and device mappings still need a separate physical
acceptance pass.
