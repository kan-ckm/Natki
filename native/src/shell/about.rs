// the about page in settings: which version this is, its updates, where to get help, and whose work it stands on

use super::integrations::GITHUB_URL;
use super::settings::{action_pill, card_group, light_badge, page_title, row_divider, section_title};
use super::update::VERSION;
use super::Shell;
use crate::gfx::Align;
use crate::theme::{bold, border_subtle, display, font, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, icon, id, row, text, text_raw, El, Id, Ui};
use crate::widgets::{hover, logo};

const WEBSITE_URL: &str = "https://tomatodev.me/natki";
const MOCHY_URL: &str = "https://github.com/ryukeicii/Mochy-Desktop";

// what a bug report needs and nothing about the listener
fn details(card: &str) -> String {
    format!("Natki {VERSION} \u{b7} {} {} \u{b7} {card}", std::env::consts::OS, std::env::consts::ARCH)
}

fn open(link: &str) {
    let _ = natki_core::integrations::open_in_browser(link);
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let (news, site, source) = (id("about-news"), id("about-site"), id("about-source"));
    let (report, copy, mochy, licence) = (id("about-report"), id("about-copy"), id("about-mochy"), id("about-licence"));
    if ui.clicked(news) {
        shell.settings_ui.close(&shell.backend);
        shell.open_tour();
    }
    let first_run = id("about-first-run");
    if ui.clicked(first_run) {
        shell.settings_ui.close(&shell.backend);
        shell.launch_onboarding();
    }
    if ui.clicked(site) {
        open(WEBSITE_URL);
    }
    if ui.clicked(source) {
        open(GITHUB_URL);
    }
    if ui.clicked(report) {
        open(&format!("{GITHUB_URL}/issues/new"));
    }
    if ui.clicked(mochy) {
        open(MOCHY_URL);
    }
    if ui.clicked(licence) {
        open(&format!("{GITHUB_URL}/blob/main/LICENSE"));
    }
    let details = details(&shell.cards.drawn_by);
    if ui.clicked(copy) {
        let done = crate::system::copy_text(details.clone());
        shell.toast(if done { "App details copied." } else { "Couldn't copy the app details." }.to_string());
    }

    let hero = col()
        .w_full()
        .pad(26.0, 20.0, 22.0, 20.0)
        .radius(18.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .align_center()
        .child(logo(96.0, 1.0))
        .child(text_raw("Natki", display(26.0, text_color())).margin(10.0, 0.0, 0.0, 0.0))
        .child(
            text("YouTube Music, your own files and your own servers, together in one quiet player.", font(13.0, text_secondary()).line_height(1.45).align(Align::Center))
                .max_w(360.0)
                .margin(6.0, 0.0, 0.0, 0.0),
        )
        .child(
            row()
                .gap(8.0)
                .margin(18.0, 0.0, 0.0, 0.0)
                .child(action_pill(ui, news, "What's new", false, false))
                .child(action_pill(ui, site, "Website", false, false))
                .child(action_pill(ui, source, "Source code", false, false)),
        );

    col()
        .w_full()
        .child(page_title("About"))
        .child(hero)
        .child(super::update::section(shell, ui, dirty))
        .child(section_title("Help"))
        .child(
            card_group()
                .child(tap_row(ui, first_run, "sparkles", "First-user onboarding", text("See the first steps again", note())))
                .child(row_divider())
                .child(link_row(ui, report, "edit", "Report a problem", text("Opens GitHub in your browser", note())))
                .child(row_divider())
                .child(tap_row(ui, copy, "info", "Copy app details", text_raw(details, note()))),
        )
        .child(section_title("Credits"))
        .child(
            card_group()
                .child(link_row(ui, mochy, "heart", "Based on Mochy", text("The original app, by ryukeicii and realidkroo", note())))
                .child(row_divider())
                .child(link_row(ui, licence, "lock", "Free and open source", text("GPL-3.0 licence, provided without warranty", note()))),
        )
        .child(
            text("Natki isn't affiliated with YouTube, Spotify or any other service it connects to.", font(12.0, text_tertiary()).line_height(1.45).align(Align::Center))
                .w_full()
                .margin(18.0, 0.0, 6.0, 0.0),
        )
}

fn note() -> crate::gfx::TextStyle {
    font(12.0, text_secondary()).lines(2)
}

// one that leaves the app for the browser
fn link_row<'a>(ui: &mut Ui, me: Id, glyph: &'static str, title: &'static str, line: El<'a>) -> El<'a> {
    tap_row(ui, me, glyph, title, line).child(icon("arrowRight", 13.0, text_tertiary()))
}

pub(super) fn tap_row<'a>(ui: &mut Ui, me: Id, glyph: &'static str, title: &'static str, line: El<'a>) -> El<'a> {
    row()
        .id(me)
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(10.0)
        .align_center()
        .bg(surface_hover().with_alpha(0.55 * hover(ui, me)))
        .child(light_badge(glyph))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(title, bold(14.0, text_color()))).child(line))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bug_report_says_the_version_the_system_and_the_card() {
        let line = super::details("AMD Radeon 660M (OpenGL)");
        assert!(line.contains(super::VERSION) && line.contains(std::env::consts::OS) && line.ends_with("660M (OpenGL)"));
    }
}
