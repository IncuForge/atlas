use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use warpui::elements::{
    Border, ChildView, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Expanded, Flex,
    Hoverable, MainAxisAlignment, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::ui_components::{button::ButtonVariant, components::UiComponent};
use warpui::{AppContext, Element, SingletonEntity, ViewContext, ViewHandle};

use crate::appearance::Appearance;
use crate::compass::{CompassCatalogStatus, CompassRuntimeStatus, CompassSessionsModel};
use crate::editor::{EditorView, SingleLineEditorOptions, TextColors, TextOptions};
use crate::ui_components::icons::Icon;
use crate::workspace::WorkspaceAction;

use super::ai_page::{AISettingsPageAction, AISettingsPageView};
use super::settings_page::{render_sub_header_with_description, SettingsWidget};

std::thread_local! {
    static EXPANDED_PROVIDERS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub(super) fn toggle_provider(provider: &str) {
    EXPANDED_PROVIDERS.with(|providers| {
        let mut providers = providers.borrow_mut();
        if !providers.insert(provider.to_owned()) {
            providers.remove(provider);
        }
    });
}

fn is_expanded(provider: &str) -> bool {
    EXPANDED_PROVIDERS.with(|providers| providers.borrow().contains(provider))
}

struct ProviderRow {
    base_url: ViewHandle<EditorView>,
    api_key: ViewHandle<EditorView>,
    toggle: MouseStateHandle,
    save: MouseStateHandle,
    health: MouseStateHandle,
    model_buttons: RefCell<HashMap<String, MouseStateHandle>>,
}

pub(super) struct CompassProvidersWidget {
    rows: HashMap<String, ProviderRow>,
    retry: MouseStateHandle,
    copy_diagnostics: MouseStateHandle,
    custom_provider: ViewHandle<EditorView>,
    custom_api: ViewHandle<EditorView>,
    custom_base_url: ViewHandle<EditorView>,
    custom_api_key: ViewHandle<EditorView>,
    custom_models: ViewHandle<EditorView>,
    custom_save: MouseStateHandle,
}

impl CompassProvidersWidget {
    pub(super) fn new(ctx: &mut ViewContext<AISettingsPageView>) -> Self {
        let providers: Vec<_> = {
            let model = CompassSessionsModel::as_ref(ctx);
            let mut providers = HashMap::<String, String>::new();
            for item in model.catalog() {
                providers
                    .entry(item.provider.clone())
                    .or_insert_with(|| item.base_url.clone().unwrap_or_default());
            }
            providers
                .into_iter()
                .map(|(provider, default_base_url)| {
                    let config = model.provider_config(&provider);
                    (provider, default_base_url, config)
                })
                .collect()
        };
        let mut rows = HashMap::new();
        for (provider, default_base_url, config) in providers {
            let base_url = editor(
                config.base_url.as_deref().unwrap_or_default(),
                if default_base_url.is_empty() {
                    "Default Pi endpoint"
                } else {
                    &default_base_url
                },
                false,
                ctx,
            );
            let api_key = editor(
                "",
                if config.api_key_configured {
                    "API key configured — enter a new key to replace it"
                } else {
                    "API key"
                },
                true,
                ctx,
            );
            rows.insert(
                provider,
                ProviderRow {
                    base_url,
                    api_key,
                    toggle: MouseStateHandle::default(),
                    save: MouseStateHandle::default(),
                    health: MouseStateHandle::default(),
                    model_buttons: RefCell::new(HashMap::new()),
                },
            );
        }
        Self {
            rows,
            retry: MouseStateHandle::default(),
            copy_diagnostics: MouseStateHandle::default(),
            custom_provider: editor("", "my-provider", false, ctx),
            custom_api: editor("openai-completions", "openai-completions", false, ctx),
            custom_base_url: editor("", "https://api.example.com/v1", false, ctx),
            custom_api_key: editor(
                "",
                "API key (optional if Pi login provides auth)",
                true,
                ctx,
            ),
            custom_models: editor("", "model-id, another-model-id", false, ctx),
            custom_save: MouseStateHandle::default(),
        }
    }
}

impl SettingsWidget for CompassProvidersWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "compass pi providers models api key base url endpoint health"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let selected_model = model
            .selected_model()
            .map(|selected| (selected.provider.clone(), selected.id.clone()));
        let mut column = Flex::column();
        column.add_child(render_sub_header_with_description(
            appearance,
            "Pi Providers",
            "Providers and model catalogs come from the installed Pi agent. Atlas writes endpoint overrides and credentials to Pi's own configuration files.",
        ));
        column.add_child(render_runtime_status(model, appearance));
        column.add_child(self.render_custom_provider(appearance));

        match model.catalog_status() {
            CompassCatalogStatus::NotLoaded | CompassCatalogStatus::Loading => {
                column.add_child(muted("Loading Pi's provider catalog…", appearance));
            }
            CompassCatalogStatus::Failed => {
                column.add_child(render_catalog_failure(
                    model,
                    self.retry.clone(),
                    self.copy_diagnostics.clone(),
                    appearance,
                ));
            }
            CompassCatalogStatus::Ready => {
                if let Some(warning) = model.catalog_warning() {
                    column.add_child(
                        Container::new(
                            Flex::column()
                                .with_child(body("Provider catalog is incomplete", appearance))
                                .with_child(muted(warning, appearance))
                                .finish(),
                        )
                        .with_margin_bottom(12.)
                        .with_uniform_padding(10.)
                        .with_background(appearance.theme().surface_1())
                        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                        .finish(),
                    );
                }
                let mut providers = BTreeMap::<&str, Vec<_>>::new();
                for item in model.catalog() {
                    providers.entry(&item.provider).or_default().push(item);
                }
                let mut providers: Vec<_> = providers.into_iter().collect();
                providers.sort_by_key(|(provider, models)| {
                    (
                        !models
                            .iter()
                            .any(|item| model.is_model_available(&item.provider, &item.id)),
                        provider.to_string(),
                    )
                });
                let active_provider_count = providers
                    .iter()
                    .filter(|(_, models)| {
                        models
                            .iter()
                            .any(|item| model.is_model_available(&item.provider, &item.id))
                    })
                    .count();
                let active_model_count = model
                    .catalog()
                    .iter()
                    .filter(|item| model.is_model_available(&item.provider, &item.id))
                    .count();
                column.add_child(
                    Container::new(muted(
                        format!(
                            "{} providers  ·  {} connected  ·  {} active models",
                            providers.len(),
                            active_provider_count,
                            active_model_count
                        ),
                        appearance,
                    ))
                    .with_margin_top(8.)
                    .with_margin_bottom(14.)
                    .finish(),
                );
                for (provider, mut models) in providers {
                    models.sort_by(|left, right| left.name.cmp(&right.name));
                    let Some(row) = self.rows.get(provider) else {
                        continue;
                    };
                    let configured = models
                        .iter()
                        .any(|item| model.is_model_available(&item.provider, &item.id));
                    column.add_child(render_provider_summary(
                        provider,
                        models.len(),
                        configured,
                        subscription_plan(provider).or_else(|| {
                            (provider == "anthropic"
                                && model.provider_config(provider).oauth_configured)
                                .then_some("Claude Pro or Max")
                        }),
                        is_expanded(provider),
                        row.toggle.clone(),
                        appearance,
                    ));
                    if is_expanded(provider) {
                        column.add_child(render_provider(
                            provider,
                            &models,
                            row,
                            selected_model.as_ref(),
                            model,
                            appearance,
                        ));
                    }
                }
            }
        }
        column.finish()
    }
}

impl CompassProvidersWidget {
    fn render_custom_provider(&self, appearance: &Appearance) -> Box<dyn Element> {
        let provider = self.custom_provider.clone();
        let api = self.custom_api.clone();
        let base_url = self.custom_base_url.clone();
        let api_key = self.custom_api_key.clone();
        let models = self.custom_models.clone();
        let save = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, self.custom_save.clone())
            .with_centered_text_label("Add custom provider".to_owned())
            .build()
            .on_click(move |ctx, app, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::SavePiCustomProvider {
                    provider: provider.as_ref(app).buffer_text(app),
                    api: api.as_ref(app).buffer_text(app),
                    base_url: base_url.as_ref(app).buffer_text(app),
                    api_key: api_key.as_ref(app).buffer_text(app),
                    model_ids: models
                        .as_ref(app)
                        .buffer_text(app)
                        .split(',')
                        .map(str::trim)
                        .filter(|model| !model.is_empty())
                        .map(str::to_owned)
                        .collect(),
                });
            })
            .finish();
        Container::new(
            Flex::column()
                .with_child(body("Custom provider", appearance))
                .with_child(muted(
                    "Adds a provider directly to Pi's models.json. Atlas preserves other providers and Pi remains the model registry.",
                    appearance,
                ))
                .with_child(label("Provider ID", appearance))
                .with_child(ChildView::new(&self.custom_provider).finish())
                .with_child(label("Pi API type", appearance))
                .with_child(ChildView::new(&self.custom_api).finish())
                .with_child(muted(
                    "Supported: openai-completions, openai-responses, anthropic-messages, google-generative-ai",
                    appearance,
                ))
                .with_child(label("Base URL", appearance))
                .with_child(ChildView::new(&self.custom_base_url).finish())
                .with_child(label("API key", appearance))
                .with_child(ChildView::new(&self.custom_api_key).finish())
                .with_child(label("Model IDs, comma separated", appearance))
                .with_child(ChildView::new(&self.custom_models).finish())
                .with_child(
                    Container::new(
                        Flex::row()
                            .with_main_axis_alignment(MainAxisAlignment::End)
                            .with_child(save)
                            .finish(),
                    )
                    .with_margin_top(12.)
                    .finish(),
                )
                .finish(),
        )
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(14.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_bottom(14.)
        .finish()
    }
}

fn render_runtime_status(
    model: &CompassSessionsModel,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let (title, detail) = match model.runtime_status() {
        Some(CompassRuntimeStatus::Ready(probe)) => (
            format!("Pi ready · {}", probe.version.display),
            format!("Using {}", probe.binary.display()),
        ),
        Some(CompassRuntimeStatus::NewerUntested(probe)) => (
            format!(
                "Pi {} is newer than Atlas has tested",
                probe.version.display
            ),
            format!("Using {}", probe.binary.display()),
        ),
        Some(CompassRuntimeStatus::UpgradeRequired(probe)) => (
            format!("Pi {} needs an update", probe.version.display),
            "Update Pi, then use Retry to reload its catalog.".to_owned(),
        ),
        Some(CompassRuntimeStatus::Unavailable(error)) => (
            "Pi is not ready".to_owned(),
            format!("{error} Set ATLAS_PI_BINARY if Pi is not on your PATH."),
        ),
        None if model.runtime_checking() => (
            "Checking Pi…".to_owned(),
            "Atlas is verifying the local Pi installation.".to_owned(),
        ),
        None => (
            "Pi status unavailable".to_owned(),
            "Use Retry to check the local Pi installation.".to_owned(),
        ),
    };
    Container::new(
        Flex::column()
            .with_child(body(title, appearance))
            .with_child(muted(detail, appearance))
            .finish(),
    )
    .with_margin_top(10.)
    .with_margin_bottom(14.)
    .with_uniform_padding(10.)
    .with_background(appearance.theme().surface_1())
    .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
    .finish()
}

fn render_catalog_failure(
    model: &CompassSessionsModel,
    retry_state: MouseStateHandle,
    copy_state: MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let error = model
        .catalog_error()
        .unwrap_or("Pi's provider catalog could not be loaded")
        .to_owned();
    let diagnostics = format!(
        "Atlas Pi provider diagnostics\nCatalog error: {error}\nRuntime: {}",
        runtime_diagnostic(model.runtime_status())
    );
    let retry = appearance
        .ui_builder()
        .button(ButtonVariant::Accent, retry_state)
        .with_centered_text_label("Retry".to_owned())
        .build()
        .on_click(|ctx, _, _| {
            ctx.dispatch_typed_action(AISettingsPageAction::RetryPiProviderCatalog);
        })
        .finish();
    let copy = appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, copy_state)
        .with_centered_text_label("Copy diagnostics".to_owned())
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(WorkspaceAction::CopyTextToClipboard(diagnostics.clone()));
        })
        .finish();
    Container::new(
        Flex::column()
            .with_child(body("Could not load Pi providers", appearance))
            .with_child(muted(error, appearance))
            .with_child(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(copy)
                    .with_child(Container::new(retry).with_margin_left(8.).finish())
                    .finish(),
            )
            .finish(),
    )
    .with_uniform_padding(12.)
    .with_background(appearance.theme().surface_1())
    .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
    .finish()
}

fn runtime_diagnostic(status: Option<&CompassRuntimeStatus>) -> String {
    match status {
        Some(CompassRuntimeStatus::Ready(probe)) => {
            format!(
                "ready: {} ({})",
                probe.version.display,
                probe.binary.display()
            )
        }
        Some(CompassRuntimeStatus::NewerUntested(probe)) => {
            format!(
                "newer, untested: {} ({})",
                probe.version.display,
                probe.binary.display()
            )
        }
        Some(CompassRuntimeStatus::UpgradeRequired(probe)) => {
            format!(
                "update required: {} ({})",
                probe.version.display,
                probe.binary.display()
            )
        }
        Some(CompassRuntimeStatus::Unavailable(error)) => format!("unavailable: {error}"),
        None => "not checked".to_owned(),
    }
}

fn render_provider_summary(
    provider: &str,
    model_count: usize,
    configured: bool,
    subscription: Option<&str>,
    expanded: bool,
    mouse_state: MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let provider_id = provider.to_owned();
    let provider_name = provider_display_name(provider);
    let status_label = if configured {
        if subscription.is_some() {
            "Subscription connected"
        } else {
            "Connected"
        }
    } else if subscription.is_some() {
        "Sign in with Pi"
    } else {
        "Needs setup"
    }
    .to_owned();
    let model_label = format!(
        "{}  ·  {} {}",
        provider,
        model_count,
        if model_count == 1 { "model" } else { "models" }
    );
    let theme = appearance.theme();
    let hoverable = Hoverable::new(mouse_state, move |state| {
        let icon_color = if configured {
            theme.accent()
        } else {
            theme.disabled_ui_text_color()
        };
        let icon = ConstrainedBox::new(Icon::Cloud.to_warpui_icon(icon_color).finish())
            .with_width(18.)
            .with_height(18.)
            .finish();
        let status = Container::new(
            Text::new_inline(
                status_label.clone(),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(icon_color.into())
            .finish(),
        )
        .with_horizontal_padding(8.)
        .with_vertical_padding(4.)
        .with_background(theme.surface_3())
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(12.)))
        .finish();
        let chevron = ConstrainedBox::new(
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
            .to_warpui_icon(theme.disabled_ui_text_color())
            .finish(),
        )
        .with_width(16.)
        .with_height(16.)
        .finish();
        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(
                    Container::new(icon)
                        .with_uniform_padding(8.)
                        .with_background(theme.surface_3())
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                        .with_margin_right(10.)
                        .finish(),
                )
                .with_child(
                    Expanded::new(
                        1.,
                        Flex::column()
                            .with_child(body(provider_name.clone(), appearance))
                            .with_child(muted(model_label.clone(), appearance))
                            .finish(),
                    )
                    .finish(),
                )
                .with_child(status)
                .with_child(Container::new(chevron).with_margin_left(10.).finish())
                .finish(),
        )
        .with_uniform_padding(10.)
        .with_background(if state.is_hovered() || state.is_clicked() {
            theme.surface_2()
        } else {
            theme.surface_1()
        })
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_bottom(8.)
        .finish()
    })
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(AISettingsPageAction::TogglePiProvider(provider_id.clone()));
    });
    hoverable.finish()
}

fn provider_display_name(provider: &str) -> String {
    provider
        .split('-')
        .map(|word| match word {
            "ai" => "AI".to_owned(),
            "openai" => "OpenAI".to_owned(),
            "xai" => "xAI".to_owned(),
            "zai" => "Z.AI".to_owned(),
            "github" => "GitHub".to_owned(),
            "lmstudio" => "LM Studio".to_owned(),
            "opencode" => "OpenCode".to_owned(),
            "openrouter" => "OpenRouter".to_owned(),
            "deepseek" => "DeepSeek".to_owned(),
            "huggingface" => "Hugging Face".to_owned(),
            "cloudflare" => "Cloudflare".to_owned(),
            "cn" => "China".to_owned(),
            "ams" => "Amsterdam".to_owned(),
            "sgp" => "Singapore".to_owned(),
            word => {
                let mut characters = word.chars();
                characters
                    .next()
                    .map(|first| first.to_uppercase().collect::<String>() + characters.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn subscription_plan(provider: &str) -> Option<&'static str> {
    match provider {
        "openai-codex" => Some("ChatGPT Plus or Pro"),
        "github-copilot" => Some("GitHub Copilot"),
        _ => None,
    }
}

fn render_provider(
    provider: &str,
    models: &[&compass_core::CompassModelInfo],
    row: &ProviderRow,
    selected_model: Option<&(String, String)>,
    model: &CompassSessionsModel,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let base_url = row.base_url.clone();
    let api_key = row.api_key.clone();
    let provider_for_save = provider.to_owned();
    let save = appearance
        .ui_builder()
        .button(ButtonVariant::Accent, row.save.clone())
        .with_centered_text_label("Save".to_owned())
        .build()
        .on_click(move |ctx, app, _| {
            ctx.dispatch_typed_action(AISettingsPageAction::SavePiProvider {
                provider: provider_for_save.clone(),
                base_url: base_url.as_ref(app).buffer_text(app),
                api_key: api_key.as_ref(app).buffer_text(app),
            });
        })
        .finish();
    let first_model = models
        .first()
        .map(|model| model.id.clone())
        .unwrap_or_default();
    let health = appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, row.health.clone())
        .with_centered_text_label(if subscription_plan(provider).is_some() {
            "Check connection".to_owned()
        } else {
            "API health".to_owned()
        })
        .build()
        .on_click({
            let provider = provider.to_owned();
            move |ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::CheckPiProviderHealth {
                    provider: provider.clone(),
                    model_id: first_model.clone(),
                });
            }
        })
        .finish();

    let mut content = if let Some(plan) = subscription_plan(provider) {
        Flex::column()
            .with_child(body("Subscription authentication", appearance))
            .with_child(muted(
                if model.provider_config(provider).oauth_configured {
                    format!(
                        "Connected through {plan} OAuth. Pi owns and refreshes the credentials; Atlas only reads the connection state."
                    )
                } else {
                    format!(
                        "This is not an API-key provider. Open Pi in a terminal, run /login, and choose {plan}; Atlas will pick up the OAuth session."
                    )
                },
                appearance,
            ))
            .with_child(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(health)
                    .finish(),
            )
    } else {
        let mut connection = Flex::column()
            .with_child(body("Connection settings", appearance))
            .with_child(muted(
                "Leave the endpoint empty to use Pi's default. API keys are stored in Pi's auth.json.",
                appearance,
            ));
        if provider == "anthropic" {
            connection.add_child(muted(
                "Anthropic also supports Claude Pro/Max OAuth through Pi's /login; subscription usage may be billed as extra usage by Anthropic.",
                appearance,
            ));
        }
        connection
            .with_child(label("Base URL override", appearance))
            .with_child(ChildView::new(&row.base_url).finish())
            .with_child(label("API key", appearance))
            .with_child(ChildView::new(&row.api_key).finish())
            .with_child(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(health)
                    .with_child(Container::new(save).with_margin_left(8.).finish())
                    .finish(),
            )
    };
    if let Some(message) = model.provider_message(provider) {
        content.add_child(muted(message, appearance));
    }
    let active_models = models
        .iter()
        .filter(|item| model.is_model_available(&item.provider, &item.id))
        .count();
    content.add_child(
        Container::new(body(
            format!(
                "Model catalog  ·  {active_models} active of {}",
                models.len()
            ),
            appearance,
        ))
        .with_border(Border::top(1.).with_border_fill(appearance.theme().outline()))
        .with_padding_top(14.)
        .with_margin_top(14.)
        .with_margin_bottom(8.)
        .finish(),
    );
    for item in models {
        let available = model.is_model_available(&item.provider, &item.id);
        let selected = selected_model
            .is_some_and(|(selected_provider, id)| selected_provider == provider && id == &item.id);
        let key = format!("{provider}/{}", item.id);
        let state = row
            .model_buttons
            .borrow_mut()
            .entry(key)
            .or_default()
            .clone();
        let mut button = appearance
            .ui_builder()
            .button(
                if selected {
                    ButtonVariant::Accent
                } else {
                    ButtonVariant::Secondary
                },
                state,
            )
            .with_centered_text_label(if selected { "Selected" } else { "Use model" }.to_owned());
        if !available {
            button = button.disabled();
        }
        let action = AISettingsPageAction::SetCompassDefaultModel {
            provider: item.provider.clone(),
            model_id: item.id.clone(),
        };
        let details = format!(
            "{} · {} · {}{}",
            item.id,
            item.api,
            if available {
                "active"
            } else {
                "requires credentials"
            },
            item.context_window
                .map(|value| format!(" · {value} context"))
                .unwrap_or_default(),
        );
        content.add_child(
            Container::new(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(&item.name, appearance))
                                .with_child(muted(details, appearance))
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(
                        button
                            .build()
                            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                            .finish(),
                    )
                    .finish(),
            )
            .with_background(appearance.theme().surface_2())
            .with_uniform_padding(8.)
            .with_margin_bottom(4.)
            .finish(),
        );
    }
    Container::new(content.finish())
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(14.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_bottom(12.)
        .finish()
}

fn editor(
    initial: &str,
    placeholder: &str,
    password: bool,
    ctx: &mut ViewContext<AISettingsPageView>,
) -> ViewHandle<EditorView> {
    let initial = initial.to_owned();
    let placeholder = placeholder.to_owned();
    ctx.add_typed_action_view(move |ctx| {
        let appearance = Appearance::handle(ctx).as_ref(ctx);
        let mut editor = EditorView::single_line(
            SingleLineEditorOptions {
                is_password: password,
                clear_selections_on_blur: true,
                text: TextOptions {
                    font_size_override: Some(appearance.ui_font_size()),
                    font_family_override: Some(appearance.monospace_font_family()),
                    text_colors_override: Some(TextColors {
                        default_color: appearance.theme().active_ui_text_color(),
                        disabled_color: appearance.theme().disabled_ui_text_color(),
                        hint_color: appearance.theme().disabled_ui_text_color(),
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            ctx,
        );
        editor.set_placeholder_text(placeholder, ctx);
        if !initial.is_empty() {
            editor.set_buffer_text(&initial, ctx);
        }
        editor
    })
}

fn label(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(body(message, appearance))
        .with_margin_top(10.)
        .with_margin_bottom(3.)
        .finish()
}

fn body(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Text::new(
        message.into(),
        appearance.ui_font_family(),
        appearance.ui_font_size(),
    )
    .soft_wrap(true)
    .with_color(appearance.theme().active_ui_text_color().into())
    .finish()
}

fn muted(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Text::new(
        message.into(),
        appearance.ui_font_family(),
        appearance.ui_font_size(),
    )
    .soft_wrap(true)
    .with_color(appearance.theme().nonactive_ui_text_color().into())
    .finish()
}

#[cfg(test)]
mod tests {
    use super::subscription_plan;

    #[test]
    fn only_oauth_only_providers_hide_the_api_key_form() {
        assert_eq!(
            subscription_plan("openai-codex"),
            Some("ChatGPT Plus or Pro")
        );
        assert_eq!(subscription_plan("github-copilot"), Some("GitHub Copilot"));
        assert_eq!(subscription_plan("anthropic"), None);
        assert_eq!(subscription_plan("openai"), None);
    }
}
