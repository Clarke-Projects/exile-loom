use super::*;

#[derive(Clone, Copy)]
pub(super) enum Feedback {
    Ready,
    Busy,
    Success,
    Refused,
}

pub(super) fn feedback(label: &gtk::Label, state: Feedback, text: &str) {
    for class in [
        "craft-feedback-success",
        "craft-feedback-refused",
        "craft-feedback-busy",
    ] {
        label.remove_css_class(class);
    }
    match state {
        Feedback::Ready => {}
        Feedback::Busy => label.add_css_class("craft-feedback-busy"),
        Feedback::Success => label.add_css_class("craft-feedback-success"),
        Feedback::Refused => label.add_css_class("craft-feedback-refused"),
    }
    label.set_text(text);
}

pub(super) enum Prepared {
    Base(Pool, Item),
    Saved(Pool, Item),
    Recipe(Box<bench::recipe::Replayed>),
}
impl Prepared {
    fn name(&self) -> &str {
        match self {
            Self::Base(pool, _) | Self::Saved(pool, _) => &pool.base_name,
            Self::Recipe(replayed) => &replayed.pool.base_name,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Request {
    sequence: u64,
    scratch_revision: u64,
}

pub(super) struct Pending {
    request: Request,
    candidate: Prepared,
}

#[derive(Default)]
pub(super) struct Review {
    sequence: Cell<u64>,
    revision: Cell<u64>,
    pending: RefCell<Option<Pending>>,
    clean: RefCell<Option<ScratchFrame>>,
}

impl View {
    pub(super) fn scratch_changed(&self) {
        self.review.revision.set(self.review.revision.get() + 1);
    }

    pub(super) fn start_request(&self) -> Option<Request> {
        if self.reloading.get() {
            return None;
        }
        self.clear_review();
        let sequence = self.review.sequence.get() + 1;
        self.review.sequence.set(sequence);
        Some(Request {
            sequence,
            scratch_revision: self.review.revision.get(),
        })
    }

    pub(super) fn request_current(&self, request: Request) -> bool {
        request.sequence == self.review.sequence.get()
            && request.scratch_revision == self.review.revision.get()
    }

    fn clear_review(&self) {
        self.review.pending.take();
        self.review_bar.set_visible(false);
    }

    pub(super) fn cancel_replacement(&self) {
        self.clear_review();
        feedback(
            &self.base_feedback,
            Feedback::Ready,
            "Replacement cancelled. Scratch and history were kept.",
        );
    }

    pub(super) fn stale_replacement(&self) {
        feedback(
            &self.base_feedback,
            Feedback::Refused,
            "Scratch or request changed. Open the replacement again; nothing was replaced.",
        );
    }

    pub(super) fn load_replacement(
        self: &Rc<Self>,
        request: Request,
        busy: &'static str,
        work: impl FnOnce() -> Result<Prepared, String> + Send + 'static,
    ) {
        if self.reloading.get() || !self.request_current(request) {
            self.stale_replacement();
            return;
        }
        self.reloading.set(true);
        self.load_button.set_sensitive(false);
        self.save_recipe_button.set_sensitive(false);
        feedback(&self.status, Feedback::Busy, busy);
        let (sender, recv) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
            let Some(view) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let result = match recv.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => Err("The crafting worker stopped.".into()),
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            };
            view.reloading.set(false);
            view.load_button
                .set_sensitive(!view.bases.borrow().is_empty());
            view.save_recipe_button
                .set_sensitive(view.recipe.borrow().is_some());
            view.sync_controls_from_item();
            feedback(&view.status, Feedback::Ready, "");
            match result {
                Ok(candidate) => view.offer_replacement(request, candidate),
                Err(reason) => {
                    let text =
                        format!("Scratch item not opened: {reason}. Scratch was left unchanged.");
                    feedback(&view.status, Feedback::Refused, &text);
                    feedback(&view.base_feedback, Feedback::Refused, &text);
                }
            }
            gtk::glib::ControlFlow::Break
        });
    }

    pub(super) fn keep_item_baseline(&self, saved: Item) {
        let saved_recipe = self
            .review
            .clean
            .borrow()
            .as_ref()
            .filter(|clean| clean.item == saved)
            .and_then(|clean| clean.recipe.clone());
        self.review.clean.replace(Some(ScratchFrame {
            item: saved,
            recipe: saved_recipe,
        }));
    }

    pub(super) fn keep_baseline(&self) {
        let Some(item) = self.item.borrow().clone() else {
            return;
        };
        self.review.clean.replace(Some(ScratchFrame {
            item,
            recipe: self.recipe.borrow().clone(),
        }));
    }

    pub(super) fn scratch_revision(&self) -> u64 {
        self.review.revision.get()
    }

    fn needs_review(&self) -> bool {
        let item = self.item.borrow();
        let Some(item) = item.as_ref() else {
            return false;
        };
        let recipe = self.recipe.borrow();
        self.review
            .clean
            .borrow()
            .as_ref()
            .is_none_or(|old| &old.item != item || old.recipe.as_ref() != recipe.as_ref())
            || !self.history.borrow().is_empty()
            || !self.redo_stack.borrow().is_empty()
    }

    fn offer_replacement(&self, request: Request, candidate: Prepared) {
        if !self.request_current(request) {
            self.stale_replacement();
        } else if self.needs_review() {
            let text = format!(
                "Replace this scratch with {}? The current item, recipe and session undo/redo history will be replaced. Cancel to keep them.",
                candidate.name()
            );
            self.review_note.set_text(&text);
            feedback(
                &self.base_feedback,
                Feedback::Ready,
                "Verified replacement ready. Scratch has not changed.",
            );
            self.review
                .pending
                .replace(Some(Pending { request, candidate }));
            self.review_bar.set_visible(true);
            self.review_cancel.grab_focus();
        } else {
            self.install_prepared(candidate);
        }
    }

    pub(super) fn confirm_replacement(&self) {
        let pending = self.review.pending.take();
        self.clear_review();
        let Some(Pending { request, candidate }) = pending else {
            return;
        };
        if !self.request_current(request) {
            self.stale_replacement();
            return;
        }
        self.install_prepared(candidate);
    }

    fn install_prepared(&self, candidate: Prepared) {
        let name = candidate.name().to_owned();
        self.scratch_changed();
        match candidate {
            Prepared::Base(pool, item) => {
                self.new_item(pool, item);
                feedback(
                    &self.base_feedback,
                    Feedback::Success,
                    &format!("Opened scratch item: {name}. Equipment was not changed."),
                );
            }
            Prepared::Saved(pool, item) => {
                self.new_item(pool, item);
                self.change.set_text("Restored exact ordinary rolls from a saved item. No build or game gear changed.");
                feedback(
                    &self.base_feedback,
                    Feedback::Success,
                    &format!("Opened saved scratch item: {name}."),
                );
            }
            Prepared::Recipe(replayed) => {
                self.restore_recipe(*replayed);
                feedback(
                    &self.base_feedback,
                    Feedback::Success,
                    &format!("Opened checked recipe: {name}."),
                );
            }
        }
        // The replacement succeeded; the selected operation still has its own
        // independent status, including a refusal on the newly loaded item.
        self.keep_baseline();
    }
}
