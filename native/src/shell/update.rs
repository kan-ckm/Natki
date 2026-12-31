// the app's own updates, a quiet check at start, a concise "What's new" sheet when something newer arrives, and the updates card in settings

use super::alert::{Alert, AlertAction, AlertTone};
use super::settings::{action_pill, card_group, logo_badge, row_divider, section_title, toggle_row};
use super::settings_prefs::{animations_enabled, auto_update_check, blur_enabled, pref_bool, set_pref};
use super::Shell;
use crate::backend::UpdateNews;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, font, border_glass, GLASS_BLUR, GLASS_SATURATION, glass_tint, panel, surface, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, icon, id, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use natki_core::updater::{Prepared, Release};
use serde_json::json;
use std::collections::HashSet;

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_NOTES: usize = 12;
const SHEET_MAX_W: f32 = 480.0;
const SHEET_RADIUS: f32 = crate::theme::PANEL_RADIUS + 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NoteKind {
    Added,
    Fixed,
    Improved,
    Changed,
}

impl NoteKind {
    fn label(self) -> &'static str {
        match self {
            Self::Added => "New",
            Self::Fixed => "Fix",
            Self::Improved => "Improved",
            Self::Changed => "Change",
        }
    }

    // monochrome tints that match the app's black-and-white glass palette
    fn tint(self) -> (Color, Color) {
        match self {
            Self::Added => (Color::WHITE.with_alpha(0.92), Color::BLACK),
            Self::Fixed => (Color::WHITE.with_alpha(0.18), text_color()),
            Self::Improved => (Color::WHITE.with_alpha(0.11), text_secondary()),
            Self::Changed => (Color::WHITE.with_alpha(0.06), text_secondary()),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct NoteItem {
    pub kind: NoteKind,
    pub text: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct ReleaseSummary {
    pub items: Vec<NoteItem>,
    pub hidden: usize,
}

#[derive(Default)]
pub(crate) struct UpdateState {
    // the start-up check runs once, after settings arrive
    started: bool,
    checking: bool,
    available: Option<Release>,
    // kept while the sheet fades out so the card stays readable during close animation
    shown: Option<Release>,
    sheet_open: bool,
    progress: Option<f32>,
    ready: Option<Prepared>,
    // put off while it was still downloading, so it waits for a press instead of closing the app mid-song
    postponed: bool,
    note: Option<String>,
}

impl UpdateState {
    pub(crate) fn step_back(&mut self) -> bool {
        let open = self.sheet_open;
        if open {
            self.later();
        }
        open
    }

    // closes the sheet until the next start, and the update stays one press away in settings
    fn later(&mut self) {
        self.sheet_open = false;
        self.postponed = self.progress.is_some();
    }

    // keeps what was downloaded, true when it should go in right away
    fn downloaded(&mut self, prepared: Prepared) -> bool {
        self.progress = None;
        self.ready = Some(prepared);
        !std::mem::take(&mut self.postponed)
    }
}

impl Shell {
    // asks github for anything newer, and a manual check says so even when there's nothing
    pub(crate) fn check_update(&mut self, manual: bool) {
        if self.update.checking {
            return;
        }
        self.update.checking = true;
        self.update.note = manual.then(|| "Checking...".to_string());
        let previews = pref_bool(&self.settings, &["updates", "previews"], false);
        self.backend.check_update(previews, manual);
    }

    // the first settings to arrive start the quiet check, if people want one
    pub(crate) fn maybe_check_update(&mut self) {
        if !self.update.started {
            self.update.started = true;
            natki_core::updater::tidy();
            #[cfg(all(unix, not(target_os = "macos")))]
            std::thread::spawn(|| {
                if let Ok(exe) = std::env::current_exe() {
                    let bytes = include_bytes!("../../assets/app-icons/icon.png");
                    let _ = natki_core::updater::sync_linux_icon_bytes(&exe, bytes, true);
                }
            });
            if preview_update_enabled() {
                self.accept_update(UpdateNews::Available(preview_release()));
                return;
            }
            if auto_update_check(&self.settings) {
                self.check_update(false);
            }
        }
    }

    pub(crate) fn accept_update(&mut self, news: UpdateNews) {
        match news {
            UpdateNews::Available(release) => {
                self.update.checking = false;
                self.update.note = None;
                self.update.shown = Some(release.clone());
                self.update.available = Some(release);
                self.update.sheet_open = true;
                (self.wake)();
            }
            UpdateNews::UpToDate { manual } => {
                self.update.checking = false;
                self.update.note = manual.then(|| format!("You're on the newest version, {VERSION}."));
            }
            UpdateNews::CheckFailed { message, manual } => {
                self.update.checking = false;
                self.update.note = manual.then_some(message);
            }
            UpdateNews::Progress(p) => self.update.progress = Some(p),
            UpdateNews::Ready(prepared) => {
                let version = prepared.version.clone();
                if self.update.downloaded(prepared) {
                    self.install_update();
                } else {
                    self.toast(format!("Natki {version} is ready. Install it any time from Settings."));
                }
            }
            UpdateNews::Failed(message) => {
                self.update.progress = None;
                self.update.postponed = false;
                self.update.note = Some(message.clone());
                self.alerts.raise(Alert::styled(AlertTone::Warn, "update", "The update didn't finish", message, vec![AlertAction::Dismiss]));
            }
        }
    }

    // downloads the update, then puts it in place and restarts into it
    pub(crate) fn install_update(&mut self) {
        if let Some(prepared) = self.update.ready.take() {
            match natki_core::updater::install(&prepared) {
                Ok(()) => self.window.request = Some(super::WindowRequest::Quit),
                Err(message) => {
                    self.update.note = Some(message.clone());
                    self.alerts.raise(Alert::styled(AlertTone::Warn, "update", "The update needs a hand", message, vec![AlertAction::Dismiss]));
                }
            }
            return;
        }
        if self.update.progress.is_some() {
            self.update.postponed = false;
            return;
        }
        let Some(release) = self.update.available.clone() else {
            self.check_update(true);
            return;
        };
        if natki_core::updater::is_package_managed() {
            let _ = natki_core::integrations::open_in_browser(&release.page);
            self.update.sheet_open = false;
            self.toast("Natki was installed as a system package. Opened the releases page — update with your package manager.".into());
            return;
        }
        if release.asset_url.is_none() {
            let _ = natki_core::integrations::open_in_browser(&release.page);
            self.toast("There's no download for this computer yet, so the release page is open in your browser.".into());
            return;
        }
        self.update.progress = Some(0.0);
        self.toast(format!("Downloading Natki {}...", release.version));
        self.backend.download_update(release);
    }
}

// draws the centered "What's new" update summary sheet on top of the app and settings
pub(super) fn draw_sheet(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let package_managed = natki_core::updater::is_package_managed();
    if shell.update.sheet_open {
        if ui.clicked(id("upd-github")) {
            if let Some(page) = shell.update.shown.as_ref().map(|r| r.page.clone()).filter(|p| !p.is_empty()) {
                let _ = natki_core::integrations::open_in_browser(&page);
            }
        } else if ui.clicked(id("upd-later")) {
            shell.update.later();
        } else if ui.clicked(id("upd-install")) {
            shell.install_update();
        }
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.update.sheet_open {
        0.34
    } else {
        0.24
    };
    let open = ui.flag(id("upd-sheet"), shell.update.sheet_open, dur);
    if open < 0.001 {
        return;
    }
    let Some(release) = shell.update.shown.clone() else { return };
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.5 * open));
    ui.render(scene, text_system, div().id(id("upd-scrim")).w_full().h_full(), full);

    let glass = blur_enabled(&shell.settings);
    let card_w = (w - 36.0).min(SHEET_MAX_W).max(300.0);
    let max_list_h = (h - 260.0).clamp(110.0, 320.0);

    let badge = row()
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(accent())
        .child(icon("update", 17.0, accent_ink()));

    let mut version_line = format!("v{VERSION}  →  v{}", release.version);
    if let Some(size) = format_size(release.size) {
        version_line.push_str("  ·  ");
        version_line.push_str(&size);
    }

    let head = row()
        .w_full()
        .gap(12.0)
        .align_center()
        .child(badge)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Update available", bold(18.0, text_color()).tracking(-0.02)))
                .child(text(version_line, font(12.5, text_secondary()))),
        );

    let summary = parse_release_notes(&release.notes);
    let inner_w = card_w - 40.0;
    let body = if summary.items.is_empty() {
        div()
            .w_full()
            .p(14.0)
            .radius(12.0)
            .bg(surface().with_alpha(0.75))
            .stroke(1.0, border_glass())
            .child(text("This release doesn't list detailed changes yet.", font(13.0, text_secondary()).wrap((inner_w - 28.0).max(160.0)).line_height(1.4)))
    } else {
        let item_text_w = (inner_w - 24.0 - 68.0 - 10.0).max(120.0);
        let mut list = col().w_full().gap(6.0);
        for item in &summary.items {
            let (tag_bg, tag_fg) = item.kind.tint();
            let tag = row()
                .min_w(68.0)
                .h(20.0)
                .px(8.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(tag_bg)
                .child(text(item.kind.label(), bold(10.5, tag_fg)));
            let line = row()
                .w_full()
                .px(12.0)
                .py(9.0)
                .gap(10.0)
                .radius(10.0)
                .align_start()
                .bg(surface().with_alpha(0.68))
                .child(tag)
                .child(text(item.text.clone(), font(13.0, text_color()).wrap(item_text_w).line_height(1.36)).grow(1.0).min_w(0.0));
            list = list.child(line);
        }
        if summary.hidden > 0 {
            let more = format!("{} more changes on GitHub", summary.hidden);
            list = list.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(4.0)
                    .child(text(crate::i18n::tr(more.into()), font(12.0, text_tertiary()))),
            );
        }
        col().w_full().max_h(max_list_h).scroll_y(id("upd-notes-scroll")).child(list)
    };

    let mut foot = row().w_full().gap(8.0).align_center();
    if !release.page.is_empty() {
        let gh_id = id("upd-github");
        let gh_lit = hover(ui, gh_id);
        let gh_press = bounce(ui, gh_id, 1.02, 0.96);
        let gh = row()
            .id(gh_id)
            .h(38.0)
            .px(12.0)
            .radius(19.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.05 + 0.06 * gh_lit))
            .scale(gh_press)
            .child(text("GitHub", font(13.0, text_secondary().lerp(text_color(), gh_lit))));
        foot = foot.child(gh);
    }
    foot = foot.child(div().grow(1.0));

    let later_id = id("upd-later");
    let later_lit = hover(ui, later_id);
    let later_press = bounce(ui, later_id, 1.02, 0.96);
    let later = row()
        .id(later_id)
        .h(38.0)
        .px(14.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.08 + 0.06 * later_lit))
        .scale(later_press)
        .child(text("Later", font(13.0, text_secondary().lerp(text_color(), later_lit))));
    foot = foot.child(later);

    let install_id = id("upd-install");
    let install_lit = hover(ui, install_id);
    let install_press = bounce(ui, install_id, 1.02, 0.96);
    let install_label = match shell.update.progress {
        Some(p) => format!("Downloading... {}%", (p * 100.0).round() as i32),
        None if package_managed => "Open releases".to_string(),
        None => "Update now".to_string(),
    };
    let install_btn = row()
        .id(install_id)
        .h(38.0)
        .px(18.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * install_lit))
        .scale(install_press)
        .child(text(crate::i18n::tr(install_label.into()), bold(13.5, accent_ink())));

    foot = foot.child(install_btn);

    let pkg_note = package_managed.then(|| {
        text(
            "Installed as a Linux package — download the new package from GitHub and install via your package manager.",
            font(12.0, text_secondary()).wrap(inner_w.max(180.0)).line_height(1.38),
        )
    });

    let mut card = col()
        .id(id("upd-card"))
        .w(card_w)
        .p(20.0)
        .gap(14.0)
        .radius(SHEET_RADIUS)
        .bg(if glass { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(20.0, 56.0, Color::BLACK.with_alpha(0.48 * open * open))
        .opacity(open)
        .scale(0.94 + 0.06 * open)
        .offset(0.0, 12.0 * (1.0 - open))
        .child(head)
        .child(body)
        .child_opt(pkg_note)
        .child(foot);
    if glass {
        card = card.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    let layer = row().w_full().h_full().center().child(card);
    ui.render(scene, text_system, layer, full);
}

// the updates card in settings, about
pub(super) fn section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("upd-notes")) && shell.update.available.is_some() {
        shell.update.shown = shell.update.available.clone();
        shell.update.sheet_open = true;
    }
    if ui.clicked(id("upd-check")) {
        if shell.update.available.is_some() {
            shell.install_update();
        } else {
            shell.check_update(true);
        }
    }
    let auto = auto_update_check(&shell.settings);
    let previews = pref_bool(&shell.settings, &["updates", "previews"], false);
    let (r_auto, f_auto) = toggle_row(ui, id("upd-auto"), Some("update"), "Check automatically", auto);
    let (r_prev, f_prev) = toggle_row(ui, id("upd-previews"), Some("flask"), "Include previews", previews);
    if f_auto {
        set_pref(&mut shell.settings, &["updates", "autoCheck"], json!(!auto));
        *dirty = true;
    }
    if f_prev {
        set_pref(&mut shell.settings, &["updates", "previews"], json!(!previews));
        *dirty = true;
    }
    let state = &shell.update;
    let has_update = state.available.is_some();
    let package_managed = natki_core::updater::is_package_managed();
    let (line, button) = match (&state.available, state.progress) {
        (_, Some(p)) => (format!("Downloading... {}%", (p * 100.0).round() as i32), "Downloading"),
        (Some(r), None) if package_managed => (format!("Natki {} is ready to download", r.version), "Open releases"),
        (Some(r), None) if state.ready.is_some() => (format!("Natki {} is ready to install", r.version), "Update now"),
        (Some(r), None) => (format!("Natki {} is ready to download", r.version), "Update now"),
        (None, None) if state.checking => ("Checking...".to_string(), "Checking"),
        (None, None) => (state.note.clone().unwrap_or_else(|| format!("You're on version {VERSION}")), "Check now"),
    };
    let mut actions = row().gap(8.0).align_center().no_shrink();
    if has_update && state.progress.is_none() {
        actions = actions.child(action_pill(ui, id("upd-notes"), "What's new", false, false));
    }
    actions = actions.child(action_pill(ui, id("upd-check"), button, false, has_update));
    let head = row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .align_center()
        .child(logo_badge())
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(format!("Natki {VERSION}"), bold(14.0, text_color()))).child(text(crate::i18n::tr(line.into()), font(12.5, text_secondary()).lines(2))))
        .child(actions);
    col()
        .w_full()
        .child(section_title("Updates"))
        .child(card_group().child(head).child(row_divider()).child(r_auto).child(row_divider()).child(r_prev))
}

fn format_size(bytes: u64) -> Option<String> {
    if bytes == 0 {
        return None;
    }
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    if bytes as f64 >= MB {
        Some(format!("{:.1} MB", bytes as f64 / MB))
    } else {
        Some(format!("{:.0} KB", (bytes as f64 / KB).max(1.0)))
    }
}

fn preview_update_enabled() -> bool {
    std::env::var_os("NATKI_PREVIEW_UPDATE")
        .is_some_and(|v| v != "0" && !v.is_empty())
}

fn preview_release() -> Release {
    Release {
        version: "1.2.7".into(),
        notes: "\
### Added
- Apple Music Sync with embedded sign-in window, library & playlist picker, cover art, search, and cached list (Settings → Integrations → Apple Music)
- Import Apple Music public links (`music.apple.com`), Apple Music/iTunes XML exports, CSV, and JSON without signing in
- Browser `media-user-token` fallback option when connecting Apple Music
- \"What's new\" update summary sheet showing categorized changes, version range, file size, and download progress
- Vietnamese and Korean translations for Apple Music Sync and the update summary sheet

### Improved
- Shared track matcher and CSV parser between Spotify Sync and Apple Music Sync
- Update sheet uses monochrome glass styling, filters out GitHub boilerplate, and adds a \"What's new\" button in Settings → Updates

### Changed
- Onboarding Apple Music button now opens Settings → Integrations → Apple Music directly
- Settings search indexes Spotify and Apple Music shortcuts

**Full Changelog**: https://github.com/kan-ckm/Natki/compare/v1.2.6...v1.2.7"
            .into(),
        page: format!("https://github.com/{}/releases", natki_core::updater::REPO),
        asset_url: None,
        asset_name: None,
        size: 38_400_000,
        sha256: None,
    }
}

// distills github release markdown into short, categorized items suitable for an in-app summary card
pub(crate) fn parse_release_notes(notes: &str) -> ReleaseSummary {
    let mut section_kind: Option<NoteKind> = None;
    let mut skip_section = false;
    let mut in_comment = false;
    let mut seen = HashSet::new();
    let mut all_items = Vec::new();

    for raw in notes.lines() {
        let mut line = raw.trim();
        if in_comment {
            if let Some(end) = line.find("-->") {
                line = line[end + 3..].trim();
                in_comment = false;
            } else {
                continue;
            }
        }
        let cleaned_comment = strip_html_comments(line, &mut in_comment);
        let line = cleaned_comment.trim();
        if line.is_empty() || is_divider(line) {
            continue;
        }
        if let Some(heading) = parse_heading(line) {
            let low = heading.to_lowercase();
            if low.contains("new contributor") {
                skip_section = true;
                continue;
            }
            skip_section = false;
            section_kind = classify_heading(&low);
            continue;
        }
        if skip_section {
            continue;
        }
        let plain_low = strip_inline_md(line).to_lowercase();
        if plain_low.starts_with("full changelog:") || plain_low.starts_with("full changelog :") {
            continue;
        }
        let item_body = strip_bullet(line).unwrap_or(line);
        let cleaned = strip_github_noise(&strip_inline_md(item_body));
        let (kind, body) = classify_and_strip_prefix(&cleaned, section_kind);
        let body = capitalize_first(body.trim().trim_end_matches('.'));
        if body.is_empty() {
            continue;
        }
        let key = body.to_lowercase();
        if seen.insert(key) {
            all_items.push(NoteItem { kind, text: body });
        }
    }

    let total = all_items.len();
    let hidden = total.saturating_sub(MAX_NOTES);
    all_items.truncate(MAX_NOTES);
    ReleaseSummary { items: all_items, hidden }
}

fn strip_html_comments(mut s: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(s.len());
    while let Some(start) = s.find("<!--") {
        out.push_str(&s[..start]);
        let rest = &s[start + 4..];
        if let Some(end) = rest.find("-->") {
            s = &rest[end + 3..];
        } else {
            *in_comment = true;
            return out;
        }
    }
    out.push_str(s);
    out
}

fn is_divider(line: &str) -> bool {
    line.len() >= 3 && line.chars().all(|c| c == '-' || c == '*' || c == '_')
}

fn parse_heading(line: &str) -> Option<&str> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = line[hashes..].trim();
        if !rest.is_empty() {
            return Some(rest);
        }
    }
    None
}

fn classify_heading(low: &str) -> Option<NoteKind> {
    if low.contains("fix") || low.contains("bug") || low.contains("hotfix") || low.contains("patch") || low.contains("sửa lỗi") {
        Some(NoteKind::Fixed)
    } else if low.contains("improv") || low.contains("perf") || low.contains("enhanc") || low.contains("optim") || low.contains("cải thiện") {
        Some(NoteKind::Improved)
    } else if low.contains("added") || low.contains("feature") || low.contains("new") || low.contains("tính năng") || low.contains("mới") {
        Some(NoteKind::Added)
    } else {
        None
    }
}

fn strip_bullet(line: &str) -> Option<&str> {
    for prefix in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some(rest.trim());
        }
    }
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &line[digits..];
        if let Some(body) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some(body.trim());
        }
    }
    None
}

// strips markdown links, bold/italic markers and backticks while preserving visible text
fn strip_inline_md(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(mid) = (i + 1..chars.len()).find(|&j| chars[j] == ']') {
                if mid + 1 < chars.len() && chars[mid + 1] == '(' {
                    if let Some(end) = (mid + 2..chars.len()).find(|&j| chars[j] == ')') {
                        for &c in &chars[i + 1..mid] {
                            out.push(c);
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        if matches!(chars[i], '`' | '*') {
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// trims trailing github autogenerated attribution such as "by @user in https://github.com/.../pull/12"
fn strip_github_noise(s: &str) -> String {
    let mut text = s.trim();
    if let Some(idx) = text.rfind(" in https://github.com/") {
        text = text[..idx].trim();
        if let Some(by_idx) = text.rfind(" by @") {
            text = text[..by_idx].trim();
        }
    }
    text.to_string()
}

fn classify_and_strip_prefix(s: &str, section: Option<NoteKind>) -> (NoteKind, &str) {
    let trimmed = s.trim();
    let low = trimmed.to_lowercase();
    let prefixes: &[(&str, NoteKind)] = &[
        ("feat", NoteKind::Added),
        ("add", NoteKind::Added),
        ("fix", NoteKind::Fixed),
        ("bug", NoteKind::Fixed),
        ("hotfix", NoteKind::Fixed),
        ("perf", NoteKind::Improved),
        ("improve", NoteKind::Improved),
        ("refactor", NoteKind::Improved),
        ("update", NoteKind::Changed),
        ("chore", NoteKind::Changed),
        ("docs", NoteKind::Changed),
        ("style", NoteKind::Changed),
    ];
    for &(kw, kind) in prefixes {
        if let Some(after) = low.strip_prefix(kw) {
            let mut rest = &trimmed[kw.len()..];
            if after.starts_with('(') {
                if let Some(close) = rest.find(')') {
                    rest = &rest[close + 1..];
                } else {
                    continue;
                }
            }
            if let Some(body) = rest.strip_prefix("!:").or_else(|| rest.strip_prefix(':')) {
                return (kind, body.trim());
            }
        }
    }
    (section.unwrap_or(NoteKind::Changed), trimmed)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared() -> Prepared {
        Prepared { version: "9.9.9".into(), path: "natki".into() }
    }

    #[test]
    fn an_update_put_off_while_downloading_waits_for_a_press() {
        let mut state = UpdateState { sheet_open: true, progress: Some(0.4), ..UpdateState::default() };
        assert!(state.step_back());
        assert!(!state.sheet_open);
        assert!(!state.downloaded(prepared()));
        assert!(state.ready.is_some());
        // it was only put off once
        assert!(state.downloaded(prepared()));
    }

    #[test]
    fn later_before_downloading_leaves_the_next_download_alone() {
        let mut state = UpdateState { sheet_open: true, ..UpdateState::default() };
        state.later();
        assert!(!state.step_back());
        assert!(state.downloaded(prepared()));
    }

    #[test]
    fn parses_github_autogenerated_notes_and_strips_noise() {
        let raw = "\
## What's Changed
<!-- internal note -->
* feat(ui): Add **What's new** sheet by @kan-ckm in https://github.com/kan-ckm/Natki/pull/42
* fix: Avoid `UNPLAYABLE` crash on Android client by @kan-ckm in https://github.com/kan-ckm/Natki/pull/41
* perf(audio): Reuse resample buffers by @kan-ckm in https://github.com/kan-ckm/Natki/pull/40

## New Contributors
* @bob made their first contribution in https://github.com/kan-ckm/Natki/pull/39

**Full Changelog**: https://github.com/kan-ckm/Natki/compare/v1.2.6...v1.2.7";
        let summary = parse_release_notes(raw);
        assert_eq!(summary.hidden, 0);
        assert_eq!(summary.items.len(), 3);
        assert_eq!(summary.items[0], NoteItem { kind: NoteKind::Added, text: "Add What's new sheet".into() });
        assert_eq!(summary.items[1], NoteItem { kind: NoteKind::Fixed, text: "Avoid UNPLAYABLE crash on Android client".into() });
        assert_eq!(summary.items[2], NoteItem { kind: NoteKind::Improved, text: "Reuse resample buffers".into() });
    }

    #[test]
    fn parses_keep_a_changelog_sections_and_caps_long_lists() {
        let mut raw = String::from("### Added\n");
        for i in 1..=8 {
            raw.push_str(&format!("- Feature {i}\n"));
        }
        raw.push_str("### Bug Fixes\n");
        for i in 1..=8 {
            raw.push_str(&format!("- Fixed issue {i}\n"));
        }
        raw.push_str("- Fixed issue 1\n");
        let summary = parse_release_notes(&raw);
        assert_eq!(summary.items.len(), MAX_NOTES);
        assert_eq!(summary.hidden, 4);
        assert_eq!(summary.items[0].kind, NoteKind::Added);
        assert_eq!(summary.items[8].kind, NoteKind::Fixed);
    }

    #[test]
    fn handles_empty_and_plain_notes() {
        assert!(parse_release_notes("   \n<!-- empty -->\n---").items.is_empty());
        let plain = parse_release_notes("See [release docs](https://example.com) for details.");
        assert_eq!(plain.items.len(), 1);
        assert_eq!(plain.items[0], NoteItem { kind: NoteKind::Changed, text: "See release docs for details".into() });
    }

    #[test]
    fn stepping_back_closes_the_sheet_and_tints_stay_monochrome() {
        crate::theme::set_palette(crate::theme::Palette::MONOCHROME);
        let mut state = UpdateState { sheet_open: true, ..Default::default() };
        assert!(state.step_back());
        assert!(!state.sheet_open);
        assert!(!state.step_back());

        for kind in [NoteKind::Added, NoteKind::Fixed, NoteKind::Improved, NoteKind::Changed] {
            let (bg, fg) = kind.tint();
            assert!((bg.r - bg.g).abs() < 1e-6 && (bg.g - bg.b).abs() < 1e-6, "bg for {kind:?} should be monochrome");
            assert!((fg.r - fg.g).abs() < 1e-6 && (fg.g - fg.b).abs() < 1e-6, "fg for {kind:?} should be monochrome");
        }
    }
}
