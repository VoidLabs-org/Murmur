//! Starts the real API and gateway for a test, which then talks to them over the network.
//!
//! Needs Postgres and Redis, so run `just up` first. A test gets its own database from
//! `sqlx::test`. Turn off sqlx's own migrations, because the API applies them:
//!
//! ```ignore
//! #[sqlx::test(migrations = false)]
//! async fn name_of_the_behaviour(db: PgPool) {
//!     let mut setup = Setup::new(db);
//!     setup.gateway.identify_timeout = Duration::from_millis(100);
//!     let murmur = setup.start().await;
//! }
//! ```

pub mod logs;
pub mod redis_proxy;

use std::{env, net::SocketAddr, time::Duration};

use axum::Router;
use futures_util::{SinkExt, StreamExt};
use murmur_common::{
    config::RedisSettings,
    http::{TaskTracker, serve_until},
};
use murmur_db::PgPool;
use murmur_protocol::{
    AuthResponse, ClientFrame, ClientOp, CreateInviteRequest, CreateServerRequest,
    EditMessageRequest, ErrorCode, ErrorResponse, GatewayFrame, GatewayOp, Invite, LoginRequest,
    Message as ChatMessage, MessageList, RefreshRequest, RefreshResponse, RegisterRequest, Secret,
    SendMessageRequest, ServerWithChannels,
};
use reqwest::{Response, StatusCode};
use tokio::{
    net::{TcpSocket, TcpStream},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, client_async, connect_async, tungstenite::Message,
};
use uuid::Uuid;

/// What the services will start with. Change the settings before calling [`Setup::start`].
pub struct Setup {
    pub db: PgPool,
    pub api: murmur_api::Settings,
    pub gateway: murmur_gateway::Settings,
    /// Makes the gateway's sockets hold about this many bytes for a client that does not read. The
    /// system's default can be several MB.
    pub gateway_send_buffer: Option<u32>,
}

impl Setup {
    /// The default settings, with a Redis key prefix no other test uses.
    pub fn new(db: PgPool) -> Self {
        let redis = RedisSettings {
            url: env::var("REDIS_URL")
                .expect("REDIS_URL is set in .cargo/config.toml")
                .into(),
            key_prefix: format!("test:{}:", Uuid::new_v4()),
        };
        let signing_secret = Secret::from("a-signing-secret-that-only-tests-use");
        Self {
            db,
            api: murmur_api::Settings::new(signing_secret.clone(), redis.clone()),
            gateway: murmur_gateway::Settings::new(signing_secret, redis),
            gateway_send_buffer: None,
        }
    }

    /// Starts both services on random ports. They stop when the test ends.
    pub async fn start(self) -> Murmur {
        let background = TaskTracker::new();
        let api = murmur_api::app(self.db.clone(), self.api, background.clone())
            .await
            .expect("the API should start");
        let api = Service::start(api, background, None).await;
        let gateway = start_gateway(&self.db, &self.gateway, self.gateway_send_buffer).await;
        Murmur {
            http: reqwest::Client::new(),
            api: api.addr.clone(),
            gateway: gateway.addr.clone(),
            api_service: api,
            gateway_service: gateway,
            db: self.db,
            gateway_settings: self.gateway,
            gateway_send_buffer: self.gateway_send_buffer,
        }
    }
}

async fn start_gateway(
    db: &PgPool,
    settings: &murmur_gateway::Settings,
    send_buffer: Option<u32>,
) -> Service {
    let gateway =
        murmur_gateway::app(db.clone(), settings.clone()).expect("the gateway should start");
    Service::start(gateway, TaskTracker::new(), send_buffer).await
}

/// The running services.
pub struct Murmur {
    pub http: reqwest::Client,
    /// The API's address, as `127.0.0.1:port`.
    pub api: String,
    /// The gateway's address, as `127.0.0.1:port`.
    pub gateway: String,
    api_service: Service,
    gateway_service: Service,
    db: PgPool,
    gateway_settings: murmur_gateway::Settings,
    gateway_send_buffer: Option<u32>,
}

impl Murmur {
    /// Starts another gateway with the same settings. It stops when the returned value is dropped.
    pub async fn start_second_gateway(&self) -> Service {
        start_gateway(&self.db, &self.gateway_settings, self.gateway_send_buffer).await
    }

    /// Asks the gateway to stop, and fails if open connections hold it up.
    pub async fn stop_gateway(self) {
        self.gateway_service.stop().await;
    }

    /// Asks the API to stop, and returns once it has.
    pub async fn stop_api(self) {
        self.api_service.stop().await;
    }
}

/// How long a test waits for something that should happen at once.
const PATIENCE: Duration = Duration::from_secs(5);

/// A running service.
pub struct Service {
    /// As `127.0.0.1:port`.
    pub addr: String,
    /// The service stops when this is used or dropped.
    stop: oneshot::Sender<()>,
    stopped: JoinHandle<()>,
}

impl Service {
    async fn stop(self) {
        self.stop.send(()).expect("the service should be running");
        timeout(PATIENCE, self.stopped)
            .await
            .expect("the service should stop")
            .expect("the service should not panic");
    }

    async fn start(router: Router, background: TaskTracker, send_buffer: Option<u32>) -> Self {
        let socket = TcpSocket::new_v4().expect("a socket should exist");
        if let Some(size) = send_buffer {
            // Accepted connections inherit it.
            socket
                .set_send_buffer_size(size)
                .expect("the buffer size can be set");
        }
        socket
            .bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .expect("a free port should exist");
        let listener = socket.listen(1024).expect("the port can be listened on");
        let addr = listener.local_addr().expect("the listener has an address");
        let (stop, stop_requested) = oneshot::channel();
        let shutdown = async {
            let _ = stop_requested.await;
        };
        // Longer than a test waits, so that a service that only stops by force fails the test.
        let drain_limit = PATIENCE * 2;
        let stopped = tokio::spawn(async move {
            serve_until(listener, router, background, shutdown, drain_limit)
                .await
                .expect("the service should not fail");
        });
        Self {
            addr: addr.to_string(),
            stop,
            stopped,
        }
    }
}

/// A client's connection to the gateway.
pub struct GatewayClient {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

impl GatewayClient {
    pub async fn connect(murmur: &Murmur) -> Self {
        Self::connect_to(&murmur.gateway).await
    }

    /// Connects to the gateway at this address, as `127.0.0.1:port`.
    pub async fn connect_to(gateway: &str) -> Self {
        let (socket, _) = connect_async(format!("ws://{gateway}/gateway?v=1"))
            .await
            .expect("the gateway should accept the connection");
        Self { socket }
    }

    /// Connects over a socket that takes in little at a time, so that the gateway notices when this
    /// client reads slowly.
    pub async fn connect_with_small_buffer(gateway: &str) -> Self {
        let socket = TcpSocket::new_v4().expect("a socket should exist");
        socket
            .set_recv_buffer_size(16 * 1024)
            .expect("the buffer size can be set");
        let addr = gateway.parse().expect("the gateway's address is valid");
        let stream = socket
            .connect(addr)
            .await
            .expect("the gateway should accept the connection");
        let url = format!("ws://{gateway}/gateway?v=1");
        let (socket, _) = client_async(url, MaybeTlsStream::Plain(stream))
            .await
            .expect("the gateway should accept the connection");
        Self { socket }
    }

    /// Connects to the gateway at this address and identifies. The next frame is the first one
    /// after `READY`.
    pub async fn identified(gateway: &str, auth: &AuthResponse) -> Self {
        let mut client = Self::connect_to(gateway).await;
        let hello = client.receive().await;
        assert!(matches!(hello.op, GatewayOp::Hello { .. }), "{hello:?}");
        client.identify(auth).await;
        client.expect_ready().await;
        client
    }

    pub async fn identify(&mut self, auth: &AuthResponse) {
        let token = auth.access_token.clone();
        self.send(ClientOp::Identify { token }).await;
    }

    pub async fn expect_ready(&mut self) {
        let ready = self.receive().await;
        assert!(matches!(ready.op, GatewayOp::Ready { .. }), "{ready:?}");
        assert_eq!(ready.seq, Some(1));
    }

    pub async fn send(&mut self, op: ClientOp) {
        let frame = serde_json::to_string(&ClientFrame { seq: None, op });
        self.send_raw(Message::text(frame.expect("the frame serialises")))
            .await;
    }

    /// Sends something that need not be a valid frame.
    pub async fn send_raw(&mut self, message: Message) {
        self.socket
            .send(message)
            .await
            .expect("the connection should be open");
    }

    /// Waits for the next frame.
    pub async fn receive(&mut self) -> GatewayFrame {
        match self.next().await {
            Message::Text(text) => serde_json::from_str(&text).expect("a gateway frame"),
            other => panic!("expected a frame, got {other:?}"),
        }
    }

    /// Checks that the gateway sends nothing more and closes the connection with this code.
    pub async fn assert_closed(&mut self, code: impl Into<u16>) {
        match self.next().await {
            Message::Close(Some(close)) => {
                assert_eq!(u16::from(close.code), code.into(), "{}", close.reason);
            }
            other => panic!("expected the connection to close, got {other:?}"),
        }
    }

    /// Returns every frame until the gateway closes the connection with this code.
    pub async fn receive_until_closed(&mut self, code: impl Into<u16>) -> Vec<GatewayFrame> {
        let mut frames = Vec::new();
        loop {
            match self.next().await {
                Message::Text(text) => {
                    frames.push(serde_json::from_str(&text).expect("a gateway frame"));
                }
                Message::Close(Some(close)) => {
                    assert_eq!(u16::from(close.code), code.into(), "{}", close.reason);
                    return frames;
                }
                other => panic!("expected a frame or the end, got {other:?}"),
            }
        }
    }

    async fn next(&mut self) -> Message {
        timeout(PATIENCE, self.socket.next())
            .await
            .expect("the gateway should send something")
            .expect("the connection should be open")
            .expect("the connection should not break")
    }
}

/// A valid registration.
pub fn ada() -> RegisterRequest {
    RegisterRequest {
        username: "Ada.L".to_owned(),
        display_name: "Ada".to_owned(),
        email: "Ada@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

/// A valid registration that shares nothing unique with [`ada`].
pub fn grace() -> RegisterRequest {
    RegisterRequest {
        username: "grace".to_owned(),
        display_name: "Grace".to_owned(),
        email: "grace@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

pub async fn register(murmur: &Murmur, request: &RegisterRequest) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/register", murmur.api))
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

/// Registers an account that must be accepted.
pub async fn register_ok(murmur: &Murmur, request: &RegisterRequest) -> AuthResponse {
    let response = register(murmur, request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("an account and its tokens")
}

pub async fn login(murmur: &Murmur, email: &str, password: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/login", murmur.api))
        .json(&LoginRequest {
            email: email.to_owned(),
            password: password.into(),
        })
        .send()
        .await
        .expect("the API should answer")
}

pub async fn login_ok(murmur: &Murmur, email: &str, password: &str) -> AuthResponse {
    let response = login(murmur, email, password).await;
    assert_eq!(response.status(), StatusCode::OK, "{email:?}");
    response.json().await.expect("the user and their tokens")
}

pub async fn refresh(murmur: &Murmur, refresh_token: &Secret) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/refresh", murmur.api))
        .json(&RefreshRequest {
            refresh_token: refresh_token.clone(),
        })
        .send()
        .await
        .expect("the API should answer")
}

pub async fn refresh_ok(murmur: &Murmur, refresh_token: &Secret) -> RefreshResponse {
    let response = refresh(murmur, refresh_token).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("new tokens")
}

pub async fn assert_refresh_refused(murmur: &Murmur, refresh_token: &Secret) {
    let response = refresh(murmur, refresh_token).await;
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
}

pub async fn logout(murmur: &Murmur, access_token: &Secret) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/logout", murmur.api))
        .bearer_auth(access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

pub async fn create_server(murmur: &Murmur, access_token: &Secret, name: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/servers", murmur.api))
        .bearer_auth(access_token.expose())
        .json(&CreateServerRequest {
            name: name.to_owned(),
        })
        .send()
        .await
        .expect("the API should answer")
}

pub async fn create_server_ok(
    murmur: &Murmur,
    access_token: &Secret,
    name: &str,
) -> ServerWithChannels {
    let response = create_server(murmur, access_token, name).await;
    assert_eq!(response.status(), StatusCode::CREATED, "{name:?}");
    response.json().await.expect("a server and its channels")
}

pub async fn invite_request(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    request: &CreateInviteRequest,
) -> Response {
    murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{server_id}/invites",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

/// Creates an invite that must be accepted.
pub async fn create_invite(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    request: &CreateInviteRequest,
) -> Invite {
    let response = invite_request(murmur, auth, server_id, request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("an invite")
}

pub async fn accept(murmur: &Murmur, auth: &AuthResponse, code: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/invites/{code}/accept", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

/// Joins with an invite that must work.
pub async fn accept_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    invite: &Invite,
) -> ServerWithChannels {
    let response = accept(murmur, auth, invite.code.expose()).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("a server and its channels")
}

/// Creates a server that both users are members of.
pub async fn shared_server(
    murmur: &Murmur,
    owner: &AuthResponse,
    member: &AuthResponse,
) -> ServerWithChannels {
    let server = create_server_ok(murmur, &owner.access_token, "Engines").await;
    let request = CreateInviteRequest::default();
    let invite = create_invite(murmur, owner, server.server.id, &request).await;
    accept_ok(murmur, member, &invite).await
}

pub async fn send_message(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    request: &SendMessageRequest,
) -> Response {
    murmur
        .http
        .post(format!(
            "http://{}/v1/channels/{channel_id}/messages",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

/// Sends a new message that must be accepted.
pub async fn send_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    content: &str,
) -> ChatMessage {
    let request = SendMessageRequest {
        content: content.into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    let response = send_message(murmur, auth, channel_id, &request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("a message")
}

/// Sends a new reply that must be accepted.
pub async fn reply_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    original: &ChatMessage,
    content: &str,
) -> ChatMessage {
    let request = SendMessageRequest {
        content: content.into(),
        nonce: Uuid::new_v4(),
        reply_to_id: Some(original.id),
    };
    let response = send_message(murmur, auth, original.channel_id, &request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("a message")
}

fn message_url(murmur: &Murmur, channel_id: Uuid, message_id: Uuid) -> String {
    format!(
        "http://{}/v1/channels/{channel_id}/messages/{message_id}",
        murmur.api
    )
}

pub async fn edit_message(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    message_id: Uuid,
    content: &str,
) -> Response {
    murmur
        .http
        .patch(message_url(murmur, channel_id, message_id))
        .bearer_auth(auth.access_token.expose())
        .json(&EditMessageRequest {
            content: content.into(),
        })
        .send()
        .await
        .expect("the API should answer")
}

/// Edits a message, which must be allowed.
pub async fn edit_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    message: &ChatMessage,
    content: &str,
) -> ChatMessage {
    let response = edit_message(murmur, auth, message.channel_id, message.id, content).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("a message")
}

pub async fn delete_message(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    message_id: Uuid,
) -> Response {
    murmur
        .http
        .delete(message_url(murmur, channel_id, message_id))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

/// Deletes a message, which must be allowed.
pub async fn delete_ok(murmur: &Murmur, auth: &AuthResponse, message: &ChatMessage) {
    let response = delete_message(murmur, auth, message.channel_id, message.id).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

/// Reads the history with this query string.
pub async fn history_request(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    query: &str,
) -> Response {
    murmur
        .http
        .get(format!(
            "http://{}/v1/channels/{channel_id}/messages?{query}",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

/// Reads a page of the history that must be allowed.
pub async fn history(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    query: &str,
) -> Vec<ChatMessage> {
    let response = history_request(murmur, auth, channel_id, query).await;
    assert_eq!(response.status(), StatusCode::OK, "{query:?}");
    let list: MessageList = response.json().await.expect("a list of messages");
    list.messages
}

/// Checks that a reply is this error, in the shape every route shares.
pub async fn assert_error(response: Response, status: StatusCode, code: ErrorCode) {
    assert_eq!(response.status(), status);
    let error: ErrorResponse = response.json().await.expect("the shared error shape");
    assert_eq!(error.code, code);
}
