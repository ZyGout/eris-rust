//! Tests of the event payload types that no dispatch test builds.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::constants::ChannelType;
use crate::id::{ChannelId, GuildId, UserId};

#[test]
fn possibly_uncached_values() {
    let client = crate::test_util::client();
    let user = Arc::new(User::new(&json!({ "id": "5", "username": "u" }), &client));
    let cached = PossiblyUncached::from_cache(Some(Arc::clone(&user)), UserId::new(5));
    assert_eq!(cached.id(), UserId::new(5));
    assert!(cached.cached().is_some());
    let uncached: PossiblyUncached<User> = PossiblyUncached::from_cache(None, UserId::new(6));
    assert!(matches!(uncached.clone(), PossiblyUncached::Uncached { id } if id == UserId::new(6)));
    let channel = MessageChannel::Uncached {
        id: ChannelId::new(1),
        guild_id: Some(GuildId::new(2)),
    };
    assert_eq!(
        (channel.id(), channel.guild_id()),
        (ChannelId::new(1), Some(GuildId::new(2)))
    );
}

#[test]
fn types_index_d_ts_declares_without_event() {
    // `OldCall` and `OldGroupChannel` are declared by index.d.ts, but no Eris event carries them.
    let call = OldCall {
        ended_timestamp: Some(1),
        participants: vec![UserId::new(1)],
        region: "us-east".into(),
        ringing: Vec::new(),
        unavailable: false,
    };
    assert_eq!(call.participants.len(), 1);
    let group = OldGroupChannel {
        icon: None,
        name: Some("friends".into()),
        owner_id: Some(UserId::new(3)),
        kind: ChannelType::GroupDm,
    };
    assert_eq!(group.kind.value(), 3);
    let raw = RawPacket::from_value(&json!({ "op": 0, "s": 2, "t": "X", "d": { "a": 1 } }));
    assert_eq!((raw.op, raw.s, raw.t.as_deref()), (0, Some(2), Some("X")));
}
