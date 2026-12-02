//! The structure REST methods send the request of the Client method they delegate to.

use serde_json::json;

use super::*;
use crate::client::Client;
use crate::client::rest::test_support::mock;
use crate::id::LobbyId;
use crate::structures::member::MemberCtx;
use crate::test_util::MockServer;
use crate::util::collection::Collection;

fn seen(server: &MockServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.route()))
        .collect()
}

fn message(c: &Client, flags: u64, webhook: bool) -> Message {
    let mut data =
        json!({ "id": "20", "channel_id": "10", "content": "m", "timestamp": "2021-01-01T00:00:00Z", "flags": flags });
    if webhook {
        data["webhook_id"] = json!("5");
    }
    Message::new(&data, c)
}

// parity: Message.addReaction:delegates, Message.createThreadWithMessage:delegates, Message.crosspost:delegates, Message.delete:delegates, Message.deleteWebhook:delegates, Message.edit:delegates, Message.editWebhook:delegates, Message.getReaction:delegates, Message.pin:delegates, Message.unpin:delegates, Message.removeReaction:delegates, Message.removeReactionEmoji:delegates, Message.removeReactions:delegates
#[tokio::test]
async fn message_delegations() {
    let (server, c) = mock().await;
    let m = message(&c, 0, true);
    let _ = m.add_reaction("👍").await;
    let _ = m.create_thread_with_message(CreateThreadOptions::default()).await;
    let _ = m.crosspost().await;
    let _ = m.delete(Some("r")).await;
    let _ = m.delete_webhook("tok").await;
    let _ = m.edit("new").await;
    let _ = m.edit_webhook("tok", WebhookPayloadEdit::default()).await;
    let _ = m.get_reaction("👍", GetMessageReactionOptions::default()).await;
    let _ = m.pin().await;
    let _ = m.unpin().await;
    let _ = m.remove_reaction("👍", Some(UserId::new(2))).await;
    let _ = m.remove_reaction_emoji("👍").await;
    let _ = m.remove_reactions().await;
    assert_eq!(
        seen(&server),
        [
            "PUT /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/@me",
            "POST /api/v10/channels/10/messages/20/threads",
            "POST /api/v10/channels/10/messages/20/crosspost",
            "DELETE /api/v10/channels/10/messages/20",
            "DELETE /api/v10/webhooks/5/tok/messages/20",
            "PATCH /api/v10/channels/10/messages/20",
            "PATCH /api/v10/webhooks/5/tok/messages/20",
            "GET /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D",
            "PUT /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/2",
            "DELETE /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D",
            "DELETE /api/v10/channels/10/messages/20/reactions",
        ]
    );
}

// parity: Message.addReaction:ephemeral, Message.crosspost:ephemeral, Message.delete:ephemeral, Message.deleteWebhook:ephemeral, Message.deleteWebhook:not-webhook, Message.edit:ephemeral, Message.editWebhook:no-ephemeral-check, Message.editWebhook:not-webhook, Message.getReaction:ephemeral, Message.pin:ephemeral, Message.unpin:ephemeral, Message.removeReaction:ephemeral, Message.removeReactionEmoji:ephemeral, Message.removeReactions:ephemeral
#[tokio::test]
async fn ephemeral_and_non_webhook_messages_are_refused() {
    let (server, c) = mock().await;
    let ephemeral = message(&c, 64, true);
    let err = |r: Result<()>| r.unwrap_err().to_string();
    assert_eq!(
        err(ephemeral.add_reaction("a").await),
        "Ephemeral messages cannot have reactions"
    );
    assert_eq!(
        ephemeral.crosspost().await.unwrap_err().to_string(),
        "Ephemeral messages cannot be crossposted"
    );
    assert_eq!(
        err(ephemeral.delete(None).await),
        "Ephemeral messages cannot be deleted"
    );
    assert_eq!(
        err(ephemeral.delete_webhook("tok").await),
        "Ephemeral messages cannot be deleted"
    );
    assert_eq!(
        ephemeral.edit("x").await.unwrap_err().to_string(),
        "Ephemeral messages cannot be edited via this method"
    );
    assert_eq!(
        ephemeral
            .get_reaction("a", Default::default())
            .await
            .unwrap_err()
            .to_string(),
        "Ephemeral messages cannot have reactions"
    );
    assert_eq!(err(ephemeral.pin().await), "Ephemeral messages cannot be pinned");
    assert_eq!(err(ephemeral.unpin().await), "Ephemeral messages cannot be pinned");
    assert_eq!(
        err(ephemeral.remove_reaction("a", None).await),
        "Ephemeral messages cannot have reactions"
    );
    assert_eq!(
        err(ephemeral.remove_reaction_emoji("a").await),
        "Ephemeral messages cannot have reactions"
    );
    assert_eq!(
        err(ephemeral.remove_reactions().await),
        "Ephemeral messages cannot have reactions"
    );
    assert!(server.requests().is_empty(), "refused without request");
    let _ = ephemeral.edit_webhook("tok", WebhookPayloadEdit::default()).await;
    assert_eq!(
        seen(&server),
        ["PATCH /api/v10/webhooks/5/tok/messages/20"],
        "ephemeral webhook messages can be edited"
    );
    let plain = message(&c, 64, false);
    assert_eq!(
        err(plain.delete_webhook("tok").await),
        "Message is not a webhook",
        "checked before the ephemeral flag"
    );
    assert_eq!(
        plain
            .edit_webhook("tok", WebhookPayloadEdit::default())
            .await
            .unwrap_err()
            .to_string(),
        "Message is not a webhook"
    );
}

// parity: Member.addRole:delegates, Member.removeRole:delegates, Member.ban:delegates, Member.unban:delegates, Member.kick:delegates, Member.edit:delegates, Role.delete:delegates, Role.edit:delegates, Role.editPosition:delegates
#[tokio::test]
async fn member_and_role_delegations() {
    let (server, c) = mock().await;
    let states = Collection::new(None);
    let member = Member::new(
        &json!({ "user": { "id": "2", "username": "u", "discriminator": "0" }, "roles": [], "joined_at": "2021-01-01T00:00:00Z" }),
        MemberCtx { client: &c, guild: Some((GuildId::new(1), &states)) },
    )
    .unwrap();
    let _ = member.add_role(RoleId::new(3), None).await;
    let _ = member.remove_role(RoleId::new(3), None).await;
    let _ = member.ban(BanMemberOptions::default()).await;
    let _ = member.unban(None).await;
    let _ = member.kick(None).await;
    let _ = member.edit(MemberOptions::default(), None).await;
    let role = Role::new(
        &json!({ "id": "3", "name": "r", "position": 2, "permissions": "0" }),
        GuildId::new(1),
        &c,
    );
    let _ = role.delete(None).await;
    let _ = role.edit(RoleOptions::default(), None).await;
    assert!(role.edit_position(5).await.is_err(), "the guild is not cached");
    assert_eq!(
        seen(&server),
        [
            "PUT /api/v10/guilds/1/members/2/roles/3",
            "DELETE /api/v10/guilds/1/members/2/roles/3",
            "PUT /api/v10/guilds/1/bans/2",
            "DELETE /api/v10/guilds/1/bans/2",
            "DELETE /api/v10/guilds/1/members/2",
            "PATCH /api/v10/guilds/1/members/2",
            "DELETE /api/v10/guilds/1/roles/3",
            "PATCH /api/v10/guilds/1/roles/3",
        ]
    );
    let guildless = Member::new(
        &json!({ "user": { "id": "2", "username": "u", "discriminator": "0" } }),
        MemberCtx {
            client: &c,
            guild: None,
        },
    )
    .unwrap();
    assert!(guildless.kick(None).await.is_err());
}

// parity: User.createTestEntitlement:delegates, User.getEntitlements:delegates, User.getEntitlements:options-default, User.deleteApplicationIdentity:delegates, User.editApplicationIdentityProfile:delegates, User.getApplicationIdentities:delegates, User.getApplicationIdentityProfile:delegates, User.getDMChannel:delegates
#[tokio::test]
async fn user_delegations() {
    let (server, c) = mock().await;
    let user = User::new(&json!({ "id": "2", "username": "u", "discriminator": "0" }), &c);
    let _ = user.create_test_entitlement(SkuId::new(3)).await;
    let _ = user
        .get_entitlements(GetEntitlementsOptions {
            user_id: Some(UserId::new(99)),
            ..Default::default()
        })
        .await;
    let _ = user.delete_application_identity("oidc", "x", None).await;
    let _ = user
        .edit_application_identity_profile("x", EditApplicationIdentityProfileOptions::default())
        .await;
    let _ = user.get_application_identities().await;
    let _ = user.get_application_identity_profile("x").await;
    let _ = user.get_dm_channel().await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/applications/7/entitlements",
            "GET /api/v10/applications/7/entitlements",
            "POST /api/v10/users/2/application-identities/7/oidc/x/delete",
            "PATCH /api/v10/applications/7/users/2/identities/x/profile",
            "GET /api/v10/users/2/application-identities/7",
            "GET /api/v10/applications/7/users/2/identities/x/profile",
            "POST /api/v10/users/@me/channels",
        ]
    );
    let r = server.requests();
    assert_eq!(
        r[0].json(),
        json!({ "owner_id": "2", "owner_type": 2, "sku_id": "3" }),
        "owned by the user"
    );
    assert_eq!(
        r[1].query(),
        vec![("user_id".to_string(), "2".to_string())],
        "the user id wins"
    );
}

// parity: Lobby.addMember:delegates, Lobby.bulkEditMembers:delegates, Lobby.createChannelInvite:delegates, Lobby.createMessage:delegates, Lobby.delete:delegates, Lobby.edit:delegates, Lobby.editLinkedChannel:delegates, Lobby.editMessageModerationMetadata:delegates, Lobby.getMessages:delegates, Lobby.leave:delegates, Lobby.removeMember:delegates, LobbyMember.createChannelInvite:delegates, LobbyMember.edit:delegates, LobbyMember.remove:delegates
#[tokio::test]
async fn lobby_delegations() {
    let (server, c) = mock().await;
    let lobby = Lobby::new(&json!({ "id": "30", "application_id": "7" }), &c);
    let _ = lobby.add_member(UserId::new(2), LobbyMemberOptions::default()).await;
    let _ = lobby.bulk_edit_members(vec![]).await;
    let _ = lobby.create_channel_invite(UserId::new(2)).await;
    let _ = lobby.create_message("hi").await;
    let _ = lobby.delete().await;
    let _ = lobby.edit(LobbyOptions::default()).await;
    let _ = lobby.edit_linked_channel(Some(None)).await;
    let _ = lobby
        .edit_message_moderation_metadata(MessageId::new(20), Metadata::new())
        .await;
    let _ = lobby.get_messages(Some(5)).await;
    let _ = lobby.leave().await;
    let _ = lobby.remove_member(UserId::new(2)).await;
    let member = LobbyMember::new(&json!({ "id": "3" }), &c, LobbyId::new(30));
    let _ = member.create_channel_invite().await;
    let _ = member.edit(LobbyMemberOptions::default()).await;
    let _ = member.remove().await;
    assert_eq!(
        seen(&server),
        [
            "PUT /api/v10/lobbies/30/members/2",
            "POST /api/v10/lobbies/30/members/bulk",
            "POST /api/v10/lobbies/30/members/2/invites",
            "POST /api/v10/lobbies/30/messages",
            "DELETE /api/v10/lobbies/30",
            "PATCH /api/v10/lobbies/30",
            "PATCH /api/v10/lobbies/30/channel-linking",
            "PUT /api/v10/lobbies/30/messages/20/moderation-metadata",
            "GET /api/v10/lobbies/30/messages",
            "DELETE /api/v10/lobbies/30/members/@me",
            "DELETE /api/v10/lobbies/30/members/2",
            "POST /api/v10/lobbies/30/members/3/invites",
            "PUT /api/v10/lobbies/30/members/3",
            "DELETE /api/v10/lobbies/30/members/3",
        ]
    );
}

// parity: SKU.createTestEntitlement:delegates, SKU.getEntitlements:delegates, SKU.getEntitlements:options-default, SKU.getSKUSubscription:delegates, SKU.getSKUSubscriptions:delegates, Entitlement.consume:delegates, Entitlement.delete:delegates
#[tokio::test]
async fn sku_and_entitlement_delegations() {
    let (server, c) = mock().await;
    let sku = Sku::new(&json!({ "id": "3", "type": 5, "name": "s" }), &c);
    let _ = sku
        .create_test_entitlement(Snowflake::new(1), EntitlementOwnerType::from_value(1))
        .await;
    let _ = sku
        .get_entitlements(GetEntitlementsOptions {
            sku_ids: Some(vec![SkuId::new(99)]),
            ..Default::default()
        })
        .await;
    let _ = sku.get_sku_subscription(SubscriptionId::new(6)).await;
    let _ = sku.get_sku_subscriptions(GetSkuSubscriptionsOptions::default()).await;
    let entitlement = Entitlement::new(&json!({ "id": "5", "sku_id": "3" }), &c);
    let _ = entitlement.consume().await;
    let _ = entitlement.delete().await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/applications/7/entitlements",
            "GET /api/v10/applications/7/entitlements",
            "GET /api/v10/skus/3/subscriptions/6",
            "GET /api/v10/skus/3/subscriptions",
            "POST /api/v10/applications/7/entitlements/5/consume",
            "DELETE /api/v10/applications/7/entitlements/5",
        ]
    );
    let r = server.requests();
    assert_eq!(r[0].json(), json!({ "owner_id": "1", "owner_type": 1, "sku_id": "3" }));
    assert_eq!(
        r[1].query(),
        vec![("sku_ids".to_string(), "3".to_string())],
        "the SKU wins"
    );
}

// parity: SoundboardSound.delete:delegates, SoundboardSound.delete:default-sound, SoundboardSound.edit:delegates, SoundboardSound.edit:default-sound, SoundboardSound.send:delegates, SoundboardSound.send:default-sound
#[tokio::test]
async fn soundboard_sound_delegations() {
    let (server, c) = mock().await;
    let sound = SoundboardSound::new(&json!({ "sound_id": "9", "name": "boom", "guild_id": "1" }), &c);
    let _ = sound.delete(None).await;
    let _ = sound.edit(GuildSoundboardSoundEdit::default()).await;
    let _ = sound.send(ChannelId::new(10)).await;
    let default = SoundboardSound::new(&json!({ "sound_id": "1", "name": "quack" }), &c);
    assert!(default.delete(None).await.is_err());
    assert!(default.edit(GuildSoundboardSoundEdit::default()).await.is_err());
    let _ = default.send(ChannelId::new(10)).await;
    assert_eq!(
        seen(&server),
        [
            "DELETE /api/v10/guilds/1/soundboard-sounds/9",
            "PATCH /api/v10/guilds/1/soundboard-sounds/9",
            "POST /api/v10/channels/10/send-soundboard-sound",
            "POST /api/v10/channels/10/send-soundboard-sound",
        ]
    );
    let r = server.requests();
    assert_eq!(
        (r[2].json(), r[3].json()),
        (
            json!({ "sound_id": "9", "source_guild_id": "1" }),
            json!({ "sound_id": "1" })
        )
    );
}

// parity: GuildScheduledEvent.delete:delegates, GuildScheduledEvent.delete:eris-bug-guild-id, GuildScheduledEvent.edit:delegates, GuildScheduledEvent.edit:eris-bug-guild-id, GuildScheduledEvent.getUsers:delegates, GuildTemplate.delete:delegates, GuildTemplate.edit:delegates, GuildTemplate.sync:delegates, StageInstance.delete:delegates, StageInstance.edit:delegates, AutoModerationRule.delete:delegates, AutoModerationRule.edit:delegates, ThreadMember.leave:delegates, Invite.delete:delegates, GuildIntegration.delete:delegates
#[tokio::test]
async fn other_delegations() {
    let (server, c) = mock().await;
    let event = GuildScheduledEvent::new(&json!({ "id": "5", "guild_id": "1", "name": "e" }), &c);
    let _ = event.delete().await;
    let _ = event.edit(GuildScheduledEventEditOptions::default(), None).await;
    let _ = event.get_users(GetGuildScheduledEventUsersOptions::default()).await;
    let template = GuildTemplate::new(
        &json!({ "code": "abc", "source_guild_id": "1", "serialized_source_guild": {} }),
        &c,
    );
    let _ = template.delete().await;
    let _ = template.edit(GuildTemplateOptions::default()).await;
    let _ = template.sync().await;
    let stage = StageInstance::new(&json!({ "id": "4", "channel_id": "10", "guild_id": "1" }), &c);
    let _ = stage.delete().await;
    let _ = stage.edit(StageInstanceOptions::default()).await;
    let rule = AutoModerationRule::new(
        &json!({ "id": "4", "guild_id": "1", "creator_id": "2", "trigger_type": 1 }),
        &c,
    );
    let _ = rule.delete(None).await;
    let _ = rule.edit(AutoModerationEditOptions::default()).await;
    let thread_member = ThreadMember::new(&json!({ "id": "20", "user_id": "2" }), &c);
    let _ = thread_member.leave().await;
    let invite = Invite::new(&json!({ "code": "xyz" }), &c);
    let _ = invite.delete(None).await;
    let integration = GuildIntegration::new(
        &json!({ "id": "8", "name": "i", "type": "discord" }),
        GuildId::new(1),
        &c,
    );
    let _ = integration.delete().await;
    assert_eq!(
        seen(&server),
        [
            "DELETE /api/v10/guilds/1/scheduled-events/5",
            "PATCH /api/v10/guilds/1/scheduled-events/5",
            "GET /api/v10/guilds/1/scheduled-events/5/users",
            "DELETE /api/v10/guilds/1/templates/abc",
            "PATCH /api/v10/guilds/1/templates/abc",
            "PUT /api/v10/guilds/1/templates/abc",
            "DELETE /api/v10/stage-instances/10",
            "PATCH /api/v10/stage-instances/10",
            "DELETE /api/v10/guilds/1/auto-moderation/rules/4",
            "PATCH /api/v10/guilds/1/auto-moderation/rules/4",
            "DELETE /api/v10/channels/20/thread-members/2",
            "DELETE /api/v10/invites/xyz",
            "DELETE /api/v10/guilds/1/integrations/8",
        ]
    );
}
