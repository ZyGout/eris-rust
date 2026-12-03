# Lobbies and the Social SDK

The [Discord Social SDK](https://discord.com/developers/docs/discord-social-sdk/overview) brings
Discord features into games: friends, voice, and lobbies where players chat. Your game server uses
this crate to manage what the players' clients cannot do themselves.

## Lobbies

A [`Lobby`](crate::structures::lobby::Lobby) is a group of users who can chat together, with
optional metadata. Your server creates it with the bot token and manages its members:

```rust,no_run
use eris_rust::client::rest::{BulkEditLobbyMemberOptions, LobbyMemberOptions, LobbyOptions};
use eris_rust::constants::LobbyMemberFlags;
use eris_rust::id::UserId;
# async fn run(client: eris_rust::Client, player1: UserId, player2: UserId, player3: UserId) -> eris_rust::Result<()> {

let metadata = |pairs: &[(&str, &str)]| {
    Some(Some(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()))
};
let lobby = client
    .create_lobby(LobbyOptions {
        name: Some(Some("Ranked match #4821".into())),
        metadata: metadata(&[("map", "harbor"), ("mode", "ranked")]),
        idle_timeout_seconds: Some(300),
        members: Some(vec![
            BulkEditLobbyMemberOptions {
                id: player1,
                member: LobbyMemberOptions {
                    metadata: metadata(&[("team", "red")]),
                    ..LobbyMemberOptions::default()
                },
                ..BulkEditLobbyMemberOptions::default()
            },
            BulkEditLobbyMemberOptions {
                id: player2,
                member: LobbyMemberOptions {
                    metadata: metadata(&[("team", "blue")]),
                    flags: Some(LobbyMemberFlags::CAN_LINK_LOBBY.bits()),
                    ..LobbyMemberOptions::default()
                },
                ..BulkEditLobbyMemberOptions::default()
            },
        ]),
        ..LobbyOptions::default()
    })
    .await?;

lobby
    .add_member(
        player3,
        LobbyMemberOptions {
            additional_name: Some(Some("Captain Rex".into())),
            ..LobbyMemberOptions::default()
        },
    )
    .await?;
lobby.remove_member(player1).await?;
# Ok(())
# }
```

`bulk_edit_members` adds, updates or removes up to 25 members in one request. A lobby holds up
to 1,000 members.

### Linked channels

A lobby can be linked to a text channel of a Discord server, so the lobby chat and the channel
stay in sync. A member with the `CAN_LINK_LOBBY` flag links it from the game. Your server can
then give members a single-use invite to that channel:

```rust,no_run
# async fn run(lobby: eris_rust::structures::lobby::Lobby, player2: eris_rust::id::UserId) -> eris_rust::Result<()> {
let invite = lobby.create_channel_invite(player2).await?;
println!("https://discord.gg/{}", invite.code);
# Ok(())
# }
```

### On behalf of a player

Some routes act as a player, with the player's OAuth2 token and the `sdk.social_layer` scope.
Create a second client with that token:

```rust,no_run
use eris_rust::client::rest::CreateOrJoinLobbyOptions;
use eris_rust::{Client, ClientOptions};
# async fn run(access_token: &str) -> eris_rust::Result<()> {

let player = Client::new(format!("Bearer {access_token}"), ClientOptions::default())?;

let joined = player
    .create_or_join_lobby(CreateOrJoinLobbyOptions {
        secret: "party-7f3a".into(),
        name: Some(Some("Party".into())),
        ..CreateOrJoinLobbyOptions::default()
    })
    .await?;
player.create_lobby_message(joined.id, "gg!").await?;
let messages = player.get_lobby_messages(joined.id, None).await?;
player.leave_lobby(joined.id).await?;
# Ok(())
# }
```

## Provisional accounts

Players without a Discord account can still use the Social SDK through a provisional account
tied to your own account system:

```rust,no_run
use eris_rust::client::rest::ProvisionalAccountTokenOptions;
# async fn run(client: eris_rust::Client) -> eris_rust::Result<()> {

let token = client
    .create_provisional_account_token(ProvisionalAccountTokenOptions {
        external_user_id: "user-1234".into(), // The id in your account system
        preferred_global_name: Some(Some("Rex".into())),
        ..ProvisionalAccountTokenOptions::default()
    })
    .await?;
// Give token.access_token to the game client
# Ok(())
# }
```

`exchange_provisional_account_token` does the same from an identity provider token (OpenID
Connect, Steam, Epic Online Services). When a player later links a real Discord account, the
provisional account is merged into it. `unmerge_provisional_account` undoes that.

All the lobby and Social SDK methods are on the [`Client`](crate::Client) and the
[`Lobby`](crate::structures::lobby::Lobby).
