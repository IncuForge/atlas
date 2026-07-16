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
use crate::editor::{EditorView, SingleLineEditorOptions, TextColors, TextOptions};
use crate::ui_components::icons::Icon;

use super::ai_page::{AISettingsPageAction, AISettingsPageView};
use super::settings_page::{SettingsWidget, build_sub_header};

const PI_PACKAGES_URL: &str = "https://pi.dev/packages";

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
}

impl CompassSessionsWidget {
    pub(super) fn new() -> Self {
        Self {
            resume_buttons: RefCell::new(HashMap::new()),
            delete_buttons: RefCell::new(HashMap::new()),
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
        let mut column = Flex::column()
            .with_child(build_sub_header(appearance, "Pi Sessions", None).finish())
            .with_child(body(
                "Resume sessions created by Pi in any terminal, or permanently delete their shared Pi session files. A permanent deletion affects every terminal using this Pi installation.",
                appearance,
            ));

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
}

impl CompassPackagesWidget {
    pub(super) fn new() -> Self {
        Self {
            marketplace_button: RefCell::new(MouseStateHandle::default()),
            install_buttons: RefCell::new(HashMap::new()),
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
            .with_child(build_sub_header(appearance, "Pi Packages", None).finish())
            .with_child(body(
                "Install extensions, skills, prompt templates, and themes with Pi. Compass never maintains a second package registry.",
                appearance,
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
                format!(
                    "Showing Pi's first {} of {} packages, in the site's Most downloads order. Review source before installing: extensions execute with your user permissions.",
                    model.package_catalog().len(),
                    model
                        .package_catalog_total()
                        .map(|total| total.to_string())
                        .unwrap_or_else(|| "…".to_owned())
                ),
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

        for package in model.package_catalog() {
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
                                .with_child(muted(&package.description, appearance))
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
                        install_button
                            .build()
                            .on_click(move |ctx, _, _| {
                                ctx.dispatch_typed_action(AISettingsPageAction::InstallPiPackage(
                                    source.clone(),
                                ));
                            })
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
            .with_child(build_sub_header(appearance, "Web Search", None).finish())
            .with_child(body(
                "Compass uses pi-search-hub for web_search and web_read. It supports automatic fallback and combined ranking across 19 backends.",
                appearance,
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
                                            .with_child(muted(
                                                "One search interface with provider fallback handled by Pi.",
                                                appearance,
                                            ))
                                            .finish(),
                                    )
                                    .finish(),
                                )
                                .with_child(status_pill(
                                    if installed { "Installed" } else { "Not installed" },
                                    installed,
                                    appearance,
                                ))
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
                            .with_margin_top(12.)
                            .finish(),
                        )
                        .finish(),
                )
                .with_background(appearance.theme().surface_1())
                .with_uniform_padding(14.)
                .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
                .with_margin_top(14.)
                .finish(),
            );
        if let Some(message) = model.package_message() {
            column.add_child(section_title(message, appearance));
        }
        column = column
            .with_child(section_title("Set up search", appearance))
            .with_child(card(
                Flex::column()
                    .with_child(body("Configure here or run /search-setup in Pi", appearance))
                    .with_child(muted(
                        "Compass writes the same global Pi search.json used by the extension. Leave an existing credential blank to keep it unchanged; ALL_CAPS environment-variable names and !shell commands are supported.",
                        appearance,
                    ))
                    .with_child(
                        Container::new(body("Verify with /search-status, then run /reload", appearance))
                            .with_margin_top(10.)
                            .finish(),
                    )
                    .with_child(muted(
                        "Pi reports which providers are active and reloads the extension without restarting.",
                        appearance,
                    ))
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
                                .with_child(muted(backend.description, appearance))
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(status_pill(
                        if config.enabled {
                            "Enabled"
                        } else {
                            "Disabled"
                        },
                        config.enabled,
                        appearance,
                    ))
                    .finish(),
            );
            if let Some(editor) = &row.credential {
                content.add_child(
                    Container::new(ChildView::new(editor).finish())
                        .with_margin_top(10.)
                        .finish(),
                );
                if config.credential_configured {
                    content.add_child(muted("A credential or instance URL is already configured; leave blank to keep it.", appearance));
                }
            }
            content.add_child(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(save)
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
}

impl CompassMcpWidget {
    pub(super) fn new() -> Self {
        Self {
            install_button: RefCell::new(MouseStateHandle::default()),
            details_button: RefCell::new(MouseStateHandle::default()),
        }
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
            .with_child(build_sub_header(appearance, "MCP for Pi", None).finish())
            .with_child(body(
                "Pi does not include MCP by default. Install the recommended adapter or any Pi MCP package you prefer; Compass only indexes what Pi loads.",
                appearance,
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
            .with_child(build_sub_header(appearance, "Pi Skills", None).finish())
            .with_child(body(
                "These skills come directly from Pi packages and project configuration.",
                appearance,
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
                    .with_child(muted(description, appearance))
                    .finish(),
            )
            .finish(),
        );
    if let Some(action) = action {
        row.add_child(action);
    }
    Container::new(row.finish())
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(14.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_top(14.)
        .finish()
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
                    .with_child(muted(description, appearance))
                    .finish(),
            )
            .finish(),
        )
        .with_child(status_pill(label, positive, appearance))
        .finish();
    Container::new(row)
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(14.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_top(12.)
        .finish()
}

fn card(child: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(child)
        .with_background(appearance.theme().surface_1())
        .with_uniform_padding(12.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_margin_top(8.)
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
    Container::new(body(message, appearance))
        .with_margin_top(18.)
        .with_margin_bottom(6.)
        .finish()
}

fn body(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Text::new(
        message.into(),
        appearance.ui_font_family(),
        appearance.ui_font_size(),
    )
    .soft_wrap(true)
    .finish()
}

fn muted(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Text::new(
        message.into(),
        appearance.ui_font_family(),
        appearance.ui_font_size(),
    )
    .soft_wrap(true)
    .with_color(appearance.theme().disabled_ui_text_color().into())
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
