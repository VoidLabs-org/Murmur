//! A user's open connections learn about servers they create or join, and follow them. The other
//! members learn who joined.

use murmur_protocol::{
    CreateInviteRequest, GatewayFrame, GatewayOp, Member, Message, Presence, RegisterRequest,
    ServerWithChannels, User,
};
use murmur_tests::{
    GatewayClient, Setup, accept_ok, ada, create_invite, create_server_ok, grace, register_ok,
    send_ok, shared_server,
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
    let other_gateway = murmur.start_second_gateway().await;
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
    let mut clients = [
        GatewayClient::identified(&murmur.gateway, &grace).await,
        GatewayClient::identified(&other_gateway.addr, &grace).await,
    ];

    let joined = accept_ok(&murmur, &grace, &invite).await;
    assert_eq!(joined, server);
    for client in &mut clients {
        assert_eq!(client.receive().await, server_create(2, &joined));
    }

    // Their own MEMBER_JOIN would have arrived first.
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Welcome, Grace!").await;
    for client in &mut clients {
        assert_eq!(client.receive().await, message_create(3, &message));
    }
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
    let mut clients = [
        GatewayClient::identified(&murmur.gateway, &grace).await,
        GatewayClient::identified(&murmur.gateway, &ada).await,
    ];

    accept_ok(&murmur, &grace, &invite).await;
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Hello again.").await;
    // A second SERVER_CREATE or MEMBER_JOIN would have arrived first.
    for client in &mut clients {
        assert_eq!(client.receive().await, message_create(2, &message));
    }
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

#[sqlx::test(migrations = false)]
async fn joining_a_server_announces_the_new_member_to_its_members(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let other_gateway = murmur.start_second_gateway().await;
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
    let mut members = [
        GatewayClient::identified(&murmur.gateway, &ada).await,
        GatewayClient::identified(&other_gateway.addr, &ada).await,
    ];

    accept_ok(&murmur, &grace, &invite).await;
    let joined = GatewayFrame {
        seq: Some(2),
        op: GatewayOp::MemberJoin {
            server_id: server.server.id,
            member: Member {
                user: User {
                    id: grace.user.id,
                    username: "grace".to_owned(),
                    display_name: "Grace".to_owned(),
                },
                // Nobody's presence is known yet.
                presence: Presence::Offline,
            },
        },
    };
    for member in &mut members {
        assert_eq!(member.receive().await, joined);
    }
}

#[sqlx::test(migrations = false)]
async fn a_new_member_is_not_announced_to_a_non_member(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let alan = RegisterRequest {
        username: "alan".to_owned(),
        display_name: "Alan".to_owned(),
        email: "alan@example.com".to_owned(),
        password: "correct horse battery".into(),
    };
    let alan = register_ok(&murmur, &alan).await;
    let mut stranger = GatewayClient::identified(&murmur.gateway, &alan).await;

    shared_server(&murmur, &ada, &grace).await;
    let own = create_server_ok(&murmur, &alan.access_token, "Mine").await;
    // Grace joining Ada's server would have arrived first.
    assert_eq!(stranger.receive().await, server_create(2, &own));
}
