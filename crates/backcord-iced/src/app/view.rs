//! The layers the view stacks: the window itself, then whatever is open
//! over it (the profile card, mention suggestions, the emoji picker, a
//! menu, the modal), each with a backdrop that takes a click outside; and
//! the theme it's drawn in.

use std::time::{Duration, Instant};

use iced::{
    Element, Length, Point, Task,
    widget::{Space, column, container, row, stack},
};

use crate::{
    controls::outside,
    fonts,
    picker::{self, Target},
    theme::Theme,
    widgets::{Anchor, Place, ghost::shuts, motion::Kind, veil},
};

use super::{
    App, Message,
    layers::{Layer, Popup, Popup::Layer as L},
};

/// The zoom level's note, this far below the window's top or its bar.
const ZOOM_NOTE_TOP: f32 = 12.0;

/// How long after the last move of a slider that changes the theme what's
/// laid out in the old one is made again.
const THEME_SETTLES: Duration = Duration::from_millis(120);

/// A theme being dragged ([`App::move_theme`]).
pub struct ThemeMoved {
    /// The theme what's laid out is in: the one before the first move.
    from: Theme,
    last: Instant,
    steps: u32,
}

fn settles_in(left: Duration) -> Task<Message> {
    crate::after(left, Message::Shell(crate::shell::Event::ThemeSettles))
}

/// A theme turning by itself, under a veil ([`App::turn_theme_softly`]).
pub struct ThemeVeil {
    veil: veil::Veil,
    /// The theme chosen as it began, and the one to choose, by id; none
    /// when only the server's own changes (`server_themes.rs`).
    from: String,
    next: Option<String>,
    /// It lifts before it was down: the step asked for as it fell is still
    /// to come, and isn't its end.
    early: bool,
}

/// The veil's next step once it's still, with a few frames to spare.
fn veil_in(moves: Duration) -> Task<Message> {
    const SPARE: Duration = Duration::from_millis(60);
    crate::after(
        crate::widgets::motion::lasts(moves) + SPARE,
        Message::Shell(crate::shell::Event::ThemeVeil),
    )
}

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        // Custom Icons move while the other pictures do.
        backcord_iced_kit::icons::set_customs_play(crate::pictures::plays(self));
        // On a desktop that isn't shown, or with the display off, what moves
        // redraws for nobody.
        use backcord_iced_kit::widgets::{unseen::unseen, veil::veiled};
        let veil = self.theme_veil.as_ref().map(|turn| turn.veil);
        let whole = veiled(self.whole(), veil.or_else(|| crate::reading::veil(self)));
        unseen(whole, self.shell.unseen)
    }

    /// What's open in the panel's window `id`, over it: the cards and the
    /// menu opened there, each as [`App::whole`] lays it.
    pub fn layers_beside<'a>(
        &'a self,
        id: iced::window::Id,
        ctx: crate::ctx::Ctx<'a>,
    ) -> Vec<Element<'a, Message>> {
        let mut layers = Vec::new();
        if self.panels.cards_in(Some(id)) {
            let (cards, profiles) = (&self.cards, &self.profiles);
            let mut role = crate::info_cards::role_layers(cards, profiles, ctx);
            if !self.cards.role_over
                && let Some([behind, card]) = role.take()
            {
                layers.extend([behind, self.popup(L(Layer::RoleCard), card)]);
            }
            if let Some(card) = crate::profile::card_view(ctx) {
                let close = Message::Profile(crate::profile::Event::Close);
                layers.extend([outside(close, false), self.popup(L(Layer::Card), card)]);
            }
            if let Some([behind, card]) = role {
                layers.extend([behind, self.popup(L(Layer::RoleCard), card)]);
            }
            if let Some([behind, card]) = crate::info_cards::server_layers(cards, profiles, ctx) {
                layers.extend([behind, self.popup(L(Layer::ServerCard), card)]);
            }
            if let Some([behind, card]) = crate::info_cards::expression_layers(cards, profiles, ctx)
            {
                layers.extend([behind, self.popup(L(Layer::ExpressionCard), card)]);
            }
            if let Some(card) = self.win.tag_card.get().or(self.win.tag_card.leaving()) {
                layers.extend(
                    crate::tag_card::layers(card, ctx)
                        .into_iter()
                        .map(|layer| self.popup(L(Layer::TagCard), layer)),
                );
            }
        }
        if self.panels.menu_in(Some(id))
            && let Some(menu) = self.win.menu.as_ref()
            && let Some(menu) = crate::menus::view(menu, ctx)
        {
            let close = Message::Menu(crate::menus::Event::Close);
            layers.extend([
                backcord_iced_kit::controls::menu_outside(close),
                shuts(menu, "menu", 0, Kind::Menu),
            ]);
        }
        layers
    }

    fn whole(&self) -> Element<'_, Message> {
        // Whatever this returns, what it no longer shows goes at its end.
        let _viewing = self.win.pictures.view();
        // The window's own parts in the theme as shown, see-through over a
        // custom background; what opens over them in the solid one.
        self.solid_look.set(false);
        // App Lock: nothing but the lock while it's shut.
        if self.lock.locked {
            return self.frame_layers(crate::app_lock::view(self));
        }
        if !crate::signin::workspace(self) {
            return self.frame_layers(crate::signin::view(self.ctx()));
        }
        // Under a screen over the whole window nothing of the window's own
        // shows, so its moving pictures rest; Customize your theme shows it.
        let covered = crate::call::dm::screen_over(self);
        self.win.pictures.players.cover(covered);
        // The window's own background is the theme's chat (`window_style`).
        // The rail and the sidebar on the rail's ground, the account's card
        // (the call's dock in it) across the foot of both.
        // The sidebar's ground goes on down behind the card, as Discord
        // Phoenix's, so the card sits inset in one column: the rail's
        // ground beside its left, the sidebar's beside its right, and
        // the same gap above it as at its sides and foot.
        // Free Layout may put the rail and the sidebar at the window's
        // right, together or apart; the card spans the column the sidebar
        // is in (the rail's too, together), at its foot or top.
        let rail = self.theme.rail;
        let sidebar_ground = self.theme.sidebar;
        let layout = &self.layout;
        let rail_right = crate::free_layout::rail_right(layout);
        let sidebar_right = crate::free_layout::sidebar_right(layout);
        let together = crate::free_layout::together(layout);
        let sidebar_fill = || {
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| crate::style::fill(sidebar_ground))
        };
        // Black Glass's glass: the rail's ground under the rail alone, so
        // the lists' isn't laid over it too and seen more solid than it.
        let glass = crate::look_extras::glass_shown(self, &self.theme.id);
        let (column_ground, rail_ground) = if glass {
            (iced::Color::TRANSPARENT, rail)
        } else {
            (rail, iced::Color::TRANSPARENT)
        };
        let rail_room = container(Space::new())
            .width(crate::rail::shown(layout))
            .height(Length::Fill)
            .style(move |_| crate::style::fill(rail_ground));
        let grounds = match (together, rail_right) {
            (true, false) => row![rail_room, sidebar_fill()],
            (true, true) => row![sidebar_fill(), rail_room],
            (false, _) => row![sidebar_fill()],
        };
        // A conversation alone has no rail beside it.
        let rail_view =
            (!crate::conversation::hides_channels(layout)).then(|| -> Element<'_, Message> {
                container(crate::rail::view(&self.rail, self.ctx()))
                    .height(Length::Fill)
                    .style(move |_| crate::style::fill(rail_ground))
                    .into()
            });
        let sidebar_view = crate::sidebar::view(&self.sidebar, self.ctx());
        let (mut lists, rail_apart) = if together {
            let lists = if rail_right {
                row![sidebar_view].extend(rail_view)
            } else {
                row![].extend(rail_view).push(sidebar_view)
            };
            (lists, None)
        } else {
            (row![sidebar_view], rail_view)
        };
        lists = lists.height(Length::Fill);
        let card = (!crate::conversation::hides_card(layout))
            .then(|| stack![crate::account::view(self.ctx())].push_under(grounds));
        let navigation_column = if crate::free_layout::card_top(layout) {
            column![].extend(card.map(Element::from)).push(lists)
        } else {
            column![lists].extend(card.map(Element::from))
        };
        let column_width = crate::free_layout::card_column(layout);
        let navigation = crate::backdrop::panel_frost(
            self,
            container(navigation_column)
                .width(column_width)
                .height(Length::Fill)
                .style(move |_| crate::style::fill(column_ground))
                .into(),
        );
        // The sidebar's edge drags it wider or narrower: the edge toward
        // the chat, which drags the other way at the window's right.
        let splitter = if sidebar_right {
            crate::widgets::Splitter::new(
                iced::Color::TRANSPARENT,
                self.theme.line,
                self.theme.faint,
                |by| Message::Side(crate::sidebar::Event::Resize(-by)),
                Message::Side(crate::sidebar::Event::Resized),
                Message::Side(crate::sidebar::Event::ResetWidth),
            )
        } else {
            crate::widgets::Splitter::new(
                iced::Color::TRANSPARENT,
                self.theme.line,
                self.theme.faint,
                |by| Message::Side(crate::sidebar::Event::Resize(by)),
                Message::Side(crate::sidebar::Event::Resized),
                Message::Side(crate::sidebar::Event::ResetWidth),
            )
        };
        let navigation = stack![
            navigation,
            container(splitter)
                .width(column_width)
                .align_x(if sidebar_right {
                    iced::Alignment::Start
                } else {
                    iced::Alignment::End
                })
        ];
        let rail_apart: Option<Element<'_, Message>> = rail_apart.map(|rail_view| {
            crate::backdrop::panel_frost(
                self,
                container(rail_view)
                    .height(Length::Fill)
                    .style(move |_| crate::style::fill(column_ground))
                    .into(),
            )
        });
        // Dim Around the Chat: all but the chat under a shade.
        let navigation = crate::view_extras::beside_chat(self, navigation.into());
        let rail_apart = rail_apart.map(|rail| crate::view_extras::beside_chat(self, rail));
        // A chat window's and Reading mode's conversation has no lists.
        let conversation = crate::conversation::conversation(self);
        let base: Element<'_, Message> = if crate::conversation::hides_channels(layout) {
            row![conversation]
        } else {
            let (left, right) = if sidebar_right {
                (rail_apart, Some(navigation))
            } else {
                (Some(navigation), rail_apart)
            };
            row![].extend(left).push(conversation).extend(right)
        }
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
        // Always a stack, so the window's widget state stays as overlays
        // come and go: the card, the suggestions, the picker, a menu, the
        // modal, each over the last.
        // The custom background under everything, its first layer even
        // without one so the window's own keep their state; the grounds
        // over it are see-through for it.
        let backdrop = crate::backdrop::view(self)
            .or_else(|| crate::theme_kits::backdrop(self))
            // Animated Background gives way to them, and its dialog says so.
            .inspect(|_| crate::shader_background::given_way())
            .or_else(|| crate::shader_background::backdrop(self))
            .or_else(|| crate::look_extras::backdrop(self))
            .unwrap_or_else(|| iced::widget::Space::new().into());
        // Snowfall and Cursor Buddy over the window, taking no clicks.
        let under = stack![backdrop, base]
            .extend(crate::free_layout::voice_card(self))
            .extend(crate::free_layout::bar(self))
            .extend(crate::fun::overlays(self))
            .extend(crate::confetti::overlay(self))
            // A point drawing nothing, which has the GPU let go of what it
            // kept for a video whose Upscale or AI Smoothness went off.
            .extend(crate::upscale::gpu::letting_go().then(|| crate::upscale::gpu::Releaser.into()))
            .width(Length::Fill)
            .height(Length::Fill);
        // Black Glass: a screen over the whole window (Settings, a server's or
        // a channel's, a call over the whole window) is glass too, so the window under it is hidden, its
        // state kept, and the screen drawn in the window's glass theme.
        let screen_glass = glass && (covered || crate::call::stage::theatre_shown(self));
        self.win.pictures.players.cover(false);
        let under = backcord_iced_kit::widgets::hide::Hide::new(under, screen_glass);
        // Hidden so, or under a call that covers all of it in a solid ground,
        // its flames, snow and moving background ask for no frames. Settings
        // is a card over the window dimmed, and the call's chat may be
        // see-through: what's under those still shows.
        let unseen = screen_glass
            || crate::call::stage::full_shown(self)
            || crate::call::stage::theatre_shown(self) && !crate::call::stage::theatre_chat(self);
        let under = backcord_iced_kit::widgets::unseen::unseen(under, unseen);
        let under = crate::call::flight::under(self, under);
        self.solid_look.set(true);
        // What opens over the window, in a stack of its own, as large as
        // the window, so the window can be taken without it for the menus'
        // glass (`backdrop::follow_layers`) and keep its state.
        let mut layers = stack![Space::new().width(Length::Fill).height(Length::Fill)];
        // A role's card, under the card of someone on it; over the profile
        // it was opened from, with Clickable Roles.
        let mut role_over = None;
        // The cards opened in a panel's own window show there
        // ([`App::layers_beside`]).
        let cards_here = self.panels.cards_in(None);
        if cards_here
            && let Some(role) =
                crate::info_cards::role_layers(&self.cards, &self.profiles, self.ctx())
        {
            if self.cards.role_over {
                role_over = Some(role);
            } else {
                let [behind, card] = role;
                layers = layers
                    .push(behind)
                    .push(self.popup(L(Layer::RoleCard), card));
            }
        }
        if cards_here && let Some(card) = crate::profile::card_view(self.ctx()) {
            layers = layers
                .push(outside(
                    Message::Profile(crate::profile::Event::Close),
                    false,
                ))
                .push(self.popup(L(Layer::Card), card));
        }
        // The picker for a dialog's emoji opens over the dialog.
        let mut over_dialogs = None;
        if let Some(picker) = self.win.picker.get() {
            // Over a card's video playing, the web view leaves it out.
            let shown = crate::web_video::cover(picker::view(picker, self.ctx()));
            // It grows out of the button it's for: its corner by that one,
            // or its middle where the pointer opened it.
            let (across, down) = match &picker.target {
                Target::Composer | Target::Edit => (1.0, 1.0),
                _ => (0.5, 0.5),
            };
            let shown: iced::Element<'_, Message> =
                crate::widgets::motion::grow_from(shown, across, down);
            let size = picker.fitted(self.window.height);
            let place = match &picker.target {
                // Over the emoji button, its right edge level with the button's.
                Target::Composer => {
                    let right = crate::conversation::chat_right(self) - 8.0 - 4.0;
                    let bottom = crate::composer::composer_buttons_top(self) - 8.0;
                    Place::new(shown, Point::new(right - size.width, bottom), 8.0)
                        .anchor(Anchor::Bottom)
                }
                // Over the edit's field, at the timeline's right.
                Target::Edit => {
                    let right = crate::conversation::chat_right(self) - 16.0;
                    let bottom = crate::edit::edit_top(self)
                        .unwrap_or(crate::composer::composer_top(self))
                        - 8.0;
                    Place::new(shown, Point::new(right - size.width, bottom), 8.0)
                        .anchor(Anchor::Bottom)
                }
                Target::React(_, at)
                | Target::Status(at)
                | Target::Poll(_, at)
                | Target::Bio(at)
                | Target::AutoStatus(at)
                | Target::TypingStyle(at)
                | Target::ServerTrait(_, at)
                | Target::RoleIcon(at)
                | Target::Expression(at)
                | Target::PostReaction(at)
                | Target::ForumTag(_, at)
                | Target::VoiceEffect(at) => Place::new(shown, *at, 8.0).anchor(Anchor::Pointer),
            };
            let place = self.popup(L(Layer::Picker), place.into());
            if matches!(
                picker.target,
                Target::Status(_)
                    | Target::Poll(..)
                    | Target::Bio(_)
                    | Target::AutoStatus(_)
                    | Target::TypingStyle(_)
                    | Target::ServerTrait(..)
                    | Target::RoleIcon(_)
                    | Target::Expression(_)
                    | Target::PostReaction(_)
                    | Target::ForumTag(..)
            ) {
                over_dialogs = Some(place);
            } else {
                layers = layers
                    .push(outside(Message::Picker(picker::Event::Close), false))
                    .push(place);
            }
        }
        for layer in crate::call::dm::call_layers(self) {
            layers = layers.push(layer);
        }
        // Floating Notes' notepad, at the chat's top right.
        if let Some(notes) = crate::floating_notes::view(self) {
            let right = crate::conversation::chat_right(self) - 16.0;
            layers = layers.push(Place::new(
                notes,
                Point::new(right - crate::floating_notes::WIDTH, 64.0),
                8.0,
            ));
        }
        // Over the call's layers, under its popups and Settings.
        if let Some(island) = crate::island::view(self) {
            layers = layers.push(island);
        }
        if let Some(viewer) = crate::call::corner::clip_viewer(self) {
            layers = layers.push(viewer);
        }
        if let Some(popup) = crate::call::popups::call_popup_view(self) {
            layers = layers
                .push(outside(Message::Call(crate::call::Event::Close), false))
                .push(self.popup(L(Layer::CallPopup), popup));
        }
        // Open, or closed and drawn going, as the tag's card below.
        self.solid_look.set(!screen_glass);
        if let Some(settings) = self.win.settings.get().or(self.win.settings.leaving()) {
            layers = layers.push(self.popup(
                L(Layer::Settings),
                crate::settings::view(settings, self.ctx()),
            ));
        }
        if let Some(settings) = self
            .server_screen
            .get()
            .and_then(|screen| crate::server_settings::view(screen, self.ctx()))
        {
            layers = layers.push(self.popup(L(Layer::ServerSettings), settings));
        }
        if let Some(settings) = self
            .channel_screen
            .get()
            .and_then(|screen| crate::channel_settings::view(screen, self.ctx()))
        {
            layers = layers.push(self.popup(L(Layer::ChannelSettings), settings));
        }
        self.solid_look.set(true);
        // Over the settings, as a member's from Members.
        if let Some(full) = crate::profile::full_profile_view(self.ctx()) {
            layers = layers.push(self.popup(Popup::FullProfile, full));
        }
        if let Some(editor) = crate::profile::editor::profile_editor_view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ProfileEditor), editor));
        }
        if let Some([behind, card]) = role_over {
            layers = layers
                .push(behind)
                .push(self.popup(L(Layer::RoleCard), card));
        }
        // A mutual server's, over the profile that lists it.
        if cards_here
            && let Some([behind, card]) =
                crate::info_cards::server_layers(&self.cards, &self.profiles, self.ctx())
        {
            layers = layers
                .push(behind)
                .push(self.popup(L(Layer::ServerCard), card));
        }
        if cards_here
            && let Some([behind, card]) =
                crate::info_cards::expression_layers(&self.cards, &self.profiles, self.ctx())
        {
            layers = layers
                .push(behind)
                .push(self.popup(L(Layer::ExpressionCard), card));
        }
        // A server tag's, over the profile or the messages it's on.
        if cards_here && let Some(card) = self.win.tag_card.get().or(self.win.tag_card.leaving()) {
            layers = layers.extend(
                crate::tag_card::layers(card, self.ctx())
                    .into_iter()
                    .map(|layer| self.popup(L(Layer::TagCard), layer)),
            );
        }
        if let Some(popover) = crate::status::popover_view(&self.status, self.ctx()) {
            layers = layers
                .push(outside(Message::Status(crate::status::Event::Close), false))
                .push(self.popup(L(Layer::AccountPopover), popover));
        }
        if let Some(gallery) = crate::gallery::view(self) {
            layers = layers.push(self.popup(L(Layer::Gallery), gallery));
        }
        if let Some(panel) = crate::missed::view(self) {
            layers = layers.push(self.popup(L(Layer::Missed), panel));
        }
        if let Some(wall) = crate::media_wall::view(self) {
            layers = layers.push(self.popup(L(Layer::MediaWall), wall));
        }
        if let Some(dialog) = crate::status::dialog_view(&self.status, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::StatusEditor), dialog));
        }
        for (layer, dialog) in [
            (
                Layer::NewDm,
                crate::switcher::new_dm_view(&self.quick, self.ctx()),
            ),
            (
                Layer::Poll,
                crate::switcher::poll_view(&self.quick, self.ctx()),
            ),
            (
                Layer::Switcher,
                crate::switcher::switcher_view(&self.quick, self.ctx()),
            ),
            (
                Layer::ServerDialog,
                crate::server_dialogs::view(&self.server_dialogs, self.ctx()),
            ),
            (
                Layer::LinkDialog,
                crate::link_dialogs::view(&self.link_dialogs, self.ctx()),
            ),
        ] {
            if let Some(dialog) = dialog {
                layers = layers.push(self.popup(L(layer), dialog));
            }
        }
        if let Some(place) = over_dialogs {
            layers = layers
                .push(outside(Message::Picker(picker::Event::Close), false))
                .push(place);
        }
        if let Some(popout) = crate::search_popout::view(self.ctx()) {
            layers = layers.push(shuts(popout, "search-popout", 0, Kind::Menu));
        }
        if let Some(dialog) = crate::search_filters::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::SearchFilters), dialog));
        }
        if let Some(popover) =
            crate::header_popovers::view(&self.popovers, &self.header.name, self.ctx())
        {
            layers = layers.push(self.popup(L(Layer::HeaderPopover), popover));
        }
        if let Some(modal) = crate::bot_modal::view(&self.modal, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Modal), modal));
        }
        if let Some(viewer) = crate::image_viewer::view(&self.viewer, self.ctx()) {
            let viewer = crate::widgets::motion::fade(viewer);
            layers = layers.push(self.popup(L(Layer::Viewer), viewer));
        }
        if let Some(icon) = crate::icon_viewer::view(&self.icon, self.ctx()) {
            let icon = crate::widgets::motion::fade(icon);
            layers = layers.push(self.popup(L(Layer::IconViewer), icon));
        }
        if let Some(panel) = crate::format::view(self.format.as_ref(), self.window, self.ctx()) {
            layers = layers
                .push(backcord_iced_kit::controls::menu_outside(Message::Format(
                    crate::format::Event::Close,
                )))
                .push(shuts(panel, "format", 0, Kind::Menu));
        }
        // Under the menu, for its Add Role.
        if let Some(window) = crate::mod_view::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ModView), window));
        }
        if let Some(menu) = self
            .win
            .menu
            .as_ref()
            .filter(|_| self.panels.menu_in(None))
            .and_then(|menu| crate::menus::view(menu, self.ctx()))
        {
            let menu = shuts(menu, "menu", 0, Kind::Menu);
            layers = layers
                .push(backcord_iced_kit::controls::menu_outside(Message::Menu(
                    crate::menus::Event::Close,
                )))
                .push(menu);
        }
        if let Some(window) = crate::reactions::view(&self.reactions, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Reactions), window));
        }
        if let Some(window) = crate::permissions::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Permissions), window));
        }
        if let Some(window) = crate::badge_directory::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Badges), window));
        }
        if let Some(dialog) = crate::shop::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Shop), dialog));
        }
        if let Some(dialog) = crate::app_purchase::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::AppPurchase), dialog));
        }
        if let Some(open) = self.composer.launcher.as_ref() {
            let here = crate::app_launcher::call_here(self, &open.room);
            let dialog = crate::app_launcher::view(self.ctx(), open, here);
            layers = layers.push(self.popup(L(Layer::AppLauncher), dialog));
        }
        if let Some(dialog) = crate::chat_export::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ChatExport), dialog));
        }
        if let Some(dialog) = crate::report::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Report), dialog));
        }
        if let Some(dialog) = crate::folder_colour::view(self.folder_colour.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::FolderColour), dialog));
        }
        if let Some(dialog) =
            crate::favorite_dialog::view(self.favorite_dialog.as_ref(), self.ctx())
        {
            layers = layers.push(self.popup(L(Layer::FavoriteDialog), dialog));
        }
        if let Some(dialog) = crate::message_log::view(self.message_log.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::MessageLog), dialog));
        }
        if let Some(dialog) = crate::shortcuts::view(self.ctx(), self.combos) {
            layers = layers.push(self.popup(L(Layer::Combos), dialog));
        }
        if let Some(dialog) = crate::first_steps::view(self.first_steps.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::FirstSteps), dialog));
        }
        if let Some(dialog) =
            crate::modify_attachment::view(self.modify_attachment.as_ref(), self.ctx())
        {
            layers = layers.push(self.popup(L(Layer::ModifyAttachment), dialog));
        }
        if let Some(dialog) = crate::split_cuts::view(self.split_cuts.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::SplitCuts), dialog));
        }
        if let Some(dialog) = crate::file_view::view(self.file_view.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ModifyAttachment), dialog));
        }
        if let Some(dialog) =
            crate::image_markup::view(self.image_extras.markup.as_ref(), self.ctx())
        {
            layers = layers.push(self.popup(L(Layer::ModifyAttachment), dialog));
        }
        if let Some(dialog) = crate::link_check::view(self.link_check.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::LinkCheck), dialog));
        }
        if let Some(dialog) = crate::crowd::view(self.crowd.shown.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Crowd), dialog));
        }
        if let Some(dialog) = crate::look_plugins::view(self.look.scan.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::MetadataScan), dialog));
        }
        if let Some(dialog) = crate::look_more::view(&self.look.more, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::InvisibleChat), dialog));
        }
        if let Some(dialog) = crate::text_tools::view(self.text_tool.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::TextTool), dialog));
        }
        if let Some(dialog) = crate::writing_extras::view(&self.text_extras, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::TextExtras), dialog));
        }
        if let Some(dialog) = crate::compose_extras::view(&self.compose_extras, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ComposeExtras), dialog));
        }
        if let Some(dialog) = crate::reply_extras::view(&self.reply_extras, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ReplyExtras), dialog));
        }
        if let Some(dialog) = crate::image_compare::view(&self.inspect_tools.compare, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ImageCompare), dialog));
        }
        if let Some(dialog) = crate::message_changes::view(&self.inspect_tools.words, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::MessageWords), dialog));
        }
        if let Some(dialog) = crate::larpcord::view(&self.larpcord, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::LarpCord), dialog));
        }
        if let Some(dialog) = crate::identity::view(&self.identity, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Identity), dialog));
        }
        if let Some(dialog) = crate::henchman_profile::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::HenchProfile), dialog));
        }
        if let Some(dialog) = crate::backy::popout_view(self) {
            layers = layers.push(self.popup(L(Layer::BackyActivity), dialog));
        }
        if let Some(dialog) = crate::channel_extras::view(&self.channel_extras, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ChannelExtras), dialog));
        }
        if let Some(dialog) = crate::fun_extras::view(self) {
            layers = layers.push(self.popup(L(Layer::FunExtras), dialog));
        }
        if let Some(dialog) = crate::secret_chat::view(self.secret_chat.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::SecretChat), dialog));
        }
        if let Some(modal) = crate::dialogs::delete_view(self.confirm_focus, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ConfirmDelete), modal));
        }
        if let Some(modal) = crate::dialogs::ask_view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::AskMessage), modal));
        }
        if let Some(dialog) = crate::reminders::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::CustomReminder), dialog));
        }
        if let Some(dialog) = crate::composing::schedule_view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ScheduleMessage), dialog));
        }
        if let Some(dialog) = crate::quick_tools::stamp_view(self.stamp.as_ref(), self.ctx()) {
            layers = layers.push(self.popup(L(Layer::ScheduleMessage), dialog));
        }
        if let Some(dialog) = crate::person_menu::view(&self.person, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::PersonDialog), dialog));
        }
        if let Some(dialog) = crate::friends::add_friend_view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::AddFriend), dialog));
        }
        if let Some(dialog) = crate::friends::groups::view(self.ctx()) {
            layers = layers.push(self.popup(L(Layer::FriendGroup), dialog));
        }
        if let Some(forward) = crate::forward::view(&self.forward, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Forwarding), forward));
        }
        if let Some(leaving) =
            crate::dialogs::leaving_view(self.leaving.as_deref(), self.trust_leaving, self.ctx())
        {
            layers = layers.push(self.popup(L(Layer::Leaving), leaving));
        }
        if let Some(dialog) = crate::dialogs::too_long_view(self.composer.too_long, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::TooLong), dialog));
        }
        if let Some(dialog) = crate::sendguard::view(&self.sendguard, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Sendguard), dialog));
        }
        // Over the whole window: a card's video playing hides under it.
        if let Some(drop) = crate::uploads::drop_view(self.ctx()) {
            layers = layers.push(crate::web_video::cover(drop));
        }
        // Channel Peek's card, over the chat.
        if let Some(card) = crate::ways_around::view(self) {
            layers = layers.push(card);
        }
        // Undo Moderation Actions' bar.
        if let Some(bar) = crate::mod_undo::view(self) {
            layers = layers.push(bar);
        }
        // A call ringing, over the screens that cover the window too.
        if let Some(incoming) = crate::call::dm::incoming_view(self) {
            layers = layers.push(shuts(incoming, "incoming", 0, Kind::Menu));
        }
        if let Some(prompt) = crate::mfa::view(&self.mfa, self.ctx()) {
            layers = layers.push(self.popup(L(Layer::Mfa), prompt));
        }
        // While the keys are on the messages a press says so, for one off
        // the list to take them (`timeline::keys::follow_press`).
        let layers = stack![
            under,
            backcord_iced_kit::widgets::hide::Hide::new(
                layers.width(Length::Fill).height(Length::Fill),
                self.backdrop.capturing,
            )
        ];
        let content = crate::widgets::RightPress::spot(
            layers.width(Length::Fill).height(Length::Fill),
            &self.pressed,
        )
        .hears(self.panels.focused().is_none())
        .telling(self.keyed.is_some().then_some(Message::Nothing));
        // Fingers, and presses just beside a control.
        let content = crate::widgets::near::Near::new(content);
        // Mouse Gestures: the right button's strokes, before its presses.
        let content = crate::widgets::Strokes::new(content, crate::ways_around::strokes(self));
        // A middle click scrolls the list under it towards the pointer.
        let theme = &self.theme;
        let arrow = |icon| {
            self.look()
                .icon(icon, 10, crate::theme::rgb(theme.secondary))
        };
        let content = crate::widgets::Autoscroll::new(
            content,
            &[crate::timeline::TIMELINE, crate::thread::LIST],
            crate::widgets::AutoscrollLook {
                ground: theme.raised,
                edge: theme.line,
                dot: theme.secondary,
                up: arrow(crate::pictures::Icon::ChevronUp),
                down: arrow(crate::pictures::Icon::ChevronDown),
            },
        );
        // What just closed goes over it.
        let content = crate::widgets::ghost::host(content, self.backdrop.capturing);
        // Round the title bar's too, whose place moves the content's.
        crate::web_video::host(
            crate::call::flight::whole(
                crate::call::flight::of_window(self),
                crate::widgets::ghost::host_over(
                    self.frame_layers(content),
                    self.backdrop.capturing,
                ),
            ),
            self.playback.web.as_ref(),
            // Over the window: the web view, a window of its own over
            // BACKCORD's, would show through it. The picker over the list
            // is left out of it instead (`web_video::cover`).
            self.layers()
                .any(|layer| layer.floats() && layer != Layer::Picker)
                || self.format.is_some(),
            self.device_scale(),
        )
    }

    /// The window's content under the title bar, when BACKCORD draws one,
    /// where it takes the window's place (`self.window` is its size), and
    /// over it the zoom level's note, the inbox, the bar and the edges that
    /// resize the window. Ctrl and the wheel zoom over all of it.
    fn frame_layers<'a>(
        &'a self,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let mut layers = stack![crate::widgets::Below::new(
            content,
            crate::window_bar::bar_height(self)
        )]
        // What follows is over the window, no dialog's (`focus`).
        .push(container(Space::new()).id(iced::widget::Id::new(super::focus::END)));
        if let Some(note) = self.zoom_note_view() {
            layers = layers.push(note);
        }
        // App Lock: over the lock, only the bar and the window's edges.
        let open = !self.lock.locked;
        if open && let Some(notices) = crate::notices::view(self) {
            layers = layers.push(notices);
        }
        if open && let Some(inbox) = crate::window_bar::inbox_view(self) {
            layers = layers.push(self.popup_over(Layer::Inbox, inbox));
        }
        if open && let Some(closed) = crate::tabs::popout_view(self) {
            layers = layers.push(self.popup_over(Layer::TabsClosed, closed));
        }
        // Past the inbox too, whose buttons Tab goes among.
        layers = layers.push(container(Space::new()).id(iced::widget::Id::new(super::focus::END)));
        if let Some(bar) = crate::window_bar::window_bar(self) {
            let bar = crate::view_extras::beside_chat(self, bar);
            layers = layers.push(column![bar, Space::new().height(Length::Fill)]);
        }
        // Parla con Loquendo's panel, floating over the rest.
        if open && let Some(panel) = crate::tts_panel::view(self) {
            layers = layers.push(self.popup_over(Layer::TtsPanel, panel));
        }
        // DevTools over everything but the edges that resize the window.
        if open && let Some(panel) = crate::devtools::view(self) {
            layers = layers.push(panel);
        }
        if let Some(edges) = crate::window_bar::resize_edges(self) {
            layers = layers.push(edges);
        }
        // A color theme under all of it, the title bar too: one quad.
        let ground = crate::colour_theme::ground(self);
        let layers = container(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: ground,
                ..Default::default()
            });
        crate::widgets::CtrlWheel::new(layers, zoom_turn, backcord_core::zoom::Wheel::reset).into()
    }

    /// The zoom level, a moment after it changes.
    fn zoom_note_view(&self) -> Option<Element<'_, Message>> {
        self.shell.zoom_note?;
        let theme = &self.theme;
        let tip = theme.tooltip;
        let note = container(
            iced::widget::text(format!("{:.0}%", self.shell.zoom * 100.0))
                .size(16)
                .font(fonts::BOLD)
                .color(theme.text),
        )
        .padding([0, 14])
        .height(36)
        .align_y(iced::Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            shadow: crate::style::raised_shadow(),
            ..crate::style::rounded(tip, 18.0)
        });
        Some(
            column![
                Space::new().height(crate::window_bar::bar_height(self) + ZOOM_NOTE_TOP),
                container(crate::web_video::cover(note)).center_x(Length::Fill)
            ]
            .into(),
        )
    }

    pub fn window_style(&self, theme: &iced::Theme) -> iced::theme::Style {
        // The game overlay's window shows what's under it.
        if iced::theme::Base::name(theme) == crate::overlay::THEME {
            return iced::theme::Style {
                background_color: iced::Color::TRANSPARENT,
                text_color: self.theme.text,
            };
        }
        // Window Material's backdrop shows where nothing is drawn; Black
        // Glass's through its chat's glass ground.
        if let Some(ground) = crate::look_extras::clear_ground(self) {
            return iced::theme::Style {
                background_color: ground,
                text_color: self.theme.text,
            };
        }
        iced::theme::Style {
            background_color: self.theme_solid.chat,
            text_color: self.theme.text,
        }
    }

    pub fn theme(&self) -> iced::Theme {
        self.theme.iced()
    }

    /// Shows the window in another theme, built in or the person's own, and
    /// keeps the choice, as Appearance does. Returns whether there's such a
    /// theme. Pictures stay as they are; only what the client drew in the
    /// old colours (icons, dots, the card's name) is drawn again, and the
    /// member list's styled names take the theme's palette. A color theme
    /// goes: the theme is chosen in its place.
    pub fn choose_theme(&mut self, id: &str) -> bool {
        if self.themes.find(id).is_none() {
            return false;
        }
        crate::colour_theme::clear(&mut self.layout.prefs, self.client.root());
        let turned = self.turn_theme(id);
        crate::server_themes::say_usual(self);
        // Chosen by hand, it shows over one being edited too.
        let editing = self.themes.here().is_none()
            && self
                .win
                .settings
                .get()
                .is_some_and(|settings| settings.preview().is_some());
        if turned && editing {
            let theme = crate::look_plugins::themed(self);
            self.show_theme(theme);
            self.make_lists();
        }
        turned
    }

    /// As [`Self::choose_theme`], for a theme that changes by itself with
    /// the hour or with Windows: a color theme stays over it, and so does
    /// one being edited, until its editor closes.
    pub fn turn_theme(&mut self, id: &str) -> bool {
        let Some(theme) = self.themes.find(id) else {
            return false;
        };
        self.themes.choose(self.client.root(), &theme.id);
        let theme = crate::look_plugins::to_show(self);
        self.show_theme(theme);
        // Under a server's own theme its colours stay, and the face and the
        // layout are still the chosen one's.
        self.take_look();
        // The Terminal theme's tree is another list: made again now.
        self.make_lists();
        true
    }

    /// [`Self::turn_theme`] under a veil of the new theme's chat colour,
    /// for a theme that changes while someone may be looking: the window is
    /// drawn again once, while the veil covers it. At once where nothing
    /// moves or nobody sees it.
    pub fn turn_theme_softly(&mut self, id: &str) -> Task<Message> {
        // Under a server's own theme there's nothing to see.
        if self.themes.here().is_some() {
            self.turn_theme(id);
            return Task::none();
        }
        let covered = self.shell.unseen || self.lock.locked;
        if covered || !veil::moves() {
            self.theme_veil = None;
            self.turn_theme(id);
            return Task::none();
        }
        let Some(theme) = self.themes.find(id) else {
            return Task::none();
        };
        match &mut self.theme_veil {
            // Another hour's or Windows' again, under the same veil.
            Some(turn) if !turn.veil.lifting() => {
                turn.next = Some(theme.id);
                Task::none()
            }
            Some(_) => {
                self.turn_theme(id);
                Task::none()
            }
            None => {
                self.theme_veil = Some(ThemeVeil {
                    veil: veil::Veil::falls(crate::access::theme_ground(&theme)),
                    from: self.themes.chosen_id().to_owned(),
                    next: Some(theme.id),
                    early: false,
                });
                veil_in(veil::FALLS)
            }
        }
    }

    /// Shows `id`, the theme of the server just entered, or with none the
    /// one chosen, under the same veil: the channel shows first, and the
    /// window is drawn again once it's covered. Servers gone through
    /// meanwhile change nothing: the veil's end looks where one is.
    pub fn turn_here(&mut self, id: Option<String>) -> Task<Message> {
        let next = id.as_deref().unwrap_or(self.themes.chosen_id()).to_owned();
        let unseen = self.shell.unseen || self.lock.locked;
        // The theme editor shows the one it edits all the same.
        let editing = self
            .win
            .settings
            .get()
            .is_some_and(|settings| settings.preview().is_some());
        if unseen || editing || !veil::moves() || next == self.themes.shown_id() {
            self.show_here(id);
            return self.lift_needless_veil();
        }
        let Some(theme) = self.themes.find(&next) else {
            return Task::none();
        };
        let ground = crate::access::theme_ground(&theme);
        if let Some(turn) = &mut self.theme_veil {
            // On its way down for another server: in this one's colour.
            if turn.next.is_none() && !turn.veil.lifting() {
                turn.veil = turn.veil.colored(ground);
            }
            return Task::none();
        }
        self.theme_veil = Some(ThemeVeil {
            veil: veil::Veil::falls(ground),
            from: self.themes.chosen_id().to_owned(),
            next: None,
            early: false,
        });
        veil_in(veil::FALLS)
    }

    /// Lifts at once a veil coming down for a server left meanwhile, as
    /// what shows is already right; one for the hour's or Windows' theme
    /// goes on.
    pub fn lift_needless_veil(&mut self) -> Task<Message> {
        let waits = crate::backdrop::waits(self);
        let Some(turn) = &mut self.theme_veil else {
            return Task::none();
        };
        if turn.next.is_some() || turn.veil.lifting() || waits {
            return Task::none();
        }
        let (back, left) = turn.veil.turned_back();
        turn.veil = back;
        turn.early = true;
        veil_in(left)
    }

    /// Shows the background made for the place just entered
    /// (`server_wallpapers.rs`) under the same veil, the one coming down for
    /// its theme if there's one; at once where nothing moves or nobody sees.
    pub fn veil_next(&mut self) -> Task<Message> {
        if !crate::backdrop::waits(self) {
            return Task::none();
        }
        if self.shell.unseen || self.lock.locked || !veil::moves() {
            return crate::backdrop::take_next(self);
        }
        if self.theme_veil.is_some() {
            // Down, it takes the background too; lifting, it's asked again
            // at its end.
            return Task::none();
        }
        self.theme_veil = Some(ThemeVeil {
            veil: veil::Veil::falls(crate::access::theme_ground(&self.theme_solid)),
            from: self.themes.chosen_id().to_owned(),
            next: None,
            early: false,
        });
        veil_in(veil::FALLS)
    }

    /// `id` in the window at once, over the theme chosen, or none.
    fn show_here(&mut self, id: Option<String>) {
        self.themes.here = id;
        let theme = crate::look_plugins::to_show(self);
        // Its icons, also where its colours are those already shown.
        if !self.show_changed(theme) {
            self.take_look();
            self.make_lists();
        }
        self.dirty = true;
    }

    /// The veil is down: the theme turns behind it and it lifts; or it's
    /// up, and goes.
    pub fn move_veil(&mut self) -> Task<Message> {
        let Some(turn) = self.theme_veil.take() else {
            return Task::none();
        };
        if turn.early {
            self.theme_veil = Some(ThemeVeil {
                early: false,
                ..turn
            });
            return Task::none();
        }
        if turn.veil.lifting() {
            // Another server entered as it lifted has its turn now, and a
            // background made meanwhile.
            return Task::batch([crate::server_themes::follow(self), self.veil_next()]);
        }
        let here = crate::server_themes::wanted(self);
        let moved = self.themes.here != here;
        // Another theme chosen by hand meanwhile stays.
        let next = turn
            .next
            .as_deref()
            .filter(|_| self.themes.chosen_id() == turn.from);
        if let Some(next) = next {
            self.themes.here = here;
            self.turn_theme(next);
        } else if moved {
            self.show_here(here);
        }
        let background = crate::backdrop::take_next(self);
        self.theme_veil = Some(ThemeVeil {
            veil: turn.veil.lifts(),
            ..turn
        });
        Task::batch([background, veil_in(veil::LIFTS)])
    }

    /// The face of the text the theme shown takes: Discord Phoenix's own,
    /// or BACKCORD's, or Accessibility's easy-reading one. Every theme draws
    /// the same icons.
    pub fn take_look(&self) {
        // A server's own theme brings its colours and icons alone: the
        // layout and the face stay the chosen one's.
        let usual = self.themes.usual_of(&self.theme.id);
        let own = self.themes.here() == Some(self.theme.id.as_str());
        crate::terminal::keep(own.then(|| usual == crate::terminal::ID));
        crate::terminal::set_active(crate::terminal::on(&self.theme));
        // A copy of a built-in theme keeps its icons and face.
        let look = crate::theme_kits::look_of(self, &self.theme.id);
        crate::theme_kits::set_icon_pack(crate::theme_kits::icon_pack(look));
        crate::icon_skins::apply_pack(&self.layout.prefs);
        let look = crate::theme_kits::look_of(self, usual);
        // Retro Discord's face, while its theme is shown (`retro_discord.rs`).
        choose_face(
            crate::access::face(&self.layout.prefs, look)
                .or_else(|| crate::retro_discord::face(&self.layout.prefs, usual))
                .unwrap_or_else(|| fonts::UiFace::of_theme(look)),
        );
    }

    /// Shows the window in `theme` without keeping it, as the theme
    /// editor shows what's edited.
    pub fn show_theme(&mut self, theme: Theme) {
        self.show_changed(theme);
    }

    /// [`Self::show_theme`]; whether anything was drawn again for it.
    fn show_changed(&mut self, theme: Theme) -> bool {
        let old = self.wear(theme);
        crate::theme_kits::follow(self);
        // What a drag put off is done with it, from the theme before that.
        let old = self.theme_moved.take().map(|moved| moved.from).or(old);
        if let Some(old) = &old {
            self.draw_again(old);
        }
        old.is_some()
    }

    /// As [`Self::show_theme`] while a slider or a pad is dragged: every
    /// ground and ink is the new one at once, and what was laid out or
    /// drawn in the old ones (the messages, the member list) is made again
    /// once, a moment after the last move.
    pub fn move_theme(&mut self, theme: Theme) -> Task<Message> {
        let Some(old) = self.wear(theme) else {
            return Task::none();
        };
        if old.id != self.theme.id {
            self.take_look();
        }
        let now = Instant::now();
        if let Some(moved) = &mut self.theme_moved {
            moved.last = now;
            moved.steps = moved.steps.wrapping_add(1);
            // Icons are kept by their colour: a long drag through many
            // lets go of those it left.
            if moved.steps.is_multiple_of(32) {
                self.win.icons.forget();
            }
            return Task::none();
        }
        self.theme_moved = Some(ThemeMoved {
            from: old,
            last: now,
            steps: 0,
        });
        settles_in(THEME_SETTLES)
    }

    /// The moment after the drag's first move, or its last as then known:
    /// still moving, it's looked at again later.
    pub fn settle_theme(&mut self) -> Task<Message> {
        let Some(moved) = &self.theme_moved else {
            return Task::none();
        };
        let left = THEME_SETTLES.saturating_sub(moved.last.elapsed());
        if !left.is_zero() {
            return settles_in(left);
        }
        if let Some(moved) = self.theme_moved.take() {
            self.draw_again(&moved.from);
            // What the sync takes in lays out in the new inks.
            self.dirty = true;
        }
        Task::none()
    }

    /// Takes `theme`, as the window's settings dress it, for every part to
    /// paint with; the one before, unless it's the same.
    fn wear(&mut self, theme: Theme) -> Option<Theme> {
        crate::backdrop::follow_theme(self);
        let theme = crate::look_extras::restyle(self, theme);
        let theme = crate::colour_theme::restyle(self, theme);
        backcord_iced_kit::style::set_shade(theme.dim);
        crate::access::follow(&theme);
        self.theme_solid = theme.clone();
        self.theme_over = crate::backdrop::menus(self, theme.clone());
        let theme = crate::backdrop::see_through(self, theme);
        let theme = crate::look_extras::see_through(self, theme);
        let theme = crate::shader_background::see_through(self, theme);
        let theme = crate::theme_kits::see_through(self, theme);
        let theme = crate::colour_theme::see_through(self, theme);
        if theme == self.theme {
            return None;
        }
        Some(std::mem::replace(&mut self.theme, theme))
    }

    /// What was drawn or laid out in `old`'s colours is made again.
    fn draw_again(&mut self, old: &Theme) {
        self.win.pictures.marks.borrow_mut().clear();
        self.win.icons.forget();
        self.take_look();
        self.show_roster(false);
        // Text laid out in the old theme's inks: the rows' again now, the
        // rest as each is next taken in.
        crate::timeline::recolour(self, old);
        self.header.topic = None;
        self.make_lists();
        self.popovers.forget_laid();
        crate::search::forget_found(self);
        crate::missed::forget_found(self);
        crate::forum::forget_guidelines(self);
        self.drafts.starter = None;
    }
}

/// What a turn of the wheel with Ctrl held comes to: the zoom's step,
/// as `zoom::Wheel` makes it of a notch or 60 px of a touchpad.
fn zoom_turn(
    wheel: &mut backcord_core::zoom::Wheel,
    delta: iced::mouse::ScrollDelta,
) -> Option<Message> {
    let step = match delta {
        iced::mouse::ScrollDelta::Lines { y, .. } => wheel.lines(f64::from(y)),
        iced::mouse::ScrollDelta::Pixels { y, .. } => wheel.pixels(f64::from(y)),
    };
    step.map(|step| Message::Shell(crate::shell::Event::ZoomStep(step)))
}

/// Draws the window's text in `face`.
#[cfg(not(test))]
fn choose_face(face: fonts::UiFace) {
    fonts::choose_face(face);
}

/// Every test thread shares the font system, so a test's theme leaves the
/// face as it is and keeps the one it would choose for the test to read.
#[cfg(test)]
fn choose_face(face: fonts::UiFace) {
    CHOSEN_FACE.set(face);
}

#[cfg(test)]
thread_local! {
    /// The face the theme shown last chose, on this test's thread.
    pub static CHOSEN_FACE: std::cell::Cell<fonts::UiFace> =
        const { std::cell::Cell::new(fonts::UiFace::DmSans) };
}
