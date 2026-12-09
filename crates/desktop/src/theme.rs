use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cottonmd_vault::Vault;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, Style, Visuals};
use serde::{Deserialize, Serialize};

pub const RADIUS_CARD: u8 = 10;
pub const RADIUS_CONTROL: u8 = 5;
pub const RADIUS_BADGE: u8 = 4;
pub const FONT_SEMIBOLD: &str = "inter-semibold";
const FONT_REGULAR: &str = "inter-regular";
const FONT_ICONS: &str = "phosphor-regular";
#[cfg(target_os = "macos")]
const FONT_SYSTEM_UI: &str = "macos-sfns";
#[cfg(target_os = "macos")]
const FONT_SYSTEM_MONO: &str = "macos-menlo";

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub bg_editor: Color32,
    pub bg_sidebar: Color32,
    pub bg_ribbon: Color32,
    pub bg_tab_bar: Color32,
    pub bg_elevated: Color32,
    pub bg_code: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub heading: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_fill: Color32,
    pub accent_soft: Color32,
    pub badge_bg: Color32,
    pub dot_grid: Color32,
    pub shadow: Color32,
    pub unsaved: Color32,
    pub done: Color32,
    pub unresolved: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            canvas: Color32::from_rgb(28, 28, 28),
            bg_editor: Color32::from_rgb(28, 28, 28),
            bg_sidebar: Color32::from_rgb(40, 40, 40),
            bg_ribbon: Color32::from_rgb(40, 40, 40),
            bg_tab_bar: Color32::from_rgb(40, 40, 40),
            bg_elevated: Color32::from_rgb(46, 46, 46),
            bg_code: Color32::from_rgb(35, 35, 35),
            border: Color32::from_rgb(51, 51, 51),
            border_strong: Color32::from_rgb(63, 63, 63),
            text_primary: Color32::from_rgb(218, 218, 218),
            heading: Color32::from_rgb(218, 218, 218),
            text_muted: Color32::from_rgb(179, 179, 179),
            text_faint: Color32::from_rgb(102, 102, 102),
            accent: Color32::from_rgb(168, 130, 255),
            accent_fill: Color32::from_rgb(112, 83, 229),
            accent_soft: Color32::from_rgb(51, 43, 77),
            badge_bg: Color32::from_rgb(51, 51, 51),
            dot_grid: Color32::from_rgb(51, 51, 51),
            shadow: Color32::from_black_alpha(96),
            unsaved: Color32::from_rgb(233, 151, 63),
            done: Color32::from_rgb(68, 207, 110),
            unresolved: Color32::from_rgb(251, 70, 76),
        }
    }

    pub fn light() -> Self {
        Self {
            canvas: Color32::from_rgb(246, 246, 246),
            bg_editor: Color32::from_rgb(255, 255, 255),
            bg_sidebar: Color32::from_rgb(246, 246, 246),
            bg_ribbon: Color32::from_rgb(246, 246, 246),
            bg_tab_bar: Color32::from_rgb(246, 246, 246),
            bg_elevated: Color32::from_rgb(239, 239, 239),
            bg_code: Color32::from_rgb(250, 250, 250),
            border: Color32::from_rgb(228, 228, 228),
            border_strong: Color32::from_rgb(218, 218, 218),
            text_primary: Color32::from_rgb(34, 34, 34),
            heading: Color32::from_rgb(34, 34, 34),
            text_muted: Color32::from_rgb(92, 92, 92),
            text_faint: Color32::from_rgb(171, 171, 171),
            accent: Color32::from_rgb(120, 82, 238),
            accent_fill: Color32::from_rgb(120, 82, 238),
            accent_soft: Color32::from_rgb(234, 227, 252),
            badge_bg: Color32::from_rgb(239, 239, 239),
            dot_grid: Color32::from_rgb(228, 228, 228),
            shadow: Color32::from_black_alpha(28),
            unsaved: Color32::from_rgb(236, 117, 0),
            done: Color32::from_rgb(8, 185, 78),
            unresolved: Color32::from_rgb(233, 49, 71),
        }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());
}

fn load_system_font(path: &str, index: u32) -> Option<Arc<egui::FontData>> {
    let bytes = fs::read(path).ok()?;
    let mut data = egui::FontData::from_owned(bytes);
    data.index = index;
    Some(Arc::new(data))
}

fn build_font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        FONT_ICONS.into(),
        Arc::new(egui_phosphor::Variant::Regular.font_data()),
    );
    fonts.font_data.insert(
        FONT_REGULAR.into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        FONT_SEMIBOLD.into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );

    let mut has_system_ui = false;
    let mut has_system_mono = false;
    #[cfg(target_os = "macos")]
    {
        if let Some(sfns) = load_system_font("/System/Library/Fonts/SFNS.ttf", 0) {
            fonts.font_data.insert(FONT_SYSTEM_UI.into(), sfns);
            has_system_ui = true;
        }
        if let Some(menlo) = load_system_font("/System/Library/Fonts/Menlo.ttc", 0) {
            fonts.font_data.insert(FONT_SYSTEM_MONO.into(), menlo);
            has_system_mono = true;
        }
    }

    let default_fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallbacks = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let build_prop_chain = |primary: &[&str], with_system_ui: bool| -> Vec<String> {
        let mut chain = Vec::new();
        #[cfg(target_os = "macos")]
        if with_system_ui && has_system_ui {
            chain.push(FONT_SYSTEM_UI.to_owned());
        }
        let _ = (with_system_ui, has_system_ui);
        for name in primary {
            chain.push((*name).to_owned());
        }
        chain.push(FONT_ICONS.to_owned());
        chain.extend(default_fallbacks.iter().cloned());
        chain
    };

    let proportional_chain = build_prop_chain(&[FONT_REGULAR], true);
    let mut semibold_chain = vec![FONT_SEMIBOLD.to_owned()];
    #[cfg(target_os = "macos")]
    if has_system_ui {
        semibold_chain.push(FONT_SYSTEM_UI.to_owned());
    }
    semibold_chain.push(FONT_REGULAR.to_owned());
    semibold_chain.push(FONT_ICONS.to_owned());
    semibold_chain.extend(default_fallbacks.iter().cloned());

    let mut mono_chain = Vec::new();
    #[cfg(target_os = "macos")]
    if has_system_mono {
        mono_chain.push(FONT_SYSTEM_MONO.to_owned());
    }
    let _ = has_system_mono;
    mono_chain.extend(mono_fallbacks);
    mono_chain.push(FONT_ICONS.to_owned());

    fonts
        .families
        .insert(FontFamily::Proportional, proportional_chain);
    fonts
        .families
        .insert(FontFamily::Name(FONT_SEMIBOLD.into()), semibold_chain);
    fonts.families.insert(FontFamily::Monospace, mono_chain);
    fonts
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_SEMIBOLD.into()))
}

pub fn apply_palette(ctx: &egui::Context, dark: bool, pal: Palette) -> Palette {
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };

    visuals.panel_fill = pal.canvas;
    visuals.window_fill = pal.bg_editor;
    visuals.extreme_bg_color = pal.bg_code;
    visuals.faint_bg_color = pal.bg_elevated;
    visuals.hyperlink_color = pal.accent;
    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, pal.accent);

    visuals.widgets.noninteractive.bg_fill = pal.bg_editor;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = pal.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = pal.accent_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, contrast_text_on(pal.accent_fill));
    visuals.widgets.hovered.bg_fill = pal.bg_elevated;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.text_faint);
    visuals.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: pal.shadow };
    visuals.window_shadow = visuals.popup_shadow;
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.window_stroke = Stroke::new(1.0, pal.border);

    let mut style = Style { visuals, ..Style::default() };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(36.0, 30.0);
    style.spacing.window_margin = egui::Margin::same(16);
    ctx.set_style(style);

    pal
}

pub fn contrast_text_on(bg: Color32) -> Color32 {
    fn lin(v: u8) -> f32 {
        let c = v as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let lum = 0.2126 * lin(bg.r()) + 0.7152 * lin(bg.g()) + 0.0722 * lin(bg.b());
    let contrast_white = 1.05 / (lum + 0.05);
    let dark = Color32::from_rgb(28, 28, 28);
    let dark_lum = 0.2126 * lin(dark.r()) + 0.7152 * lin(dark.g()) + 0.0722 * lin(dark.b());
    let contrast_dark = (lum + 0.05) / (dark_lum + 0.05);
    if contrast_white >= contrast_dark {
        Color32::WHITE
    } else {
        dark
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomThemeSpec {
    pub name: String,
    #[serde(default = "default_theme_base")]
    pub base: String,
    pub canvas: Option<String>,
    pub bg_editor: Option<String>,
    pub bg_sidebar: Option<String>,
    pub bg_ribbon: Option<String>,
    pub bg_tab_bar: Option<String>,
    pub bg_elevated: Option<String>,
    pub bg_code: Option<String>,
    pub border: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_strong: Option<String>,
    pub text_primary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    pub text_muted: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_faint: Option<String>,
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_fill: Option<String>,
    pub accent_soft: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge_bg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_grid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaved: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
}

fn default_theme_base() -> String {
    "dark".to_string()
}

impl CustomThemeSpec {
    pub fn is_dark(&self) -> bool {
        !self.base.eq_ignore_ascii_case("light")
    }

    pub fn to_palette(&self) -> Palette {
        let mut pal = if self.is_dark() {
            Palette::dark()
        } else {
            Palette::light()
        };
        if let Some(c) = self.bg_editor.as_deref().and_then(parse_hex_color) {
            pal.bg_editor = c;
            pal.canvas = c;
        }
        if let Some(c) = self.canvas.as_deref().and_then(parse_hex_color) {
            pal.canvas = c;
        }
        if let Some(c) = self.bg_sidebar.as_deref().and_then(parse_hex_color) {
            pal.bg_sidebar = c;
            pal.bg_ribbon = c;
            pal.bg_tab_bar = c;
        }
        if let Some(c) = self.bg_ribbon.as_deref().and_then(parse_hex_color) {
            pal.bg_ribbon = c;
        }
        if let Some(c) = self.bg_tab_bar.as_deref().and_then(parse_hex_color) {
            pal.bg_tab_bar = c;
        }
        if let Some(c) = self.bg_elevated.as_deref().and_then(parse_hex_color) {
            pal.bg_elevated = c;
        }
        if let Some(c) = self.bg_code.as_deref().and_then(parse_hex_color) {
            pal.bg_code = c;
        }
        if let Some(c) = self.border.as_deref().and_then(parse_hex_color) {
            pal.border = c;
        }
        if let Some(c) = self.border_strong.as_deref().and_then(parse_hex_color) {
            pal.border_strong = c;
        }
        if let Some(c) = self.text_primary.as_deref().and_then(parse_hex_color) {
            pal.text_primary = c;
            pal.heading = c;
        }
        if let Some(c) = self.heading.as_deref().and_then(parse_hex_color) {
            pal.heading = c;
        }
        if let Some(c) = self.text_muted.as_deref().and_then(parse_hex_color) {
            pal.text_muted = c;
        }
        if let Some(c) = self.text_faint.as_deref().and_then(parse_hex_color) {
            pal.text_faint = c;
        }
        if let Some(c) = self.accent.as_deref().and_then(parse_hex_color) {
            pal.accent = c;
            pal.accent_fill = c;
        }
        if let Some(c) = self.accent_fill.as_deref().and_then(parse_hex_color) {
            pal.accent_fill = c;
        }
        if let Some(c) = self.accent_soft.as_deref().and_then(parse_hex_color) {
            pal.accent_soft = c;
        }
        if let Some(c) = self.badge_bg.as_deref().and_then(parse_hex_color) {
            pal.badge_bg = c;
        }
        if let Some(c) = self.dot_grid.as_deref().and_then(parse_hex_color) {
            pal.dot_grid = c;
        }
        if let Some(c) = self.unsaved.as_deref().and_then(parse_hex_color) {
            pal.unsaved = c;
        }
        if let Some(c) = self.done.as_deref().and_then(parse_hex_color) {
            pal.done = c;
        }
        if let Some(c) = self.unresolved.as_deref().and_then(parse_hex_color) {
            pal.unresolved = c;
        }
        pal
    }
}

pub fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn builtin_custom_themes() -> Vec<CustomThemeSpec> {
    vec![
        CustomThemeSpec {
            name: "colorfull".into(),
            base: "light".into(),
            canvas: Some("#F8FAFC".into()),
            bg_editor: Some("#FFFFFF".into()),
            bg_sidebar: Some("#F3F6F9".into()),
            bg_ribbon: Some("#204289".into()),
            bg_tab_bar: Some("#ECF1F5".into()),
            bg_elevated: Some("#E4ECF2".into()),
            bg_code: Some("#F1F5F8".into()),
            border: Some("#D9E2E9".into()),
            border_strong: Some("#BAC9D6".into()),
            text_primary: Some("#1F2B45".into()),
            heading: Some("#204289".into()),
            text_muted: Some("#3C5175".into()),
            text_faint: Some("#6F829E".into()),
            accent: Some("#EE4B22".into()),
            accent_fill: Some("#204289".into()),
            accent_soft: Some("#E1F4FB".into()),
            badge_bg: Some("#E2EBF2".into()),
            dot_grid: Some("#C6D5E1".into()),
            unsaved: Some("#F78C2C".into()),
            done: Some("#50C7E7".into()),
            unresolved: Some("#EE4B22".into()),
        },
        CustomThemeSpec {
            name: "medical".into(),
            base: "light".into(),
            canvas: Some("#FAFAFD".into()),
            bg_editor: Some("#FFFFFF".into()),
            bg_sidebar: Some("#FAFAFD".into()),
            bg_ribbon: Some("#EEEFFD".into()),
            bg_tab_bar: Some("#FAFAFD".into()),
            bg_elevated: Some("#EEEFFD".into()),
            bg_code: Some("#F4F5FE".into()),
            border: Some("#E0E2F8".into()),
            border_strong: Some("#C7CAF0".into()),
            text_primary: Some("#122056".into()),
            text_muted: Some("#4A5482".into()),
            text_faint: Some("#878FB5".into()),
            accent: Some("#5B65DC".into()),
            accent_fill: Some("#5B65DC".into()),
            accent_soft: Some("#EEEFFD".into()),
            badge_bg: Some("#EEEFFD".into()),
            dot_grid: Some("#D8DBF5".into()),
            ..Default::default()
        },
    ]
}

pub fn load_custom_themes(vault_root: Option<&Path>, config_dir: &str) -> Vec<CustomThemeSpec> {
    let mut by_name: std::collections::BTreeMap<String, CustomThemeSpec> = builtin_custom_themes()
        .into_iter()
        .map(|spec| (spec.name.clone(), spec))
        .collect();
    if let Some(root) = vault_root {
        let dir = root.join(config_dir).join("themes");
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(spec) = serde_json::from_str::<CustomThemeSpec>(&raw) {
                        by_name.insert(spec.name.clone(), spec);
                    }
                }
            }
        }
    }
    by_name.into_values().collect()
}

pub fn install_sample_theme(vault: &Vault) -> io::Result<PathBuf> {
    let dir = vault.root().join(vault.config_dir()).join("themes");
    fs::create_dir_all(&dir)?;
    let spec = CustomThemeSpec {
        name: "Nord Night".into(),
        base: "dark".into(),
        bg_editor: Some("#2E3440".into()),
        bg_sidebar: Some("#242933".into()),
        bg_ribbon: Some("#242933".into()),
        bg_tab_bar: Some("#242933".into()),
        bg_elevated: Some("#3B4252".into()),
        bg_code: Some("#272C36".into()),
        border: Some("#434C5E".into()),
        text_primary: Some("#ECEFF4".into()),
        text_muted: Some("#D8DEE9".into()),
        accent: Some("#88C0D0".into()),
        accent_soft: Some("#3B4D5E".into()),
        ..Default::default()
    };
    let path = dir.join("nord-night.json");
    let json = serde_json::to_string_pretty(&spec).map_err(io::Error::other)?;
    fs::write(&path, json)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON_FONT_SIZE: f32 = 16.0;

    fn with_installed_fonts<R>(measure: impl FnOnce(&egui::text::Fonts) -> R) -> R {
        let ctx = egui::Context::default();
        ctx.set_fonts(build_font_definitions());
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        ctx.fonts(measure)
    }

    fn text_width(fonts: &egui::text::Fonts, text: &str, font_id: FontId) -> f32 {
        fonts
            .layout_no_wrap(text.to_owned(), font_id, Color32::WHITE)
            .size()
            .x
    }

    #[test]
    fn lowercase_text_and_spaces_have_visible_width_in_every_family() {
        with_installed_fonts(|fonts| {
            for font_id in [FontId::proportional(14.0), semibold(14.0)] {
                let single_letter_width = text_width(fonts, "I", font_id.clone());
                let word_width = text_width(fonts, "Ideas and notes", font_id);
                assert!(word_width > single_letter_width * 8.0);
            }
        });
    }

    #[test]
    fn icons_render_from_the_icon_font_in_every_family() {
        with_installed_fonts(|fonts| {
            for font_id in [FontId::proportional(ICON_FONT_SIZE), semibold(ICON_FONT_SIZE)] {
                for icon in [
                    egui_phosphor::regular::FILE_TEXT,
                    egui_phosphor::regular::FOLDER,
                    egui_phosphor::regular::CARET_RIGHT,
                    egui_phosphor::regular::COLUMNS,
                    egui_phosphor::regular::FLOPPY_DISK,
                ] {
                    let icon_width = text_width(fonts, icon, font_id.clone());
                    assert!((icon_width - ICON_FONT_SIZE).abs() < 1.0, "{icon:?} width {icon_width}");
                }
            }
        });
    }

    #[test]
    fn regular_text_font_precedes_icon_font() {
        let definitions = build_font_definitions();
        let proportional = definitions
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let icon_position = proportional.iter().position(|name| name == FONT_ICONS);
        let regular_position = proportional.iter().position(|name| name == FONT_REGULAR);
        assert!(regular_position < icon_position);
    }

    #[test]
    fn custom_theme_overrides_palette_colors() {
        let spec: CustomThemeSpec = serde_json::from_str(
            r##"{"name":"Test","base":"dark","bg_editor":"#112233","accent":"#AABBCC"}"##,
        )
        .unwrap();
        let pal = spec.to_palette();
        assert_eq!(pal.bg_editor, Color32::from_rgb(0x11, 0x22, 0x33));
        assert_eq!(pal.accent, Color32::from_rgb(0xAA, 0xBB, 0xCC));
        assert_eq!(parse_hex_color("#日本語"), None);
    }

    #[test]
    fn contrast_text_picks_accessible_foreground() {
        assert_eq!(
            contrast_text_on(Color32::from_rgb(112, 83, 229)),
            Color32::WHITE
        );
        assert_eq!(
            contrast_text_on(Color32::from_rgb(168, 130, 255)),
            Color32::from_rgb(28, 28, 28)
        );
        assert_eq!(
            contrast_text_on(Color32::from_rgb(224, 222, 113)),
            Color32::from_rgb(28, 28, 28)
        );
    }

    #[test]
    fn builtin_custom_themes_include_medical_and_colorfull_with_exact_colors() {
        let builtins = builtin_custom_themes();
        let medical = builtins.iter().find(|t| t.name == "medical").unwrap();
        assert!(!medical.is_dark());
        let m_pal = medical.to_palette();
        assert_eq!(m_pal.text_primary, Color32::from_rgb(0x12, 0x20, 0x56));
        assert_eq!(m_pal.accent, Color32::from_rgb(0x5B, 0x65, 0xDC));
        assert_eq!(m_pal.bg_elevated, Color32::from_rgb(0xEE, 0xEF, 0xFD));
        assert_eq!(m_pal.canvas, Color32::from_rgb(0xFA, 0xFA, 0xFD));
        assert_eq!(m_pal.bg_editor, Color32::from_rgb(0xFF, 0xFF, 0xFF));

        let colorfull = builtins.iter().find(|t| t.name == "colorfull").unwrap();
        assert!(!colorfull.is_dark());
        let c_pal = colorfull.to_palette();
        assert_eq!(c_pal.bg_ribbon, Color32::from_rgb(0x20, 0x42, 0x89));
        assert_eq!(c_pal.heading, Color32::from_rgb(0x20, 0x42, 0x89));
        assert_eq!(c_pal.text_primary, Color32::from_rgb(0x1F, 0x2B, 0x45));
        assert_eq!(c_pal.accent, Color32::from_rgb(0xEE, 0x4B, 0x22));
        assert_eq!(c_pal.accent_fill, Color32::from_rgb(0x20, 0x42, 0x89));
        assert_eq!(c_pal.unsaved, Color32::from_rgb(0xF7, 0x8C, 0x2C));
        assert_eq!(c_pal.done, Color32::from_rgb(0x50, 0xC7, 0xE7));
        assert_eq!(c_pal.border, Color32::from_rgb(0xD9, 0xE2, 0xE9));
        assert_eq!(c_pal.bg_editor, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    }

    #[test]
    fn load_custom_themes_without_vault_still_provides_builtins() {
        let loaded = load_custom_themes(None, ".cottonmd");
        let names: Vec<&str> = loaded.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["colorfull", "medical"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_obsidian_system_fonts_load_and_measure_cleanly() {
        let defs = build_font_definitions();
        let prop = defs.families.get(&FontFamily::Proportional).unwrap();
        let mono = defs.families.get(&FontFamily::Monospace).unwrap();
        assert_eq!(prop.first().map(String::as_str), Some(FONT_SYSTEM_UI));
        assert_eq!(mono.first().map(String::as_str), Some(FONT_SYSTEM_MONO));

        with_installed_fonts(|fonts| {
            let prop_w = text_width(fonts, "Welcome to CottonMD", FontId::proportional(15.5));
            let mono_w = text_width(fonts, "fn main() {}", FontId::monospace(14.0));
            assert!(prop_w.is_finite() && prop_w > 80.0);
            assert!(mono_w.is_finite() && mono_w > 50.0);
        });
    }
}
