//! Screen dispatch + shared screen helpers.

mod home;
mod project;
mod storyboard;
pub(crate) use storyboard::build_shot_graph;
mod characters;
mod assets;
pub mod studio;
mod queue;
mod shot_run;
mod gpu_screen;
mod review;
mod export;
mod image_workflows;

use crate::app::{H3App, Screen};
use egui::Rect;

/// Top-level dispatch on the current screen — every screen renders inside the
/// central panel's UI.
pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    let scroll = egui::ScrollArea::both()
        .id_salt("screen_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            // 18px left gutter + top gap, applied as a max_rect-inset child ui.
            // A `ui.horizontal { add_space; vertical }` gutter can over-claim
            // width in egui's measure pass and force an unwanted horizontal
            // scrollbar; an inset child keeps available_width() correct and
            // never expands the content width.
            let r = ui.available_rect_before_wrap();
            let content_rect = Rect::from_min_max(
                egui::pos2(r.left() + 18.0, r.top() + metrics_gap()),
                r.max,
            );
            let mut screen_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(content_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            match app.screen {
                Screen::Home => home::draw(app, &mut screen_ui),
                Screen::Projects => project::draw(app, &mut screen_ui),
                Screen::Storyboard => storyboard::draw(app, &mut screen_ui),
                Screen::Characters => characters::draw(app, &mut screen_ui),
                Screen::Assets => assets::draw(app, &mut screen_ui),
                Screen::Studio => studio::draw(app, &mut screen_ui),
                Screen::Queue => queue::draw(app, &mut screen_ui),
                Screen::ShotRun => shot_run::draw(app, &mut screen_ui),
                Screen::Gpu => gpu_screen::draw(app, &mut screen_ui),
                Screen::Review => review::draw(app, &mut screen_ui),
                Screen::Export => export::draw(app, &mut screen_ui),
                Screen::RemoveBg => image_workflows::remove_bg::draw(app, &mut screen_ui),
                Screen::TextToImage => image_workflows::text_to_image::draw(app, &mut screen_ui),
                Screen::Cinematic => image_workflows::cinematic::draw(app, &mut screen_ui),
                Screen::MultiView => image_workflows::multi_view::draw(app, &mut screen_ui),
                Screen::Combined => image_workflows::combined::draw(app, &mut screen_ui),
            }
        });
    let _ = scroll;
}

/// Top padding inside content area.
fn metrics_gap() -> f32 { 8.0 }
