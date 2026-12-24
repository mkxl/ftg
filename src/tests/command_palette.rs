use crate::{
    command::Command,
    command_palette::{CommandPalette, PaletteAction},
    config::Config,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mkutils::KeyBinding;
use ratatui::{Terminal, backend::TestBackend, buffer::Cell, style::Modifier};

fn press(palette: &mut CommandPalette, code: KeyCode) -> PaletteAction {
    palette.on_key_event(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn navigation_runs_the_configured_command_and_arguments() {
    let mut config = Config::try_default().unwrap();

    config.key_map.set_bindings(vec![
        KeyBinding {
            keys: vec![KeyEvent::new(KeyCode::Up, KeyModifiers::ALT)],
            binding: Command::ScrollUp(37),
        },
        KeyBinding {
            keys: vec![KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)],
            binding: Command::ScrollDown(42),
        },
    ]);

    let mut palette = CommandPalette::new(&config);

    for ch in "SCROLL".chars() {
        press(&mut palette, KeyCode::Char(ch));
    }
    press(&mut palette, KeyCode::Down);
    press(&mut palette, KeyCode::Down);
    assert!(matches!(
        press(&mut palette, KeyCode::Enter),
        PaletteAction::Execute(Command::ScrollDown(42))
    ));
    press(&mut palette, KeyCode::Up);
    assert!(matches!(
        press(&mut palette, KeyCode::Enter),
        PaletteAction::Execute(Command::ScrollUp(37))
    ));
    press(&mut palette, KeyCode::Char('x'));
    assert!(matches!(press(&mut palette, KeyCode::Enter), PaletteAction::Ignore));
    press(&mut palette, KeyCode::Backspace);
    assert!(matches!(
        press(&mut palette, KeyCode::Enter),
        PaletteAction::Execute(Command::ScrollUp(37))
    ));
}

#[test]
fn short_palette_keeps_selected_result_visible_and_displays_empty_filter_results() {
    let config = Config::try_default().unwrap();
    let mut palette = CommandPalette::new(&config);
    let mut terminal = Terminal::new(TestBackend::new(38, 5)).unwrap();

    for _ in 0..config.key_map.bindings().len() {
        press(&mut palette, KeyCode::Down);
    }
    terminal.draw(|frame| palette.render(&config, frame)).unwrap();

    let selected_text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
        .map(Cell::symbol)
        .collect();

    assert!(selected_text.contains("Next tab"));
    press(&mut palette, KeyCode::Char('z'));
    terminal.draw(|frame| palette.render(&config, frame)).unwrap();

    let text: String = terminal.backend().buffer().content().iter().map(Cell::symbol).collect();

    assert!(text.contains("Filter: z"));
    assert!(text.contains("No matching commands"));
}
