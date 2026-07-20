use crate::localization::localized;
use crate::model::OnboardingStateModel;

use super::OnboardingSlide;
use pathfinder_color::ColorU;
use ui_components::{button, Component as _, Options as _};
use warp_core::ui::{appearance::Appearance, theme::color::internal_colors, Icon};
use warpui::{
    clipboard::ClipboardContent,
    elements::{
        shimmering_text::{ShimmerConfig, ShimmeringTextElement, ShimmeringTextStateHandle},
        Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Flex,
        FormattedTextElement, MainAxisAlignment, MainAxisSize, ParentElement, Radius,
    },
    keymap::Keystroke,
    text_layout::TextAlignment,
    AppContext, Element, Entity, ModelHandle, SingletonEntity as _, TypedActionView, View,
    ViewContext,
};

#[derive(Clone, Debug)]
pub enum IntroSlideAction {
    GetStartedClicked,
    SelectPiInstallMethod(usize),
    CopyPiInstallCommand,
    OpenPiInstallGuide,
}

const PI_INSTALL_COMMANDS: [(&str, &str); 5] = [
    ("curl", "curl -fsSL https://pi.dev/install.sh | sh"),
    (
        "PowerShell",
        "powershell -c \"irm https://pi.dev/install.ps1 | iex\"",
    ),
    (
        "npm",
        "npm install -g --ignore-scripts @earendil-works/pi-coding-agent",
    ),
    (
        "pnpm",
        "pnpm add -g --ignore-scripts @earendil-works/pi-coding-agent",
    ),
    (
        "bun",
        "bun add -g --ignore-scripts @earendil-works/pi-coding-agent",
    ),
];
const PI_INSTALL_GUIDE: &str = "https://pi.dev/";

fn pi_install_method_is_disabled(index: usize) -> bool {
    cfg!(target_os = "macos") && index == 1
}

pub struct IntroSlide {
    onboarding_state: ModelHandle<OnboardingStateModel>,
    get_started_button: button::Button,
    install_method_buttons: [button::Button; PI_INSTALL_COMMANDS.len()],
    copy_install_button: button::Button,
    install_guide_button: button::Button,
    selected_install_method: usize,
    shimmering_title_handle: ShimmeringTextStateHandle,
}

impl IntroSlide {
    pub(crate) fn new(onboarding_state: ModelHandle<OnboardingStateModel>) -> Self {
        Self {
            onboarding_state,
            get_started_button: button::Button::default(),
            install_method_buttons: std::array::from_fn(|_| button::Button::default()),
            copy_install_button: button::Button::default(),
            install_guide_button: button::Button::default(),
            selected_install_method: if cfg!(target_os = "windows") { 1 } else { 0 },
            shimmering_title_handle: ShimmeringTextStateHandle::new(),
        }
    }
}

impl Entity for IntroSlide {
    type Event = ();
}

impl View for IntroSlide {
    fn ui_name() -> &'static str {
        "IntroSlide"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let content = self.render_centered_content(appearance);
        let constrained = ConstrainedBox::new(content).with_max_width(520.).finish();
        // Background is rendered by the parent onboarding view (including background images).
        Container::new(Align::new(constrained).finish()).finish()
    }
}

impl IntroSlide {
    fn get_started_clicked(&mut self, ctx: &mut ViewContext<Self>) {
        self.onboarding_state.update(ctx, |model, ctx| {
            model.next(ctx);
        });
    }
}

impl OnboardingSlide for IntroSlide {
    fn on_enter(&mut self, ctx: &mut ViewContext<Self>) {
        self.get_started_clicked(ctx);
    }
}

impl IntroSlide {
    fn render_centered_content(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();

        let logo_fill = internal_colors::fg_overlay_4(theme);
        let logo = ConstrainedBox::new(Icon::WarpLogoLight.to_warpui_icon(logo_fill).finish())
            .with_width(64.)
            .with_height(64.)
            .finish();

        let base_color: ColorU = internal_colors::fg_overlay_4(theme).into();
        let shimmer_color: ColorU = theme.foreground().into();
        let title = ShimmeringTextElement::new(
            localized("onboarding-intention-title", "Welcome to Atlas"),
            appearance.ui_font_family(),
            32.,
            base_color,
            shimmer_color,
            ShimmerConfig::default(),
            self.shimmering_title_handle.clone(),
        )
        .finish();

        let subtitle_color = internal_colors::text_sub(theme, theme.background().into_solid());
        let subtitle = FormattedTextElement::from_str(
            localized(
                "onboarding-intro-subtitle",
                "A local-first terminal and agentic workspace powered by your external Pi installation.",
            ),
            appearance.ui_font_family(),
            16.,
        )
        .with_color(subtitle_color)
        .with_alignment(TextAlignment::Center)
        .with_line_height_ratio(1.0)
        .finish();

        let helper_title = FormattedTextElement::from_str(
            "Install Pi to power Compass",
            appearance.ui_font_family(),
            15.,
        )
        .with_color(theme.foreground().into())
        .finish();
        let helper_copy = FormattedTextElement::from_str(
            "Atlas never bundles or modifies Pi. Install it once, then Atlas will discover the same providers, packages, and sessions you use elsewhere.",
            appearance.ui_font_family(),
            13.,
        )
        .with_color(subtitle_color)
        .with_alignment(TextAlignment::Center)
        .finish();
        let mut method_tabs = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center);
        for (index, (label, _)) in PI_INSTALL_COMMANDS.iter().enumerate() {
            let is_selected = index == self.selected_install_method;
            let is_disabled = pi_install_method_is_disabled(index);
            let method_button = self.install_method_buttons[index].render(
                appearance,
                button::Params {
                    content: button::Content::Label(label.to_uppercase().into()),
                    theme: &button::themes::Naked,
                    options: button::Options {
                        disabled: is_disabled,
                        size: button::Size::Small,
                        on_click: Some(Box::new(move |ctx, _app, _pos| {
                            ctx.dispatch_typed_action(IntroSlideAction::SelectPiInstallMethod(
                                index,
                            ));
                        })),
                        ..button::Options::default(appearance)
                    },
                },
            );
            let mut tab =
                Container::new(ConstrainedBox::new(method_button).with_width(96.).finish());
            if is_selected {
                tab = tab.with_border(Border::bottom(2.).with_border_fill(theme.accent()));
            }
            method_tabs = method_tabs.with_child(tab.finish());
        }

        let (_, selected_command) = PI_INSTALL_COMMANDS[self.selected_install_method];
        let command_text = FormattedTextElement::from_str(
            format!("$  {selected_command}"),
            appearance.ui_font_family(),
            11.,
        )
        .with_color(theme.foreground().into())
        .finish();
        let copy_install_button = self.copy_install_button.render(
            appearance,
            button::Params {
                content: button::Content::Label("Copy".into()),
                theme: &button::themes::Secondary,
                options: button::Options {
                    size: button::Size::Small,
                    on_click: Some(Box::new(|ctx, _app, _pos| {
                        ctx.dispatch_typed_action(IntroSlideAction::CopyPiInstallCommand);
                    })),
                    ..button::Options::default(appearance)
                },
            },
        );
        let command_row = Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(command_text)
                .with_child(copy_install_button)
                .finish(),
        )
        .with_uniform_padding(14.)
        .finish();
        let install_picker = Container::new(
            Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(
                    Container::new(method_tabs.finish())
                        .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                        .finish(),
                )
                .with_child(command_row)
                .finish(),
        )
        .with_background(theme.surface_2())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .finish();
        let install_guide_button = self.install_guide_button.render(
            appearance,
            button::Params {
                content: button::Content::Label("Open official guide".into()),
                theme: &button::themes::Naked,
                options: button::Options {
                    size: button::Size::Small,
                    on_click: Some(Box::new(|ctx, _app, _pos| {
                        ctx.dispatch_typed_action(IntroSlideAction::OpenPiInstallGuide);
                    })),
                    ..button::Options::default(appearance)
                },
            },
        );

        let helper = Container::new(
            Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(helper_title)
                .with_child(Container::new(helper_copy).with_margin_top(8.).finish())
                .with_child(Container::new(install_picker).with_margin_top(16.).finish())
                .with_child(
                    Container::new(install_guide_button)
                        .with_margin_top(10.)
                        .finish(),
                )
                .finish(),
        )
        .with_margin_top(24.)
        .with_uniform_padding(16.)
        .with_background(theme.surface_1())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(10.)))
        .finish();

        let enter = Keystroke::parse("enter").unwrap_or_default();
        let get_started_button = self.get_started_button.render(
            appearance,
            button::Params {
                content: button::Content::Label(
                    localized("onboarding-get-started", "Get started").into(),
                ),
                theme: &button::themes::Primary,
                options: button::Options {
                    keystroke: Some(enter),
                    on_click: Some(Box::new(|ctx, _app, _pos| {
                        ctx.dispatch_typed_action(IntroSlideAction::GetStartedClicked);
                    })),
                    ..button::Options::default(appearance)
                },
            },
        );

        Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(logo)
            .with_child(title)
            .with_child(Container::new(subtitle).with_margin_top(12.).finish())
            .with_child(helper)
            .with_child(
                Container::new(get_started_button)
                    .with_margin_top(24.)
                    .finish(),
            )
            .finish()
    }
}

impl TypedActionView for IntroSlide {
    type Action = IntroSlideAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            IntroSlideAction::GetStartedClicked => {
                self.get_started_clicked(ctx);
            }
            IntroSlideAction::SelectPiInstallMethod(index) => {
                if *index < PI_INSTALL_COMMANDS.len() && !pi_install_method_is_disabled(*index) {
                    self.selected_install_method = *index;
                    ctx.notify();
                }
            }
            IntroSlideAction::CopyPiInstallCommand => {
                let (_, command) = PI_INSTALL_COMMANDS[self.selected_install_method];
                ctx.clipboard()
                    .write(ClipboardContent::plain_text(command.to_owned()));
            }
            IntroSlideAction::OpenPiInstallGuide => ctx.open_url(PI_INSTALL_GUIDE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pi_install_method_is_disabled;

    #[test]
    fn powershell_is_disabled_only_on_macos() {
        assert_eq!(pi_install_method_is_disabled(1), cfg!(target_os = "macos"));
        assert!(!pi_install_method_is_disabled(0));
        assert!(!pi_install_method_is_disabled(2));
    }
}
