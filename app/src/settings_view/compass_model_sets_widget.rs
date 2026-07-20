use std::cell::RefCell;
use std::collections::HashMap;

use warpui::elements::{
    Border, ChildView, Container, CornerRadius, CrossAxisAlignment, Expanded, Flex,
    MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::ui_components::{button::ButtonVariant, components::UiComponent};
use warpui::{AppContext, Element, SingletonEntity};

use crate::appearance::Appearance;
use crate::compass::CompassSessionsModel;

use super::ai_page::{AISettingsPageAction, AISettingsPageView};
use super::settings_page::{
    render_sub_header_with_description, render_sub_sub_header, SettingsWidget,
};

pub(super) struct CompassModelSetsWidget {
    buttons: RefCell<HashMap<String, MouseStateHandle>>,
}

impl CompassModelSetsWidget {
    pub(super) fn new() -> Self {
        Self {
            buttons: RefCell::new(HashMap::new()),
        }
    }

    fn button(&self, key: impl Into<String>) -> MouseStateHandle {
        self.buttons
            .borrow_mut()
            .entry(key.into())
            .or_default()
            .clone()
    }
}

impl SettingsWidget for CompassModelSetsWidget {
    type View = AISettingsPageView;

    fn search_terms(&self) -> &str {
        "compass pi model sets scoped models workflows cycling thinking"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let model = CompassSessionsModel::as_ref(app);
        let active_id = model.active_model_set_id();
        let mut column = Flex::column();
        column.add_child(render_sub_header_with_description(
            appearance,
            "Model Sets",
            "Create named Pi model scopes for different workflows. The active set is applied when a new Compass conversation starts; existing Pi sessions are never restarted.",
        ));
        column.add_child(
            Container::new(ChildView::new(view.model_set_name_editor()).finish())
                .with_margin_top(12.)
                .with_margin_bottom(12.)
                .finish(),
        );

        if model.model_sets().is_empty() {
            column.add_child(card(
                Flex::column()
                    .with_child(body("No model sets yet", appearance))
                    .with_child(muted(
                        "Create one above. Atlas seeds it with the currently selected Pi model.",
                        appearance,
                    ))
                    .finish(),
                appearance,
            ));
        }

        for set in model.model_sets() {
            let selected = active_id == Some(set.id.as_str());
            let set_id = set.id.clone();
            let delete_id = set.id.clone();
            let select = appearance
                .ui_builder()
                .button(
                    if selected {
                        ButtonVariant::Accent
                    } else {
                        ButtonVariant::Secondary
                    },
                    self.button(format!("select:{}", set.id)),
                )
                .with_centered_text_label(if selected {
                    "Active".to_owned()
                } else {
                    "Use for new conversations".to_owned()
                })
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(AISettingsPageAction::SelectCompassModelSet(Some(
                        set_id.clone(),
                    )));
                })
                .finish();
            let delete = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.button(format!("delete:{}", set.id)),
                )
                .with_centered_text_label("Delete".to_owned())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(AISettingsPageAction::DeleteCompassModelSet(
                        delete_id.clone(),
                    ));
                })
                .finish();
            column.add_child(card(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Expanded::new(
                            1.,
                            Flex::column()
                                .with_child(body(&set.name, appearance))
                                .with_child(muted(
                                    format!(
                                        "{} {} in Pi cycle order",
                                        set.models.len(),
                                        if set.models.len() == 1 {
                                            "model"
                                        } else {
                                            "models"
                                        }
                                    ),
                                    appearance,
                                ))
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(select)
                    .with_child(Container::new(delete).with_margin_left(8.).finish())
                    .finish(),
                appearance,
            ));
        }

        let Some(active) = model.active_model_set() else {
            column.add_child(
                Container::new(muted(
                    "Choose a model set to edit its ordered Pi scope. Without an active set, Compass uses Pi's normal model configuration.",
                    appearance,
                ))
                .with_margin_top(16.)
                .finish(),
            );
            return column.finish();
        };

        column.add_child(section_title(
            format!("Models in {}", active.name),
            appearance,
        ));
        for (index, scoped) in active.models.iter().enumerate() {
            let set_id = active.id.clone();
            let provider = scoped.provider.clone();
            let model_id = scoped.model_id.clone();
            let label = format!("{provider}/{model_id}");
            let detail = scoped
                .thinking_level
                .as_deref()
                .map_or("Inherits the session thinking level".to_owned(), |level| {
                    format!("Thinking: {level}")
                });
            let remove = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.button(format!("remove:{set_id}:{provider}:{model_id}")),
                )
                .with_centered_text_label("Remove".to_owned())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(AISettingsPageAction::ToggleCompassModelSetModel {
                        set_id: set_id.clone(),
                        provider: provider.clone(),
                        model_id: model_id.clone(),
                    });
                })
                .finish();
            let mut actions = Flex::row();
            if index > 0 {
                let set_id = active.id.clone();
                actions.add_child(
                    appearance
                        .ui_builder()
                        .button(
                            ButtonVariant::Secondary,
                            self.button(format!("up:{set_id}:{index}")),
                        )
                        .with_centered_text_label("Up".to_owned())
                        .build()
                        .on_click(move |ctx, _, _| {
                            ctx.dispatch_typed_action(
                                AISettingsPageAction::MoveCompassModelSetModel {
                                    set_id: set_id.clone(),
                                    index,
                                    direction: -1,
                                },
                            );
                        })
                        .finish(),
                );
            }
            if index + 1 < active.models.len() {
                let set_id = active.id.clone();
                actions.add_child(
                    Container::new(
                        appearance
                            .ui_builder()
                            .button(
                                ButtonVariant::Secondary,
                                self.button(format!("down:{set_id}:{index}")),
                            )
                            .with_centered_text_label("Down".to_owned())
                            .build()
                            .on_click(move |ctx, _, _| {
                                ctx.dispatch_typed_action(
                                    AISettingsPageAction::MoveCompassModelSetModel {
                                        set_id: set_id.clone(),
                                        index,
                                        direction: 1,
                                    },
                                );
                            })
                            .finish(),
                    )
                    .with_margin_left(6.)
                    .finish(),
                );
            }
            if let Some(catalog_model) = model
                .catalog()
                .iter()
                .find(|item| item.provider == scoped.provider && item.id == scoped.model_id)
            {
                let levels = catalog_model.supported_thinking_levels();
                if !levels.is_empty() {
                    let current = scoped.thinking_level.as_deref();
                    let next = current
                        .and_then(|current| {
                            levels
                                .iter()
                                .position(|level| level.as_str() == current)
                                .and_then(|index| levels.get(index + 1))
                                .copied()
                        })
                        .or_else(|| current.is_none().then(|| levels[0]))
                        .map(|level| level.as_str().to_owned());
                    let set_id = active.id.clone();
                    let provider = scoped.provider.clone();
                    let model_id = scoped.model_id.clone();
                    let label = current.map_or("Thinking: inherit".to_owned(), |level| {
                        format!("Thinking: {level}")
                    });
                    actions.add_child(
                        Container::new(
                            appearance
                                .ui_builder()
                                .button(
                                    ButtonVariant::Secondary,
                                    self.button(format!("thinking:{set_id}:{provider}:{model_id}")),
                                )
                                .with_centered_text_label(label)
                                .build()
                                .on_click(move |ctx, _, _| {
                                    ctx.dispatch_typed_action(
                                        AISettingsPageAction::SetCompassModelSetThinking {
                                            set_id: set_id.clone(),
                                            provider: provider.clone(),
                                            model_id: model_id.clone(),
                                            thinking_level: next.clone(),
                                        },
                                    );
                                })
                                .finish(),
                        )
                        .with_margin_left(6.)
                        .finish(),
                    );
                }
            }
            actions.add_child(Container::new(remove).with_margin_left(6.).finish());
            column.add_child(model_row(label, detail, actions.finish(), appearance));
        }

        column.add_child(section_title("Available configured Pi models", appearance));
        let mut available: Vec<_> = model
            .catalog()
            .iter()
            .filter(|item| model.is_model_available(&item.provider, &item.id))
            .collect();
        available.sort_by(|left, right| {
            (&left.provider, &left.name).cmp(&(&right.provider, &right.name))
        });
        for item in available {
            if active
                .models
                .iter()
                .any(|entry| entry.provider == item.provider && entry.model_id == item.id)
            {
                continue;
            }
            let set_id = active.id.clone();
            let provider = item.provider.clone();
            let model_id = item.id.clone();
            let add = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.button(format!("add:{set_id}:{provider}:{model_id}")),
                )
                .with_centered_text_label("Add".to_owned())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(AISettingsPageAction::ToggleCompassModelSetModel {
                        set_id: set_id.clone(),
                        provider: provider.clone(),
                        model_id: model_id.clone(),
                    });
                })
                .finish();
            column.add_child(model_row(
                item.name.clone(),
                format!("{}/{}", item.provider, item.id),
                add,
                appearance,
            ));
        }

        column.finish()
    }
}

fn model_row(
    title: impl Into<String>,
    detail: impl Into<String>,
    action: Box<dyn Element>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    Container::new(
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(
                Expanded::new(
                    1.,
                    Flex::column()
                        .with_child(body(title, appearance))
                        .with_child(muted(detail, appearance))
                        .finish(),
                )
                .finish(),
            )
            .with_child(action)
            .finish(),
    )
    .with_uniform_padding(10.)
    .with_background(appearance.theme().surface_1())
    .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
    .with_margin_bottom(6.)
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

fn section_title(message: impl Into<String>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(render_sub_sub_header(appearance, message.into(), None))
        .with_margin_top(20.)
        .with_margin_bottom(8.)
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
