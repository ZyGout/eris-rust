//! `ExtendedUser`: the bot's own user, with its private account fields.

use serde_json::Value;

use crate::client::Client;
use crate::constants::{PremiumType, UserFlags};
use crate::structures::user::User;
use crate::util::collection::ToJson;
use crate::util::json::{self, JsonOut};

structure! {
    /// The bot's own user, from READY or OAuth2 (Eris's `ExtendedUser`). Dereferences to
    /// [`User`].
    pub struct ExtendedUser {
        /// The user fields.
        pub base: User,
        /// Email of the account.
        pub email: Option<String>,
        /// Whether the email is verified.
        pub verified: Option<bool>,
        /// Account flags.
        pub flags: Option<UserFlags>,
        /// Language of the account.
        pub locale: Option<String>,
        /// Whether two-factor authentication is enabled.
        pub mfa_enabled: Option<bool>,
        /// Nitro type.
        pub premium_type: Option<PremiumType>,
    }
}

inherits!(ExtendedUser => User);

impl std::fmt::Display for ExtendedUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[ExtendedUser {}]", self.id)
    }
}

impl ExtendedUser {
    /// The bot user from a payload.
    pub fn new(data: &Value, client: &Client) -> Self {
        let mut user = Self {
            base: User::new(data, client),
            email: None,
            verified: None,
            flags: None,
            locale: None,
            mfa_enabled: None,
            premium_type: None,
        };
        user.update(data);
        user
    }

    /// Applies a partial payload: the user fields, then the account fields present.
    pub fn update(&mut self, data: &Value) {
        self.base.update(data);
        if json::has(data, "email") {
            self.email = json::string(data, "email");
        }
        if json::has(data, "verified") {
            self.verified = data.get("verified").and_then(Value::as_bool);
        }
        if json::has(data, "flags") {
            self.flags = json::uint(data, "flags").map(UserFlags::from_bits_retain);
        }
        if json::has(data, "locale") {
            self.locale = json::string(data, "locale");
        }
        if json::has(data, "mfa_enabled") {
            self.mfa_enabled = data.get("mfa_enabled").and_then(Value::as_bool);
        }
        if json::has(data, "premium_type") {
            self.premium_type = json::uint(data, "premium_type").map(PremiumType::from_value);
        }
    }
}

impl ToJson for ExtendedUser {
    /// The user form plus `email`, `flags`, `locale`, `mfaEnabled`, `premiumType` and
    /// `verified`.
    fn to_json(&self) -> Value {
        let mut out = JsonOut::with_id(self.id.get());
        self.base.json_fields(&mut out);
        out.opt("email", self.email.as_ref())
            .opt("flags", self.flags.as_ref())
            .opt("locale", self.locale.as_ref())
            .opt("mfaEnabled", self.mfa_enabled.as_ref())
            .opt("premiumType", self.premium_type.as_ref())
            .opt("verified", self.verified.as_ref())
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::client;
    use serde_json::json;

    fn data() -> Value {
        json!({
            "id": "80351110224678912", "username": "Bot", "discriminator": "0", "avatar": null, "bot": true,
            "email": null, "verified": true, "flags": 64, "locale": "en-US", "mfa_enabled": true, "premium_type": 2
        })
    }

    // parity: ExtendedUser.constructor:update-on-create, ExtendedUser.update:email-partial, ExtendedUser.update:verified-partial, ExtendedUser.update:flags-partial, ExtendedUser.update:locale-partial, ExtendedUser.update:mfa-partial, ExtendedUser.update:premium-type-partial
    #[test]
    fn reads_and_updates_the_account_fields() {
        let mut u = ExtendedUser::new(&data(), &client());
        assert_eq!(u.username, "Bot");
        assert!(u.bot);
        assert_eq!(u.email, None);
        assert_eq!(u.verified, Some(true));
        assert_eq!(u.flags, Some(UserFlags::HOUSE_BRAVERY));
        assert_eq!(u.locale.as_deref(), Some("en-US"));
        assert_eq!(u.mfa_enabled, Some(true));
        assert_eq!(u.premium_type, Some(PremiumType::Nitro));
        u.update(&json!({ "email": "bot@example.com", "username": "Bot2" }));
        assert_eq!(u.email.as_deref(), Some("bot@example.com"));
        assert_eq!(u.username, "Bot2");
        assert_eq!(u.verified, Some(true));
        assert_eq!(u.locale.as_deref(), Some("en-US"));
        u.update(&json!({ "verified": false, "flags": 0, "locale": "fr", "mfa_enabled": false, "premium_type": 0 }));
        assert_eq!(u.verified, Some(false));
        assert_eq!(u.flags, Some(UserFlags::empty()));
        assert_eq!(u.locale.as_deref(), Some("fr"));
        assert_eq!(u.mfa_enabled, Some(false));
        assert_eq!(u.premium_type, Some(PremiumType::None));
    }

    // parity: ExtendedUser.toJSON:props
    #[test]
    fn json_form_includes_premium_type() {
        let mut d = data();
        d["email"] = json!("bot@example.com");
        let u = ExtendedUser::new(&d, &client());
        let j = u.to_json();
        assert_eq!(j["email"], "bot@example.com");
        assert_eq!(j["flags"], 64);
        assert_eq!(j["locale"], "en-US");
        assert_eq!(j["mfaEnabled"], true);
        assert_eq!(j["verified"], true);
        assert_eq!(j["premiumType"], 2);
        assert_eq!(j["username"], "Bot");
        assert_eq!(u.to_string(), "[ExtendedUser 80351110224678912]");
    }
}
