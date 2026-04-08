use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, Mutex};

struct RpcError {
    code: i64,
    message: String,
}

#[derive(Clone)]
pub struct DaemonConnection {
    writer_tx: mpsc::Sender<Vec<u8>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>>>,
    next_id: Arc<Mutex<u64>>,
}

impl DaemonConnection {
    pub async fn connect(
        host: &str,
        port: u16,
    ) -> Result<(Self, mpsc::Receiver<(String, Value)>), String> {
        let addr = format!("{}:{}", host, port);
        let stream = TcpStream::connect(&addr)
            .await
            .map_err(|e| e.to_string())?;
        let (reader, writer) = stream.into_split();

        let (writer_tx, writer_rx) = mpsc::channel::<Vec<u8>>(64);
        let (event_tx, event_rx) = mpsc::channel::<(String, Value)>(256);
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tokio::spawn(Self::writer_loop(writer, writer_rx));

        let reader_pending = pending.clone();
        tokio::spawn(Self::reader_loop(reader, reader_pending, event_tx));

        Ok((
            Self {
                writer_tx,
                pending,
                next_id: Arc::new(Mutex::new(1)),
            },
            event_rx,
        ))
    }

    async fn writer_loop(
        mut writer: tokio::net::tcp::OwnedWriteHalf,
        mut rx: mpsc::Receiver<Vec<u8>>,
    ) {
        while let Some(data) = rx.recv().await {
            let len = data.len() as u32;
            if writer.write_all(&len.to_be_bytes()).await.is_err() {
                break;
            }
            if writer.write_all(&data).await.is_err() {
                break;
            }
        }
    }

    async fn reader_loop(
        mut reader: tokio::net::tcp::OwnedReadHalf,
        pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>>>,
        event_tx: mpsc::Sender<(String, Value)>,
    ) {
        loop {
            let mut len_buf = [0u8; 4];
            if reader.read_exact(&mut len_buf).await.is_err() {
                break;
            }
            let len = u32::from_be_bytes(len_buf) as usize;
            if len > 10 * 1024 * 1024 {
                break;
            }

            let mut payload = vec![0u8; len];
            if reader.read_exact(&mut payload).await.is_err() {
                break;
            }

            let msg: Value = match serde_json::from_slice(&payload) {
                Ok(v) => v,
                Err(_) => continue,
            };

            if let Some(id) = msg.get("id").and_then(|v| v.as_u64()) {
                let result = if let Some(r) = msg.get("result") {
                    Ok(r.clone())
                } else if let Some(e) = msg.get("error") {
                    Err(RpcError {
                        code: e.get("code").and_then(|v| v.as_i64()).unwrap_or(-1),
                        message: e
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                } else {
                    Ok(Value::Null)
                };
                let mut map = pending.lock().await;
                if let Some(tx) = map.remove(&id) {
                    let _ = tx.send(result);
                }
            } else if let Some(method) = msg.get("method").and_then(|v| v.as_str()) {
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                let _ = event_tx.send((method.to_string(), params)).await;
            }
        }
    }

    pub async fn send_request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = {
            let mut next = self.next_id.lock().await;
            let id = *next;
            *next += 1;
            id
        };

        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        let payload = serde_json::to_vec(&request).map_err(|e| e.to_string())?;

        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().await;
            map.insert(id, tx);
        }

        self.writer_tx
            .send(payload)
            .await
            .map_err(|_| "连接已断开".to_string())?;

        match tokio::time::timeout(Duration::from_secs(10), rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(e))) => Err(format!("RPC错误 {}: {}", e.code, e.message)),
            Ok(Err(_)) => Err("连接已断开".to_string()),
            Err(_) => Err("请求超时".to_string()),
        }
    }
}
