//! Opt-in application timing. GTK's after-paint signal is not scanout time.
use gtk::prelude::*;
use gtk4 as gtk;
use std::{sync::OnceLock, time::Instant};

static STARTED: OnceLock<Option<Instant>> = OnceLock::new();

pub fn start() {
    STARTED.get_or_init(|| {
        (std::env::var("EXILE_LOOM_TIMING").as_deref() == Ok("1")).then(Instant::now)
    });
}

fn start_time() -> Option<Instant> {
    STARTED.get().copied().flatten()
}

pub struct Phase {
    name: &'static str,
    began: Option<Instant>,
}

pub fn phase(name: &'static str) -> Phase {
    Phase {
        name,
        began: start_time().map(|_| Instant::now()),
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let (Some(began), Some(started)) = (self.began, start_time()) {
            eprintln!(
                "EXILE_TIMING event=phase name={} at_ms={:.3} duration_ms={:.3}",
                self.name,
                started.elapsed().as_secs_f64() * 1000.,
                began.elapsed().as_secs_f64() * 1000.
            );
        }
    }
}

fn next_paint(win: &gtk::ApplicationWindow, stack: &gtk::Stack, event: &'static str) {
    let Some(started) = start_time() else { return };
    let requested = Instant::now();
    let page = stack.visible_child_name();
    let stack = stack.downgrade();
    win.add_tick_callback(move |_, clock| {
        let stack = stack.clone();
        let page = page.clone();
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None::<gtk::glib::SignalHandlerId>));
        let one_shot = slot.clone();
        let id = clock.connect_after_paint(move |clock| {
            if let Some(id) = one_shot.take() {
                clock.disconnect(id);
            }
            if let Some(stack) = stack.upgrade()
                && page == stack.visible_child_name()
            {
                let page = page.as_deref().unwrap_or("none");
                eprintln!(
                    "EXILE_TIMING event={event} page={page} at_ms={:.3} request_ms={:.3}",
                    started.elapsed().as_secs_f64() * 1000.,
                    requested.elapsed().as_secs_f64() * 1000.
                );
            }
        });
        slot.replace(Some(id));
        gtk::glib::ControlFlow::Break
    });
}

pub fn window(win: &gtk::ApplicationWindow, stack: &gtk::Stack) {
    if start_time().is_none() {
        return;
    }
    next_paint(win, stack, "first_gtk_after_paint");
    let win = win.downgrade();
    stack.connect_visible_child_notify(move |stack| {
        if let Some(win) = win.upgrade() {
            next_paint(&win, stack, "page_gtk_after_paint");
        }
    });
}
