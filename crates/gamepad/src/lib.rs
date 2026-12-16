//! Optional planner-only actions from mapped gamepad buttons.
//! No keyboard/mouse handling, global navigation, or OS input injection.
use std::{collections::VecDeque, time::Duration};

#[cfg(all(feature = "sdl3", target_os = "linux"))]
mod sdl;
#[cfg(all(feature = "sdl3", target_os = "linux"))]
pub use sdl::{DeviceStatus, Error, Gamepad};

pub const QUEUE_LIMIT: usize = 16;
const REPEAT_DELAY: Duration = Duration::from_millis(350);
const REPEAT_STEP: Duration = Duration::from_millis(110);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Activate,
    Back,
    PreviousTab,
    NextTab,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub south: bool,
    pub east: bool,
    pub left_shoulder: bool,
    pub right_shoulder: bool,
}
impl Buttons {
    fn direction(self) -> Option<Action> {
        if self.up != self.down {
            Some(if self.up { Action::Up } else { Action::Down })
        } else if self.left != self.right {
            Some(if self.left {
                Action::Left
            } else {
                Action::Right
            })
        } else {
            None
        }
    }
}

#[derive(Default, Debug)]
pub struct ActionMapper {
    sample: Option<Buttons>,
    repeated_direction: Option<Action>,
    next_repeat: Option<Duration>,
    last_time: Option<Duration>,
    queue: VecDeque<(Action, bool)>,
}
impl ActionMapper {
    pub fn new() -> Self {
        Self::default()
    }
    /// Clear queued actions. The next sample is a baseline, so a held button
    /// on reconnect/resume does not activate anything.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn pop_action(&mut self) -> Option<Action> {
        self.queue.pop_front().map(|(a, _)| a)
    }
    fn push(&mut self, action: Action, repeat: bool) {
        if self.queue.len() >= QUEUE_LIMIT {
            if repeat {
                return;
            }
            // Keep a newly pressed control over an older synthetic repeat.
            if let Some(i) = self.queue.iter().position(|(_, repeat)| *repeat) {
                self.queue.remove(i);
            } else {
                self.queue.pop_front();
            }
        }
        self.queue.push_back((action, repeat));
    }
    /// Consume one active sample. Delays never generate catch-up repeat bursts.
    pub fn update(&mut self, current: Buttons, now: Duration) {
        if self.last_time.is_some_and(|last| last > now) {
            self.reset();
        }
        self.last_time = Some(now);
        let direction = current.direction();
        let Some(prior) = self.sample.replace(current) else {
            self.repeated_direction = None;
            self.next_repeat = None;
            return;
        };
        if direction != prior.direction() {
            self.repeated_direction = direction;
            self.next_repeat = direction.and_then(|_| now.checked_add(REPEAT_DELAY));
            if let Some(action) = direction {
                self.push(action, false);
            }
        } else if let Some(action) = self.repeated_direction
            && self.next_repeat.is_some_and(|at| now >= at)
        {
            self.push(action, true);
            self.next_repeat = now.checked_add(REPEAT_STEP);
        }
        for (now, prior, action) in [
            (current.south, prior.south, Action::Activate),
            (current.east, prior.east, Action::Back),
            (
                current.left_shoulder,
                prior.left_shoulder,
                Action::PreviousTab,
            ),
            (
                current.right_shoulder,
                prior.right_shoulder,
                Action::NextTab,
            ),
        ] {
            if now && !prior {
                self.push(action, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }
    #[test]
    fn rearm_does_not_activate_a_held_control() {
        let mut m = ActionMapper::new();
        let a = Buttons {
            south: true,
            up: true,
            ..Buttons::default()
        };
        m.update(a, ms(0));
        m.update(a, ms(900));
        assert_eq!(m.pop_action(), None);
        m.update(Buttons::default(), ms(901));
        m.update(a, ms(902));
        assert_eq!(m.pop_action(), Some(Action::Up));
        assert_eq!(m.pop_action(), Some(Action::Activate));
        m.update(a, ms(903));
        assert_eq!(m.pop_action(), None);
        m.reset();
        m.update(a, ms(904));
        assert_eq!(m.pop_action(), None);
    }
    #[test]
    fn dpad_repeat_and_no_catchup() {
        let mut m = ActionMapper::new();
        m.update(Buttons::default(), ms(0));
        let p = Buttons {
            right: true,
            ..Buttons::default()
        };
        m.update(p, ms(1));
        assert_eq!(m.pop_action(), Some(Action::Right));
        m.update(p, ms(350));
        assert_eq!(m.pop_action(), None);
        m.update(p, ms(351));
        assert_eq!(m.pop_action(), Some(Action::Right));
        m.update(p, ms(100_000));
        assert_eq!(m.pop_action(), Some(Action::Right));
        assert_eq!(m.pop_action(), None);
        m.update(p, ms(2)); // time discontinuity: rearm
        assert_eq!(m.pop_action(), None);
    }
    #[test]
    fn opposite_axes_neutral_and_shoulders_one_shot() {
        let mut m = ActionMapper::new();
        m.update(Buttons::default(), ms(0));
        let p = Buttons {
            left: true,
            right: true,
            left_shoulder: true,
            right_shoulder: true,
            east: true,
            ..Buttons::default()
        };
        m.update(p, ms(1));
        assert_eq!(m.pop_action(), Some(Action::Back));
        assert_eq!(m.pop_action(), Some(Action::PreviousTab));
        assert_eq!(m.pop_action(), Some(Action::NextTab));
        m.update(p, ms(99999));
        assert_eq!(m.pop_action(), None);
    }
    #[test]
    fn queue_stays_bounded_and_new_press_displaces_old_repeat() {
        let mut m = ActionMapper::new();
        m.update(Buttons::default(), ms(0));
        let p = Buttons {
            down: true,
            ..Buttons::default()
        };
        for i in 1..100 {
            m.update(p, ms(i * 400));
        }
        assert_eq!(m.queue.len(), QUEUE_LIMIT);
        m.update(Buttons { south: true, ..p }, ms(50_000));
        assert_eq!(m.queue.len(), QUEUE_LIMIT);
        assert!(std::iter::from_fn(|| m.pop_action()).any(|a| a == Action::Activate));
    }
}
