//! A user's open connections learn about servers they create or join, and follow them.

use murmur_protocol::{CreateInviteRequest, GatewayFrame, GatewayOp, Message, ServerWithChannels};
use murmur_tests::{
    GatewayClient, Setup, accept_ok, ada, create_invite, create_server_ok, grace, register_ok,
    send_ok,
};
use sqlx::PgPool;

fn server_create(seq: u64, server: &ServerWithChannels) -> GatewayFrame {
    GatewayFrame {
        seq: Some(seq),
        op: GatewayOp::ServerCreate(server.clone()),
    }
}

fn message_create(seq: u64, message: &Message) -> GatewayFrame {
    GatewayFrame {
        seq: Some(seq),
        op: GatewayOp::MessageCreate(message.clone()),
    }
}

#[sqlx::test(migrations = false)]
async fn creating_a_server_announces_it_and_its_messages_arrive_live(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let other_gateway = murmur.start_second_gateway().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut clients = [
        GatewayClient::identified(&murmur.gateway, &ada).await,
        GatewayClient::identified(&other_gateway.addr, &ada).await,
    ];

    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    for client in &mut clients {
        assert_eq!(client.receive().await, server_create(2, &server));
    }

    let message = send_ok(&murmur, &ada, server.channels[0].id, "First!").await;
    for client in &mut clients {
        assert_eq!(client.receive().await, message_create(3, &message));
    }
}

#[sqlx::test(migrations = false)]
async fn joining_a_server_announces_it_and_its_messages_arrive_live(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let invite = create_invite(
        &murmur,
        &ada,
        server.server.id,
        &CreateInviteRequest::default(),
    )
    .await;
    let mut client = GatewayClient::identified(&murmur.gateway, &grace).await;

    let joined = accept_ok(&murmur, &grace, &invite).await;
    assert_eq!(client.receive().await, server_create(2, &joined));

    let message = send_ok(&murmur, &ada, server.channels[0].id, "Welcome, Grace!").await;
    assert_eq!(client.receive().await, message_create(3, &message));
}

#[sqlx::test(migrations = false)]
async fn accepting_an_invite_again_announces_nothing(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let invite = create_invite(
        &murmur,
        &ada,
        server.server.id,
        &CreateInviteRequest::default(),
    )
    .await;
    accept_ok(&murmur, &grace, &invite).await;
    let mut client = GatewayClient::identified(&murmur.gateway, &grace).await;

    accept_ok(&murmur, &grace, &invite).await;
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Hello again.").await;
    // A second SERVER_CREATE would have arrived first.
    assert_eq!(client.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn another_users_new_server_is_not_announced(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let mut client = GatewayClient::identified(&murmur.gateway, &grace).await;

    create_server_ok(&murmur, &ada.access_token, "Private").await;
    let own = create_server_ok(&murmur, &grace.access_token, "Mine").await;
    // Ada's server would have arrived first.
    assert_eq!(client.receive().await, server_create(2, &own));
}
