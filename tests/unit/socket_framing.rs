use super::*;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

#[tokio::test]
async fn reads_one_newline_terminated_frame() {
    let (mut client, mut server) = UnixStream::pair().unwrap();
    client.write_all(b"PING\r\n").await.unwrap();
    assert_eq!(socket_get_limited(&mut server, 64).await.unwrap(), "PING");
}

#[tokio::test]
async fn rejects_empty_frames() {
    let (mut client, mut server) = UnixStream::pair().unwrap();
    client.write_all(b"\n").await.unwrap();
    assert_eq!(
        socket_get_limited(&mut server, 64)
            .await
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn rejects_oversized_frames() {
    let (mut client, mut server) = UnixStream::pair().unwrap();
    client.write_all(b"12345").await.unwrap();
    assert_eq!(
        socket_get_limited(&mut server, 4).await.unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn rejects_unterminated_frames_on_eof() {
    let (mut client, mut server) = UnixStream::pair().unwrap();
    client.write_all(b"PING").await.unwrap();
    drop(client);
    assert_eq!(
        socket_get_limited(&mut server, 64)
            .await
            .unwrap_err()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[tokio::test]
async fn rejects_newline_injection_on_send() {
    let (mut client, _server) = UnixStream::pair().unwrap();
    assert_eq!(
        socket_send(&mut client, "PING\nSTATUS")
            .await
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
}
