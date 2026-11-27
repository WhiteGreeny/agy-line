//! Pure, host-independent rendering and domain logic kernel for `agy-line`.
//!
//! By design, this crate must never depend on filesystem, subprocess, network, or environment APIs.

pub mod config;
pub mod metrics;
pub mod pricing;
pub mod render;
pub mod sanitize;
pub mod state;
pub mod terminal;
pub mod theme;

pub use config::{
    AgyLineConfig, ConfigDiagnostic, ConfigInspectResult, DiagnosticLevel, EffortFormat, Language,
    LineConfig, ModelPricingConfig, NarrowMode, PowerlineConfig, PresetName, PricingConfig,
    WidgetConfig, WidgetKind, WidgetOptions, WidgetSpec, find_manual_only_key, json_schema_string,
    normalize_and_inspect, preset_lines, validate_config,
};
pub use render::{RenderOptions, RenderedFrame, render_frame};
pub use state::{CollectedContext, HudState, RawPayload};
pub use theme::{RenderStyle, ThemeName};
