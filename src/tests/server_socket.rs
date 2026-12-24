use super::TmpDir;
use crate::server_socket::ServerSocket;
use std::{fs, os::unix::fs::symlink};
use tokio::net::{UnixListener, UnixStream};

#[tokio::test]
async fn concurrent_starters_recover_a_stale_socket_only_once() {
    let dir = TmpDir::new("ftg-bind");
    let path = dir.join("socket");

    drop(UnixListener::bind(&path).unwrap());

    let (first, second) = tokio::join!(ServerSocket::bind(&path), ServerSocket::bind(&path));

    assert_ne!(first.is_ok(), second.is_ok());
    let winner = first.or(second).unwrap();

    assert!(UnixStream::connect(&path).await.is_ok());
    drop(winner);
    assert!(!path.exists());
}

#[tokio::test]
async fn bind_and_cleanup_preserve_non_socket_entries_and_replacements() {
    let dir = TmpDir::new("ftg-bind");
    let path = dir.join("socket");
    let link = dir.join("link");
    let live = ServerSocket::bind(&path).await.unwrap();

    symlink(&path, &link).unwrap();
    assert!(ServerSocket::bind(&link).await.is_err());
    assert!(link.is_symlink());
    assert!(ServerSocket::connect(&link).await.is_err());
    fs::remove_file(&path).unwrap();
    fs::write(&path, "keep me").unwrap();
    drop(live);
    assert!(ServerSocket::bind(&path).await.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep me");
}
