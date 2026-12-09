use eframe::egui::{self, Key, Modifiers};

use crate::commands::{all_commands, parse_shortcut, shortcut_for, CommandId};
use crate::state::AppState;

#[must_use]
pub fn handle_shortcuts(ctx: &egui::Context, state: &mut AppState) -> bool {
    let is_typing = ctx.wants_keyboard_input();
    let mut triggered_commands: Vec<CommandId> = Vec::new();
    let mut should_pick_vault = false;

    ctx.input_mut(|input| {
        if state.any_modal_open() && input.consume_key(Modifiers::NONE, Key::Escape) {
            state.close_all_modals();
        }
        if !is_typing && input.consume_key(Modifiers::NONE, Key::Slash) {
            state.focus_file_filter();
        }
        if input.consume_key(Modifiers::COMMAND, Key::K) {
            triggered_commands.push(CommandId::QuickSwitcher);
        }
        if input.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::ArrowLeft) {
            triggered_commands.push(CommandId::NavigateBack);
        }
        if input.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::ArrowRight) {
            triggered_commands.push(CommandId::NavigateForward);
        }

        for spec in all_commands() {
            let shortcut = shortcut_for(spec, &state.config.hotkeys);
            if let Some((mods, key)) = parse_shortcut(shortcut) {
                let needs_typing_guard = mods.is_none() || mods == Modifiers::SHIFT;
                if (!needs_typing_guard || !is_typing) && input.consume_key(mods, key) {
                    triggered_commands.push(spec.id);
                }
            }
        }
    });

    for cmd in triggered_commands {
        if state.execute_command(cmd) {
            should_pick_vault = true;
        }
    }
    should_pick_vault
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::NoteViewMode;

    fn press_command_key(state: &mut AppState, key: Key) -> bool {
        let ctx = egui::Context::default();
        let key_event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let raw_input = egui::RawInput {
            modifiers: Modifiers::COMMAND,
            events: vec![key_event],
            ..Default::default()
        };
        let mut should_pick_vault_folder = false;
        let _ = ctx.run(raw_input, |ctx| {
            should_pick_vault_folder = handle_shortcuts(ctx, state);
        });
        should_pick_vault_folder
    }

    #[test]
    fn command_o_requests_vault_picker_without_opening_quick_switcher() {
        let mut state = AppState::empty();
        assert!(press_command_key(&mut state, Key::O));
        assert!(!state.show_quick_switcher);
    }

    #[test]
    fn command_p_and_command_k_toggle_quick_switcher_without_vault_picker() {
        for key in [Key::P, Key::K] {
            let mut state = AppState::empty();
            assert!(!press_command_key(&mut state, key));
            assert!(state.show_quick_switcher);
        }
    }

    #[test]
    fn editor_mode_cycles_through_edit_split_preview() {
        let mut state = AppState::empty();
        state
            .workspace
            .open_note("a.md", "# A", NoteViewMode::Edit, false, true);
        let _ = press_command_key(&mut state, Key::E);
        assert!(matches!(
            state.workspace.focused_pane().active().kind,
            crate::workspace::TabKind::Note { mode: NoteViewMode::Split, .. }
        ));
        let _ = press_command_key(&mut state, Key::E);
        assert!(matches!(
            state.workspace.focused_pane().active().kind,
            crate::workspace::TabKind::Note { mode: NoteViewMode::Preview, .. }
        ));
        let _ = press_command_key(&mut state, Key::E);
        assert!(matches!(
            state.workspace.focused_pane().active().kind,
            crate::workspace::TabKind::Note { mode: NoteViewMode::Edit, .. }
        ));
    }

    #[test]
    fn escape_is_not_consumed_when_no_modal_is_open() {
        let mut state = AppState::empty();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut esc_still_available = false;
        let _ = ctx.run(raw_input, |ctx| {
            let _ = handle_shortcuts(ctx, &mut state);
            esc_still_available = ctx.input(|i| i.key_pressed(Key::Escape));
        });
        assert!(esc_still_available);
    }
}
