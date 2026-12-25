//! Every connected member hears of channel changes live, and nobody else does.

use murmur_protocol::{
    AuthResponse, Channel, CreateChannelRequest, GatewayFrame, GatewayOp, Message,
    UpdateChannelRequest,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, create_server_ok, grace, register_ok, send_ok, shared_server,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

async fn create_channel_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    name: &str,
) -> Channel {
    let response = murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{server_id}/channels",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(&CreateChannelRequest {
            name: name.to_owned(),
        })
        .send()
        .await
        .expect("the API should answer");
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("a channel")
}

async fn update_channel_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    request: &UpdateChannelRequest,
) -> Channel {
    let response = murmur
        .http
        .patch(format!("http://{}/v1/channels/{channel_id}", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .json(request)
        .send()
        .await
        .expect("the API should answer");
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("a channel")
}

async fn delete_channel_ok(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid) {
    let response = murmur
        .http
        .delete(format!("http://{}/v1/channels/{channel_id}", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer");
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

fn frame(seq: u64, op: GatewayOp) -> GatewayFrame {
    GatewayFrame { seq: Some(seq), op }
}

fn message_create(seq: u64, message: &Message) -> GatewayFrame {
    frame(seq, GatewayOp::MessageCreate(message.clone()))
}

#[sqlx::test(migrations = false)]
async fn every_change_reaches_every_connected_member_on_any_gateway(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let other_gateway = murmur.start_second_gateway().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server_id = shared_server(&murmur, &ada, &grace).await.server.id;
    let mut clients = [
        GatewayClient::identified(&murmur.gateway, &ada).await,
        GatewayClient::identified(&murmur.gateway, &grace).await,
        GatewayClient::identified(&other_gateway.addr, &grace).await,
    ];

    let created = create_channel_ok(&murmur, &ada, server_id, "random").await;
    let request = UpdateChannelRequest {
        name: Some("off-topic".to_owned()),
        topic: Some("Anything goes.".to_owned()),
    };
    let updated = update_channel_ok(&murmur, &ada, created.id, &request).await;
    delete_channel_ok(&murmur, &ada, created.id).await;

    for client in &mut clients {
        let channel = created.clone();
        let create = GatewayOp::ChannelCreate { server_id, channel };
        assert_eq!(client.receive().await, frame(2, create));
        let channel = updated.clone();
        let update = GatewayOp::ChannelUpdate { server_id, channel };
        assert_eq!(client.receive().await, frame(3, update));
        let channel_id = created.id;
        let delete = GatewayOp::ChannelDelete {
            server_id,
            channel_id,
        };
        assert_eq!(client.receive().await, frame(4, delete));
    }
}

#[sqlx::test(migrations = false)]
async fn messages_of_a_new_channel_arrive_without_reconnecting(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server_id = shared_server(&murmur, &ada, &grace).await.server.id;
    let mut client = GatewayClient::identified(&murmur.gateway, &grace).await;

    let channel = create_channel_ok(&murmur, &ada, server_id, "random").await;
    let create = GatewayOp::ChannelCreate {
        server_id,
        channel: channel.clone(),
    };
    assert_eq!(client.receive().await, frame(2, create));

    let message = send_ok(&murmur, &ada, channel.id, "First!").await;
    assert_eq!(client.receive().await, message_create(3, &message));
}

#[sqlx::test(migrations = false)]
async fn changes_do_not_reach_a_non_member(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let private = create_server_ok(&murmur, &ada.access_token, "Private").await;
    let general = private.channels[0].id;
    let own = create_server_ok(&murmur, &grace.access_token, "Mine").await;
    let mut stranger = GatewayClient::identified(&murmur.gateway, &grace).await;

    let channel = create_channel_ok(&murmur, &ada, private.server.id, "random").await;
    let request = UpdateChannelRequest {
        name: None,
        topic: Some("Secret plans.".to_owned()),
    };
    update_channel_ok(&murmur, &ada, general, &request).await;
    delete_channel_ok(&murmur, &ada, channel.id).await;

    let mine = create_channel_ok(&murmur, &grace, own.server.id, "mine").await;
    // Any of Ada's changes would have arrived first.
    let create = GatewayOp::ChannelCreate {
        server_id: own.server.id,
        channel: mine,
    };
    assert_eq!(stranger.receive().await, frame(2, create));
}

#[sqlx::test(migrations = false)]
async fn a_server_created_after_connecting_announces_its_channel_changes(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;

    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let server_id = server.server.id;
    assert_eq!(
        client.receive().await,
        frame(2, GatewayOp::ServerCreate(server))
    );

    let channel = create_channel_ok(&murmur, &ada, server_id, "random").await;
    let create = GatewayOp::ChannelCreate { server_id, channel };
    assert_eq!(client.receive().await, frame(3, create));
}
