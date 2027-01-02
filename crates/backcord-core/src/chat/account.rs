//! The account's own settings: devices, linked accounts, gifts, data and
//! privacy, reports, standing and two-factor sign-in.

/// A Discord account whose login BACKCORD keeps, to switch to.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SavedAccount {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// An account Discord signed out of this device, as the sign-in screen
/// offers it: Discord's own shows it to sign in to again, its email
/// address or phone number already typed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SignedOutAccount {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Its email address or phone number, when Discord gave it.
    pub sign_in_name: Option<String>,
    /// How many accounts to switch to the saved list has before it.
    pub before: usize,
}

/// A device signed in to the Discord account, as its Devices settings
/// list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its session's hash, which signing it out names.
    pub id: String,
    pub os: Option<String>,
    /// Its client or browser.
    pub platform: Option<String>,
    pub location: Option<String>,
    /// When it was last used, roughly, in Unix milliseconds.
    pub last_used: Option<u64>,
    /// It's this device, which Discord's list marks and doesn't sign out.
    pub current: bool,
}

/// What Discord's account settings read of the Discord account, as Account
/// Info and Password & Security show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountInfo {
    pub email: Option<String>,
    /// Its phone number, in E.164.
    pub phone: Option<String>,
    /// Its email address is verified.
    pub verified: bool,
    /// Discord couldn't deliver to its email address.
    pub bounced: bool,
    /// Codes texted to the phone confirm two-factor authentication.
    pub sms: bool,
    pub age: AgeGroup,
    /// Its security keys and passkeys.
    pub keys: Vec<SecurityKey>,
}

impl AccountInfo {
    /// Whether the account has an email or a phone to sign in with: an
    /// unclaimed one, made without, is lost when its login ends.
    pub fn claimed(&self) -> bool {
        self.email.is_some() || self.phone.is_some()
    }
}

/// The account's age group, as Discord keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgeGroup {
    /// Discord didn't say.
    #[default]
    Unknown,
    Unconfirmed,
    Teen,
    Adult,
    /// An adult by Discord's own signals, not confirmed by the person.
    AssignedAdult,
}

/// A security key or passkey of the Discord account's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityKey {
    pub id: String,
    pub name: String,
    /// When it was last used, in Unix milliseconds.
    pub last_used: Option<u64>,
}

/// An account on another service linked to the Discord account, as
/// Connections shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedAccount {
    /// The service, as Discord names it: `steam`, `twitch`, `github`.
    pub kind: String,
    /// The account's id on that service.
    pub id: String,
    pub name: String,
    pub verified: bool,
    /// The service took back Discord's access: it needs connecting again.
    pub revoked: bool,
    /// The profile shows it.
    pub visible: bool,
    /// The profile shows its details, for one that has any.
    pub metadata_visible: Option<bool>,
    /// Its activity shows as the account's status, and its friends are
    /// synced: none where the service has no such choice.
    pub show_activity: Option<bool>,
    pub friend_sync: Option<bool>,
    /// The servers it lets the account join, a creator's it supports.
    pub servers: Vec<LinkedServer>,
}

/// A server a connection lets the account join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedServer {
    /// What joining it takes.
    pub id: String,
    /// The server, as the servers list names it.
    pub server: String,
    pub name: String,
    pub icon: Option<String>,
    /// The creator, by their name on the service.
    pub account: String,
}

impl LinkedAccount {
    /// Whether `setting` is on.
    pub fn on(&self, setting: ConnectionSetting) -> bool {
        match setting {
            ConnectionSetting::Visible => self.visible,
            ConnectionSetting::MetadataVisible => self.metadata_visible == Some(true),
            ConnectionSetting::ShowActivity => self.show_activity == Some(true),
            ConnectionSetting::FriendSync => self.friend_sync == Some(true),
        }
    }

    /// Turns `setting` on or off, where the connection has it.
    pub fn set(&mut self, setting: ConnectionSetting, on: bool) {
        match setting {
            ConnectionSetting::Visible => self.visible = on,
            ConnectionSetting::MetadataVisible => {
                if let Some(shown) = self.metadata_visible.as_mut() {
                    *shown = on;
                }
            }
            ConnectionSetting::ShowActivity => {
                if let Some(shown) = self.show_activity.as_mut() {
                    *shown = on;
                }
            }
            ConnectionSetting::FriendSync => {
                if let Some(synced) = self.friend_sync.as_mut() {
                    *synced = on;
                }
            }
        }
    }
}

/// One of a connection's choices on Connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionSetting {
    /// Display on profile.
    Visible,
    /// Display details on profile.
    MetadataVisible,
    /// Display it as your status.
    ShowActivity,
    /// Sync friends to Discord.
    FriendSync,
}

/// An application the Discord account authorized, as Authorized Apps
/// shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedApp {
    /// The authorization's id, which deauthorizing takes.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The address of its icon; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// The scopes granted, such as `identify`.
    pub scopes: Vec<String>,
    /// When it was authorized, in Unix milliseconds.
    pub authorized: Option<u64>,
}

/// What Connections and Authorized Apps ask of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedAsk {
    Connections,
    /// Turn one of the connection `id` of `kind`'s choices on or off.
    Set {
        kind: String,
        id: String,
        setting: ConnectionSetting,
        on: bool,
    },
    Disconnect {
        kind: String,
        id: String,
    },
    /// The page on `kind`'s service that links an account of it, `handle`'s
    /// where the service needs to know whose.
    Connect {
        kind: String,
        handle: Option<String>,
    },
    /// Link a domain.
    Domain(String),
    /// Join a connection's server, by its [`LinkedServer::id`].
    Join(String),
    Apps,
    /// Revoke an authorization by its id.
    Deauthorize(String),
}

/// What Discord answered a [`LinkedAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedAnswer {
    Connections(Result<Vec<LinkedAccount>, String>),
    /// The connections changed, here or elsewhere: these are all of them.
    Listed(Vec<LinkedAccount>),
    Set {
        kind: String,
        id: String,
        setting: ConnectionSetting,
        on: bool,
        result: Result<LinkedAccount, String>,
    },
    Disconnected {
        kind: String,
        id: String,
        result: Result<(), String>,
    },
    Connect {
        kind: String,
        result: Result<String, String>,
    },
    /// The domain is linked, or has to show this proof first.
    Domain(Result<Option<String>, String>),
    Joined {
        id: String,
        result: Result<(), String>,
    },
    Apps(Result<Vec<AuthorizedApp>, String>),
    Deauthorized {
        id: String,
        result: Result<(), String>,
    },
}

/// A server's boosts, as its Server Boosts page shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerBoosts {
    /// How many are spent on its level and perks, when that's known.
    pub spent: Option<u32>,
    /// Discord's features of it, which say what's unlocked.
    pub features: Vec<String>,
    /// Those ending first, then what happened, the latest first.
    pub activity: Vec<BoostEvent>,
    /// Why Recent Activity didn't come, when the rest did.
    pub refused: Option<String>,
    /// When it was read, in Unix milliseconds: an older one arriving late
    /// doesn't take its place.
    pub read: u64,
    /// The power-ups Discord gives an end for, the soonest first.
    pub power_ups: Vec<PowerUp>,
}

/// A power-up a server's boosts pay for, valid until `ends`, in Unix
/// milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerUp {
    pub id: String,
    /// The server that has it, by BACKCORD's id for it.
    pub server: String,
    /// What it is, when Discord says.
    pub name: Option<String>,
    pub ends: u64,
}

/// A line of Server Boosts' Recent Activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostEvent {
    /// Whose boost, by Discord id, their name, and its role's colours.
    pub user: String,
    pub name: String,
    pub color: Option<u32>,
    pub gradient: Option<(u32, Option<u32>)>,
    pub what: BoostWhat,
    /// When, in Unix seconds.
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoostWhat {
    Gave,
    Expired,
    /// It ends then.
    Expiring,
}

/// Until when a boost lasts, in Unix milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoostTerm {
    /// Discord doesn't say.
    #[default]
    Unknown,
    /// Paid again then, and it goes on.
    Renews(u64),
    /// Canceled: it ends then.
    Ends(u64),
    /// Paid for until then, with no payment method to renew it.
    Paid(u64),
}

/// One of the account's Server Boosts, as Server Boost shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostSlot {
    /// The slot's id, which moving and canceling it take.
    pub id: String,
    /// The server it boosts, by BACKCORD's id for it; none for one unused.
    pub server: Option<String>,
    /// When it was put there, in Unix milliseconds.
    pub since: Option<u64>,
    /// Canceled: it goes at the end of the billing period.
    pub canceled: bool,
    /// Until when it lasts.
    pub term: BoostTerm,
    /// Until when it can't move, in Unix milliseconds.
    pub cooldown: Option<u64>,
}

impl BoostSlot {
    /// Whether it can't be moved yet at `now`.
    pub fn cooling(&self, now: u64) -> bool {
        self.cooldown.is_some_and(|until| until > now)
    }
}

/// One kind of gift the account bought, as Gift Inventory shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gift {
    pub sku: String,
    /// The subscription plan, for a subscription's gift.
    pub plan: Option<String>,
    /// What it grants, such as Nitro.
    pub name: String,
    /// A subscription's length: months (1) or years (2), and how many.
    pub interval: Option<(u8, u32)>,
    /// How many of it the account has.
    pub copies: usize,
    /// The links made for it that still work.
    pub codes: Vec<GiftLink>,
}

/// A gift link the account made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiftLink {
    pub code: String,
    /// When it stops working, in Unix milliseconds.
    pub expires: Option<u64>,
}

/// What Server Boost and Gift Inventory ask of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryAsk {
    Boosts,
    /// Put the boost `slot` on `server` (BACKCORD's id), from wherever
    /// it was.
    Boost {
        slot: String,
        server: String,
    },
    /// Cancel the boost `slot`, or with `cancel` false keep it again.
    Cancel {
        slot: String,
        cancel: bool,
    },
    Gifts,
    /// Make a link for one of the gifts of `sku` and `plan`.
    MakeLink {
        sku: String,
        plan: Option<String>,
    },
    /// Revoke the gift link `code`.
    Revoke(String),
}

/// What Discord answered an [`InventoryAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryAnswer {
    Boosts(Result<Vec<BoostSlot>, String>),
    Boosted {
        slot: String,
        server: String,
        result: Result<(), String>,
    },
    Canceled {
        slot: String,
        cancel: bool,
        result: Result<BoostSlot, String>,
    },
    Gifts(Result<Vec<Gift>, String>),
    LinkMade {
        sku: String,
        plan: Option<String>,
        result: Result<GiftLink, String>,
    },
    Revoked {
        code: String,
        result: Result<(), String>,
    },
}

/// What Privacy & Safety's data section or the email settings ask of
/// Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataAsk {
    /// The account's latest data request.
    Harvest,
    Consents,
    EmailSettings,
    /// Asks for a copy of the account's data: the kinds of
    /// `backcord_discord::data_privacy::BACKENDS` chosen.
    RequestHarvest(Vec<String>),
    SetConsent(Consent, bool),
    SetEmail(String, bool),
}

/// What the report dialog asks of Discord: the menu of questions for a kind
/// of report, and the finished report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportAsk {
    /// The menu of `message` or `user` reports.
    Menu(String),
    /// Posts a report of a `kind` of menu to the menu's `postback_url`.
    Submit {
        postback: String,
        kind: String,
        body: serde_json::Value,
        /// The report's number, which its answer has.
        ask: u64,
    },
}

/// What Discord answered a [`ReportAsk`] with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportAnswer {
    /// The menu of a kind, as Discord's JSON.
    Menu {
        kind: String,
        result: Result<serde_json::Value, String>,
    },
    /// Whether Discord took the report of this number.
    Sent {
        ask: u64,
        result: Result<(), String>,
    },
}

/// What Discord answered a [`DataAsk`] with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataAnswer {
    /// The latest data request; none if the account made none.
    Harvest(Result<Option<Harvest>, String>),
    Consents(Result<Consents, String>),
    EmailSettings(Result<EmailSettings, String>),
    Requested(Result<Harvest, String>),
    ConsentSet {
        consent: Consent,
        on: bool,
        result: Result<Consents, String>,
    },
    EmailSet {
        category: String,
        on: bool,
        result: Result<EmailSettings, String>,
    },
}

/// A copy of the account's data that Discord prepares and emails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harvest {
    /// Discord is still preparing it.
    pub pending: bool,
    /// Discord emailed it.
    pub delivered: bool,
    /// The address Discord sends it to.
    pub email: String,
    /// When a new request is taken again, in Unix milliseconds, while this
    /// one holds it off.
    pub again_at: Option<u64>,
    /// A Discord employee's account, which can't ask.
    pub staff: bool,
}

/// What Discord may use the account's data for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    /// To personalize Discord.
    Personalization,
    /// To improve Discord.
    UsageStatistics,
}

impl Consent {
    /// What Discord calls it.
    pub fn wire(self) -> &'static str {
        match self {
            Self::Personalization => "personalization",
            Self::UsageStatistics => "usage_statistics",
        }
    }
}

/// The consents to use the account's data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Consents {
    pub personalization: bool,
    pub usage_statistics: bool,
}

impl Consents {
    pub fn of(self, consent: Consent) -> bool {
        match consent {
            Consent::Personalization => self.personalization,
            Consent::UsageStatistics => self.usage_statistics,
        }
    }

    pub fn set(&mut self, consent: Consent, on: bool) {
        match consent {
            Consent::Personalization => self.personalization = on,
            Consent::UsageStatistics => self.usage_statistics = on,
        }
    }
}

/// The kinds of email Discord sends the account, each on or off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmailSettings {
    pub categories: Vec<(String, bool)>,
}

impl EmailSettings {
    /// Whether the category is on; off when Discord didn't say.
    pub fn on(&self, category: &str) -> bool {
        self.categories
            .iter()
            .any(|(name, on)| name == category && *on)
    }

    /// Whether Discord listed the category.
    pub fn has(&self, category: &str) -> bool {
        self.categories.iter().any(|(name, _)| name == category)
    }

    pub fn set(&mut self, category: &str, on: bool) {
        match self
            .categories
            .iter_mut()
            .find(|(name, _)| name == category)
        {
            Some((_, was)) => *was = on,
            None => self.categories.push((category.to_owned(), on)),
        }
    }
}

/// The Discord account's standing, as Account Status shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub state: StandingState,
    pub violations: Vec<Violation>,
}

/// How much Discord lets the account do, from all good to suspended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StandingState {
    #[default]
    AllGood,
    Limited,
    VeryLimited,
    AtRisk,
    Suspended,
}

/// A violation Discord found on the account, or a server's it's in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub id: String,
    /// The rule broken, as Discord words it.
    pub description: String,
    /// The server that broke it, for a server's.
    pub server: Option<String>,
    /// Discord's page explaining the rule.
    pub explainer: Option<String>,
    /// What Discord did.
    pub actions: Vec<String>,
    /// When it was found, and when it stops counting, in Unix
    /// milliseconds; none for never.
    pub at: Option<u64>,
    pub expires: Option<u64>,
    pub appeal: Appeal,
}

impl Violation {
    /// Whether it still counts against the account at `now`.
    pub fn active(&self, now: u64) -> bool {
        self.expires.is_none_or(|expires| expires > now)
    }
}

/// Whether a review of a violation can be asked for, and how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appeal {
    /// Here, with a reason.
    InApp,
    /// On Discord's web form.
    Web,
    /// By confirming the account's age.
    AgeCheck,
    Pending,
    /// Reviewed: kept, or removed.
    Upheld,
    Removed,
    /// Not any more, or never for this kind.
    No,
}

/// One of the account's backup codes for two-factor authentication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupCode {
    pub code: String,
    /// It was used, and works no more.
    pub consumed: bool,
}

/// A change to the Discord account itself, as My Account makes it. Its
/// passwords and codes never show in logs: its `Debug` names the change
/// alone.
#[derive(Clone, PartialEq, Eq)]
pub enum AccountChange {
    Username {
        username: String,
        password: String,
    },
    Password {
        current: String,
        new: String,
    },
    /// Have Discord email a code to the verified address, to change it.
    SendEmailCode,
    /// Trade the code emailed for the token that changes the address.
    VerifyEmailCode(String),
    Email {
        email: String,
        password: String,
        /// The token the emailed code gave, when the address was verified.
        token: Option<String>,
    },
    /// Check the password before two-factor authentication's setup shows
    /// the secret.
    CheckTotpPassword(String),
    EnableTotp {
        password: String,
        secret: String,
        code: String,
    },
    DisableTotp,
    /// Have Discord email the key that shows the backup codes.
    BackupCodesChallenge(String),
    BackupCodes {
        key: String,
        nonce: String,
    },
    /// Claim an account made without an email: its email and a password.
    Claim {
        email: String,
        password: String,
    },
    /// Have Discord send the link that verifies the email again.
    ResendVerification,
    /// Agree again to Discord's Terms of Service and Privacy Policy, as the
    /// `AGREEMENTS` required action asks; [`Event::AgreementsAccepted`]
    /// follows.
    AcceptAgreements,
    /// Have Discord text a code to a phone number, to add it.
    SendPhoneCode(String),
    /// Trade the code texted for the token that adds the number.
    VerifyPhone {
        phone: String,
        code: String,
    },
    AddPhone {
        token: String,
        password: String,
    },
    RemovePhone(String),
    /// Turn codes texted to the phone on or off for two-factor
    /// authentication.
    Sms {
        on: bool,
        password: String,
    },
    /// Add a passkey or security key, named: Windows' dialog makes it for
    /// Discord's options; [`AccountAnswer::BackupCodes`] follows when it's
    /// the account's first two-factor method.
    AddKey(String),
    /// Remove a security key, by its id.
    RemoveKey(String),
    /// Rename a security key, by its id.
    RenameKey {
        id: String,
        name: String,
    },
    /// Find the login another device's QR code started, by the fingerprint
    /// its link carries; [`AccountAnswer::LoginFound`] follows.
    FindLogin(String),
    /// Approve the login a handshake token stands for, signing the other
    /// device in, or turn it down.
    AnswerLogin {
        handshake: String,
        approve: bool,
    },
    /// Disable the account, or delete it.
    RemoveAccount {
        delete: bool,
        password: String,
    },
    /// Ask Discord to review a violation, by its id, with why (Discord's
    /// appeal signal) and a note.
    RequestReview {
        violation: String,
        signal: u8,
        note: String,
    },
    /// Start confirming the account's age.
    VerifyAge,
}

impl std::fmt::Debug for AccountChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Username { .. } => "Username",
            Self::Password { .. } => "Password",
            Self::SendEmailCode => "SendEmailCode",
            Self::VerifyEmailCode(_) => "VerifyEmailCode",
            Self::Email { .. } => "Email",
            Self::CheckTotpPassword(_) => "CheckTotpPassword",
            Self::EnableTotp { .. } => "EnableTotp",
            Self::DisableTotp => "DisableTotp",
            Self::BackupCodesChallenge(_) => "BackupCodesChallenge",
            Self::BackupCodes { .. } => "BackupCodes",
            Self::Claim { .. } => "Claim",
            Self::ResendVerification => "ResendVerification",
            Self::AcceptAgreements => "AcceptAgreements",
            Self::SendPhoneCode(_) => "SendPhoneCode",
            Self::VerifyPhone { .. } => "VerifyPhone",
            Self::AddPhone { .. } => "AddPhone",
            Self::RemovePhone(_) => "RemovePhone",
            Self::Sms { .. } => "Sms",
            Self::AddKey(_) => "AddKey",
            Self::RemoveKey(_) => "RemoveKey",
            Self::RenameKey { .. } => "RenameKey",
            Self::FindLogin(_) => "FindLogin",
            Self::AnswerLogin { .. } => "AnswerLogin",
            Self::RemoveAccount { .. } => "RemoveAccount",
            Self::RequestReview { .. } => "RequestReview",
            Self::VerifyAge => "VerifyAge",
        })
    }
}

/// What Discord answered a change to the account with, when it took it.
#[derive(Clone, PartialEq, Eq)]
pub enum AccountAnswer {
    Done,
    /// The token that changes the email address.
    EmailToken(String),
    /// The password is right: the secret for the authenticator app, made
    /// for it.
    PasswordChecked {
        secret: String,
    },
    BackupCodes(Vec<BackupCode>),
    /// The nonce that shows the backup codes with the key emailed.
    BackupNonce(String),
    /// The token that adds the phone number texted.
    PhoneToken(String),
    /// A page to open in the browser, which goes on there.
    Page(String),
    /// The login a QR code started, found: the handshake token that
    /// approves it or turns it down.
    LoginFound(String),
    /// A login found was turned down.
    LoginTurnedDown,
}

impl std::fmt::Debug for AccountAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Done => "Done",
            Self::EmailToken(_) => "EmailToken",
            Self::PasswordChecked { .. } => "PasswordChecked",
            Self::BackupCodes(_) => "BackupCodes",
            Self::BackupNonce(_) => "BackupNonce",
            Self::PhoneToken(_) => "PhoneToken",
            Self::Page(_) => "Page",
            Self::LoginFound(_) => "LoginFound",
            Self::LoginTurnedDown => "LoginTurnedDown",
        })
    }
}

/// Whether this build can confirm with a passkey or security key: on
/// Windows, whose WebAuthn API shows its own dialog. Elsewhere a passkey
/// isn't offered.
pub const PASSKEYS: bool = cfg!(windows);

/// A way to confirm with two-factor authentication, as Discord offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MfaMethod {
    /// A passkey or security key, which Windows asks for ([`PASSKEYS`]).
    Passkey,
    /// A code from an authenticator app.
    App,
    /// A code Discord texts.
    Sms,
    Password,
    /// One of the account's backup codes.
    Backup,
}
