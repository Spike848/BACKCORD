//! What Summon Henchmen's button opens on a right click: the saved
//! accounts, each ticked to come when summoned (at most twenty,
//! `backcord_core::henchmen::MOST_HENCHMEN`), with how each summoned one stands, and the captcha
//! waiting, if one does, to open again.

use backcord_core::badge_farm::AltNote;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::column};

use crate::call::Event;
use crate::{
    app::Message,
    controls::{Check, heading},
    pictures::Icon,
};

/// The menu's width.
pub(super) const HENCHMEN_WIDTH: f32 = 300.0;
/// The tallest its list grows before it scrolls.
const LIST_HEIGHT: f32 = 360.0;

/// How a summoned one stands, in a few words.
fn standing(note: &AltNote) -> String {
    match note {
        AltNote::Connecting => tr("Connecting...").to_owned(),
        AltNote::Joining(_) => tr("Joining the server...").to_owned(),
        AltNote::Captcha(..) => tr("Waiting for the captcha").to_owned(),
        AltNote::InCall(_) => tr("In the call").to_owned(),
        AltNote::Ended(None) => tr("Left the call").to_owned(),
        AltNote::Ended(Some(why)) => t(why),
        AltNote::Refused(_, why) => tr(why.label()).to_owned(),
        AltNote::WaitingCall(_) | AltNote::WaitingStream(_) | AltNote::Watching(_) => {
            tr("Connected").to_owned()
        }
    }
}

pub(super) fn henchmen_menu<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let me = state.discord_user.as_deref().unwrap_or_default();
    let skip = &ctx.layout.prefs.henchmen_skip;
    let mut rows = column![heading(theme, tr("HENCHMEN (AT MOST 20)"), 4.0)].spacing(2);
    // Whether they stay once the person leaves voice, for the next summons.
    let stay = ctx.layout.prefs.henchmen_stay;
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Stay in voice when I leave"),
        Some(tr("Press Dismiss Henchmen in a call to send them away").into()),
        None,
        Check::Box(stay),
        Some(Message::Call(Event::HenchStay(!stay))),
    ));
    // Those dragged onto another voice channel stay there until called back.
    if state.henchmen.on {
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            tr("Colonize"),
            Some(tr("Shares them out among every voice channel of the server").into()),
            Some(Icon::Users),
            Check::None,
            Some(Message::Call(Event::HenchColonize)),
        ));
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            tr("Call them back"),
            Some(tr("Those dragged to another channel come back to you").into()),
            Some(Icon::Users),
            Check::None,
            Some(Message::Call(Event::HenchRecall)),
        ));
    }
    // A camera on and a stream, both showing nothing, at once for those
    // there and for the next summons.
    let camera = ctx.layout.prefs.henchmen_camera;
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Fake camera"),
        Some(tr("On or off at once, without them leaving").into()),
        None,
        Check::Box(camera),
        Some(Message::Call(Event::HenchCamera(!camera))),
    ));
    let voice_status = ctx.layout.prefs.henchmen_voice_status;
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Auto Voice Status"),
        Some(tr("Each sets yours in a channel it's in without you; emoji where it may").into()),
        None,
        Check::Box(voice_status),
        Some(Message::Call(Event::HenchVoiceStatus(!voice_status))),
    ));
    let live = ctx.layout.prefs.henchmen_live;
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Fake stream"),
        Some(tr("Each goes live: a black picture, 2 pixels, 1 fps").into()),
        None,
        Check::Box(live),
        Some(Message::Call(Event::HenchLive(!live))),
    ));
    if state.henchmen.captcha().is_some() {
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            tr("Open the captcha"),
            Some(tr("A henchman waits for it to join the server").into()),
            Some(Icon::Link),
            Check::None,
            Some(Message::Call(Event::HenchCaptcha)),
        ));
    }
    let mut list = column![].spacing(2);
    let mut any = false;
    for account in state
        .saved_accounts
        .iter()
        .filter(|account| account.id != me)
    {
        any = true;
        let comes = !skip.contains(&account.id);
        let summoned = state
            .henchmen
            .members
            .iter()
            .find(|member| member.account == account.id);
        let line = crate::call::popups::popup_row(
            ctx,
            account.name.clone(),
            summoned.map(|member| standing(&member.note).into()),
            None,
            Check::Box(comes),
            Some(Message::Call(Event::HenchPick(account.id.clone(), !comes))),
        );
        // A right click shows its Edit Profile under it.
        list = list.push(
            iced::widget::mouse_area(line)
                .on_right_press(Message::Call(Event::HenchRow(account.id.clone()))),
        );
        if ctx.call.hench_menu.as_deref() == Some(account.id.as_str()) {
            list = list.push(crate::call::popups::popup_row(
                ctx,
                tr("Edit Profile"),
                None,
                Some(Icon::Pencil),
                Check::None,
                Some(Message::Call(Event::HenchEdit(account.id.clone()))),
            ));
        }
    }
    if !any {
        list = list.push(crate::call::popups::popup_row(
            ctx,
            tr("No other saved account yet."),
            None,
            None,
            Check::None,
            None,
        ));
    }
    rows = rows
        .push(iced::widget::container(crate::widgets::scroll_view(list)).max_height(LIST_HEIGHT));
    rows.padding(6).into()
}
