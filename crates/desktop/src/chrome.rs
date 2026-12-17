use gtk::prelude::*;
use gtk4 as gtk;

pub const APP_NAME: &str = "Exile Loom";
pub const WINDOW_TITLE: &str = "Exile Loom · PoE2 Planner";
pub const APP_ID: &str = "io.github.demonmagus.Planner";

#[derive(Clone, Copy)]
enum Control {
    Minimize,
    ToggleMaximize,
    Close,
}
pub fn header(win: &gtk::ApplicationWindow) -> gtk::HeaderBar {
    let banner = gtk::HeaderBar::builder().show_title_buttons(false).build();
    let title = gtk::Label::new(Some(WINDOW_TITLE));
    title.add_css_class("planner-brand");
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let bytes =
        gtk::glib::Bytes::from_static(include_bytes!("../../../assets/branding/planner.png"));
    let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(pixbuf) = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        22,
        22,
        true,
        gtk::gio::Cancellable::NONE,
    ) {
        let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
        brand.append(&gtk::Image::from_paintable(Some(&texture)));
    }
    brand.append(&title);
    banner.set_title_widget(Some(&brand));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    buttons.set_margin_start(7);
    buttons.append(&button(win, Control::Minimize, "Minimize"));
    buttons.append(&button(win, Control::ToggleMaximize, "Maximize"));
    buttons.append(&button(win, Control::Close, "Close"));
    banner.pack_end(&buttons);
    banner
}
fn named(button: &gtk::Button, text: &str) {
    button.set_tooltip_text(Some(text));
    button.update_property(&[gtk::accessible::Property::Label(text)]);
}
fn button(win: &gtk::ApplicationWindow, kind: Control, name: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("native-window-control");
    b.set_widget_name(match kind {
        Control::Minimize => "window-minimize",
        Control::ToggleMaximize => "window-maximize",
        Control::Close => "window-close",
    });

    if matches!(kind, Control::Close) {
        b.add_css_class("native-window-close");
    }
    named(&b, name);
    let shape = gtk::DrawingArea::builder()
        .content_width(16)
        .content_height(16)
        .build();
    shape.set_can_target(false);
    let window = win.downgrade();
    shape.set_draw_func(move |_, c, w, h| {
        let x = (w as f64 / 2.).floor();
        let y = (h as f64 / 2.).floor();
        // Direct vector glyphs: never depend on Plasma's GTK icon theme.
        c.set_source_rgb(0.90, 0.93, 0.89);
        c.set_line_width(1.45);
        c.set_line_cap(gtk::cairo::LineCap::Round);
        match kind {
            Control::Minimize => {
                c.move_to(x - 5.0, y + 3.0);
                c.line_to(x + 5.0, y + 3.0);
            }
            Control::Close => {
                c.move_to(x - 4.5, y - 4.5);
                c.line_to(x + 4.5, y + 4.5);
                c.move_to(x + 4.5, y - 4.5);
                c.line_to(x - 4.5, y + 4.5);
            }
            Control::ToggleMaximize => {
                if window.upgrade().is_some_and(|w| w.is_maximized()) {
                    c.move_to(x - 1., y - 6.);
                    c.line_to(x + 6., y - 6.);
                    c.line_to(x + 6., y + 1.);
                    c.rectangle(x - 5., y - 2., 7., 7.);
                } else {
                    c.rectangle(x - 4.6, y - 4.6, 9.2, 9.2);
                }
            }
        }
        let _ = c.stroke();
    });
    b.set_child(Some(&shape));
    let window = win.downgrade();
    b.connect_clicked(move |_| {
        if let Some(w) = window.upgrade() {
            match kind {
                Control::Minimize => w.minimize(),
                Control::ToggleMaximize => {
                    if w.is_maximized() {
                        w.unmaximize();
                    } else {
                        w.maximize();
                    }
                }
                Control::Close => w.close(),
            }
        }
    });
    if matches!(kind, Control::ToggleMaximize) {
        let button = b.downgrade();
        let glyph = shape.downgrade();
        win.connect_maximized_notify(move |w| {
            if let Some(b) = button.upgrade() {
                named(
                    &b,
                    if w.is_maximized() {
                        "Restore"
                    } else {
                        "Maximize"
                    },
                );
            }
            if let Some(s) = glyph.upgrade() {
                s.queue_draw();
            }
        });
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Button> {
        if w.widget_name() == name {
            return w.clone().downcast::<gtk::Button>().ok();
        }
        let mut c = w.first_child();
        while let Some(k) = c {
            if let Some(b) = find(&k, name) {
                return Some(b);
            }
            c = k.next_sibling();
        }
        None
    }
    fn await_state(pred: impl Fn() -> bool) {
        let now = std::time::Instant::now();
        let main = gtk::glib::MainContext::default();
        loop {
            while main.pending() {
                main.iteration(false);
            }
            if pred() {
                return;
            }
            assert!(
                now.elapsed() < std::time::Duration::from_secs(3),
                "compositor did not confirm window state"
            );
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
    #[test]
    #[ignore = "requires a desktop compositor"]
    fn native_titlebar_actions() {
        gtk::init().unwrap();
        let window = gtk::ApplicationWindow::builder()
            .title("Native titlebar QA")
            .default_width(430)
            .default_height(260)
            .build();
        let bar = header(&window);
        window.set_titlebar(Some(&bar));
        window.present();
        await_state(|| window.is_mapped());
        let maximize = find(bar.upcast_ref(), "window-maximize").unwrap();
        maximize.emit_clicked();
        await_state(|| window.is_maximized());
        assert_eq!(maximize.tooltip_text().as_deref(), Some("Restore"));
        maximize.emit_clicked();
        await_state(|| !window.is_maximized());
        assert_eq!(maximize.tooltip_text().as_deref(), Some("Maximize"));
        find(bar.upcast_ref(), "window-minimize")
            .unwrap()
            .emit_clicked();
        let main = gtk::glib::MainContext::default();
        while main.pending() {
            main.iteration(false);
        }
        let surface = window.surface().unwrap();
        // Wayland has no portable minimized-state round trip for clients.
        // On X11 the actual window manager must confirm the transition.
        if surface.display().type_().name().contains("X11") {
            let t = surface.downcast::<gtk::gdk::Toplevel>().unwrap();
            await_state(|| t.state().contains(gtk::gdk::ToplevelState::MINIMIZED));
        }
        find(bar.upcast_ref(), "window-close")
            .unwrap()
            .emit_clicked();
        await_state(|| !window.is_mapped());
    }
}
