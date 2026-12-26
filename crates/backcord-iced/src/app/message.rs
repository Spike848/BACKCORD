//! The messages the window's parts send, and the backend's events in
//! batches.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use backcord_core::chat::{ChatMessage, Event};
use iced::{Point, futures::Stream, keyboard};

use crate::{
    mfa,
    picker::{self, Target},
    piece::Select,
    signin,
};

use super::unhurried::{self, Unhurried};

/// The open timeline's messages, as the core shares them.
pub type Messages = Arc<Vec<Arc<ChatMessage>>>;

/// Events the backend sent, taken out once by `update`: the core's events
/// aren't `Clone`, which a message must be.
pub type Batch = Arc<Mutex<Vec<Event>>>;

/// The most backend events applied together before the window takes them
/// in.
const EVENT_BATCH: usize = 64;

/// The most fitted pictures taken in together.
const FITTED_BATCH: usize = 256;

/// The least time between two batches: each has the whole window built and
/// laid out again, so what comes meanwhile goes together in the next, and
/// what moves keeps most frames to itself. The first after a quiet while
/// goes at once.
const BATCH_PAUSE: Duration = Duration::from_millis(32);

#[derive(Clone)]
pub enum Message {
    /// What a backend sent, with which it is, as `App::backend_generation`
    /// counts them.
    Events(u64, Batch),
    /// A look at what custom plug-ins asked the window for, each second
    /// while one runs.
    Plugins,
    /// Auto Theme Switcher's look at the clock, each half minute while it's
    /// on (`settings/pages/tweaks.rs`).
    AutoTheme,
    /// Whether someone is using the window.
    Away(crate::away::Event),
    /// A backend's events ended: the number of the backend they came
    /// from, as `App::backend_generation` counts them.
    Stopped(u64),
    /// Linking a Discord account went a step further.
    Linking(backcord_core::discord_link::Progress),
    /// The QR code's linking, beside the form's.
    LinkingQr(backcord_core::discord_link::Progress),
    /// A linking's progress ended: the QR code's, or the form's.
    /// By the task's generation (`Client::link_generation`), so an older
    /// one's end says nothing.
    LinkingEnded {
        qr: bool,
        generation: u64,
    },
    /// The sign-in screen and the verify banner; Discord's two-factor
    /// prompt.
    SignIn(signin::Event),
    Mfa(mfa::Event),
    /// A command from the test display's control file.
    Control(String),
    /// The timeline: its scrolling, its rows and what's done on them
    /// (`timeline/`).
    Timeline(crate::timeline::Event),
    /// The core's notice over the conversation, dismissed.
    DismissNotice,
    /// What Discord asks of the account, taken from its banner
    /// (`banners::required_banner`).
    RequiredAction(crate::banners::Required),
    /// Open sign-in page on the banner of a network that asks to sign in
    /// first (`banners::offline_banner`).
    NetworkSignIn,
    /// Stop on the banner of a bulk action on many picked (`banners.rs`).
    StopPaced,
    /// Wait for a spot in a full voice channel, or stop waiting
    /// (`banners.rs`).
    WaitForSpot(Option<backcord_core::application::SpotWait>),
    /// The gate before an age-restricted channel (`age_gate.rs`).
    AgeGate(crate::age_gate::Event),
    /// The bar's Back to Roles Settings, while a Discord server is viewed
    /// as some of its roles.
    StopViewingAs,
    /// The DevTools panel (`devtools.rs`).
    DevTools(crate::devtools::Event),
    /// Parla con Loquendo's panel (`tts_panel.rs`).
    TtsPanel(crate::tts_panel::Event),
    /// LarpCord's panel (`larpcord.rs`).
    LarpCord(crate::larpcord::Event),
    /// Identity's dialog (`identity.rs`).
    Identity(crate::identity::Event),
    /// A henchman's Edit Profile (`henchman_profile.rs`).
    HenchProfile(crate::henchman_profile::Event),
    /// Backy activity's popout (`backy.rs`).
    Backy(crate::backy::Popout),
    /// Hardening outside its page (`hardening.rs`): a permission's
    /// countdown, a refused link's notice, a hidden embed shown.
    Hardening(crate::hardening::Global),
    /// Safe Mode's and the culprit finder's buttons (`sysplus_safe.rs`).
    SysplusSafe(crate::sysplus_safe::Event),
    /// The banner of a proxy or tunnel that can't be used (`tunnel.rs`).
    Tunnel(crate::tunnel::Event),
    /// A link in the timeline's text, and where the pointer is.
    Link(String, Point),
    /// The member list and its Activity panel (`members.rs`).
    Members(crate::members::Event),
    /// The server rail, the sidebar, the account's card.
    Rail(crate::rail::Event),
    /// Questify's Quests button and its menus (`questify.rs`).
    Questify(crate::questify::Event),
    Side(crate::sidebar::Event),
    /// A channel or category dragged in the sidebar.
    Arrange(crate::arrange::Event),
    Account(crate::account::Event),
    /// The Dynamic Island's tabs and Spotify's buttons (`island.rs`).
    Island(crate::island::Event),
    /// Appearance's custom background (`backdrop.rs`).
    Backdrop(crate::backdrop::Event),
    /// The minute turned, for the clocks that show minutes: open polls',
    /// the activity cards'.
    Minute,
    /// The day turned: today's message times become yesterday's.
    Day,
    /// The composer's and the inline edit's fields, bars and buttons.
    Write(crate::composer::Event),
    /// Secret Guard's and Confirm Mass Mentions' question, and Undo Send's
    /// bar (`sendguard.rs`).
    Sendguard(crate::sendguard::Event),
    /// The small plug-ins of `chat_extras.rs`: their lines, bars and steps.
    ChatExtras(crate::chat_extras::Event),
    /// The text formatting button and its panel.
    Format(crate::format::Event),
    /// The expression picker: opened for the composer, the edit or a
    /// reaction on a tab, and what's done in it.
    OpenPicker(Target, crate::picker::Tab),
    Forward(crate::forward::Event),
    Picker(picker::Event),
    /// Text in the timeline: a press or drag on it, the button let go, a
    /// press on nothing.
    Select(Select),
    SelectEnd,
    SelectClear,
    /// The open menu, its submenu and a message's hover bar (`menus.rs`).
    Menu(crate::menus::Event),
    /// Someone's menu, at the pointer, by their id; the person dialog.
    PersonMenu(String, Point),
    Person(crate::person_menu::Event),
    /// The delete confirmation's answers, and the masked link question's
    /// (`dialogs.rs`).
    Dialog(crate::dialogs::Event),
    /// A key nothing in the window took; as the window hands it on, with
    /// where it is on the keyboard, which tells push to talk's key.
    Key(keyboard::Key, keyboard::Modifiers),
    /// The text the system writes for it comes last, with Shift, Caps Lock
    /// and AltGr in it: the key is as the layout has it unmodified.
    Pressed(
        keyboard::Key,
        keyboard::Modifiers,
        keyboard::key::Physical,
        Option<String>,
    ),
    /// Shift, Ctrl, Alt or the logo key went down or up.
    Modifiers(keyboard::Modifiers),
    /// Fallback fonts the shaper wanted are in (`fonts::load_wanted`), or a
    /// frame left letters for the next (`fonts::unfinished`): the view is
    /// built and its text laid out again.
    FontsLoaded,
    /// Nothing to do: a click a backdrop takes.
    Nothing,
    /// The Menu key on the control with the keys, at this place in the
    /// window's content.
    MenuKey(Point),
    /// The header's bell: the open channel's notification choices.
    Bell,
    AskPictures,
    Report,
    /// A copy of a picture at the size it shows at was made.
    Fitted(Vec<crate::pictures::Fitted>),
    /// The backend's events a batch left for after a frame
    /// (`App::take_left`).
    MoreEvents,
    /// A poll's card.
    Poll(crate::polls::Event),
    /// A message's translation, or the draft's (`translate.rs`).
    Translate(crate::translate::Event),
    /// A voice message's card.
    Voice(crate::playback::Event),
    /// A video's cell asked for something.
    Clip(crate::playback::Clip),
    /// A card's site video playing in its place (`web_video.rs`).
    WebVideo(crate::web_video::Event),
    /// An app's select menu: opened, an option toggled, searched, closed.
    BotSelect(crate::bot_select::Event),
    /// Something done on a role's or a mutual server's card (`info_cards.rs`).
    Info(crate::info_cards::Event),
    /// Something done on a server tag's card (`tag_card.rs`).
    TagCard(crate::tag_card::Event),
    /// A popup closed has been drawn going (`widgets::motion::leave`).
    PopupGone(crate::app::layers::Popup),
    /// Something done on a profile: the card, the full one, the DM's panel.
    Profile(crate::profile::Event),
    /// Something done on the friends list, the requests or Add Friend.
    Friends(crate::friends::Event),
    /// Something done in the Reactions window.
    Reactions(crate::reactions::Event),
    /// Something done in Permissions Viewer's window.
    Permissions(crate::permissions::Event),
    /// Something done in Mod View's window.
    ModView(crate::mod_view::Event),
    /// Something done in the badge directory a profile's badge opens.
    Badges(crate::badge_directory::Event),
    /// Something done in Discord's Shop, its details or its checkout.
    Shop(crate::shop::Event),
    /// Something done in the App Launcher (`app_launcher.rs`).
    Launcher(crate::app_launcher::Event),
    /// Something done in an app's store's purchase dialog.
    AppPurchase(backcord_core::application::AppPurchaseInput),
    /// Something done in the App Directory.
    AppDirectory(backcord_core::application::DirectoryInput),
    AppDirectoryScrolled(iced::widget::scrollable::Viewport),
    /// Something done in Export Chat's dialog.
    ChatExport(crate::chat_export::Event),
    /// Something done in the report dialog (Report Message, Report User).
    ReportDialog(crate::report::Event),
    /// New video frames the view shows differently: a source's first, or
    /// a message's video's, with how far it's got (milliseconds).
    Frames(Option<u64>),
    /// Something done to the call or in it (`call/`).
    Call(crate::call::Event),
    /// Something done in Settings (`settings/`).
    Settings(crate::settings::Event),
    /// Saving a clip and what became of it (`clips.rs`).
    Clips(crate::clips::Event),
    /// The game overlay's window (`overlay.rs`).
    Overlay(crate::overlay::Event),
    /// The update check's, which runs with Settings closed.
    Updates(crate::updates::Event),
    /// The keybinds' watcher told where they work, or of a toggling one's
    /// press, by the watch's count.
    Keybinds(u64, crate::keybinds::Told),
    /// Something done in a server's settings (`server_settings/`).
    ServerSettings(crate::server_settings::Event),
    /// Something done in the invite, join, channel or leave dialog
    /// (`server_dialogs.rs`).
    ServerDialog(crate::server_dialogs::Event),
    LinkDialog(crate::link_dialogs::Event),
    ChannelSettings(crate::channel_settings::Event),
    Status(crate::status::Event),
    Switcher(crate::switcher::Event),
    /// A message's picture large, or its attachment saved
    /// (`image_viewer.rs`).
    Image(crate::image_viewer::Event),
    /// View Icons' picture large (`icon_viewer.rs`).
    Icon(crate::icon_viewer::Event),
    /// A rail folder's name and colour (`folder_colour.rs`).
    FolderColour(crate::folder_colour::Event),
    /// Message Logger's log (`message_log.rs`).
    Logger(crate::message_log::Event),
    /// Keyboard Combos opens, or closes (`shortcuts.rs`).
    Combos(bool),
    /// A shortcut heard wherever the keys are.
    Shortcut(crate::shortcuts::Shortcut),
    /// Modify Attachment, for a file waiting to go (`modify_attachment.rs`).
    ModifyAttachment(crate::modify_attachment::Event),
    /// A text file whole, from its card (`file_view.rs`).
    FileView(crate::file_view::Event),
    /// Encrypted Messages' dialog for a chat (`secret_chat.rs`).
    SecretChat(crate::secret_chat::Event),
    /// App Lock's screen and settings (`app_lock.rs`).
    AppLock(crate::app_lock::Event),
    /// Anon.li Drop's upload (`anonli.rs`).
    AnonLi(crate::anonli::Event),
    /// External Upload's upload (`file_hosts.rs`).
    FileHost(crate::file_hosts::Event),
    /// Link Check's dialog (`link_check.rs`).
    LinkCheck(crate::link_check::Event),
    /// The look plug-ins (`look_plugins.rs`).
    Look(crate::look_plugins::Event),
    /// View Raw's, Decode Base64's and Unit Converter's dialog
    /// (`text_tools.rs`).
    TextTool(crate::text_tools::Event),
    /// The "text_extras" plug-ins' dialog and editor (`writing_extras.rs`).
    TextExtras(crate::writing_extras::Event),
    StatusCycler(crate::status_cycler::Event),
    /// The risky plug-ins' tick; see `crate::risky_tick`.
    RiskyTick,
    /// Solo media's and Solo testo's tick (`auto_purge.rs`).
    AutoPurgeTick,
    /// Stalking's notices told (`backy/stalking.rs`).
    StalkingTick,
    /// The plug-ins for writing and messages (`composing.rs`).
    Composing(crate::composing::Event),
    /// Send Timestamps' dialog and Game Activity Toggle's button
    /// (`quick_tools.rs`).
    QuickTools(crate::quick_tools::Event),
    /// Stream Proof's button (`stream_proof.rs`).
    StreamProof(crate::stream_proof::Event),
    Notes(crate::floating_notes::Event),
    /// Pop Out Chat's windows (`chatwin.rs`).
    ChatWin(crate::chatwin::Event),
    /// The fun plug-ins (`fun.rs`).
    Fun(crate::fun::Event),
    /// Free Layout (`free_layout.rs`).
    FreeLayout(crate::free_layout::Event),
    /// Custom Icons (`icon_skins.rs`).
    IconSkins(crate::icon_skins::Event),
    Gallery(crate::gallery::Event),
    /// A risky plug-in's job, and what it says when it ends
    /// (`settings/pages/risky_plugins.rs`).
    RiskyJob(crate::settings::RiskyJob),
    RiskyNotice(String),
    /// Quote as Image's picture, drawn, and the conversation it's for
    /// (`quote.rs`).
    Quoted(String, Option<std::path::PathBuf>),
    /// A tool's job (`settings/pages/tool_plugins.rs`).
    ToolJob(crate::settings::ToolJob),
    /// The small tools' clocks, answers and buttons (`small_tools.rs`).
    SmallTools(crate::small_tools::Event),
    /// The image_extras plug-ins' answers and Image Markup's dialog (`image_extras.rs`).
    ImageExtras(crate::image_extras::Event),
    /// What the plug-ins of `compose_extras.rs` ask and are told.
    ComposeExtras(crate::compose_extras::Event),
    /// What the plug-ins of `reply_extras.rs` ask and are answered.
    ReplyExtras(crate::reply_extras::Event),
    /// The integrations' searches, sends and buttons (`outside_services.rs`).
    OutsideServices(crate::outside_services::Event),
    /// The inspect_tools plug-ins' events (`inspect_tools.rs`).
    InspectTools(crate::inspect_tools::Event),
    /// Soundboard Log's, Voice Priority Ducking's and Network Diagnostic's
    /// buttons and answers (`call_extras.rs`).
    CallExtras(crate::call_extras::Event),
    /// Place Sounds' files and packs, and the like (`sound_extras.rs`).
    SoundExtras(crate::sound_extras::Event),
    /// The "channel_extras" plug-ins' dialog, previews and song (`channel_extras.rs`).
    ChannelExtras(crate::channel_extras::Event),
    /// The automation_extras plugins' ticks, buttons and answers (`automation_extras.rs`).
    AutomationExtras(crate::automation_extras::Event),
    /// The look and access plug-ins' clocks and controller (`look_extras.rs`).
    LookExtras(crate::look_extras::Event),
    /// The system tools' clocks, buttons and commands (`system_tools.rs`).
    SystemTools(crate::system_tools::Event),
    /// The "web_extras" plugins' buttons and pages read (`web_extras.rs`).
    WebExtras(crate::web_extras::Event),
    /// The call tools' checks and buttons (`call_tools.rs`).
    CallTools(crate::call_tools::Event),
    /// The "fun_extras" plug-ins' panels, buddies, nudges and theme (`fun_extras.rs`).
    FunExtras(crate::fun_extras::Event),
    /// The developer tools' watch and buttons (`developer_tools.rs`).
    DeveloperTools(crate::developer_tools::Event),
    /// IRC Bridge's and Folder Mirror's clock and buttons (`outside_window.rs`).
    OutsideWindow(crate::outside_window::Event),
    /// The status plug-ins' ticks and buttons (`status_plugins.rs`).
    StatusPlugins(crate::status_plugins::Event),
    /// The voice plug-ins' clock (`call_rules.rs`).
    CallRules(crate::call_rules::Event),
    /// The thread beside the channel, or the New Thread form (`thread.rs`).
    Thread(crate::thread::Event),
    Popover(crate::header_popovers::Event),
    Modal(crate::bot_modal::Event),
    Forum(crate::forum::Event),
    BrowseChannels(crate::browse_channels::Event),
    /// A server's Server Boosts page (`boosts_page.rs`).
    Boosts(crate::boosts_page::Event),
    Search(crate::search::Event),
    /// The keys go to the field with this id.
    Focus(&'static str),
    /// The window's frame and size, the tray, notifications, later starts
    /// and the zoom (`shell.rs`).
    Shell(crate::shell::Event),
    /// The window's own title bar (`window_bar.rs`).
    Bar(crate::window_bar::Event),
}

/// The backend's events, up to [`EVENT_BATCH`] at a time and
/// [`BATCH_PAUSE`] apart, [`unhurried::pause`] where all of them can wait.
pub fn batches(
    mut events: tokio::sync::mpsc::UnboundedReceiver<Event>,
) -> impl Stream<Item = Batch> + Send + 'static {
    use iced::futures::{StreamExt, stream};
    let events = stream::poll_fn(move |context| events.poll_recv(context));
    let mut told = Unhurried::default();
    gathered(
        events,
        EVENT_BATCH,
        (BATCH_PAUSE, unhurried::pause),
        move |event| told.waits(event),
    )
    .map(|batch| Arc::new(Mutex::new(batch)))
}

/// The copies of pictures the fitter made, together as they come: a list
/// scrolled in has dozens, one after another.
pub(super) fn fitted(
    copies: impl Stream<Item = crate::pictures::Fitted> + Send + 'static,
) -> impl Stream<Item = Vec<crate::pictures::Fitted>> + Send + 'static {
    paced(copies, FITTED_BATCH, BATCH_PAUSE)
}

/// What `source` gives, in order, up to `most` at a time: the first at
/// once, and what comes in the `pause` after a batch together at its end. A
/// full batch, which more is waiting behind, has a quarter of it after.
fn paced<T: Send + 'static>(
    source: impl Stream<Item = T> + Send + 'static,
    most: usize,
    pause: Duration,
) -> impl Stream<Item = Vec<T>> + Send + 'static {
    gathered(source, most, (pause, move || pause), |_| false)
}

/// As [`paced`], but a batch of nothing but what `waits` comes the second
/// pause after the last, or as soon as something that doesn't wait comes,
/// with it and in order. `waits` is asked once for each, in order, and the
/// second pause again as a window comes back in sight.
fn gathered<T: Send + 'static>(
    source: impl Stream<Item = T> + Send + 'static,
    most: usize,
    (pause, longer): (Duration, impl Fn() -> Duration + Clone + Send + 'static),
    waits: impl FnMut(&T) -> bool + Send + 'static,
) -> impl Stream<Item = Vec<T>> + Send + 'static {
    use iced::futures::{FutureExt, StreamExt, future, stream};
    use std::pin::pin;
    use tokio::time::Instant;
    let start = (
        Box::pin(source.fuse()),
        (waits, longer),
        None::<(Instant, Instant)>,
    );
    stream::unfold(
        start,
        move |(mut source, (mut waits, longer), rests)| async move {
            let first = source.next().await?;
            if let Some((until, _)) = rests {
                tokio::time::sleep_until(until).await;
            }
            let mut waiting = waits(&first);
            let mut batch = vec![first];
            loop {
                while batch.len() < most {
                    let Some(Some(item)) = source.next().now_or_never() else {
                        break;
                    };
                    waiting &= waits(&item);
                    batch.push(item);
                }
                let Some((_, last)) = rests.filter(|_| waiting && batch.len() < most) else {
                    break;
                };
                // Asked for before the pause is, so no return is missed.
                let back = pin!(unhurried::back());
                let next = pin!(tokio::time::timeout_at(last + longer(), source.next()));
                let came = match future::select(next, back).await {
                    future::Either::Left((came, _)) => came,
                    future::Either::Right(_) => continue,
                };
                // Its end, or the time's, ends the wait.
                let Ok(Some(item)) = came else {
                    break;
                };
                waiting &= waits(&item);
                batch.push(item);
            }
            let rest = if batch.len() < most { pause } else { pause / 4 };
            let now = Instant::now();
            let rests = Some((now + rest, now));
            Some((batch, (source, (waits, longer), rests)))
        },
    )
}

#[cfg(test)]
mod tests {
    use iced::futures::{FutureExt, StreamExt};

    use super::{Duration, gathered, paced};

    /// A pause no test outlasts.
    const LONG: Duration = Duration::from_secs(3600);

    fn runtime() -> backcord_core::runtime::BackgroundRuntime {
        backcord_core::runtime::BackgroundRuntime::new().expect("runtime")
    }

    #[test]
    fn what_comes_in_a_batchs_pause_waits_for_the_next() {
        let (send, receive) = iced::futures::channel::mpsc::unbounded();
        runtime().block_on(async move {
            let mut batches = Box::pin(paced(receive, 64, LONG));
            send.unbounded_send(1).expect("sent");
            assert_eq!(batches.next().await, Some(vec![1]), "the first at once");
            for each in 2..10 {
                send.unbounded_send(each).expect("sent");
                assert!(
                    batches.next().now_or_never().is_none(),
                    "none builds the window by itself"
                );
            }
        });
    }

    /// Even numbers wait: they gather until an odd one comes.
    #[test]
    fn what_can_wait_gathers_until_something_that_cannot_comes() {
        let (send, receive) = iced::futures::channel::mpsc::unbounded();
        runtime().block_on(async move {
            let pauses = (Duration::ZERO, || LONG);
            let mut batches = Box::pin(gathered(receive, 64, pauses, |each: &i32| each % 2 == 0));
            send.unbounded_send(2).expect("sent");
            assert_eq!(batches.next().await, Some(vec![2]), "the first at once");
            for each in [4, 6, 8] {
                send.unbounded_send(each).expect("sent");
                let soon = tokio::time::timeout(Duration::from_millis(20), batches.next());
                assert!(soon.await.is_err(), "it waits");
            }
            send.unbounded_send(9).expect("sent");
            assert_eq!(batches.next().await, Some(vec![4, 6, 8, 9]));
            // The end doesn't leave what waited behind.
            send.unbounded_send(10).expect("sent");
            drop(send);
            assert_eq!(batches.next().await, Some(vec![10]));
            assert_eq!(batches.next().await, None);
        });
    }

    #[test]
    fn every_one_comes_once_in_order_and_so_does_the_end() {
        let (send, receive) = iced::futures::channel::mpsc::unbounded();
        for each in 0..10 {
            send.unbounded_send(each).expect("sent");
        }
        drop(send);
        let batches: Vec<Vec<i32>> =
            runtime().block_on(paced(receive, 4, Duration::ZERO).collect::<Vec<_>>());
        assert_eq!(batches, [vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9]]);
    }
}
