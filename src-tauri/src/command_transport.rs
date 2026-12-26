use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
    time::Duration,
};
use tauri::AppHandle;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::Semaphore,
    time::timeout,
};

const MAX_FRAME: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_CONNECTIONS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List {},
    Describe { id: String },
    Run { id: String },
    Status { run_id: String },
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Response {
    pub version: u8,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    fn success(data: Value) -> Self {
        Self {
            version: 1,
            ok: true,
            data: Some(data),
            error: None,
        }
    }
    fn failure(code: &str) -> Self {
        Self {
            version: 1,
            ok: false,
            data: None,
            error: Some(code.to_string()),
        }
    }
}

fn socket_path() -> Result<PathBuf, &'static str> {
    let raw = std::env::var_os("XDG_RUNTIME_DIR").ok_or("runtime_unavailable")?;
    let dir = PathBuf::from(raw);
    if !dir.is_absolute() {
        return Err("runtime_unavailable");
    }
    let metadata = std::fs::metadata(&dir).map_err(|_| "runtime_unavailable")?;
    if !metadata.is_dir() || metadata.uid() != current_uid() || metadata.mode() & 0o077 != 0 {
        return Err("runtime_unavailable");
    }
    Ok(dir.join("flare-command.sock"))
}

#[cfg(target_os = "linux")]
fn current_uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2)?.parse().ok())
        })
        .unwrap_or(u32::MAX)
}

#[cfg(not(target_os = "linux"))]
fn current_uid() -> u32 {
    u32::MAX
}

fn peer_is_current_user(stream: &UnixStream) -> bool {
    stream
        .peer_cred()
        .map(|cred| cred.uid() == current_uid())
        .unwrap_or(false)
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Ok(path) = socket_path() else {
            tracing::warn!("Local commands require a private XDG_RUNTIME_DIR");
            return;
        };
        if let Err(error) = serve(app, &path).await {
            tracing::warn!(%error, "Local commands unavailable");
        }
    });
}

async fn serve(app: AppHandle, path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        // Never unlink a regular file, a symlink or another running service.
        if metadata.file_type().is_socket()
            && metadata.uid() == current_uid()
            && matches!(timeout(IO_TIMEOUT, UnixStream::connect(path)).await,
                Ok(Err(ref error)) if error.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            std::fs::remove_file(path)?;
        }
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    let limit = std::sync::Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, _) = accept_with_retry(|| listener.accept()).await;
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let _ = handle_stream(stream, move |request| {
                crate::local_commands::dispatch(app, request, permit)
            })
            .await;
        });
    }
}

async fn accept_with_retry<T, F, Fut>(mut accept: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = std::io::Result<T>>,
{
    loop {
        match accept().await {
            Ok(value) => return value,
            Err(error) => {
                tracing::warn!(%error, "Local command socket accept failed, retrying");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn handle_stream<F, Fut>(mut stream: UnixStream, dispatch: F) -> Result<(), ()>
where
    F: FnOnce(Request) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<Value, &'static str>> + Send,
{
    handle_stream_with_timeout(&mut stream, dispatch, IO_TIMEOUT).await
}

async fn handle_stream_with_timeout<F, Fut>(
    stream: &mut UnixStream,
    dispatch: F,
    duration: Duration,
) -> Result<(), ()>
where
    F: FnOnce(Request) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<Value, &'static str>> + Send,
{
    if !peer_is_current_user(stream) {
        return Err(());
    }
    timeout(duration, async {
        let size = stream.read_u32().await.map_err(|_| ())? as usize;
        if size == 0 || size > MAX_FRAME {
            write_response(stream, Response::failure("invalid_request")).await?;
            return Ok(());
        }
        let mut frame = vec![0; size];
        stream.read_exact(&mut frame).await.map_err(|_| ())?;
        let response = match serde_json::from_slice::<Request>(&frame) {
            Ok(request) => match dispatch(request).await {
                Ok(data) => Response::success(data),
                Err(code) => Response::failure(code),
            },
            Err(_) => Response::failure("invalid_request"),
        };
        write_response(stream, response).await
    })
    .await
    .map_err(|_| ())?
}

async fn write_response(stream: &mut UnixStream, response: Response) -> Result<(), ()> {
    let mut bytes = serde_json::to_vec(&response).map_err(|_| ())?;
    if bytes.len() > MAX_FRAME {
        bytes = serde_json::to_vec(&Response::failure("response_too_large")).map_err(|_| ())?;
    }
    stream.write_u32(bytes.len() as u32).await.map_err(|_| ())?;
    stream.write_all(&bytes).await.map_err(|_| ())?;
    stream.shutdown().await.map_err(|_| ())
}

pub async fn client(request: Request) -> Result<Response, &'static str> {
    let path = socket_path()?;
    let mut stream = timeout(IO_TIMEOUT, UnixStream::connect(path))
        .await
        .map_err(|_| "timeout")?
        .map_err(|_| "service_unavailable")?;
    if !peer_is_current_user(&stream) {
        return Err("peer_denied");
    }
    let bytes = serde_json::to_vec(&request).map_err(|_| "invalid_request")?;
    if bytes.len() > MAX_FRAME {
        return Err("invalid_request");
    }
    timeout(IO_TIMEOUT, async {
        stream
            .write_u32(bytes.len() as u32)
            .await
            .map_err(|_| "service_unavailable")?;
        stream
            .write_all(&bytes)
            .await
            .map_err(|_| "service_unavailable")?;
        let size = stream.read_u32().await.map_err(|_| "service_unavailable")? as usize;
        if size == 0 || size > MAX_FRAME {
            return Err("invalid_response");
        }
        let mut frame = vec![0; size];
        stream
            .read_exact(&mut frame)
            .await
            .map_err(|_| "service_unavailable")?;
        let response: Response = serde_json::from_slice(&frame).map_err(|_| "invalid_response")?;
        if response.version != 1
            || response.ok != response.data.is_some()
            || response.ok == response.error.is_some()
        {
            return Err("invalid_response");
        }
        Ok(response)
    })
    .await
    .map_err(|_| "timeout")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn round_trip_and_invalid_or_oversized_frames() {
        let dir = std::env::temp_dir().join(format!(
            "flare-cmd-test-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("s");
        let listener = UnixListener::bind(&path).unwrap();
        let task = tokio::spawn(async move {
            for _ in 0..5 {
                let (stream, _) = listener.accept().await.unwrap();
                let _ = handle_stream(stream, |r| async move {
                    match r {
                        Request::List {} => Ok(json!([{"id":"safe"}])),
                        _ => Err("denied"),
                    }
                })
                .await;
            }
        });
        let mut stream = UnixStream::connect(&path).await.unwrap();
        let bytes = serde_json::to_vec(&Request::List {}).unwrap();
        stream.write_u32(bytes.len() as u32).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
        let n = stream.read_u32().await.unwrap() as usize;
        let mut out = vec![0; n];
        stream.read_exact(&mut out).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Response>(&out).unwrap(),
            Response::success(json!([{"id":"safe"}]))
        );
        for length in [0_u32, (MAX_FRAME + 1) as u32] {
            let mut stream = UnixStream::connect(&path).await.unwrap();
            stream.write_u32(length).await.unwrap();
            let n = stream.read_u32().await.unwrap() as usize;
            let mut out = vec![0; n];
            stream.read_exact(&mut out).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Response>(&out)
                    .unwrap()
                    .error
                    .as_deref(),
                Some("invalid_request")
            );
        }
        let mut stream = UnixStream::connect(&path).await.unwrap();
        let invalid = br#"{"command":"run","id":"x","input":"private"}"#;
        stream.write_u32(invalid.len() as u32).await.unwrap();
        stream.write_all(invalid).await.unwrap();
        let n = stream.read_u32().await.unwrap() as usize;
        let mut out = vec![0; n];
        stream.read_exact(&mut out).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Response>(&out)
                .unwrap()
                .error
                .as_deref(),
            Some("invalid_request")
        );
        let mut stream = UnixStream::connect(&path).await.unwrap();
        let denied = serde_json::to_vec(&Request::Describe {
            id: "revoked".into(),
        })
        .unwrap();
        stream.write_u32(denied.len() as u32).await.unwrap();
        stream.write_all(&denied).await.unwrap();
        let n = stream.read_u32().await.unwrap() as usize;
        let mut out = vec![0; n];
        stream.read_exact(&mut out).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Response>(&out)
                .unwrap()
                .error
                .as_deref(),
            Some("denied")
        );
        task.await.unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn rejects_unknown_fields_and_invalid_shapes() {
        assert!(
            serde_json::from_str::<Request>(r#"{"command":"run","id":"ok","input":"secret"}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<Request>(r#"{"command":"status","id":"x"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"command":"list","id":"extra"}"#).is_err());
    }

    #[tokio::test]
    async fn idle_peer_times_out() {
        let path = std::env::temp_dir().join(format!("flare-timeout-{}", uuid::Uuid::new_v4()));
        let listener = UnixListener::bind(&path).unwrap();
        let client = UnixStream::connect(&path).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let _client = client;
        let mut server = server;
        let result = handle_stream_with_timeout(
            &mut server,
            |_| async { Ok(Value::Null) },
            Duration::from_millis(20),
        )
        .await;
        assert!(result.is_err());
        drop(listener);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn accept_error_backs_off_then_accepts_next_connection() {
        let mut results = std::collections::VecDeque::from([
            Err(std::io::Error::from(std::io::ErrorKind::Other)),
            Ok(42),
        ]);
        let start = tokio::time::Instant::now();
        let accepted = accept_with_retry(|| {
            std::future::ready(results.pop_front().expect("test accept result"))
        })
        .await;
        assert!(start.elapsed() >= Duration::from_millis(100));
        assert_eq!(accepted, 42);
        assert!(results.is_empty());
    }
}
