//! Native creation preview backed by the same typed generator as all callers.
use super::{Active, MAX_BYTES};
use crate::{heading, label, scrolled, vertical};
use filters::{
    controls::{AlertSound, Color, Shape},
    generator::{
        self, AudioTheme, Category, GeneratorConfig, Policy, ProgressionStage, Rgb, SoundTier,
        Strictness, TierAlert, TierStyle, VisualTheme,
    },
};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

struct StyleControls {
    text: gtk::Entry,
    border: gtk::Entry,
    background: gtk::Entry,
    font: gtk::SpinButton,
    size: gtk::DropDown,
    marker_color: gtk::DropDown,
    shape: gtk::DropDown,
    beam_color: gtk::DropDown,
}
fn spin(min: f64, max: f64, initial: f64) -> gtk::SpinButton {
    let v = gtk::SpinButton::with_range(min, max, 1.);
    v.set_value(initial);
    v
}
fn choose(values: &[&str], default: &str) -> gtk::DropDown {
    let picker = gtk::DropDown::from_strings(values);
    let pos = values
        .iter()
        .position(|v| *v == default)
        .expect("known default choice");
    picker.set_selected(pos as u32);
    picker
}
fn selected<'a>(picker: &gtk::DropDown, values: &'a [&'a str]) -> Result<&'a str, String> {
    values
        .get(picker.selected() as usize)
        .copied()
        .ok_or_else(|| "Choose a valid option.".into())
}
fn rgb_entry(rgb: Rgb) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.set_max_length(7);
    e.set_width_chars(8);
    e.set_text(&format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b));
    e
}
fn parse_rgb(entry: &gtk::Entry) -> Result<Rgb, String> {
    let text = entry.text();
    let value = text.strip_prefix('#').unwrap_or(text.as_str());
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Enter RGB colors as #RRGGBB.".into());
    }
    let byte =
        |i| u8::from_str_radix(&value[i..i + 2], 16).map_err(|_| "Invalid RGB color.".to_owned());
    Ok(Rgb {
        r: byte(0)?,
        g: byte(2)?,
        b: byte(4)?,
    })
}
fn grid_field(grid: &gtk::Grid, row: i32, name: &str, widget: &impl IsA<gtk::Widget>) {
    let title = label(name);
    title.set_halign(gtk::Align::Start);
    grid.attach(&title, 0, row, 1, 1);
    grid.attach(widget, 1, row, 1, 1);
}
fn grid() -> gtk::Grid {
    gtk::Grid::builder()
        .row_spacing(5)
        .column_spacing(10)
        .build()
}
impl StyleControls {
    fn new(container: &gtk::Box, name: &str, defaults: &TierStyle) -> Self {
        let form = grid();
        let text = rgb_entry(defaults.text);
        let border = rgb_entry(defaults.border);
        let background = rgb_entry(defaults.background);
        let font = spin(18., 45., f64::from(defaults.font_size));
        let marker = defaults.minimap.split_whitespace().collect::<Vec<_>>();
        let colors = Color::ALL.map(Color::name);
        let shapes = Shape::ALL.map(Shape::name);
        let size = choose(&["0", "1", "2"], marker[0]);
        let marker_color = choose(&colors, marker[1]);
        let shape = choose(&shapes, marker[2]);
        let beam_color = choose(&colors, &defaults.effect);
        grid_field(&form, 0, "Text color (hex)", &text);
        grid_field(&form, 1, "Border color (hex)", &border);
        grid_field(&form, 2, "Background color (hex)", &background);
        grid_field(&form, 3, "Font size", &font);
        grid_field(&form, 4, "Minimap size (0 large, 2 small)", &size);
        grid_field(&form, 5, "Minimap color", &marker_color);
        grid_field(&form, 6, "Minimap shape", &shape);
        grid_field(&form, 7, "Beam color", &beam_color);
        let exp = gtk::Expander::new(Some(name));
        exp.set_child(Some(&form));
        container.append(&exp);
        Self {
            text,
            border,
            background,
            font,
            size,
            marker_color,
            shape,
            beam_color,
        }
    }
    fn value(&self) -> Result<TierStyle, String> {
        let colors = Color::ALL.map(Color::name);
        let shapes = Shape::ALL.map(Shape::name);
        Ok(TierStyle {
            text: parse_rgb(&self.text)?,
            border: parse_rgb(&self.border)?,
            background: parse_rgb(&self.background)?,
            font_size: self.font.value_as_int() as u32,
            minimap: format!(
                "{} {} {}",
                selected(&self.size, &["0", "1", "2"])?,
                selected(&self.marker_color, &colors)?,
                selected(&self.shape, &shapes)?
            ),
            effect: selected(&self.beam_color, &colors)?.into(),
        })
    }
}
struct CategoryControls {
    category: Category,
    policy: gtk::DropDown,
    junk_below: gtk::SpinButton,
    protected: gtk::CheckButton,
}
struct Controls {
    name: gtk::Entry,
    strictness: gtk::DropDown,
    progression: gtk::DropDown,
    include_build: gtk::CheckButton,
    build_scope: gtk::DropDown,
    protected: StyleControls,
    unique: StyleControls,
    highlight: StyleControls,
    target: StyleControls,
    identified_target: StyleControls,
    protected_alert: gtk::SpinButton,
    unique_alert: gtk::SpinButton,
    highlight_alert: gtk::SpinButton,
    target_alert: gtk::SpinButton,
    identified_target_alert: gtk::SpinButton,
    sound_modes: Vec<(SoundTier, gtk::DropDown, gtk::Entry)>,
    volume: gtk::SpinButton,
    silence: gtk::CheckButton,
    categories: Vec<CategoryControls>,
}
impl Controls {
    fn new(page: &gtk::Box) -> Self {
        let defaults = GeneratorConfig::new("Exile Loom");
        let profile = grid();
        let name = gtk::Entry::new();
        name.set_text(&defaults.name);
        name.set_widget_name("wizard-filter-name");
        let strictness = choose(
            &Strictness::ALL.map(Strictness::label),
            defaults.strictness.label(),
        );
        strictness.set_widget_name("wizard-filter-strictness");
        let progression = choose(
            &ProgressionStage::ALL.map(ProgressionStage::label),
            defaults.progression.label(),
        );
        progression.set_widget_name("wizard-filter-progression");
        grid_field(&profile, 0, "Filter name", &name);
        grid_field(&profile, 1, "Strictness", &strictness);
        grid_field(&profile, 2, "Progression", &progression);
        page.append(&profile);
        let include_build =
            gtk::CheckButton::with_label("Highlight planned equipment base candidates");
        include_build.set_widget_name("wizard-build-targets");
        page.append(&include_build);
        let build_scope = choose(&["I", "II", "Both"], "Both");
        build_scope.set_widget_name("wizard-build-scope");
        let scope_grid = grid();
        grid_field(&scope_grid, 0, "Planned weapon set", &build_scope);
        page.append(&scope_grid);
        page.append(&label("Unidentified items are base candidates only. Identified candidates also check verified planned affix names when available; neither rule identifies exact rolls or a specific unidentified unique. Unmatched items remain visible."));
        let category_grid = grid();
        for (i, text) in [
            "Category",
            "Style policy",
            "Hide below item level (0 preset)",
            "Protect",
        ]
        .into_iter()
        .enumerate()
        {
            category_grid.attach(&label(text), i as i32, 0, 1, 1);
        }
        let mut categories = Vec::new();
        for (i, category) in Category::ALL.into_iter().enumerate() {
            let row = (i + 1) as i32;
            let name = label(category.label());
            name.set_halign(gtk::Align::Start);
            let policy = choose(&["Preset", "Show", "Highlight"], "Preset");
            let junk_below = spin(0., 100., 0.);
            let protected = gtk::CheckButton::new();
            if category.structurally_protected() {
                protected.set_active(true);
                protected.set_sensitive(false);
                junk_below.set_sensitive(false);
            }
            category_grid.attach(&name, 0, row, 1, 1);
            category_grid.attach(&policy, 1, row, 1, 1);
            category_grid.attach(&junk_below, 2, row, 1, 1);
            category_grid.attach(&protected, 3, row, 1, 1);
            categories.push(CategoryControls {
                category,
                policy,
                junk_below,
                protected,
            });
        }
        let policies = gtk::Expander::new(Some("Advanced category overrides"));
        policies.set_child(Some(&category_grid));
        page.append(&policies);
        page.append(&heading("Colors, beams and sounds"));
        let protected = StyleControls::new(page, "Protected drops", &defaults.theme.protected);
        let unique = StyleControls::new(page, "Unique drops", &defaults.theme.unique);
        let highlight = StyleControls::new(
            page,
            "Ordinary highlighted drops",
            &defaults.theme.highlight,
        );
        let target = StyleControls::new(
            page,
            "Planned equipment base candidates",
            &defaults.theme.build_target,
        );
        let identified_target = StyleControls::new(
            page,
            "Identified planned affix-name candidates",
            &defaults.theme.identified_target,
        );
        let sounds = grid();
        let protected_alert = spin(
            f64::from(AlertSound::MIN_ID),
            f64::from(AlertSound::MAX_ID),
            f64::from(defaults.audio.protected_alert),
        );
        let unique_alert = spin(
            f64::from(AlertSound::MIN_ID),
            f64::from(AlertSound::MAX_ID),
            f64::from(defaults.audio.unique_alert),
        );
        let highlight_alert = spin(
            f64::from(AlertSound::MIN_ID),
            f64::from(AlertSound::MAX_ID),
            f64::from(defaults.audio.highlight_alert),
        );
        let target_alert = spin(
            f64::from(AlertSound::MIN_ID),
            f64::from(AlertSound::MAX_ID),
            f64::from(defaults.audio.build_target_alert),
        );
        target_alert.set_widget_name("wizard-target-alert");
        let identified_target_alert = spin(
            f64::from(AlertSound::MIN_ID),
            f64::from(AlertSound::MAX_ID),
            f64::from(defaults.audio.identified_target_alert),
        );
        identified_target_alert.set_widget_name("wizard-identified-target-alert");
        let volume = spin(
            0.,
            f64::from(AlertSound::MAX_VOLUME),
            f64::from(defaults.audio.volume),
        );
        volume.set_widget_name("wizard-alert-volume");
        let mut sound_modes = Vec::new();
        for (row, (tier, title, id)) in [
            (SoundTier::Protected, "Protected drops", &protected_alert),
            (SoundTier::Unique, "Unique drops", &unique_alert),
            (SoundTier::Highlight, "Highlighted drops", &highlight_alert),
            (SoundTier::BuildTarget, "Planned equipment", &target_alert),
            (
                SoundTier::IdentifiedTarget,
                "Identified affix candidate",
                &identified_target_alert,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mode = choose(&TierAlert::LABELS, "Numbered");
            mode.set_widget_name(&format!("wizard-{}-sound-mode", tier.key()));
            let names = gtk::Entry::builder()
                .placeholder_text("Filename(s), ; separated")
                .max_length(512)
                .build();
            names.set_widget_name(&format!("wizard-{}-sound-names", tier.key()));
            names.set_sensitive(false);
            let name_field = names.clone();
            let id_field = id.clone();
            mode.connect_selected_notify(move |m| {
                name_field.set_sensitive(matches!(m.selected(), 2 | 3));
                id_field.set_sensitive(matches!(m.selected(), 0 | 1 | 3));
            });
            sounds.attach(&label(title), 0, row as i32, 1, 1);
            sounds.attach(&mode, 1, row as i32, 1, 1);
            sounds.attach(id, 2, row as i32, 1, 1);
            sounds.attach(&names, 3, row as i32, 1, 1);
            sound_modes.push((tier, mode, names));
        }
        grid_field(&sounds, 5, "Alert volume (0–300)", &volume);
        let silence = gtk::CheckButton::with_label("Silence hidden junk drops");
        silence.set_active(defaults.audio.silence_junk);
        sounds.attach(&silence, 0, 6, 2, 1);
        let explanation = label(
            "Custom sounds refer to files beside your filter. Optional custom retains the numbered alert when the game cannot find the file. The preview does not read or play files.",
        );
        explanation.set_wrap(true);
        sounds.attach(&explanation, 0, 7, 4, 1);
        let audio = gtk::Expander::new(Some("Loot sound settings"));
        audio.set_child(Some(&sounds));
        page.append(&audio);
        Self {
            name,
            strictness,
            progression,
            include_build,
            build_scope,
            protected,
            unique,
            highlight,
            target,
            identified_target,
            protected_alert,
            unique_alert,
            highlight_alert,
            target_alert,
            identified_target_alert,
            sound_modes,
            volume,
            silence,
            categories,
        }
    }
    fn scope(&self) -> Result<app_core::filter_generator::PlannedScope, String> {
        app_core::filter_generator::PlannedScope::ALL
            .get(self.build_scope.selected() as usize)
            .copied()
            .ok_or_else(|| "Choose a planned weapon set".into())
    }
    fn value(&self) -> Result<GeneratorConfig, String> {
        let mut config = GeneratorConfig::new(self.name.text().as_str());
        config.strictness = *Strictness::ALL
            .get(self.strictness.selected() as usize)
            .ok_or("Choose strictness")?;
        config.progression = *ProgressionStage::ALL
            .get(self.progression.selected() as usize)
            .ok_or("Choose progression")?;
        config.theme = VisualTheme {
            protected: self.protected.value()?,
            unique: self.unique.value()?,
            highlight: self.highlight.value()?,
            build_target: self.target.value()?,
            identified_target: self.identified_target.value()?,
        };
        config.audio = AudioTheme {
            protected_alert: self.protected_alert.value_as_int() as u8,
            unique_alert: self.unique_alert.value_as_int() as u8,
            highlight_alert: self.highlight_alert.value_as_int() as u8,
            build_target_alert: self.target_alert.value_as_int() as u8,
            identified_target_alert: self.identified_target_alert.value_as_int() as u8,
            volume: self.volume.value_as_int() as u16,
            silence_junk: self.silence.is_active(),
            tier_modes: self
                .sound_modes
                .iter()
                .map(|(tier, mode, names)| {
                    let index = mode.selected() as usize;
                    let label = TierAlert::LABELS.get(index).ok_or("Choose a sound mode")?;
                    let names = names.text();
                    let custom = matches!(index, 2 | 3).then_some(names.as_str());
                    Ok((
                        *tier,
                        TierAlert::from_label(label, custom).map_err(|e| e.to_string())?,
                    ))
                })
                .collect::<Result<_, String>>()?,
        };
        for c in &self.categories {
            match c.policy.selected() {
                0 => {}
                1 => {
                    config.policy_overrides.insert(c.category, Policy::Show);
                }
                2 => {
                    config
                        .policy_overrides
                        .insert(c.category, Policy::Highlight);
                }
                _ => return Err("Choose valid category policy.".into()),
            }
            if c.junk_below.value_as_int() > 0 && !c.category.structurally_protected() {
                config
                    .junk_threshold_overrides
                    .insert(c.category, c.junk_below.value_as_int() as u32);
            }
            if c.protected.is_active() && !c.category.structurally_protected() {
                config.protection.extra_protected.insert(c.category);
            }
        }
        generator::validate(&config).map_err(|e| e.to_string())?;
        Ok(config)
    }
}
struct Reviewed {
    config: GeneratorConfig,
    build: Option<Value>,
    scope: Option<app_core::filter_generator::PlannedScope>,
    source_before: String,
    text: String,
}
fn generate(
    release: &Path,
    config: GeneratorConfig,
    build: Option<&Value>,
) -> Result<(String, String), String> {
    app_core::filter_generator::generate_preview(release, config, build, MAX_BYTES)
}

pub(super) fn mount(
    tabs: &gtk::Notebook,
    open: &gtk::Button,
    release: &Path,
    active: Active,
    source: Rc<dyn Fn() -> String>,
    dirty: Rc<Cell<bool>>,
    apply: Rc<dyn Fn(String)>,
) {
    let page = vertical(8);
    page.set_widget_name("filter-generator-wizard");
    page.append(&heading("Create a loot filter"));
    page.append(&label("Create a complete local draft from the verified catalog. Preview its exact rules, protection order and coverage before loading it into the editor."));
    let controls = Rc::new(Controls::new(&page));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let generate_button = gtk::Button::with_label("Generate preview");
    generate_button.set_widget_name("wizard-preview");
    let confirm = gtk::Button::with_label("Load reviewed filter into editor");
    confirm.set_widget_name("wizard-apply");
    confirm.set_sensitive(false);
    buttons.append(&generate_button);
    buttons.append(&confirm);
    page.append(&buttons);
    let status = label("Generate a preview first. No filter file is modified.");
    status.set_widget_name("wizard-status");
    page.append(&status);
    let coverage = gtk::TextView::builder()
        .editable(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();
    coverage.set_widget_name("wizard-coverage");
    let coverage_scroll = scrolled(&coverage);
    coverage_scroll.set_min_content_height(180);
    page.append(&coverage_scroll);
    let preview = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .build();
    preview.set_widget_name("wizard-source");
    let preview_scroll = scrolled(&preview);
    preview_scroll.set_min_content_height(200);
    page.append(&preview_scroll);
    let reviewed = Rc::new(RefCell::new(None::<Reviewed>));
    {
        let (controls, active, source, reviewed, release) = (
            controls.clone(),
            active.clone(),
            source.clone(),
            reviewed.clone(),
            release.to_path_buf(),
        );
        let (confirm, status, coverage, preview) = (
            confirm.downgrade(),
            status.downgrade(),
            coverage.downgrade(),
            preview.downgrade(),
        );
        generate_button.connect_clicked(move |button|{
            let (Some(confirm),Some(status),Some(coverage),Some(preview))=(confirm.upgrade(),status.upgrade(),coverage.upgrade(),preview.upgrade()) else{return};
            reviewed.take();confirm.set_sensitive(false);coverage.buffer().set_text("");preview.buffer().set_text("");
            let config=match controls.value(){Ok(config)=>config,Err(e)=>{status.set_text(&e);return;}};
            let model=controls.include_build.is_active().then(||active.borrow().clone());
            let scope=if model.is_some(){match controls.scope(){Ok(s)=>Some(s),Err(e)=>{status.set_text(&e);return;}}}else{None};
            let target=match (model.as_ref(),scope){
                (Some(model),Some(scope))=> match model["_filter_planned_sets"].as_array().ok_or_else(||"No exact planned equipment sets available".to_owned()).and_then(|sets|app_core::filter_generator::planned_scope_model_with_proof(sets,scope,model["_filter_reviewed_snapshot"]==true,model["_filter_checked_crafts"]==true).map_err(|e|e.to_string())){Ok(t)=>Some(t),Err(e)=>{status.set_text(&e);return;}},
                _=>None,
            };
            let before=source();
            button.set_sensitive(false);status.set_text("Generating and checking catalog-confirmed rules…");
            let (tx,rx)=mpsc::sync_channel(1);
            let (release,worker_config,worker_model)=(release.clone(),config.clone(),target);
            std::thread::spawn(move ||{let _=tx.send(generate(&release,worker_config,worker_model.as_ref()));});
            let (button,confirm,status,coverage,preview)=(button.downgrade(),confirm.downgrade(),status.downgrade(),coverage.downgrade(),preview.downgrade());
            let (reviewed,config,model,before)=(reviewed.clone(),config.clone(),model.clone(),before.clone());
            gtk::glib::timeout_add_local(Duration::from_millis(70),move ||{
                let result=match rx.try_recv(){
                    Ok(v)=>v, Err(mpsc::TryRecvError::Empty)=>return gtk::glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected)=>Err("Generation worker stopped.".into()),
                };
                if let (Some(button),Some(confirm),Some(status),Some(coverage),Some(preview))=(button.upgrade(),confirm.upgrade(),status.upgrade(),coverage.upgrade(),preview.upgrade()){
                    button.set_sensitive(true);
                    match result{
                        Ok((text,summary))=>{
                            coverage.buffer().set_text(&summary);preview.buffer().set_text(&text);
                            reviewed.replace(Some(Reviewed{config:config.clone(),build:model.clone(),scope,source_before:before.clone(),text}));
                            confirm.set_sensitive(true);status.set_text("Preview ready. Review coverage and exact rules before loading.");
                        }
                        Err(e)=>status.set_text(&e),
                    }
                }
                gtk::glib::ControlFlow::Break
            });
        });
    }
    {
        let (tabs, status) = (tabs.downgrade(), status.downgrade());
        confirm.connect_clicked(move |button|{
            let Some(status)=status.upgrade() else{return};
            let Some(r)=reviewed.borrow_mut().take() else{return};
            button.set_sensitive(false);
            if dirty.get() || source()!=r.source_before {
                status.set_text("Editor changed or has unsaved edits. Export/revert and generate a fresh preview.");return;
            }
            if controls.value().ok().as_ref()!=Some(&r.config)
                || controls.include_build.is_active()!=r.build.is_some()
                || (r.scope.is_some() && controls.scope().ok()!=r.scope)
                || r.build.as_ref().is_some_and(|model|model!=&*active.borrow()){
                status.set_text("Configuration or planned equipment changed. Generate a fresh preview.");return;
            }
            apply(r.text);status.set_text("Reviewed filter loaded into the draft editor; no file installed.");
            if let Some(tabs)=tabs.upgrade(){tabs.set_current_page(Some(0));}
        });
    }
    let index = tabs.append_page(
        &scrolled(&page),
        Some(&gtk::Label::new(Some("Create filter"))),
    );
    let tabs = tabs.downgrade();
    open.connect_clicked(move |_| {
        if let Some(tabs) = tabs.upgrade() {
            tabs.set_current_page(Some(index));
        }
    });
}
