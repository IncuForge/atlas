use settings::{macros::define_settings_group, SupportedPlatforms, SyncToCloud};

define_settings_group!(ScrollSettings, settings: [
    mouse_scroll_multiplier: MouseScrollMultiplier {
        type: f32,
        // Preserve native precision and momentum without turning a single mouse-wheel
        // notch into a 120 px jump in NewScrollable.
        default: 1.0,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        private: false,
        toml_path: "general.mouse_scroll_multiplier",
        description: "The scroll speed multiplier for mouse scroll events.",
    },
]);
