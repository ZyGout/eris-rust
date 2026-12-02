//! The channel REST methods send the request of the Client method they delegate to.

use serde_json::{Value, json};

use super::*;
use crate::client::rest::test_support::mock;
use crate::constants::ChannelType;
use crate::id::SoundId;
use crate::test_util::MockServer;

fn data(kind: ChannelType) -> Value {
    json!({ "id": "10", "type": kind.value(), "guild_id": "1", "name": "c" })
}

fn seen(server: &MockServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.route()))
        .collect()
}

const M: MessageId = MessageId::new(20);

// parity: GuildTextableChannel.addMessageReaction:delegates, GuildTextableChannel.createMessage:delegates, GuildTextableChannel.deleteMessage:delegates, GuildTextableChannel.deleteMessages:delegates, GuildTextableChannel.editMessage:delegates, GuildTextableChannel.endPoll:delegates, GuildTextableChannel.getMessage:delegates, GuildTextableChannel.getMessageReaction:delegates, GuildTextableChannel.getMessages:delegates, GuildTextableChannel.getPollAnswerVoters:delegates, GuildTextableChannel.purge:delegates, GuildTextableChannel.removeMessageReaction:delegates, GuildTextableChannel.removeMessageReactionEmoji:delegates, GuildTextableChannel.removeMessageReactions:delegates, GuildTextableChannel.sendTyping:delegates, GuildTextableChannel.unsendMessage:delegates, GuildTextableChannel.unsendMessage:eris-bug-this-client, GuildChannel.edit:delegates, GuildChannel.delete:delegates
#[tokio::test]
async fn textable_channel_delegations() {
    let (server, c) = mock().await;
    let ch = TextChannel::new(&data(ChannelType::GuildText), &c);
    let _ = ch.add_message_reaction(M, "👍").await;
    let _ = ch.create_message("hi", None).await;
    let _ = ch.delete_message(M, Some("r")).await;
    let _ = ch.delete_messages(vec![], None).await;
    let _ = ch.edit_message(M, "new").await;
    let _ = ch.end_poll(M).await;
    let _ = ch.get_message(M).await;
    let _ = ch
        .get_message_reaction(M, "👍", GetMessageReactionOptions::default())
        .await;
    let _ = ch
        .get_messages(GetMessagesOptions {
            limit: Some(1),
            ..Default::default()
        })
        .await;
    let _ = ch
        .get_poll_answer_voters(M, 1, GetPollAnswerVotersOptions::default())
        .await;
    let _ = ch
        .purge(PurgeChannelOptions {
            limit: 0,
            ..Default::default()
        })
        .await;
    let _ = ch.remove_message_reaction(M, "👍", None).await;
    let _ = ch.remove_message_reaction_emoji(M, "👍").await;
    let _ = ch.remove_message_reactions(M).await;
    let _ = ch.send_typing().await;
    let _ = ch.unsend_message(M).await;
    let _ = ch.edit(EditChannelOptions::default(), None).await;
    let _ = ch.delete(None).await;
    assert_eq!(
        seen(&server),
        [
            "PUT /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/@me",
            "POST /api/v10/channels/10/messages",
            "DELETE /api/v10/channels/10/messages/20",
            "PATCH /api/v10/channels/10/messages/20",
            "POST /api/v10/channels/10/polls/20/expire",
            "GET /api/v10/channels/10/messages/20",
            "GET /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D",
            "GET /api/v10/channels/10/messages",
            "GET /api/v10/channels/10/polls/20/answers/1",
            "DELETE /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D/@me",
            "DELETE /api/v10/channels/10/messages/20/reactions/%F0%9F%91%8D",
            "DELETE /api/v10/channels/10/messages/20/reactions",
            "POST /api/v10/channels/10/typing",
            "DELETE /api/v10/channels/10/messages/20",
            "PATCH /api/v10/channels/10",
            "DELETE /api/v10/channels/10",
        ]
    );
}

// parity: TextChannel.createInvite:delegates, TextChannel.getInvites:delegates, TextChannel.editPermission:delegates, TextChannel.deletePermission:delegates, TextChannel.createThread:delegates, TextChannel.createThread:eris-bug-this-client, TextChannel.createThreadWithMessage:delegates, TextChannel.getArchivedThreads:delegates, TextChannel.getJoinedPrivateArchivedThreads:delegates, TextChannel.getPins:delegates, TextChannel.pinMessage:delegates, TextChannel.unpinMessage:delegates, NewsChannel.crosspostMessage:delegates, NewsChannel.follow:delegates
#[tokio::test]
async fn text_and_news_channel_delegations() {
    let (server, c) = mock().await;
    let ch = NewsChannel::new(&data(ChannelType::GuildNews), &c);
    let _ = ch.create_invite(CreateChannelInviteOptions::default(), None).await;
    let _ = ch.get_invites().await;
    let _ = ch.create_webhook(WebhookCreateOptions::default(), None).await;
    let _ = ch.get_webhooks().await;
    let _ = ch
        .edit_permission(
            Snowflake::new(3),
            Permissions::empty(),
            Permissions::empty(),
            PermissionOverwriteType::from_value(0),
            None,
        )
        .await;
    let _ = ch.delete_permission(Snowflake::new(3), None).await;
    let _ = ch.create_thread(CreateThreadWithoutMessageOptions::default()).await;
    let _ = ch.create_thread_with_message(M, CreateThreadOptions::default()).await;
    let _ = ch
        .get_archived_threads(ArchivedThreadType::Private, GetArchivedThreadsOptions::default())
        .await;
    let _ = ch
        .get_joined_private_archived_threads(GetArchivedThreadsOptions::default())
        .await;
    let _ = ch.get_pins(GetPinsOptions::default()).await;
    let _ = ch.pin_message(M).await;
    let _ = ch.unpin_message(M).await;
    let _ = ch.crosspost_message(M).await;
    let _ = ch.follow(ChannelId::new(11), None).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/channels/10/invites",
            "GET /api/v10/channels/10/invites",
            "POST /api/v10/channels/10/webhooks",
            "GET /api/v10/channels/10/webhooks",
            "PUT /api/v10/channels/10/permissions/3",
            "DELETE /api/v10/channels/10/permissions/3",
            "POST /api/v10/channels/10/threads",
            "POST /api/v10/channels/10/messages/20/threads",
            "GET /api/v10/channels/10/threads/archived/private",
            "GET /api/v10/channels/10/users/@me/threads/archived/private",
            "GET /api/v10/channels/10/messages/pins",
            "PUT /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/pins/20",
            "POST /api/v10/channels/10/messages/20/crosspost",
            "POST /api/v10/channels/10/followers",
        ]
    );
}

// parity: ThreadChannel.getMember:delegates, ThreadChannel.getMembers:delegates, ThreadChannel.getPins:delegates, ThreadChannel.join:delegates, ThreadChannel.leave:delegates, ThreadChannel.pinMessage:delegates, ThreadChannel.unpinMessage:delegates
#[tokio::test]
async fn thread_channel_delegations() {
    let (server, c) = mock().await;
    let ch = ThreadChannel::new(&data(ChannelType::GuildPublicThread), &c);
    let _ = ch.get_member(UserId::new(2), None).await;
    let _ = ch.get_members(GetThreadMembersOptions::default()).await;
    let _ = ch.get_pins(GetPinsOptions::default()).await;
    let _ = ch.join(None).await;
    let _ = ch.leave(Some(UserId::new(2))).await;
    let _ = ch.pin_message(M).await;
    let _ = ch.unpin_message(M).await;
    assert_eq!(
        seen(&server),
        [
            "GET /api/v10/channels/10/thread-members/2",
            "GET /api/v10/channels/10/thread-members",
            "GET /api/v10/channels/10/messages/pins",
            "PUT /api/v10/channels/10/thread-members/@me",
            "DELETE /api/v10/channels/10/thread-members/2",
            "PUT /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/pins/20",
        ]
    );
}

// parity: VoiceChannel.createInvite:delegates, VoiceChannel.getInvites:delegates, VoiceChannel.editPermission:delegates, VoiceChannel.deletePermission:delegates, VoiceChannel.sendSoundboardSound:delegates, VoiceChannel.setStatus:delegates, StageChannel.createInstance:delegates, StageChannel.deleteInstance:delegates, StageChannel.editInstance:delegates, StageChannel.getInstance:delegates
#[tokio::test]
async fn voice_and_stage_channel_delegations() {
    let (server, c) = mock().await;
    let ch = StageChannel::new(&data(ChannelType::GuildStageVoice), &c);
    let _ = ch.create_invite(CreateChannelInviteOptions::default(), None).await;
    let _ = ch.get_invites().await;
    let _ = ch.create_webhook(WebhookCreateOptions::default(), None).await;
    let _ = ch.get_webhooks().await;
    let _ = ch
        .edit_permission(
            Snowflake::new(3),
            Permissions::empty(),
            Permissions::empty(),
            PermissionOverwriteType::from_value(1),
            None,
        )
        .await;
    let _ = ch.delete_permission(Snowflake::new(3), None).await;
    let _ = ch
        .send_soundboard_sound(GuildSoundboardSoundSend {
            sound_id: SoundId::new(9),
            source_guild_id: None,
        })
        .await;
    let _ = ch.set_status("live", None).await;
    let _ = ch.create_instance(CreateStageInstanceOptions::default()).await;
    let _ = ch.delete_instance().await;
    let _ = ch.edit_instance(StageInstanceOptions::default()).await;
    let _ = ch.get_instance().await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/channels/10/invites",
            "GET /api/v10/channels/10/invites",
            "POST /api/v10/channels/10/webhooks",
            "GET /api/v10/channels/10/webhooks",
            "PUT /api/v10/channels/10/permissions/3",
            "DELETE /api/v10/channels/10/permissions/3",
            "POST /api/v10/channels/10/send-soundboard-sound",
            "PUT /api/v10/channels/10/voice-status",
            "POST /api/v10/stage-instances",
            "DELETE /api/v10/stage-instances/10",
            "PATCH /api/v10/stage-instances/10",
            "GET /api/v10/stage-instances/10",
        ]
    );
}

// parity: MediaChannel.createInvite:delegates, MediaChannel.createInvite:eris-bug-this-client, MediaChannel.getInvites:delegates, MediaChannel.getInvites:eris-bug-this-client, MediaChannel.createWebhook:delegates, MediaChannel.createWebhook:eris-bug-this-client, MediaChannel.getWebhooks:delegates, MediaChannel.getWebhooks:eris-bug-this-client, MediaChannel.editPermission:delegates, MediaChannel.deletePermission:delegates, MediaChannel.createThread:delegates, MediaChannel.createThread:eris-bug-this-client, MediaChannel.getArchivedThreads:delegates, MediaChannel.getArchivedThreads:eris-bug-this-client, MediaChannel.getArchivedThreads:public-only, CategoryChannel.editPermission:delegates, CategoryChannel.deletePermission:delegates
#[tokio::test]
async fn media_and_category_channel_delegations() {
    let (server, c) = mock().await;
    let ch = MediaChannel::new(&data(ChannelType::GuildMedia), &c);
    let _ = ch.create_invite(CreateChannelInviteOptions::default(), None).await;
    let _ = ch.get_invites().await;
    let _ = ch.create_webhook(WebhookCreateOptions::default(), None).await;
    let _ = ch.get_webhooks().await;
    let _ = ch
        .edit_permission(
            Snowflake::new(3),
            Permissions::empty(),
            Permissions::empty(),
            PermissionOverwriteType::from_value(0),
            None,
        )
        .await;
    let _ = ch.delete_permission(Snowflake::new(3), None).await;
    let _ = ch.create_thread(CreateForumThreadOptions::default(), None).await;
    let _ = ch.get_archived_threads(GetArchivedThreadsOptions::default()).await;
    let category = CategoryChannel::new(&json!({ "id": "12", "type": 4, "guild_id": "1" }), &c);
    let _ = category
        .edit_permission(
            Snowflake::new(3),
            Permissions::empty(),
            Permissions::empty(),
            PermissionOverwriteType::from_value(0),
            None,
        )
        .await;
    let _ = category.delete_permission(Snowflake::new(3), None).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/channels/10/invites",
            "GET /api/v10/channels/10/invites",
            "POST /api/v10/channels/10/webhooks",
            "GET /api/v10/channels/10/webhooks",
            "PUT /api/v10/channels/10/permissions/3",
            "DELETE /api/v10/channels/10/permissions/3",
            "POST /api/v10/channels/10/threads",
            "GET /api/v10/channels/10/threads/archived/public",
            "PUT /api/v10/channels/12/permissions/3",
            "DELETE /api/v10/channels/12/permissions/3",
        ]
    );
}

// parity: DMChannel.addMessageReaction:delegates, DMChannel.createMessage:delegates, DMChannel.delete:delegates, DMChannel.deleteMessage:delegates, DMChannel.editMessage:delegates, DMChannel.getMessage:delegates, DMChannel.getMessageReaction:delegates, DMChannel.getMessages:delegates, DMChannel.getPins:delegates, DMChannel.pinMessage:delegates, DMChannel.sendTyping:delegates, DMChannel.unpinMessage:delegates, DMChannel.unsendMessage:delegates, GroupChannel.addRecipient:delegates, GroupChannel.delete:delegates, GroupChannel.edit:delegates, GroupChannel.removeRecipient:delegates
#[tokio::test]
async fn private_channel_delegations() {
    let (server, c) = mock().await;
    let dm = DmChannel::new(&json!({ "id": "10", "type": 1 }), &c);
    let _ = dm.add_message_reaction(M, "a:1").await;
    let _ = dm.create_message("hi", None).await;
    let _ = dm.delete().await;
    let _ = dm.delete_message(M).await;
    let _ = dm.edit_message(M, "new").await;
    let _ = dm.get_message(M).await;
    let _ = dm
        .get_message_reaction(M, "a:1", GetMessageReactionOptions::default())
        .await;
    let _ = dm
        .get_messages(GetMessagesOptions {
            limit: Some(1),
            ..Default::default()
        })
        .await;
    let _ = dm.get_pins(GetPinsOptions::default()).await;
    let _ = dm.pin_message(M).await;
    let _ = dm.remove_message_reaction(M, "a:1").await;
    let _ = dm.send_typing().await;
    let _ = dm.unpin_message(M).await;
    let _ = dm.unsend_message(M).await;
    let group = GroupChannel::new(&json!({ "id": "13", "type": 3 }), &c);
    let _ = group
        .add_recipient(UserId::new(2), AddGroupRecipientOptions::default())
        .await;
    let _ = group.delete().await;
    let _ = group.edit(EditGroupChannelOptions::default()).await;
    let _ = group.remove_recipient(UserId::new(2)).await;
    assert_eq!(
        seen(&server),
        [
            "PUT /api/v10/channels/10/messages/20/reactions/a%3A1/@me",
            "POST /api/v10/channels/10/messages",
            "DELETE /api/v10/channels/10",
            "DELETE /api/v10/channels/10/messages/20",
            "PATCH /api/v10/channels/10/messages/20",
            "GET /api/v10/channels/10/messages/20",
            "GET /api/v10/channels/10/messages/20/reactions/a%3A1",
            "GET /api/v10/channels/10/messages",
            "GET /api/v10/channels/10/messages/pins",
            "PUT /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/20/reactions/a%3A1/@me",
            "POST /api/v10/channels/10/typing",
            "DELETE /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/20",
            "PUT /api/v10/channels/13/recipients/2",
            "DELETE /api/v10/channels/13",
            "PATCH /api/v10/channels/13",
            "DELETE /api/v10/channels/13/recipients/2",
        ]
    );
}

async fn invite_and_pin(channel: &(impl Invitable + Pinnable)) {
    let _ = Invitable::create_invite(channel, CreateChannelInviteOptions::default(), None).await;
    let _ = Invitable::get_invites(channel).await;
    let _ = Pinnable::get_pins(channel, GetPinsOptions::default()).await;
    let _ = Pinnable::pin_message(channel, M).await;
    let _ = Pinnable::unpin_message(channel, M).await;
}

async fn permissions(channel: &impl Permissionable) {
    let kind = PermissionOverwriteType::from_value(0);
    let _ = Permissionable::edit_permission(
        channel,
        Snowflake::new(3),
        Permissions::empty(),
        Permissions::empty(),
        kind,
        None,
    )
    .await;
    let _ = Permissionable::delete_permission(channel, Snowflake::new(3), None).await;
}

#[tokio::test]
async fn the_channel_interfaces_are_traits() {
    let (server, c) = mock().await;
    let text = TextChannel::new(&data(ChannelType::GuildText), &c);
    invite_and_pin(&text).await;
    permissions(&CategoryChannel::new(
        &json!({ "id": "12", "type": 4, "guild_id": "1" }),
        &c,
    ))
    .await;
    let dm = DmChannel::new(&json!({ "id": "13", "type": 1 }), &c);
    let _ = Pinnable::get_pins(&dm, GetPinsOptions::default()).await;
    let voice = VoiceChannel::new(&data(ChannelType::GuildVoice), &c);
    let _ = Invitable::get_invites(&voice).await;
    let media = MediaChannel::new(&data(ChannelType::GuildMedia), &c);
    permissions(&media).await;
    let thread = ThreadChannel::new(&data(ChannelType::GuildPublicThread), &c);
    let _ = Pinnable::pin_message(&thread, M).await;
    assert_eq!(
        seen(&server),
        [
            "POST /api/v10/channels/10/invites",
            "GET /api/v10/channels/10/invites",
            "GET /api/v10/channels/10/messages/pins",
            "PUT /api/v10/channels/10/messages/pins/20",
            "DELETE /api/v10/channels/10/messages/pins/20",
            "PUT /api/v10/channels/12/permissions/3",
            "DELETE /api/v10/channels/12/permissions/3",
            "GET /api/v10/channels/13/messages/pins",
            "GET /api/v10/channels/10/invites",
            "PUT /api/v10/channels/10/permissions/3",
            "DELETE /api/v10/channels/10/permissions/3",
            "PUT /api/v10/channels/10/messages/pins/20",
        ]
    );
}
