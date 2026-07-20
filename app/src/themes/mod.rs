pub mod default_themes;
pub mod theme;
pub mod theme_chooser;
pub mod theme_creator;
pub mod theme_creator_body;
pub mod theme_creator_modal;
pub mod theme_deletion_body;
pub mod theme_deletion_modal;

use warp_core::ui::theme::WarpTheme;

pub fn onboarding_theme_picker_themes() -> Vec<WarpTheme> {
    vec![default_themes::herakles(), default_themes::herakles_light()]
}
