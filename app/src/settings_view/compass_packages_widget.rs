use std::cell::RefCell;
use std::collections::HashMap;

use warpui::elements::{
    Border, ChildView, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Expanded, Flex,
    MainAxisAlignment, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;
use warpui::{AppContext, Element, SingletonEntity, ViewContext, ViewHandle};

use crate::appearance::Appearance;
use crate::compass::CompassSessionsModel;
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::ui_components::icons::Icon;

use super::ai_page::{AISettingsPageAction, AISettingsPageView};
use super::settings_page::{
    render_sub_header_with_description, render_sub_sub_header, SettingsWidget,
};

const PI_PACKAGES_URL: &str = "https://pi.dev/packages";

// Spacing scale for the Compass settings pages. Sibling settings code names its spacing
// (`agent_providers_widget::FIELD_LABEL_MARGIN_TOP`, `ai_page::PER_AGENT_SECTION_MARGIN_TOP`)
// rather than repeating literals. These pages had accumulated three different top margins for the
// same card role, which is what made the density read as uneven next to the native pages.
/// Gap between a label and the control it describes.
const SPACE_TIGHT: f32 = 4.;
/// Gap between stacked controls inside one card.
const SPACE_INLINE: f32 = 8.;
/// Gap above every card, whatever its variant.
const CARD_GAP: f32 = 12.;
/// Inner padding shared by all cards.
const CARD_PADDING: f32 = 14.;
/// Corner radius shared by all cards.
const CARD_RADIUS: f32 = 8.;
/// Space above a section heading, separating it from the section before it.
const SECTION_MARGIN_TOP: f32 = 20.;
/// Space below a section heading, before its first card.
const SECTION_MARGIN_BOTTOM: f32 = 8.;

fn search_editor(
    placeholder: &str,
    password: bool,
    ctx: &mut ViewContext<AISettingsPageView>,
) -> ViewHandle<EditorView> {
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
        editor
    })
}

pub(super) struct CompassSessionsWidget {
    resume_buttons: RefCell<HashMap<String, MouseStateHandle>>,
    delete_buttons: RefCell<HashMap<String, MouseStateHandle>>,
    refresh_buttons: RefCell<HashMap<String, MouseStateHandle>>,
    fork_buttons: RefCell<HashMap<String, MouseStateHandle>>,
}

impl CompassSessionsWidget {
    pub(super) fn new() -> Self {
        Self {
            resume_buttons: RefCell::new(HashMap::new()),
            delete_buttons: RefCell::new(HashMap::new()),
            refresh_buttons: RefCell::new(HashMap::new()),
            fork_buttons: RefCell::new(HashMap::new()),
        }
    }

    fn resume_button(&self, session_id: &str) -> MouseStateHandle {
        self.resume_buttons
            .borrow_mut()
            .entry(session_id.to_owned())
            .or_default()
            .clone()
    }

    fn delete_button(&self, session_id: &str) -> MouseStateHandle {
        self.delete_buttons
            .borrow_mut()
            .entry(session_id.to_owned())
            .or_default()
            .clone()
    }

    fn refresh_button(&self, session_id: &str) -> MouseStateHandle {
        self.refresh_buttons
            .borrow_mut()
            .entry(session_id.to_owned())
            .or_default()
            .clone()
    }

    fn fork_button(&self, entry_id: &str) -> MouseStateHandle {
        self.fork_buttons
            .borrow_mut()
            .entry(entry_id.to_owned())
            .or_default()
            .clone()
    }
}

impl SettingsWidget for CompassSessionsWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "pi sessions resume restore delete history workspace conversation"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let mut column = Flex::column();
        column.add_child(render_sub_header_with_description(
            appearance,
            "Pi Sessions",
            "Resume sessions created by Pi in any terminal, or permanently delete their shared Pi session files. A permanent deletion affects every terminal using this Pi installation.",
        ));

        let live_sessions = model.live_sessions();
        if !live_sessions.is_empty() {
            column.add_child(render_sub_sub_header(
                appearance,
                "Current Compass sessions",
                None,
            ));
        }
        for live in live_sessions {
            let conversation_id = live.conversation_id;
            let key = conversation_id.to_string();
            let title = live
                .state
                .rpc_state
                .as_ref()
                .and_then(|state| state.session_name.as_deref())
                .unwrap_or("Active Pi session")
                .to_owned();
            let model_name = live
                .state
                .rpc_state
                .as_ref()
                .and_then(|state| state.model.as_ref())
                .map(|model| format!("{}/{}", model.provider, model.id))
                .unwrap_or_else(|| "No model selected".to_owned());
            let context = live
                .state
                .session_stats
                .as_ref()
                .and_then(|stats| stats.context_usage.as_ref())
                .map(|usage| {
                    let percent = usage.percent.unwrap_or_default();
                    let tokens = usage.tokens.unwrap_or_default();
                    format!(
                        "Context: {tokens} / {} tokens ({percent:.0}%)",
                        usage.context_window
                    )
                })
                .unwrap_or_else(|| "Context: waiting for Pi".to_owned());
            let activity = if live.state.is_compacting {
                "Compacting context".to_owned()
            } else if !live.state.follow_up_queue.is_empty()
                || !live.state.steering_queue.is_empty()
            {
                format!(
                    "Queued: {} steering, {} follow-up",
                    live.state.steering_queue.len(),
                    live.state.follow_up_queue.len()
                )
            } else {
                format!("Status: {:?}", live.state.status)
            };
            let mut details = Flex::column()
                .with_child(body(title, appearance))
                .with_child(
                    Container::new(muted(
                        live.working_directory.display().to_string(),
                        appearance,
                    ))
                    .with_margin_top(4.)
                    .finish(),
                )
                .with_child(
                    Container::new(muted(model_name, appearance))
                        .with_margin_top(4.)
                        .finish(),
                )
                .with_child(
                    Container::new(muted(format!("{context}  ·  {activity}"), appearance))
                        .with_margin_top(4.)
                        .finish(),
                );

            if let Some(tree) = &live.state.session_tree {
                details.add_child(
                    Container::new(muted(
                        format!(
                            "Session tree: {} entries  ·  leaf {}",
                            session_tree_entry_count(tree),
                            tree.get("leafId")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("none")
                        ),
                        appearance,
                    ))
                    .with_margin_top(4.)
                    .finish(),
                );
            }

            for (entry_id, text) in live.state.fork_messages.iter().take(8) {
                let fork_conversation_id = conversation_id;
                let fork_entry_id = entry_id.clone();
                details.add_child(
                    Container::new(
                        Flex::row()
                            .with_cross_axis_alignment(CrossAxisAlignment::Center)
                            .with_child(
                                Expanded::new(1., muted(truncate_text(text, 72), appearance))
                                    .finish(),
                            )
                            .with_child(
                                appearance
                                    .ui_builder()
                                    .button(ButtonVariant::Outlined, self.fork_button(entry_id))
                                    .with_centered_text_label("Fork here".to_owned())
                                    .build()
                                    .on_click(move |ctx, _, _| {
                                        ctx.dispatch_typed_action(
                                            AISettingsPageAction::ForkPiSession {
                                                conversation_id: fork_conversation_id,
                                                entry_id: fork_entry_id.clone(),
                                            },
                                        );
                                    })
                                    .finish(),
                            )
                            .finish(),
                    )
                    .with_margin_top(8.)
                    .finish(),
                );
            }

            let refresh_conversation_id = conversation_id;
            column.add_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(icon_tile(Icon::History, appearance))
                    .with_child(Expanded::new(1., details.finish()).finish())
                    .with_child(
                        appearance
                            .ui_builder()
                            .button(ButtonVariant::Secondary, self.refresh_button(&key))
                            .with_centered_text_label("Refresh tree".to_owned())
                            .build()
                            .on_click(move |ctx, _, _| {
                                ctx.dispatch_typed_action(AISettingsPageAction::RefreshPiSession(
                                    refresh_conversation_id,
                                ));
                            })
                            .finish(),
                    )
                    .finish(),
                appearance,
            ));
        }

        if model.stored_sessions_loading() && model.stored_sessions().is_empty() {
            column.add_child(status_card(
                Icon::Loading,
                "Loading Pi sessions",
                "Reading Pi's session index…",
                true,
                appearance,
            ));
        } else if let Some(error) = model.stored_sessions_error() {
            column.add_child(status_card(
                Icon::AlertCircle,
                "Could not read Pi sessions",
                error,
                false,
                appearance,
            ));
        } else if model.stored_sessions().is_empty() {
            column.add_child(status_card(
                Icon::History,
                "No saved sessions",
                "Pi sessions will appear here after they are saved.",
                false,
                appearance,
            ));
        }

        for session in model.stored_sessions() {
            let can_resume = session.path.is_file() && session.working_directory.is_dir();
            let resume_session_file = session.path.clone();
            let delete_session_file = session.path.clone();
            let session_id = session.id.clone();
            let delete_session_name = session
                .name
                .clone()
                .unwrap_or_else(|| truncate_text(&session.first_message, 60));
            let working_directory = session.working_directory.clone();
            let mut button = appearance
                .ui_builder()
                .button(ButtonVariant::Secondary, self.resume_button(&session.id))
                .with_centered_text_label(if can_resume {
                    "Resume in Compass".to_owned()
                } else {
                    "Workspace missing".to_owned()
                });
            if !can_resume {
                button = button.disabled();
            }

            let title = session.name.as_deref().unwrap_or(&session.first_message);
            column.add_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(icon_tile(Icon::History, appearance))
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(truncate_text(title, 90), appearance))
                                .with_child(muted(
                                    session.working_directory.display().to_string(),
                                    appearance,
                                ))
                                .with_child(
                                    Container::new(muted(
                                        format!(
                                            "{} messages  ·  {}  ·  {}",
                                            session.message_count,
                                            relative_time(session.modified),
                                            truncate_text(&session.id, 12)
                                        ),
                                        appearance,
                                    ))
                                    .with_margin_top(4.)
                                    .finish(),
                                )
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(
                        Flex::row()
                            .with_child(
                                button
                                    .build()
                                    .on_click(move |ctx, _, _| {
                                        ctx.dispatch_typed_action(
                                            AISettingsPageAction::ResumePiSession {
                                                session_file: resume_session_file.clone(),
                                                session_id: session_id.clone(),
                                                working_directory: working_directory.clone(),
                                            },
                                        );
                                    })
                                    .finish(),
                            )
                            .with_child(
                                Container::new(
                                    appearance
                                        .ui_builder()
                                        .button(
                                            ButtonVariant::Outlined,
                                            self.delete_button(&session.id),
                                        )
                                        .with_centered_text_label("Delete permanently".to_owned())
                                        .build()
                                        .on_click(move |ctx, _, _| {
                                            ctx.dispatch_typed_action(
                                                AISettingsPageAction::ConfirmDeletePiSession {
                                                    session_file: delete_session_file.clone(),
                                                    session_name: delete_session_name.clone(),
                                                },
                                            );
                                        })
                                        .finish(),
                                )
                                .with_margin_left(8.)
                                .finish(),
                            )
                            .finish(),
                    )
                    .finish(),
                appearance,
            ));
        }
        column.finish()
    }
}

pub(super) struct CompassPackagesWidget {
    marketplace_button: RefCell<MouseStateHandle>,
    install_buttons: RefCell<HashMap<String, MouseStateHandle>>,
    search_editor: ViewHandle<EditorView>,
}

impl CompassPackagesWidget {
    pub(super) fn new(ctx: &mut ViewContext<AISettingsPageView>) -> Self {
        let search_editor = search_editor(
            "Search packages by name, description, author, or type",
            false,
            ctx,
        );
        ctx.subscribe_to_view(&search_editor, |_, editor, event, ctx| match event {
            EditorEvent::Edited(_) => ctx.notify(),
            EditorEvent::Enter => {
                let query = editor.as_ref(ctx).buffer_text(ctx);
                CompassSessionsModel::handle(ctx)
                    .update(ctx, |model, ctx| model.search_package_catalog(query, ctx));
            }
            _ => {}
        });
        Self {
            marketplace_button: RefCell::new(MouseStateHandle::default()),
            install_buttons: RefCell::new(HashMap::new()),
            search_editor,
        }
    }

    fn install_button(&self, source: &str) -> MouseStateHandle {
        self.install_buttons
            .borrow_mut()
            .entry(source.to_owned())
            .or_default()
            .clone()
    }
}

impl SettingsWidget for CompassPackagesWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "pi packages marketplace extensions themes prompts npm install popular curated"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let query = self
            .search_editor
            .as_ref(app)
            .buffer_text(app)
            .trim()
            .to_lowercase();
        let packages = model
            .package_catalog()
            .iter()
            .filter(|package| {
                query.is_empty()
                    || package.name.to_lowercase().contains(&query)
                    || package.description.to_lowercase().contains(&query)
                    || package.author.to_lowercase().contains(&query)
                    || package.package_type.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        let marketplace_button = appearance
            .ui_builder()
            .button(
                ButtonVariant::Accent,
                self.marketplace_button.borrow().clone(),
            )
            .with_centered_text_label("Browse marketplace".to_owned())
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::OpenUrl(
                    PI_PACKAGES_URL.to_owned(),
                ));
            })
            .finish();
        let mut column = Flex::column()
            .with_child(render_sub_header_with_description(
                appearance,
                "Pi Packages",
                "Install extensions, skills, prompt templates, and themes with Pi. Compass never maintains a second package registry.",
            ))
            .with_child(feature_card(
                Icon::PackageCheck,
                "Pi package marketplace",
                "Extensions, skills, prompts and themes are installed and updated by Pi.",
                Some(marketplace_button),
                appearance,
            ))
            .with_child(section_title("Live package catalog", appearance))
            .with_child(muted(
                if query.is_empty() {
                    format!(
                        "Showing Pi's first {} of {} packages in the site's Most downloads order. Type to filter these results, or press Enter to search the full pi.dev catalog. Review source before installing: extensions execute with your user permissions.",
                        model.package_catalog().len(),
                        model
                            .package_catalog_total()
                            .map(|total| total.to_string())
                            .unwrap_or_else(|| "…".to_owned())
                    )
                } else {
                    format!(
                        "Showing {} matching packages from the loaded pi.dev results. Press Enter to search the full catalog for this term.",
                        packages.len()
                    )
                },
                appearance,
            ))
            // Inputs on this page sit inside a card rather than directly on the page background,
            // so the search field gets the same treatment as the search and MCP forms below.
            .with_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Container::new(
                            Icon::Search
                                .to_warpui_icon(appearance.theme().disabled_ui_text_color())
                                .finish(),
                        )
                        .with_margin_right(10.)
                        .finish(),
                    )
                    .with_child(
                        Expanded::new(1., ChildView::new(&self.search_editor).finish()).finish(),
                    )
                    .finish(),
                appearance,
            ));

        if model.package_catalog_loading() && model.package_catalog().is_empty() {
            column.add_child(status_card(
                Icon::Loading,
                "Loading pi.dev",
                "Fetching the current package catalog…",
                true,
                appearance,
            ));
        } else if let Some(error) = model.package_catalog_error() {
            column.add_child(status_card(
                Icon::AlertCircle,
                "Could not load pi.dev",
                error,
                false,
                appearance,
            ));
        }

        if !query.is_empty() && packages.is_empty() && !model.package_catalog_loading() {
            column.add_child(status_card(
                Icon::Search,
                "No matching packages",
                "Try a package name, author, capability, or contribution type.",
                false,
                appearance,
            ));
        }

        for package in packages {
            let source = format!("npm:{}", package.name);
            let mut install_button = appearance
                .ui_builder()
                .button(ButtonVariant::Secondary, self.install_button(&source))
                .with_centered_text_label("Install with Pi".to_owned());
            if model.package_installing() {
                install_button = install_button.disabled();
            }
            column.add_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(icon_tile(Icon::PackageCheck, appearance))
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(&package.name, appearance))
                                .with_child(
                                    Container::new(muted(&package.description, appearance))
                                        .with_margin_top(4.)
                                        .finish(),
                                )
                                .with_child(
                                    Container::new(muted(
                                        format!(
                                            "{}  ·  {}  ·  {}  ·  {}",
                                            package.package_type,
                                            package.author,
                                            package.downloads,
                                            package.age
                                        ),
                                        appearance,
                                    ))
                                    .with_margin_top(4.)
                                    .finish(),
                                )
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(
                        Container::new(
                            install_button
                                .build()
                                .on_click(move |ctx, _, _| {
                                    ctx.dispatch_typed_action(
                                        AISettingsPageAction::InstallPiPackage(source.clone()),
                                    );
                                })
                                .finish(),
                        )
                        .with_margin_left(18.)
                        .finish(),
                    )
                    .finish(),
                appearance,
            ));
        }

        if let Some(message) = model.package_message() {
            column.add_child(section_title(message, appearance));
        }
        column.add_child(section_title("Loaded in Compass", appearance));
        if let Some(error) = model.commands_error() {
            column.add_child(status_card(
                Icon::AlertCircle,
                "Could not read packages",
                error,
                false,
                appearance,
            ));
        } else if model.commands().is_empty() {
            column.add_child(status_card(
                Icon::PackageCheck,
                "No contributions loaded",
                "Install a package to add commands, skills, prompts, or themes.",
                false,
                appearance,
            ));
        } else {
            column.add_child(status_card(
                Icon::CheckCircleBroken,
                "Packages are active",
                format!(
                    "Pi reported {} commands and skills.",
                    model.commands().len()
                ),
                true,
                appearance,
            ));
        }
        column.finish()
    }
}

pub(super) struct CompassWebSearchWidget {
    install_button: RefCell<MouseStateHandle>,
    docs_button: RefCell<MouseStateHandle>,
    rows: HashMap<String, SearchBackendRow>,
}

struct SearchBackendRow {
    credential: Option<ViewHandle<EditorView>>,
    save: MouseStateHandle,
}

struct SearchBackend {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    credential_field: Option<&'static str>,
    credential_label: Option<&'static str>,
}

const SEARCH_BACKENDS: &[SearchBackend] = &[
    SearchBackend {
        id: "duckduckgo",
        name: "DuckDuckGo",
        description: "Keyless and rate-limited; requires Python and the ddgs package.",
        credential_field: None,
        credential_label: None,
    },
    SearchBackend {
        id: "jina",
        name: "Jina AI",
        description: "Search requires a Jina key; web reading is free without one.",
        credential_field: Some("apiKey"),
        credential_label: Some("Jina API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "marginalia",
        name: "Marginalia Search",
        description: "Keyless independent-web search using its shared public access.",
        credential_field: None,
        credential_label: None,
    },
    SearchBackend {
        id: "tavily",
        name: "Tavily",
        description: "Search API with a monthly free tier.",
        credential_field: Some("apiKey"),
        credential_label: Some("Tavily API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "serper",
        name: "Serper",
        description: "Google results through the Serper API.",
        credential_field: Some("apiKey"),
        credential_label: Some("Serper API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "brave",
        name: "Brave Search",
        description: "Brave's search API with a monthly free tier.",
        credential_field: Some("apiKey"),
        credential_label: Some("Brave API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "firecrawl",
        name: "Firecrawl",
        description: "Search works keyless with limited credits; a key raises the allowance.",
        credential_field: Some("apiKey"),
        credential_label: Some("Optional Firecrawl API key"),
    },
    SearchBackend {
        id: "exa",
        name: "Exa",
        description: "Neural search with content extraction.",
        credential_field: Some("apiKey"),
        credential_label: Some("Exa API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "exa-mcp",
        name: "Exa MCP",
        description: "Keyless, rate-limited Exa search through its public MCP endpoint.",
        credential_field: None,
        credential_label: None,
    },
    SearchBackend {
        id: "openai-codex",
        name: "OpenAI Codex",
        description: "Uses Pi-managed subscription login; enable here, then run /login in Pi.",
        credential_field: None,
        credential_label: None,
    },
    SearchBackend {
        id: "langsearch",
        name: "LangSearch",
        description: "Search API with a free tier and no credit card requirement.",
        credential_field: Some("apiKey"),
        credential_label: Some("LangSearch API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "websearchapi",
        name: "WebSearchAPI.ai",
        description: "Search API with free starter credits.",
        credential_field: Some("apiKey"),
        credential_label: Some("WebSearchAPI.ai key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "perplexity",
        name: "Perplexity Sonar",
        description: "Usage-based search and answer models; defaults to Sonar.",
        credential_field: Some("apiKey"),
        credential_label: Some("Perplexity API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "searxng",
        name: "SearXNG",
        description: "Connect a self-hosted SearXNG instance.",
        credential_field: Some("instanceUrl"),
        credential_label: Some("Instance URL, for example http://localhost:8888"),
    },
    SearchBackend {
        id: "brave-llm",
        name: "Brave LLM Context",
        description: "Pre-extracted AI context using the same key as Brave Search.",
        credential_field: Some("apiKey"),
        credential_label: Some("Brave API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "linkup",
        name: "Linkup",
        description: "EU-hosted web search and content retrieval.",
        credential_field: Some("apiKey"),
        credential_label: Some("Linkup API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "youcom",
        name: "You.com",
        description: "You.com search API.",
        credential_field: Some("apiKey"),
        credential_label: Some("You.com API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "fastcrw",
        name: "fastCRW",
        description: "Search and crawling with a free starter allowance.",
        credential_field: Some("apiKey"),
        credential_label: Some("fastCRW API key, environment variable, or !password command"),
    },
    SearchBackend {
        id: "sofya",
        name: "Sofya",
        description: "Search and fetch backed by site-specific parsers.",
        credential_field: Some("apiKey"),
        credential_label: Some("Sofya API key, environment variable, or !password command"),
    },
];

impl CompassWebSearchWidget {
    pub(super) fn new(ctx: &mut ViewContext<AISettingsPageView>) -> Self {
        let rows = SEARCH_BACKENDS
            .iter()
            .map(|backend| {
                let credential = backend.credential_label.map(|placeholder| {
                    search_editor(placeholder, backend.credential_field == Some("apiKey"), ctx)
                });
                (
                    backend.id.to_owned(),
                    SearchBackendRow {
                        credential,
                        save: MouseStateHandle::default(),
                    },
                )
            })
            .collect();
        Self {
            install_button: RefCell::new(MouseStateHandle::default()),
            docs_button: RefCell::new(MouseStateHandle::default()),
            rows,
        }
    }
}

impl SettingsWidget for CompassWebSearchWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "pi web search search hub duckduckgo jina tavily brave exa serper firecrawl perplexity searxng"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let installed = model
            .commands()
            .iter()
            .any(|command| matches!(command.name.as_str(), "search-setup" | "search-status"));
        let mut install_button = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, self.install_button.borrow().clone())
            .with_centered_text_label(
                if installed {
                    "Reinstall with Pi"
                } else {
                    "Install pi-search-hub"
                }
                .to_owned(),
            );
        if model.package_installing() {
            install_button = install_button.disabled();
        }
        let install_button = install_button
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::InstallPiPackage(
                    "npm:pi-search-hub".to_owned(),
                ));
            })
            .finish();
        let docs_button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.docs_button.borrow().clone())
            .with_centered_text_label("Package details".to_owned())
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::OpenUrl(
                    "https://pi.dev/packages/pi-search-hub".to_owned(),
                ));
            })
            .finish();
        let mut column = Flex::column()
            .with_child(render_sub_header_with_description(
                appearance,
                "Web Search",
                "Compass uses pi-search-hub for web_search and web_read. It supports automatic fallback and combined ranking across 19 backends.",
            ))
            .with_child(
                Container::new(
                    Flex::column()
                        .with_child(
                            Flex::row()
                                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                                .with_child(icon_tile(Icon::Globe, appearance))
                                .with_child(
                                    Expanded::new(
                                        1.,
                                        Flex::column()
                                            .with_child(body("pi-search-hub", appearance))
                                            .with_child(
                                                Container::new(muted(
                                                    "One search interface with provider fallback handled by Pi.",
                                                    appearance,
                                                ))
                                                .with_margin_top(4.)
                                                .finish(),
                                            )
                                            .finish(),
                                    )
                                    .finish(),
                                )
                                .with_child(
                                    Container::new(status_pill(
                                        if installed { "Installed" } else { "Not installed" },
                                        installed,
                                        appearance,
                                    ))
                                    .with_margin_left(16.)
                                    .finish(),
                                )
                                .finish(),
                        )
                        .with_child(
                            Container::new(
                                Flex::row()
                                    .with_child(install_button)
                                    .with_child(
                                        Container::new(docs_button).with_margin_left(8.).finish(),
                                    )
                                    .finish(),
                            )
                            .with_margin_top(CARD_GAP)
                            .finish(),
                        )
                        .finish(),
                )
                .with_background(appearance.theme().surface_1())
                .with_uniform_padding(CARD_PADDING)
                .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(CARD_RADIUS)))
                .with_margin_top(CARD_GAP)
                .finish(),
            );
        if let Some(message) = model.package_message() {
            column.add_child(section_title(message, appearance));
        }
        column = column
            .with_child(section_title("Set up search", appearance))
            .with_child(card(
                Flex::row()
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(
                                    "Configure here or run /search-setup in Pi",
                                    appearance,
                                ))
                                .with_child(muted(
                                    "Compass writes the same global Pi search.json used by the extension. Leave an existing credential blank to keep it unchanged; ALL_CAPS environment-variable names and !shell commands are supported.",
                                    appearance,
                                ))
                                .with_child(
                                    Container::new(body(
                                        "Verify with /search-status, then run /reload",
                                        appearance,
                                    ))
                                    .with_margin_top(SPACE_INLINE)
                                    .finish(),
                                )
                                .with_child(muted(
                                    "Pi reports which providers are active and reloads the extension without restarting.",
                                    appearance,
                                ))
                                .finish(),
                        )
                        .finish(),
                    )
                    .finish(),
                appearance,
            ))
            .with_child(section_title("DuckDuckGo dependency", appearance))
            .with_child(status_card(
                Icon::AlertCircle,
                "Python and ddgs are required",
                "DuckDuckGo runs through a Python subprocess. Install Python first if needed, then run `pip3 install ddgs` on Linux/macOS or `pip install ddgs` on Windows.",
                false,
                appearance,
            ))
            .with_child(section_title("Search providers", appearance));

        for backend in SEARCH_BACKENDS {
            let row = self.rows.get(backend.id).expect("search backend row");
            let config = model.search_backend_config(backend.id);
            let credential = row.credential.clone();
            let backend_id = backend.id.to_owned();
            let credential_field = backend.credential_field.map(str::to_owned);
            let save = appearance
                .ui_builder()
                .button(ButtonVariant::Accent, row.save.clone())
                .with_centered_text_label(
                    if config.enabled {
                        "Save"
                    } else {
                        "Save & enable"
                    }
                    .to_owned(),
                )
                .build()
                .on_click(move |ctx, app, _| {
                    let credential = credential
                        .as_ref()
                        .map(|editor| editor.as_ref(app).buffer_text(app))
                        .unwrap_or_default();
                    ctx.dispatch_typed_action(AISettingsPageAction::SavePiSearchBackend {
                        backend: backend_id.clone(),
                        credential_field: credential_field.clone(),
                        credential,
                    });
                })
                .finish();
            let mut content = Flex::column().with_child(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(backend.name, appearance))
                                .with_child(
                                    Container::new(muted(backend.description, appearance))
                                        .with_margin_top(4.)
                                        .finish(),
                                )
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(
                        Container::new(status_pill(
                            if config.enabled {
                                "Enabled"
                            } else {
                                "Disabled"
                            },
                            config.enabled,
                            appearance,
                        ))
                        .with_margin_left(16.)
                        .finish(),
                    )
                    .finish(),
            );
            if let Some(editor) = &row.credential {
                content.add_child(
                    Container::new(ChildView::new(editor).finish())
                        .with_margin_top(SPACE_INLINE)
                        .finish(),
                );
                if config.credential_configured {
                    content.add_child(muted("A credential or instance URL is already configured; leave blank to keep it.", appearance));
                }
            }
            content.add_child(
                Container::new(
                    Flex::row()
                        .with_main_axis_alignment(MainAxisAlignment::End)
                        .with_child(save)
                        .finish(),
                )
                .with_margin_top(12.)
                .finish(),
            );
            if let Some(message) = model.search_backend_message(backend.id) {
                content.add_child(muted(message, appearance));
            }
            column.add_child(card(content.finish(), appearance));
        }
        column.finish()
    }
}

pub(super) struct CompassMcpWidget {
    install_button: RefCell<MouseStateHandle>,
    details_button: RefCell<MouseStateHandle>,
    server_name: ViewHandle<EditorView>,
    command: ViewHandle<EditorView>,
    args: ViewHandle<EditorView>,
    url: ViewHandle<EditorView>,
    save_button: MouseStateHandle,
    delete_buttons: RefCell<HashMap<String, MouseStateHandle>>,
}

impl CompassMcpWidget {
    pub(super) fn new(ctx: &mut ViewContext<AISettingsPageView>) -> Self {
        Self {
            install_button: RefCell::new(MouseStateHandle::default()),
            details_button: RefCell::new(MouseStateHandle::default()),
            server_name: search_editor("Server name", false, ctx),
            command: search_editor("Command, e.g. npx", false, ctx),
            args: search_editor("Arguments, comma separated", false, ctx),
            url: search_editor("HTTP URL (instead of a command)", false, ctx),
            save_button: MouseStateHandle::default(),
            delete_buttons: RefCell::new(HashMap::new()),
        }
    }

    fn delete_button(&self, name: &str) -> MouseStateHandle {
        self.delete_buttons
            .borrow_mut()
            .entry(name.to_owned())
            .or_default()
            .clone()
    }
}

impl SettingsWidget for CompassMcpWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "pi mcp package extension model context protocol"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let installed = model
            .commands()
            .iter()
            .any(|command| matches!(command.name.as_str(), "mcp" | "mcp-auth"));
        let mut install_button = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, self.install_button.borrow().clone())
            .with_centered_text_label(
                if installed {
                    "Reinstall pi-mcp-adapter"
                } else {
                    "Install recommended adapter"
                }
                .to_owned(),
            );
        if model.package_installing() {
            install_button = install_button.disabled();
        }
        let install_button = install_button
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::InstallPiPackage(
                    "npm:pi-mcp-adapter".to_owned(),
                ));
            })
            .finish();
        let details_button = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                self.details_button.borrow().clone(),
            )
            .with_centered_text_label("Package details".to_owned())
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(AISettingsPageAction::OpenUrl(
                    "https://pi.dev/packages/pi-mcp-adapter".to_owned(),
                ));
            })
            .finish();
        let mut column = Flex::column()
            .with_child(render_sub_header_with_description(
                appearance,
                "MCP for Pi",
                "Pi does not include MCP by default. Install the recommended adapter or any Pi MCP package you prefer; Compass only indexes what Pi loads.",
            ))
            .with_child(status_card(
                Icon::Dataflow,
                if installed {
                    "Pi MCP extension detected"
                } else {
                    "No Pi MCP extension detected"
                },
                if installed {
                    "MCP tools and commands are being loaded through Pi like any other extension."
                } else {
                    "Install an MCP package through Pi when you need it; Compass will surface it here automatically."
                },
                installed,
                appearance,
            ));
        column.add_child(feature_card(
            Icon::Dataflow,
            "Recommended: pi-mcp-adapter",
            "Adds MCP support through Pi without coupling Atlas to a specific MCP server or registry. After installation, restart Pi and use /mcp setup to add or import servers.",
            Some(
                Flex::row()
                    .with_child(install_button)
                    .with_child(Container::new(details_button).with_margin_left(8.).finish())
                    .finish(),
            ),
            appearance,
        ));
        column.add_child(muted(
            "You can install any compatible MCP package with Pi. Third-party CLI agent MCP settings remain separate.",
            appearance,
        ));
        if installed {
            let name = self.server_name.clone();
            let command = self.command.clone();
            let args = self.args.clone();
            let url = self.url.clone();
            let save = appearance
                .ui_builder()
                .button(ButtonVariant::Accent, self.save_button.clone())
                .with_centered_text_label("Add MCP server".to_owned())
                .build()
                .on_click(move |ctx, app, _| {
                    ctx.dispatch_typed_action(AISettingsPageAction::SavePiMcpServer {
                        name: name.as_ref(app).buffer_text(app),
                        command: command.as_ref(app).buffer_text(app),
                        args: args
                            .as_ref(app)
                            .buffer_text(app)
                            .split(',')
                            .map(str::trim)
                            .filter(|argument| !argument.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        url: url.as_ref(app).buffer_text(app),
                    });
                })
                .finish();
            column.add_child(section_title("Global MCP servers", appearance));
            column.add_child(card(
                Flex::column()
                    .with_child(body("Add a server", appearance))
                    .with_child(
                        Container::new(muted(
                            "Use a command for a stdio server, or an HTTP URL for a remote server. Atlas writes Pi's global mcp.json; project .mcp.json files remain workspace-owned.",
                            appearance,
                        ))
                        .with_margin_top(4.)
                        .with_margin_bottom(10.)
                        .finish(),
                    )
                    .with_child(ChildView::new(&self.server_name).finish())
                    .with_child(
                        Container::new(ChildView::new(&self.command).finish())
                            .with_margin_top(SPACE_INLINE)
                            .finish(),
                    )
                    .with_child(
                        Container::new(ChildView::new(&self.args).finish())
                            .with_margin_top(SPACE_INLINE)
                            .finish(),
                    )
                    .with_child(
                        Container::new(ChildView::new(&self.url).finish())
                            .with_margin_top(SPACE_INLINE)
                            .finish(),
                    )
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
                appearance,
            ));
            if model.mcp_servers().is_empty() {
                column.add_child(status_card(
                    Icon::Dataflow,
                    "No global servers configured",
                    "Add one above, use /mcp setup in Pi, or place a project .mcp.json in a workspace.",
                    false,
                    appearance,
                ));
            }
            for server in model.mcp_servers() {
                let name = server.name.clone();
                let remove = appearance
                    .ui_builder()
                    .button(ButtonVariant::Outlined, self.delete_button(&server.name))
                    .with_centered_text_label("Remove".to_owned())
                    .build()
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(AISettingsPageAction::DeletePiMcpServer(
                            name.clone(),
                        ));
                    })
                    .finish();
                column.add_child(card(
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_child(icon_tile(Icon::Dataflow, appearance))
                        .with_child(
                            Expanded::new(
                                1.,
                                Flex::column()
                                    .with_child(body(&server.name, appearance))
                                    .with_child(
                                        Container::new(muted(&server.summary, appearance))
                                            .with_margin_top(4.)
                                            .finish(),
                                    )
                                    .finish(),
                            )
                            .finish(),
                        )
                        .with_child(Container::new(remove).with_margin_left(16.).finish())
                        .finish(),
                    appearance,
                ));
            }
            if let Some(message) = model.mcp_message() {
                column.add_child(
                    Container::new(muted(message, appearance))
                        .with_margin_top(8.)
                        .finish(),
                );
            }
        }
        if let Some(message) = model.package_message() {
            column.add_child(section_title(message, appearance));
        }
        column.finish()
    }
}

pub(super) struct CompassSkillsWidget;

impl SettingsWidget for CompassSkillsWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "pi skills knowledge commands package marketplace"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let skills: Vec<_> = model
            .commands()
            .iter()
            .filter(|command| command.source.eq_ignore_ascii_case("skill"))
            .collect();
        let mut column = Flex::column()
            .with_child(render_sub_header_with_description(
                appearance,
                "Pi Skills",
                "These skills come directly from Pi packages and project configuration.",
            ))
            .with_child(status_card(
                Icon::BookOpen,
                format!(
                    "{} loaded {}",
                    skills.len(),
                    if skills.len() == 1 { "skill" } else { "skills" }
                ),
                "Skills remain owned and loaded by Pi; Compass provides the graphical index.",
                !skills.is_empty(),
                appearance,
            ));
        for skill in skills {
            column.add_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(icon_tile(Icon::SlashCircle, appearance))
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(
                                    format!("/{}", skill.name.trim_start_matches('/')),
                                    appearance,
                                ))
                                .with_child(muted(&skill.description, appearance))
                                .finish(),
                        )
                        .finish(),
                    )
                    .finish(),
                appearance,
            ));
        }
        column.finish()
    }
}

fn feature_card(
    icon: Icon,
    title: impl Into<String>,
    description: impl Into<String>,
    action: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(icon_tile(icon, appearance))
        .with_child(
            Expanded::new(
                1.,
                Flex::column()
                    .with_child(body(title, appearance))
                    .with_child(
                        Container::new(muted(description, appearance))
                            .with_margin_top(4.)
                            .finish(),
                    )
                    .finish(),
            )
            .finish(),
        );
    if let Some(action) = action {
        row.add_child(Container::new(action).with_margin_left(18.).finish());
    }
    Container::new(row.finish())
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(CARD_PADDING)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(CARD_RADIUS)))
        .with_margin_top(CARD_GAP)
        .finish()
}

fn session_tree_entry_count(data: &serde_json::Value) -> usize {
    fn count_node(node: &serde_json::Value) -> usize {
        1usize
            + node
                .get("children")
                .and_then(serde_json::Value::as_array)
                .map(|children| children.iter().map(count_node).sum::<usize>())
                .unwrap_or_default()
    }

    data.get("tree")
        .and_then(serde_json::Value::as_array)
        .map(|roots| roots.iter().map(count_node).sum())
        .unwrap_or_default()
}

fn status_card(
    icon: Icon,
    title: impl Into<String>,
    description: impl Into<String>,
    positive: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let label = if positive { "Ready" } else { "Action needed" };
    let row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(icon_tile(icon, appearance))
        .with_child(
            Expanded::new(
                1.,
                Flex::column()
                    .with_child(body(title, appearance))
                    .with_child(
                        Container::new(muted(description, appearance))
                            .with_margin_top(SPACE_TIGHT)
                            .finish(),
                    )
                    .finish(),
            )
            .finish(),
        )
        .with_child(status_pill(label, positive, appearance))
        .finish();
    Container::new(row)
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(CARD_PADDING)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(CARD_RADIUS)))
        .with_margin_top(CARD_GAP)
        .finish()
}

fn card(child: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(child)
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(CARD_PADDING)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(CARD_RADIUS)))
        .with_margin_top(CARD_GAP)
        .finish()
}

fn icon_tile(icon: Icon, appearance: &Appearance) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(icon.to_warpui_icon(appearance.theme().accent()).finish())
            .with_uniform_padding(8.)
            .with_background(appearance.theme().surface_3())
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
            .with_margin_right(10.)
            .finish(),
    )
    .with_width(44.)
    .with_height(44.)
    .finish()
}

fn status_pill(
    label: impl Into<String>,
    positive: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let color = if positive {
        appearance.theme().accent()
    } else {
        appearance.theme().disabled_ui_text_color()
    };
    Container::new(
        Text::new_inline(
            label.into(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(color.into())
        .finish(),
    )
    .with_horizontal_padding(8.)
    .with_vertical_padding(4.)
    .with_background(appearance.theme().surface_3())
    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(12.)))
    .finish()
}

fn section_title(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(render_sub_sub_header(appearance, message.into(), None))
        .with_margin_top(SECTION_MARGIN_TOP)
        .with_margin_bottom(SECTION_MARGIN_BOTTOM)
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

fn truncate_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

fn relative_time(modified: std::time::SystemTime) -> String {
    let seconds = modified
        .elapsed()
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    match seconds {
        0..=59 => "just now".to_owned(),
        60..=3_599 => format!("{}m ago", seconds / 60),
        3_600..=86_399 => format!("{}h ago", seconds / 3_600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}
