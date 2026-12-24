use super::TmpDir;
use crate::{
    buffer_map::{BufferMap, FileIdentity},
    config::Config,
    window::Window,
    window_map::WindowMap,
};
use mkutils::PointU16;
use std::{fs, os::unix::fs::symlink};
use tokio::net::UnixStream;

#[test]
fn equal_inode_numbers_on_different_devices_are_distinct() {
    let mut buffers = BufferMap::new();
    let (a, load_a) = buffers.get_or_insert(FileIdentity::Existing { device: 1, inode: 42 });
    let (b, load_b) = buffers.get_or_insert(FileIdentity::Existing { device: 2, inode: 42 });

    assert_ne!(a, b);
    assert!(load_a && load_b);
}

#[tokio::test]
async fn hard_links_share_loads_and_missing_paths_share_editable_empty_buffers() {
    let dir = TmpDir::new("ftg-buffers");
    let mut buffers = BufferMap::new();
    let file = dir.join("file");
    let link = dir.join("link");
    let alias = dir.join("alias");
    let missing = dir.join("new/file");

    fs::write(&file, "hello").unwrap();
    fs::hard_link(&file, &link).unwrap();
    symlink(&dir.0, &alias).unwrap();

    let (id, load) = buffers.get_or_insert_from_filepath(&file).await.unwrap();

    assert!(load);
    assert_eq!(buffers.get_or_insert_from_filepath(&link).await.unwrap(), (id, false));

    let (new_id, load) = buffers.get_or_insert_from_filepath(&missing).await.unwrap();

    assert!(!load);
    assert_ne!(id, new_id);
    assert_eq!(buffers.get_mut(&new_id).unwrap().rope().len_bytes(), 0);
    assert_eq!(
        buffers
            .get_or_insert_from_filepath(&alias.join("new/file"))
            .await
            .unwrap(),
        (new_id, false)
    );
    assert!(!missing.exists());
    assert!(buffers.get_or_insert_from_filepath(&file.join("child")).await.is_err());
}

#[tokio::test]
async fn close_keeps_inactive_shared_tabs_until_the_last_window_closes() {
    let dir = TmpDir::new("ftg-buffers");
    let mut buffers = BufferMap::new();
    let path = dir.join("new");
    let (shared, _) = buffers.get_or_insert_from_filepath(&path).await.unwrap();
    let (other, _) = buffers.get_or_insert_from_filepath(&dir.join("other")).await.unwrap();
    let config = Config::try_default().unwrap();
    let mut windows = WindowMap::new();
    let (first_socket, second_socket) = UnixStream::pair().unwrap();
    let mut first = Window::new(first_socket.into(), PointU16::new(80, 24), &config.key_map).unwrap();
    let mut second = Window::new(second_socket.into(), PointU16::new(80, 24), &config.key_map).unwrap();
    let first_id = first.window_id();
    let second_id = second.window_id();

    first.push(shared, None);
    second.push(shared, None);
    second.push(other, None);
    windows.insert(first);
    windows.insert(second);
    windows.remove(&first_id, &mut buffers);
    assert!(buffers.get_mut(&shared).is_some());
    windows.remove(&second_id, &mut buffers);
    assert!(buffers.get_mut(&shared).is_none());
    assert!(buffers.get_mut(&other).is_none());
    assert_ne!(buffers.get_or_insert_from_filepath(&path).await.unwrap().0, shared);
}
