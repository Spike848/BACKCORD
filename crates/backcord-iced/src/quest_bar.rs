//! The Quest bar, as Discord has it over the account's card: one quest
//! (`QuestsPage::bar`), its game's tile and name, and under it its reward,
//! how far it got or that the reward waits. A click opens the Quests page
//! on it; the cross closes it there for good, on this device alone, and
//! leaves it on the page. It moves only as the quest does, and costs
//! nothing at rest.

use backcord_core::quests::RewardKind;
use backcord_iced_kit::{
    fonts::SEMIBOLD,
    i18n::{t, tr},
    style::good,
    widgets::Pic,
};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, button, column, container, row},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message, controls::lit_style, ctx::Ctx, elide::elide, pictures::Icon, questify::Event,
    style::rounded,
};

/// The game's tile.
const TILE: f32 = 32.0;
/// The shortest window it shows in: under this the lists need the room.
const LEAST_WINDOW: f32 = 480.0;

/// The bar, while there's a quest for it and the Quests page is shut.
pub fn view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let page = &ctx.state.quests;
    if page.open || ctx.look.window.height < LEAST_WINDOW {
        return None;
    }
    let now = backcord_core::clock::now_ms();
    let quest = page.bar(now)?;
    let theme = ctx.look.theme;
    let tile: Element<'a, Message> = match quest
        .tile
        .as_deref()
        .and_then(|url| ctx.sharp_picture(url, TILE as u32, true))
    {
        Some(handle) => Pic::square(handle, TILE).radius(6.0).into(),
        None => container(ctx.look.glyph(Icon::Quests, 20, theme.secondary))
            .center(TILE)
            .into(),
    };
    let share = quest.progress().clamp(0.0, 1.0);
    let under_way = quest.accepted() && !quest.claimable(now);
    let (words, ink) = if quest.claimable(now) {
        (tr("Claim Reward").to_owned(), good(theme))
    } else if under_way {
        let percent = (share * 100.0).floor() as u32;
        (t(format!("Quest progress: {percent}%")), theme.secondary)
    } else {
        let name = match quest.reward().map(|reward| (reward, reward.orbs)) {
            Some((reward, Some(orbs))) if reward.kind == RewardKind::Orbs => {
                t(format!("{orbs} Orbs"))
            }
            Some((reward, _)) => reward.name.clone(),
            None => quest.game.clone(),
        };
        (t(format!("Reward: {name}")), theme.secondary)
    };
    let words = column![
        elide(quest.name.as_str())
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text),
        elide(words).size(12).color(ink),
    ]
    .spacing(1)
    .width(Length::Fill);
    let mut body = column![row![tile, words].spacing(10).align_y(Alignment::Center)].spacing(6);
    if under_way {
        let (accent, ground) = (theme.accent, theme.sunken);
        let filled = (share * 1000.0).round() as u16;
        let mut bar = row![];
        if filled > 0 {
            bar = bar.push(
                container(Space::new().height(3))
                    .width(Length::FillPortion(filled))
                    .style(move |_| rounded(accent, 1.5)),
            );
        }
        // None left: a portion of 0 would take all the room.
        bar = bar.push(
            Space::new()
                .width(Length::FillPortion((1000 - filled).max(1)))
                .height(3),
        );
        body = body.push(
            container(bar)
                .width(Length::Fill)
                .style(move |_| rounded(ground, 1.5)),
        );
    }
    let open = button(body)
        .padding([8, 10])
        .width(Length::Fill)
        .on_press(Message::Questify(Event::OpenBar(quest.id.clone())))
        .style(lit_style(None, theme.wash(0.08), 8.0))
        .by_keys(quest.name.as_str(), theme.text);
    let close = ctx
        .look
        .icon_button(
            Icon::X,
            tr("Close"),
            Message::Questify(Event::CloseBar(quest.id.clone())),
        )
        .size(24.0, 14);
    Some(
        row![open, close]
            .spacing(2)
            .padding(Padding::ZERO.right(6))
            .align_y(Alignment::Center)
            .into(),
    )
}
