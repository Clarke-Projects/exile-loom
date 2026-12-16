//! Thin Linux SDL3 ABI for one mapped gamepad. Verified against SDL 3.2+ API
//! documentation and the installed 3.4.22 headers, no SDL_Event ABI required.
use crate::{Action, ActionMapper, Buttons};
use libloading::Library;
use std::{
    ffi::{c_int, c_void},
    fmt,
    marker::PhantomData,
    ptr::NonNull,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const SDL_INIT_JOYSTICK: u32 = 0x200;
const SDL_INIT_GAMEPAD: u32 = 0x2000;
const MAX_DEVICES: usize = 64;
const SCAN_INTERVAL: Duration = Duration::from_millis(500);
const LIBRARIES: &[&str] = &[
    "/usr/lib/libSDL3.so.0",
    "/usr/lib64/libSDL3.so.0",
    "/usr/lib/x86_64-linux-gnu/libSDL3.so.0",
    "/usr/lib/aarch64-linux-gnu/libSDL3.so.0",
    "/lib/x86_64-linux-gnu/libSDL3.so.0",
    "/lib/aarch64-linux-gnu/libSDL3.so.0",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    WrongThread,
    Unavailable,
    Incompatible,
    AlreadyInUse,
    InitFailed,
    EnumerationFailed,
    DeviceLimit,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongThread => "Gamepad initialization must run on the Linux main thread.",
            Self::Unavailable => "The optional system SDL3 library is unavailable.",
            Self::Incompatible => {
                "The optional SDL3 library does not expose the reviewed 3.2+ ABI."
            }
            Self::AlreadyInUse => "The SDL joystick/gamepad subsystem already has an owner.",
            Self::InitFailed => "SDL3 could not initialize mapped controller support.",
            Self::EnumerationFailed => "SDL3 could not enumerate mapped controllers.",
            Self::DeviceLimit => "The mapped controller count exceeded the supported bound.",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceStatus {
    /// UI is not opted in or not active; no controller state is read.
    Inactive,
    NoController,
    Connected,
}

unsafe extern "C" {
    fn getpid() -> c_int;
    fn gettid() -> c_int;
}
type GetVersion = unsafe extern "C" fn() -> c_int;
type WasInit = unsafe extern "C" fn(u32) -> u32;
type Init = unsafe extern "C" fn(u32) -> bool;
type Quit = unsafe extern "C" fn(u32);
type GetPads = unsafe extern "C" fn(*mut c_int) -> *mut u32;
type Free = unsafe extern "C" fn(*mut c_void);
type Open = unsafe extern "C" fn(u32) -> *mut c_void;
type Close = unsafe extern "C" fn(*mut c_void);
type Connected = unsafe extern "C" fn(*mut c_void) -> bool;
type ReadButton = unsafe extern "C" fn(*mut c_void, c_int) -> bool;
type SetEventState = unsafe extern "C" fn(bool);
type GetEventState = unsafe extern "C" fn() -> bool;
type Update = unsafe extern "C" fn();

struct Symbols {
    _lib: Library,
    init: Init,
    was_init: WasInit,
    quit: Quit,
    get_pads: GetPads,
    free: Free,
    open: Open,
    close: Close,
    connected: Connected,
    button: ReadButton,
    gamepad_event_state: GetEventState,
    joystick_event_state: GetEventState,
    gamepad_events: SetEventState,
    joystick_events: SetEventState,
    update: Update,
}
impl Symbols {
    fn load() -> Result<Self, Error> {
        // Fixed system paths only: no caller path, CWD lookup or selectable plug-in.
        let lib = LIBRARIES
            .iter()
            .find_map(|path| unsafe { Library::new(path) }.ok())
            .ok_or(Error::Unavailable)?;
        fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, Error> {
            // The caller supplies only fixed symbols with declared C ABI signatures;
            // this library is retained for every call and every opened SDL object.
            unsafe { lib.get::<T>(name).map(|s| *s) }.map_err(|_| Error::Incompatible)
        }
        let version = sym::<GetVersion>(&lib, b"SDL_GetVersion\0")?;
        let version = unsafe { version() };
        if !(3_002_000..4_000_000).contains(&version) {
            return Err(Error::Incompatible);
        }
        Ok(Self {
            init: sym(&lib, b"SDL_InitSubSystem\0")?,
            was_init: sym(&lib, b"SDL_WasInit\0")?,
            quit: sym(&lib, b"SDL_QuitSubSystem\0")?,
            get_pads: sym(&lib, b"SDL_GetGamepads\0")?,
            free: sym(&lib, b"SDL_free\0")?,
            open: sym(&lib, b"SDL_OpenGamepad\0")?,
            close: sym(&lib, b"SDL_CloseGamepad\0")?,
            connected: sym(&lib, b"SDL_GamepadConnected\0")?,
            button: sym(&lib, b"SDL_GetGamepadButton\0")?,
            gamepad_event_state: sym(&lib, b"SDL_GamepadEventsEnabled\0")?,
            joystick_event_state: sym(&lib, b"SDL_JoystickEventsEnabled\0")?,
            gamepad_events: sym(&lib, b"SDL_SetGamepadEventsEnabled\0")?,
            joystick_events: sym(&lib, b"SDL_SetJoystickEventsEnabled\0")?,
            update: sym(&lib, b"SDL_UpdateGamepads\0")?,
            _lib: lib,
        })
    }
}
static IN_USE: AtomicBool = AtomicBool::new(false);
struct Owner;
impl Owner {
    fn acquire() -> Result<Self, Error> {
        IN_USE
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self)
            .map_err(|_| Error::AlreadyInUse)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        IN_USE.store(false, Ordering::Release);
    }
}

/// Optional SDL-owned resource. Create, drive and drop it on the process main
/// thread. It cannot be sent/shared across threads.
pub struct Gamepad {
    pad: Option<NonNull<c_void>>,
    api: Symbols,
    mapper: ActionMapper,
    next_scan: Option<Duration>,
    last_poll: Option<Duration>,
    restore_gamepad_events: bool,
    restore_joystick_events: bool,
    _owner: Owner,
    _main: PhantomData<Rc<()>>,
}
impl Gamepad {
    pub fn open() -> Result<Self, Error> {
        // Linux thread-group leader is the process main thread. SDL has no video
        // subsystem here, so use this OS identity rather than SDL video affinity.
        if unsafe { gettid() != getpid() } {
            return Err(Error::WrongThread);
        }
        let owner = Owner::acquire()?;
        let api = Symbols::load()?;
        if unsafe { (api.was_init)(SDL_INIT_GAMEPAD | SDL_INIT_JOYSTICK) } != 0 {
            return Err(Error::AlreadyInUse);
        }
        if !unsafe { (api.init)(SDL_INIT_GAMEPAD) } {
            return Err(Error::InitFailed);
        }
        let (restore_gamepad_events, restore_joystick_events) = unsafe {
            let previous = ((api.gamepad_event_state)(), (api.joystick_event_state)());
            (api.gamepad_events)(false);
            (api.joystick_events)(false);
            previous
        };
        Ok(Self {
            pad: None,
            api,
            mapper: ActionMapper::new(),
            next_scan: None,
            last_poll: None,
            restore_gamepad_events,
            restore_joystick_events,
            _owner: owner,
            _main: PhantomData,
        })
    }
    fn close_pad(&mut self) {
        if let Some(p) = self.pad.take() {
            unsafe { (self.api.close)(p.as_ptr()) };
        }
        self.mapper.reset();
    }
    fn scan(&self) -> Result<Option<NonNull<c_void>>, Error> {
        let mut count = 0;
        let ids = unsafe { (self.api.get_pads)(&mut count) };
        let ids = NonNull::new(ids).ok_or(Error::EnumerationFailed)?;
        struct OwnedIds(NonNull<u32>, Free);
        impl Drop for OwnedIds {
            fn drop(&mut self) {
                unsafe { (self.1)(self.0.as_ptr().cast()) };
            }
        }
        let ids = OwnedIds(ids, self.api.free);
        let count = usize::try_from(count)
            .ok()
            .filter(|n| *n <= MAX_DEVICES)
            .ok_or(Error::DeviceLimit)?;
        // SDL owns the returned count-element array until SDL_free. Copy out
        // at most 64 IDs while the cleanup guard is still alive.
        let mut sorted = unsafe { std::slice::from_raw_parts(ids.0.as_ptr(), count) }.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        for id in sorted.into_iter().filter(|id| *id != 0) {
            let pointer = unsafe { (self.api.open)(id) };
            if let Some(p) = NonNull::new(pointer) {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }
    /// Pass false immediately whenever this app loses focus or gamepad use is
    /// disabled (including contexts where dismissal/activation is undesired).
    /// False clears actions and performs no input queries.
    pub fn poll(&mut self, engaged: bool, now: Duration) -> Result<DeviceStatus, Error> {
        if !engaged {
            self.close_pad();
            self.next_scan = None;
            self.last_poll = None;
            return Ok(DeviceStatus::Inactive);
        }
        if self.last_poll.is_some_and(|last| last > now) {
            self.mapper.reset();
            self.next_scan = None;
        }
        self.last_poll = Some(now);
        unsafe { (self.api.update)() };
        if self
            .pad
            .is_some_and(|p| !unsafe { (self.api.connected)(p.as_ptr()) })
        {
            self.close_pad();
            self.next_scan = None;
        }
        if self.pad.is_none() && self.next_scan.is_none_or(|t| now >= t) {
            self.next_scan = now.checked_add(SCAN_INTERVAL);
            self.pad = self.scan()?;
            self.mapper.reset();
        }
        let Some(p) = self.pad else {
            return Ok(DeviceStatus::NoController);
        };
        // SDL_GamepadButton is a C enum (c_int) on supported Linux ABIs.
        let r = |index| unsafe { (self.api.button)(p.as_ptr(), index) };
        self.mapper.update(
            Buttons {
                south: r(0),
                east: r(1),
                left_shoulder: r(9),
                right_shoulder: r(10),
                up: r(11),
                down: r(12),
                left: r(13),
                right: r(14),
            },
            now,
        );
        Ok(DeviceStatus::Connected)
    }
    pub fn pop_action(&mut self) -> Option<Action> {
        self.mapper.pop_action()
    }
}
impl Drop for Gamepad {
    fn drop(&mut self) {
        self.close_pad();
        unsafe {
            (self.api.gamepad_events)(self.restore_gamepad_events);
            (self.api.joystick_events)(self.restore_joystick_events);
            // Balance only our init reference; never call global SDL_Quit.
            (self.api.quit)(SDL_INIT_GAMEPAD);
        }
    }
}
