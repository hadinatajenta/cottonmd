use std::path::PathBuf;

use eframe::egui;

use crate::shell::center::CenterViews;
use crate::shell::widgets::pick_vault_folder;
use crate::shell::{center, left_sidebar, modals, ribbon, right_sidebar, status_bar};
use crate::shortcuts::handle_shortcuts;
use crate::state::AppState;
use crate::theme::{apply_palette, Palette};

#[derive(Clone, Copy)]
struct AppliedTheme {
    is_dark: bool,
    custom_hash: u64,
    palette: Palette,
}

pub struct CottonMdApp {
    state: AppState,
    views: CenterViews,
    applied_theme: Option<AppliedTheme>,
}

impl CottonMdApp {
    pub fn new(initial_vault: Option<PathBuf>, initial_uri: Option<String>) -> Self {
        Self {
            state: AppState::new_with_uri(initial_vault, initial_uri.as_deref()),
            views: CenterViews::default(),
            applied_theme: None,
        }
    }

    fn resolve_palette(&mut self, ctx: &egui::Context) -> Palette {
        let is_dark = self.state.dark_mode;
        let custom_hash = self.state.active_theme_hash();
        if let Some(applied) = self
            .applied_theme
            .filter(|a| a.is_dark == is_dark && a.custom_hash == custom_hash)
        {
            return applied.palette;
        }
        let (eff_dark, target_pal) = self.state.resolve_active_palette();
        let palette = apply_palette(ctx, eff_dark, target_pal);
        self.applied_theme = Some(AppliedTheme {
            is_dark,
            custom_hash,
            palette,
        });
        palette
    }
}

impl eframe::App for CottonMdApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.state.bind_repaint_context(ctx);
        self.state.poll_fs_events();
        self.state.poll_autosave(ctx);
        self.state.poll_sync_tasks(ctx);

        let pal = self.resolve_palette(ctx);
        if handle_shortcuts(ctx, &mut self.state) {
            pick_vault_folder(&mut self.state);
        }
        ribbon::show(ctx, &mut self.state, pal);
        status_bar::show(ctx, &self.state, pal);
        left_sidebar::show(ctx, &mut self.state, pal);
        right_sidebar::show(ctx, &mut self.state, pal);
        center::show(ctx, &mut self.state, &mut self.views, pal);
        modals::show(ctx, &mut self.state, pal);
    }
}
