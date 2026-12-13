//! The app's connection to an authority server: [`Connection::connect`]
//! does the handshake of [`crate::wire`], then requests and their answers
//! travel over it, and the server's pushes come out of the receiver it
//! returns.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use crate::error::NetError;
use crate::invite::{CampaignId, ServerUrl};
use crate::keys::SecretKey;
use crate::wire::{self, Challenge, DenyReason, Frame, Hello, ReplyBody, Request, RequestBody, ServerReply, ServerRequest, Welcome, APP_VERSION, PROTOCOL_VERSION};

/// How long a request waits for its answer.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// How long connecting (TCP, TLS, the handshake) may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// How often an idle connection is pinged (proxies close silent ones).
const KEEPALIVE: Duration = Duration::from_secs(25);

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<ReplyBody, String>>>>>;

/// A push from the server: a campaign message for this device.
pub type Push = (CampaignId, Vec<u8>);

/// A live connection to an authority server. Cheap to share (`Arc`).
#[derive(Debug)]
pub struct Connection {
    server: ServerUrl,
    out: mpsc::UnboundedSender<Message>,
    pending: Pending,
    next: AtomicU64,
    closed: Arc<AtomicBool>,
    closed_notify: Arc<Notify>,
    admin: bool,
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(wire::MAX_MESSAGE)).max_frame_size(Some(wire::MAX_MESSAGE))
}

impl Connection {
    /// Connects to `server` as the device `secret`. `tls` is used for
    /// `https://` servers ([`crate::config::OnlineSettings::tls`]).
    pub async fn connect(server: &ServerUrl, secret: &SecretKey, tls: Arc<rustls::ClientConfig>) -> Result<(Connection, mpsc::UnboundedReceiver<Push>), NetError> {
        tokio::time::timeout(CONNECT_TIMEOUT, Self::connect_inner(server, secret, tls)).await.map_err(|_| NetError::Connect(format!("{} did not answer in time", server.host())))?
    }

    async fn connect_inner(server: &ServerUrl, secret: &SecretKey, tls: Arc<rustls::ClientConfig>) -> Result<(Connection, mpsc::UnboundedReceiver<Push>), NetError> {
        let connector = server.is_tls().then_some(tokio_tungstenite::Connector::Rustls(tls));
        let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(server.ws_url(), Some(ws_config()), true, connector).await.map_err(|e| NetError::Connect(format!("{}: {e}", server.host())))?;
        let (mut sink, mut stream) = ws.split();
        // 1. The challenge.
        let challenge: Challenge = match next_text(&mut stream).await? {
            Some(t) => serde_json::from_str(&t).map_err(|e| NetError::Protocol(format!("this is not a chummer-rs authority server ({e})")))?,
            None => return Err(NetError::Connection("the server closed the connection".into())),
        };
        // 2. Hello, signed.
        let device = secret.public();
        let sig = secret.sign(&wire::hello_message(&challenge.nonce, &device));
        let hello = Hello { protocol: PROTOCOL_VERSION, app_version: APP_VERSION.to_owned(), device, signature: wire::signature_hex(&sig) };
        sink.send(Message::text(serde_json::to_string(&hello).expect("serialises"))).await.map_err(NetError::connection)?;
        // 3. Welcome.
        let welcome: Welcome = match next_text(&mut stream).await? {
            Some(t) => serde_json::from_str(&t).map_err(|e| NetError::Protocol(e.to_string()))?,
            None if challenge.protocol != PROTOCOL_VERSION => {
                return Err(NetError::Denied(DenyReason::VersionGap { client: PROTOCOL_VERSION, server: challenge.protocol, client_app: APP_VERSION.to_owned(), server_app: challenge.app_version }))
            }
            None => return Err(NetError::Connection("the server closed the connection".into())),
        };
        let admin = match welcome {
            Welcome::Accepted { admin } => admin,
            Welcome::Denied(d) => return Err(NetError::Denied(d)),
        };

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
        let (push_tx, push_rx) = mpsc::unbounded_channel::<Push>();
        let pending: Pending = Arc::default();
        let closed = Arc::new(AtomicBool::new(false));
        let closed_notify = Arc::new(Notify::new());
        let conn = Connection { server: server.clone(), out: out_tx.clone(), pending: pending.clone(), next: AtomicU64::new(1), closed: closed.clone(), closed_notify: closed_notify.clone(), admin };

        // Writer: everything the app sends, and keep-alive pings.
        let w_closed = closed.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(KEEPALIVE);
            tick.tick().await;
            loop {
                tokio::select! {
                    m = out_rx.recv() => match m {
                        Some(m) => {
                            let close = matches!(m, Message::Close(_));
                            if sink.send(m).await.is_err() || close {
                                break;
                            }
                        }
                        None => break,
                    },
                    _ = tick.tick() => {
                        if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                }
                if w_closed.load(Ordering::Acquire) {
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
            }
            let _ = sink.close().await;
        });

        // Reader: answers to their requests, pushes to the receiver.
        let r_pending = pending.clone();
        tokio::spawn(async move {
            while let Some(m) = stream.next().await {
                let bytes = match m {
                    Ok(Message::Binary(b)) => b,
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => continue,
                };
                match wire::decode::<Frame>(&bytes) {
                    Ok(Frame::Reply { id, body }) => {
                        if let Some(tx) = r_pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                            let _ = tx.send(body);
                        }
                    }
                    Ok(Frame::Push { campaign, payload }) => {
                        let _ = push_tx.send((campaign, payload));
                    }
                    Err(e) => tracing::warn!("unreadable message from the server: {e}"),
                }
            }
            closed.store(true, Ordering::Release);
            // Requests still waiting fail now.
            r_pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
            closed_notify.notify_waiters();
            drop(out_tx);
        });
        Ok((conn, push_rx))
    }

    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    /// This device is one of the server's admins.
    pub fn is_admin(&self) -> bool {
        self.admin
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Waits until the connection is gone.
    pub async fn closed(&self) {
        while !self.is_closed() {
            let n = self.closed_notify.notified();
            if self.is_closed() {
                break;
            }
            // Woken by the reader, or check again now and then.
            let _ = tokio::time::timeout(Duration::from_secs(5), n).await;
        }
    }

    /// Closes the connection.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.out.send(Message::Close(None));
        self.closed_notify.notify_waiters();
    }

    /// Sends a request and waits for its answer.
    pub async fn request(&self, body: RequestBody) -> Result<ReplyBody, NetError> {
        if self.is_closed() {
            return Err(NetError::Connection("not connected".into()));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        if self.out.send(Message::binary(wire::encode(&Request { id, body }))).is_err() {
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err(NetError::Connection("not connected".into()));
        }
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Ok(body))) => Ok(body),
            Ok(Ok(Err(e))) => Err(NetError::Remote(e)),
            Ok(Err(_)) => Err(NetError::Connection("the connection was lost".into())),
            Err(_) => {
                self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                Err(NetError::Connection("the server did not answer in time".into()))
            }
        }
    }

    /// A campaign message and its answer (both encoded by the sync layer).
    pub async fn campaign(&self, campaign: CampaignId, payload: Vec<u8>) -> Result<Vec<u8>, NetError> {
        match self.request(RequestBody::Campaign { campaign, payload }).await? {
            ReplyBody::Campaign(b) => Ok(b),
            other => Err(NetError::Protocol(format!("unexpected answer {other:?}"))),
        }
    }

    /// A server administration request.
    pub async fn server_request(&self, r: ServerRequest) -> Result<ServerReply, NetError> {
        match self.request(RequestBody::Server(r)).await? {
            ReplyBody::Server(b) => Ok(b),
            other => Err(NetError::Protocol(format!("unexpected answer {other:?}"))),
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

async fn next_text<S>(stream: &mut S) -> Result<Option<String>, NetError>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(m) = stream.next().await {
        match m.map_err(NetError::connection)? {
            Message::Text(t) => return Ok(Some(t.to_string())),
            Message::Close(_) => return Ok(None),
            _ => continue,
        }
    }
    Ok(None)
}
