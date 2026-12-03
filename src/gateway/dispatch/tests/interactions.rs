//! INTERACTION_CREATE: the interaction is built with Eris's `Interaction.from` and emitted.

use serde_json::json;

use super::world::*;
use crate::constants::{ApplicationCommandOptionType, ChannelType, InteractionContextType, InteractionType};
use crate::events::Event;
use crate::id::{AttachmentId, ChannelId, RoleId, UserId};
use crate::structures::channel::AnyChannel;
use crate::structures::interaction::{Interaction, InteractionChannel};
use crate::types::application_command::OptionValue;

// parity: dispatch:INTERACTION_CREATE, Shard.wsEvent:INTERACTION_CREATE-event
#[tokio::test]
async fn interaction_create() {
    let mut w = world();
    let events = w.feed(fixture("INTERACTION_CREATE"));
    let interaction = one(&events, |e| match e {
        Event::InteractionCreate { interaction } => Some(interaction.clone()),
        _ => None,
    });
    let Interaction::Command(command) = &*interaction else {
        panic!("a command interaction: {interaction:?}");
    };
    assert_eq!((command.id.get(), command.application_id.get()), (1200, 7));
    assert_eq!(command.kind, InteractionType::ApplicationCommand);
    assert_eq!(command.token, "interaction-token");
    assert!(!command.acknowledged());
    assert_eq!(command.context, Some(InteractionContextType::Guild));
    assert_eq!(command.locale.as_deref(), Some("fr"));
    assert_eq!(
        command.authorizing_integration_owners.guild_install.map(|g| g.get()),
        Some(100)
    );
    // The cached channel and the member, merged into the guild's member cache.
    assert!(matches!(&command.channel, InteractionChannel::Cached(AnyChannel::Text(c)) if c.id.get() == 200));
    let member = command.member.as_ref().expect("the member");
    assert_eq!(member.nick.as_deref(), Some("Ally"));
    assert_eq!(
        w.guild().members.get(&UserId::new(10)).unwrap().nick.as_deref(),
        Some("Ally")
    );
    // The command data and what it refers to.
    let data = &command.data;
    assert_eq!((data.id.get(), data.name.as_str()), (1300, "inspect"));
    let options = data.options.as_ref().expect("options");
    assert_eq!(options[0].kind, ApplicationCommandOptionType::User);
    assert_eq!(options[2].value, Some(OptionValue::Integer(3)));
    let resolved = data.resolved.as_ref().expect("resolved data");
    assert_eq!(resolved.users.as_ref().unwrap()[&UserId::new(12)].username, "carol");
    let bob = &resolved.members.as_ref().unwrap()[&UserId::new(11)];
    assert_eq!(bob.nick.as_deref(), Some("Bobby"));
    assert_eq!(
        w.guild().members.get(&UserId::new(11)).unwrap().nick.as_deref(),
        Some("Bobby")
    );
    assert_eq!(resolved.roles.as_ref().unwrap()[&RoleId::new(110)].name, "Mods");
    let channels = resolved.channels.as_ref().unwrap();
    let category = &channels[&ChannelId::new(204)];
    assert_eq!(category.channel.kind(), ChannelType::GuildCategory);
    assert_eq!(category.channel.guild_id().map(|g| g.get()), Some(100));
    assert_eq!(category.permissions.as_ref().map(|p| p.allow.bits()), Some(1024));
    assert!(category.channel.permission_overwrites().is_some());
    assert!(matches!(
        channels[&ChannelId::new(300)].channel,
        AnyChannel::PublicThread(_)
    ));
    let attachment = &resolved.attachments.as_ref().unwrap()[&AttachmentId::new(1400)];
    assert_eq!(attachment.filename, "a.png");
}

#[tokio::test]
async fn interaction_of_an_unknown_type_warns() {
    let mut w = world();
    let events = w.dispatch(
        "INTERACTION_CREATE",
        json!({ "id": "1201", "application_id": "7", "type": 99, "token": "t", "version": 1, "channel_id": "200" }),
    );
    let warned = events
        .iter()
        .any(|e| matches!(&**e, Event::Warn { message, .. } if message.starts_with("Unknown interaction type: 99\n")));
    assert!(warned);
    let unknown = one(&events, |e| match e {
        Event::InteractionCreate { interaction } => Some(interaction.clone()),
        _ => None,
    });
    assert!(matches!(&*unknown, Interaction::Unknown(u) if u.channel.as_ref().map(|c| c.id().get()) == Some(200)));
}
