use crate::{
    buffer_map::BufferMap,
    config::Config,
    task::{LoadBuffer, Task, TaskOutput},
    tests::{TmpDir, window::make_window},
    window::Window,
};
use camino::Utf8Path;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use mkutils::{Output, PointU16};
use std::{fs, os::unix::fs::symlink};
use ulid::Ulid;

const SAVE: KeyEvent = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);

async fn press(window: &mut Window, config: &Config, buffers: &mut BufferMap, key: KeyEvent) {
    let mut shared = false;
    let output = window
        .on_crossterm_event(config, buffers, Event::Key(key), &mut shared)
        .await;

    assert!(matches!(output, Output::Ok(())));
}

async fn load(buffers: &mut BufferMap, id: Ulid, path: &Utf8Path) {
    let task = Task::from(LoadBuffer::new(id, path.to_owned()));
    let TaskOutput::BufferLoaded(loaded) = task.into_task_output().await.unwrap();

    buffers
        .get_mut(&id)
        .unwrap()
        .finish_loading(loaded.rope, loaded.file_version);
}

#[tokio::test]
async fn shared_windows_save_in_order_through_file_aliases() {
    let dir = TmpDir::new("ftg-save");
    let path = dir.join("source.txt");
    let alias = dir.join("hardlink");
    let link = dir.join("symlink");
    let contents = "界\r\ncafé\n";
    let mut buffers = BufferMap::new();
    let (mut first, _first_client, config) = make_window(PointU16::new(80, 24));
    let (mut second, _second_client, _) = make_window(PointU16::new(80, 24));

    fs::write(&path, contents).unwrap();
    fs::hard_link(&path, &alias).unwrap();
    symlink(&alias, &link).unwrap();

    let (id, _) = buffers.get_or_insert_from_filepath(&path).await.unwrap();

    load(&mut buffers, id, &path).await;
    first.push(id, Some(path.clone()));
    second.push(id, Some(link.clone()));
    press(&mut first, &config, &mut buffers, KeyCode::Char('λ').into()).await;
    press(&mut second, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("λ{contents}"));

    press(&mut first, &config, &mut buffers, KeyCode::Backspace.into()).await;
    press(&mut first, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&alias).unwrap(), contents);
    assert!(link.is_symlink());
    for file in [&path, &alias, &link] {
        assert_eq!(buffers.get_or_insert_from_filepath(file).await.unwrap(), (id, false));
    }
}

#[tokio::test]
async fn save_targets_only_the_active_file_tab() {
    let dir = TmpDir::new("ftg-save-tabs");
    let first = dir.join("first");
    let second = dir.join("second");
    let mut buffers = BufferMap::new();
    let (mut window, _client, config) = make_window(PointU16::new(80, 24));

    press(&mut window, &config, &mut buffers, SAVE).await;
    for path in [&first, &second] {
        fs::write(path, "original").unwrap();

        let (id, _) = buffers.get_or_insert_from_filepath(path).await.unwrap();

        load(&mut buffers, id, path).await;
        window.push(id, Some(path.clone()));
        press(&mut window, &config, &mut buffers, KeyCode::Char('!').into()).await;
    }

    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&first).unwrap(), "original");
    assert_eq!(fs::read_to_string(&second).unwrap(), "!original");

    let (id, _) = buffers.get_or_insert_from_filepath(&first).await.unwrap();

    window.push(id, None);
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&first).unwrap(), "original");
}

#[tokio::test]
async fn pending_and_failed_loads_cannot_save_placeholder_text() {
    let dir = TmpDir::new("ftg-save-load");
    let path = dir.join("invalid.txt");
    let mut buffers = BufferMap::new();
    let (mut window, _client, config) = make_window(PointU16::new(80, 24));

    fs::write(&path, [0xff]).unwrap();

    let (id, _) = buffers.get_or_insert_from_filepath(&path).await.unwrap();

    window.push(id, Some(path.clone()));
    press(&mut window, &config, &mut buffers, KeyCode::Char('x').into()).await;
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read(&path).unwrap(), [0xff]);
    assert_eq!(buffers.get(&id).unwrap().rope().len_bytes(), 0);

    let task = Task::from(LoadBuffer::new(id, path.clone()));

    assert!(task.into_task_output().await.is_err());
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read(&path).unwrap(), [0xff]);
}

#[tokio::test]
async fn missing_replaced_and_modified_targets_preserve_edits_and_keep_window_open() {
    let dir = TmpDir::new("ftg-save-retry");
    let path = dir.join("target");
    let moved = dir.join("moved");
    let mut buffers = BufferMap::new();
    let (mut window, _client, config) = make_window(PointU16::new(80, 24));

    fs::write(&path, "").unwrap();

    let (id, _) = buffers.get_or_insert_from_filepath(&path).await.unwrap();

    load(&mut buffers, id, &path).await;
    window.push(id, Some(path.clone()));
    press(&mut window, &config, &mut buffers, KeyCode::Char('é').into()).await;
    fs::rename(&path, &moved).unwrap();
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert!(!path.exists());
    fs::write(&path, "different inode").unwrap();
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&path).unwrap(), "different inode");

    fs::rename(&moved, &path).unwrap();
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&path).unwrap(), "é");
    press(&mut window, &config, &mut buffers, KeyCode::Backspace.into()).await;
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read(&path).unwrap(), b"");

    fs::write(&path, "external edit").unwrap();
    press(&mut window, &config, &mut buffers, SAVE).await;
    assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
}
