use axum::{
    Json,
    extract::{FromRequest, Path, Request, State},
    http::StatusCode,
};
use std::sync::Arc;

use murmur_common::{
    error::ApiError,
    events::{Publisher, Topic},
};
use murmur_db::{
    PgPool,
    invites::{self, ALLOWED_MAX_USES, AcceptError, Accepted},
    permissions::ServerRole,
    servers::{self, CreateServerError, NewServer},
};
use murmur_protocol::{
    CreateInviteRequest, CreateServerRequest, ErrorCode, GatewayOp, Invite, InviteExpiry, Member,
    Presence, ServerList, ServerWithChannels,
};
use tracing::Instrument;
use uuid::Uuid;

use crate::{AppState, auth::Authenticated, json::JsonBody, page::PageParams};

pub async fn create(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    JsonBody(request): JsonBody<CreateServerRequest>,
) -> Result<(StatusCode, Json<ServerWithChannels>), ApiError> {
    let server = NewServer::parse(request).map_err(ApiError::validation_failed)?;
    let max_servers = state.max_servers_per_user;
    let created = create_and_announce(
        state.db.clone(),
        state.events.clone(),
        access.user_id,
        server,
        max_servers,
    );
    // A task of its own, because a client that hangs up stops this handler. A server saved but not
    // announced would not show on the user's open connections until they reconnect.
    let created = state.background.spawn(created.in_current_span()).await?;
    match created {
        Ok(created) => Ok((StatusCode::CREATED, Json(created))),
        Err(CreateServerError::LimitReached) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerLimitReached,
            &format!("You can be a member of at most {max_servers} servers."),
        )),
        Err(CreateServerError::Busy) => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::RateLimited,
            "Another of your requests is still being processed. Try again.",
        )),
        Err(CreateServerError::Other(error)) => Err(error.into()),
    }
}

async fn create_and_announce(
    db: PgPool,
    events: Arc<Publisher>,
    owner_id: Uuid,
    server: NewServer,
    max_servers: u32,
) -> Result<ServerWithChannels, CreateServerError> {
    let created = servers::create(&db, owner_id, server, max_servers).await?;
    announce(&events, owner_id, &created).await;
    Ok(created)
}

/// Tells the user's open connections about a server they now belong to, so that they follow it.
async fn announce(events: &Publisher, user_id: Uuid, server: &ServerWithChannels) {
    let event = GatewayOp::ServerCreate(server.clone());
    events.publish(Topic::User(user_id), &event).await;
}

pub async fn list(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    PageParams(page): PageParams,
) -> Result<Json<ServerList>, ApiError> {
    let servers = servers::list_for_member(&state.db, access.user_id, page).await?;
    Ok(Json(ServerList { servers }))
}

pub async fn create_invite(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(server_id): Path<Uuid>,
    // Read after the checks below, so that a stranger gets "not found" whatever the body holds.
    request: Request,
) -> Result<(StatusCode, Json<Invite>), ApiError> {
    let role = ServerRole::find(&state.db, server_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !role.can_create_invites() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "Only the owner can create invites.",
        ));
    }
    let JsonBody(request) = JsonBody::<CreateInviteRequest>::from_request(request, &state).await?;
    if request
        .max_uses
        .is_some_and(|uses| !ALLOWED_MAX_USES.contains(&uses))
    {
        return Err(ApiError::validation_failed(
            [(
                "max_uses".to_owned(),
                "Use 1, 10 or 100, or leave it out.".to_owned(),
            )]
            .into(),
        ));
    }
    let expires_in = request.expires_in.unwrap_or(InviteExpiry::SevenDays);
    let invite = invites::create(
        &state.db,
        server_id,
        access.user_id,
        expires_in,
        request.max_uses,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(invite)))
}

pub async fn accept_invite(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(code): Path<String>,
) -> Result<Json<ServerWithChannels>, ApiError> {
    let max_servers = state.max_servers_per_user;
    let max_members = state.max_members_per_server;
    let accepted = accept_and_announce(
        state.db.clone(),
        state.events.clone(),
        access.user_id,
        code,
        max_servers,
        max_members,
    );
    // A task of its own, for the same reason as creating a server.
    let accepted = state.background.spawn(accepted.in_current_span()).await?;
    match accepted {
        Ok(server) => Ok(Json(server)),
        Err(AcceptError::Invalid) => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            ErrorCode::InvalidInvite,
            "This invite does not work.",
        )),
        Err(AcceptError::ServerLimitReached) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerLimitReached,
            &format!("You can be a member of at most {max_servers} servers."),
        )),
        Err(AcceptError::ServerFull) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerFull,
            "This server is full.",
        )),
        Err(AcceptError::Busy) => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::RateLimited,
            "Another of your requests is still being processed. Try again.",
        )),
        Err(AcceptError::Other(error)) => Err(error.into()),
    }
}

async fn accept_and_announce(
    db: PgPool,
    events: Arc<Publisher>,
    user_id: Uuid,
    code: String,
    max_servers: u32,
    max_members: u32,
) -> Result<ServerWithChannels, AcceptError> {
    let Accepted { server, new_member } =
        invites::accept(&db, user_id, &code, max_servers, max_members).await?;
    // A member who accepts again changes nothing, so nothing is announced.
    if let Some(user) = new_member {
        let server_id = server.server.id;
        let event = GatewayOp::MemberJoin {
            server_id,
            member: Member {
                user,
                // Presence is not tracked yet, so nobody is known to be online.
                presence: Presence::Offline,
            },
        };
        // Before the user's own connections follow the server, so that they normally do not hear
        // of themselves. They learn of the server from the next event.
        events.publish(Topic::Server(server_id), &event).await;
        announce(&events, user_id, &server).await;
    }
    Ok(server)
}
