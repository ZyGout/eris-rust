# OAuth2 clients

When users log in to your website with Discord, you get an OAuth2 access token for each of them.
A [`Client`](crate::Client) created with that token, prefixed with `Bearer `, calls the API as
the user, within the scopes they granted. It never connects to the gateway: only use its REST
methods.

```rust,no_run
use eris_rust::client::rest::GetRestGuildsOptions;
use eris_rust::{Client, ClientOptions};
# async fn run(access_token: &str) -> eris_rust::Result<()> {

let user = Client::new(
    format!("Bearer {access_token}"),
    ClientOptions {
        rest_mode: true,
        ..ClientOptions::default()
    },
)?;

let me = user.get_self().await?;
let guilds = user.get_rest_guilds(GetRestGuildsOptions::default()).await?;
# Ok(())
# }
```

`rest_mode` lets the client fetch objects over REST, since it has no cache to read from.

## What a user token can do

| Method | Scope |
| --- | --- |
| `get_self` | `identify` (`email` adds the email address) |
| `get_rest_guilds` | `guilds` |
| `get_self_guild_member(guild_id)` | `guilds.members.read` |
| `get_self_connections` | `connections` |
| `get_self_entitlements(application_id, ...)` | `applications.entitlements` |
| `get_self_role_connection`, `edit_self_role_connection`, `delete_self_role_connection` | `role_connections.write` |
| `get_oauth2_authorization` | any |

Eris's `getOpenIDUserInfo` is deprecated in Eris and not ported.

## Linked roles

With linked roles, a server can give a role to members who meet conditions your app checks,
such as "has played 100 matches". Declare the metadata once with the bot token, then set each
user's values with their token:

```rust,no_run
use eris_rust::client::rest::{ApplicationRoleConnectionMetadata, RoleConnectionOptions};
use eris_rust::constants::RoleConnectionMetadataType;
# async fn run(bot: eris_rust::Client, user: eris_rust::Client, application_id: eris_rust::id::ApplicationId) -> eris_rust::Result<()> {

// Once, with the bot, after its Ready event
bot.edit_role_connection_metadata_records(vec![ApplicationRoleConnectionMetadata {
    key: "matches".into(),
    name: "Matches played".into(),
    description: "Matches played at least".into(),
    kind: RoleConnectionMetadataType::IntegerGreaterThanOrEqual,
    name_localizations: None,
    description_localizations: None,
}])
.await?;

// For each user, with their token
let mut metadata = serde_json::Map::new();
metadata.insert("matches".into(), 142.into());
user.edit_self_role_connection(
    application_id,
    RoleConnectionOptions {
        platform_name: Some(Some("My Game".into())),
        platform_username: Some(Some("Rex".into())),
        metadata: Some(Some(metadata)),
    },
)
.await?;
# Ok(())
# }
```

## Getting the token

The crate does not run the OAuth2 flow itself. Redirect users to Discord's authorization URL,
then exchange the code your redirect URL receives for a token, as described in
[Discord's OAuth2 docs](https://discord.com/developers/docs/topics/oauth2). Store the refresh
token, and refresh the access token before it expires.
