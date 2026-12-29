//! The root's glue for each screen on the contract (`docs/client/structure.md`,
//! Screens): its message handed to its update with a [`Cx`], its Escape,
//! and, for one the core opens, its slot following the core's state as
//! the window syncs. What's asked of the root then is done by
//! `App::settle`.

use iced::Task;

use super::{App, Message};
use crate::ctx::cx;

impl App {
    /// A server tag's card: a tag clicked opens its card under the press,
    /// in place of one open.
    pub fn tag_card_event(&mut self, event: crate::tag_card::Event) -> Task<Message> {
        use crate::{
            ctx::{Focus, Request},
            slot::Why,
            tag_card::{Event, Shown},
        };
        let at = self.pressed.get();
        let mut cx = cx!(self);
        match event {
            Event::Open {
                server,
                text,
                badge,
            } => {
                self.win.tag_card.close(&mut cx, Why::User);
                self.win
                    .tag_card
                    .open(|| Shown::open(server, text, badge, at, &mut cx));
                // After the keys the closed one gave back: Escape reaches it.
                cx.request(Request::Focus(Focus::Nobody));
                Task::none()
            }
            event => match self.win.tag_card.get_mut() {
                Some(card) => card.update(event, &mut cx),
                None => Task::none(),
            },
        }
    }

    pub fn channel_settings_event(
        &mut self,
        event: crate::channel_settings::Event,
    ) -> Task<Message> {
        if matches!(event, crate::channel_settings::Event::PickReaction) {
            let at = self.pressed.get();
            return crate::picker::open_picker(
                self,
                crate::picker::Target::PostReaction(at),
                crate::picker::Tab::Emoji,
            );
        }
        let mut cx = cx!(self);
        let Some(screen) = self.channel_screen.get_mut() else {
            return Task::none();
        };
        screen.update(event, &mut cx)
    }

    pub fn channel_settings_escape(&mut self) -> Task<Message> {
        let mut cx = cx!(self);
        let Some(screen) = self.channel_screen.get_mut() else {
            return Task::none();
        };
        screen.escape(&mut cx)
    }

    pub fn server_settings_event(&mut self, event: crate::server_settings::Event) -> Task<Message> {
        use crate::server_settings::Event;
        match event {
            Event::TraitEmoji(index) => {
                let at = self.pressed.get();
                return crate::picker::open_picker(
                    self,
                    crate::picker::Target::ServerTrait(index, at),
                    crate::picker::Tab::Emoji,
                );
            }
            Event::PickEmoji => {
                let at = self.pressed.get();
                return crate::picker::open_picker(
                    self,
                    crate::picker::Target::Expression(at),
                    crate::picker::Tab::Emoji,
                );
            }
            Event::RoleLocal(crate::server_settings::roles::Event::PickEmoji) => {
                let at = self.pressed.get();
                return crate::picker::open_picker(
                    self,
                    crate::picker::Target::RoleIcon(at),
                    crate::picker::Tab::Emoji,
                );
            }
            Event::RoleLocal(crate::server_settings::roles::Event::Health(ref server)) => {
                crate::channel_extras::open_health(self, server);
                return self.sync();
            }
            Event::BoostServer => return self.boost_from_server_settings(),
            _ => {}
        }
        let mut cx = cx!(self);
        let Some(screen) = self.server_screen.get_mut() else {
            return Task::none();
        };
        screen.update(event, &mut cx)
    }

    /// A locked boost perk's button: the server's settings close, unless
    /// they hold changes, and User Settings opens on Server Boost.
    fn boost_from_server_settings(&mut self) -> Task<Message> {
        self.client
            .dispatch(backcord_core::application::Action::CloseServerSettings);
        let closed = self.sync();
        if self.client.state().server_settings.is_some() {
            return closed;
        }
        Task::batch([
            closed,
            self.open_settings(crate::settings::Section::ServerBoost),
        ])
    }

    /// Escape in a server's settings: the emoji picker, or a member's
    /// menu or profile over them, closes first; then the
    /// settings' own.
    pub fn server_settings_escape(&mut self) -> Task<Message> {
        if self.win.picker.is_open() {
            return crate::picker::close_picker(self);
        }
        if self.win.menu.take().is_some() {
            return Task::none();
        }
        if self
            .profiles
            .shown
            .as_ref()
            .is_some_and(|shown| shown.look.view.large)
        {
            return self.profile_event(crate::profile::Event::Close);
        }
        let mut cx = cx!(self);
        let Some(screen) = self.server_screen.get_mut() else {
            return Task::none();
        };
        screen.escape(&mut cx)
    }

    /// A server's settings follow the core's, as the window syncs.
    pub fn server_settings_sync(&mut self) -> Task<Message> {
        let mut cx = cx!(self);
        crate::server_settings::follow(&mut self.server_screen, &mut cx)
    }

    /// The channel's settings follow the core's, as the window syncs.
    pub fn channel_settings_sync(&mut self) -> Task<Message> {
        let mut cx = cx!(self);
        crate::channel_settings::follow(&mut self.channel_screen, &mut cx)
    }

    pub fn editor_event(&mut self, event: crate::profile::editor::Event) -> Task<Message> {
        if let crate::profile::editor::Event::Shop(product) = event {
            return self.shop_from_editor(product);
        }
        let mut cx = cx!(self);
        let Some(editor) = self.profiles.editor.get_mut() else {
            return Task::none();
        };
        editor.update(event, &mut cx)
    }

    /// Go to Shop in the editor: the editor and Settings close, unless they
    /// hold changes, and the Shop opens, on `product` when there's one.
    fn shop_from_editor(&mut self, product: Option<String>) -> Task<Message> {
        use crate::profile::editor::Event;
        // The choice's window goes first: the changes held are under it.
        let window = self.editor_event(Event::Wardrobe(None));
        let closed = self.editor_event(Event::Close);
        if self.client.state().profile_editor.is_some() {
            return Task::batch([window, closed]);
        }
        let settings = self.close_settings();
        if self.win.settings.is_open() {
            return Task::batch([window, closed, settings]);
        }
        let shop = crate::profile::wishlist::open_shop(self, product);
        Task::batch([window, closed, settings, shop, self.sync()])
    }

    /// Escape in the editor: the name style window's first, then what's
    /// edited or open on the card, then the editor.
    pub fn editor_escape(&mut self) -> Task<Message> {
        let mut cx = cx!(self);
        let Some(editor) = self.profiles.editor.get_mut() else {
            return Task::none();
        };
        editor.escape(&mut cx)
    }

    pub fn editor_open(&self) -> bool {
        self.profiles.editor.is_open()
    }

    /// The switcher's, New message's and the poll's: Ctrl+K does nothing
    /// over a dialog or a screen that has the keys, which it would open
    /// behind,
    /// and an answer's emoji opens the picker beside it.
    pub fn switcher_event(&mut self, event: crate::switcher::Event) -> Task<Message> {
        use crate::switcher::Event;
        // A keybind on the palette's own keys toggles it once, not twice.
        if matches!(event, Event::Commands) && self.keybinds.palette_twice(false) {
            return Task::none();
        }
        // Enter in the command palette runs the command lit.
        let event = match event {
            Event::Go => self.quick.chosen_run().map_or(Event::Go, Event::Run),
            event => event,
        };
        match event {
            Event::Toggle | Event::Commands
                if self.client.state().switcher.is_none() && self.dialog_holds_keys() =>
            {
                Task::none()
            }
            // The command palette's command: the switcher closes, then it
            // runs.
            Event::Run(index) => {
                if self.client.state().switcher.is_none() {
                    return Task::none();
                }
                let Some(run) = self
                    .quick
                    .commands
                    .get(index)
                    .map(|command| command.run.clone())
                else {
                    return Task::none();
                };
                let mut cx = cx!(self);
                let close = self.quick.update(Event::Close, &mut cx);
                Task::batch([close, crate::palette::run(self, run)])
            }
            Event::Gather => crate::palette::gather(self),
            Event::Search(query) => {
                let mut cx = cx!(self);
                let searched = self.quick.update(Event::Search(query), &mut cx);
                self.quick.gathering = None;
                Task::batch([searched, crate::palette::gathers(self)])
            }
            Event::PollEmoji(index) => {
                let at = self.pressed.get();
                crate::picker::open_picker(
                    self,
                    crate::picker::Target::Poll(index, at),
                    crate::picker::Tab::Emoji,
                )
            }
            event => {
                let mut cx = cx!(self);
                self.quick.update(event, &mut cx)
            }
        }
    }

    /// The account's popover's and the custom status's: User Settings
    /// opens Settings, and the emoji's button the picker beside it.
    pub fn status_event(&mut self, event: crate::status::Event) -> Task<Message> {
        use crate::status::Event;
        let settings = matches!(event, Event::Settings);
        let plugins = matches!(event, Event::Plugins);
        if matches!(event, Event::Emoji) {
            let at = self.pressed.get();
            return crate::picker::open_picker(
                self,
                crate::picker::Target::Status(at),
                crate::picker::Tab::Emoji,
            );
        }
        // The sign-in comes with what the account signs in with typed.
        if let Event::LogInAgain(id) = &event {
            self.sign_in.expect_account(self.client.state(), id);
        }
        let mut cx = cx!(self);
        let task = self.status.update(event, &mut cx);
        if settings {
            return self.open_settings(crate::settings::Section::Account);
        }
        if plugins {
            return self.open_settings(crate::settings::Section::Extras);
        }
        task
    }

    /// The picture viewer's: Save asks where, and a picture's menu opens
    /// with the menus.
    pub fn image_event(&mut self, event: crate::image_viewer::Event) -> Task<Message> {
        use crate::image_viewer::Event;
        match event {
            Event::Save(item, index) => crate::image_viewer::save(item, index, self.client.state()),
            Event::Menu(item, index, video) => {
                crate::image_viewer::media_menu(self, item, index, video)
            }
            event => {
                let event = match event {
                    Event::Step(by) => {
                        self.viewer.stepped(by);
                        Event::Step(crate::image_viewer::step_over(self.ctx(), by))
                    }
                    event => event,
                };
                let mut cx = cx!(self);
                self.viewer.update(event, &mut cx)
            }
        }
    }

    /// Opens `user`'s card at `at`.
    pub fn open_card(&mut self, user: String, at: iced::Point) -> Task<Message> {
        let mut cx = cx!(self);
        self.profiles.open_card(user, at, &mut cx);
        self.settle()
    }

    /// A profile's: an activity's menu opens with the menus, Manage
    /// Privacy opens Settings, a server's card opens over the profile,
    /// and the editor's go to it.
    pub fn profile_event(&mut self, event: crate::profile::Event) -> Task<Message> {
        use crate::profile::Event;
        match event {
            // Nothing of an effect moves now: its clock rests till it can.
            Event::EffectTick(_) if !crate::profile::effects_play(self) => {
                crate::profile::hold_effects(self)
            }
            // In its own window it isn't hidden: that one comes forward.
            Event::TogglePanel if self.panels.is_out(crate::panel_windows::Panel::Profile) => {
                crate::panel_windows::open(self, crate::panel_windows::Panel::Profile)
            }
            Event::ActivityMenu(privacy) => {
                let mut rows = vec![crate::menus::MenuRow::new(
                    crate::menus::MenuAct::AllActivity,
                    backcord_iced_kit::i18n::tr("View All Activity"),
                    crate::pictures::Icon::Gamepad,
                )];
                if privacy {
                    rows.push(crate::menus::MenuRow::new(
                        crate::menus::MenuAct::ActivityPrivacy,
                        backcord_iced_kit::i18n::tr("Manage Privacy"),
                        crate::pictures::Icon::Lock,
                    ));
                }
                let at = self.pressed.get();
                self.win.menu = Some(
                    crate::menus::Menu::new(iced::Point::new(at.x + 4.0, at.y - 8.0), rows)
                        .width(crate::profile::ACTIVITY_MENU),
                );
                iced::widget::operation::focus(crate::app::NOBODY)
            }
            Event::CopyMenu(words) => {
                let rows = vec![copy_row(
                    backcord_iced_kit::i18n::tr("Copy"),
                    crate::pictures::Icon::Copy,
                    words,
                )];
                self.copy_menu(rows)
            }
            Event::BioMenu(row) => self.bio_menu(row),
            Event::ActivityPrivacy => {
                self.client
                    .dispatch(backcord_core::application::Action::CloseProfile);
                self.profiles.card = None;
                self.open_settings(crate::settings::Section::Games)
            }
            // Its card over the profile, which goes there.
            Event::Server(server) => self.info_event(crate::info_cards::Event::Server(server)),
            Event::Role(role) => {
                let at = self.pressed.get();
                let task = self.show_role(role, at);
                self.cards.role_over = true;
                task
            }
            Event::Editor(event) => self.editor_event(event),
            Event::OpenShop(sku) => crate::profile::wishlist::open_shop(self, sku),
            Event::WishLifted(place) => {
                self.pointed.wishlist.lifted = place;
                Task::none()
            }
            Event::WishMoved(from, to) => {
                crate::profile::wishlist::reorder(self, from, to);
                self.sync()
            }
            Event::WishlistScrolled(viewport) => {
                self.pointed.wishlist.scrolled(viewport);
                Task::none()
            }
            // In the server whose settings list them as a member, else the
            // open channel's, whose profile it is.
            Event::AddRole(user) => match self
                .client
                .app
                .member_place(&user)
                .map(str::to_owned)
                .or_else(|| self.client.state().selected.clone())
            {
                Some(place) => crate::mod_view::add_role_menu(self, &place, user),
                None => Task::none(),
            },
            event => {
                let mut cx = cx!(self);
                self.profiles.update(event, &mut cx)
            }
        }
    }

    /// A bio's menu at the right press: Copy for what's selected of it,
    /// Copy Text for all of it, and Copy Link and Open Link for the link
    /// the press was on.
    fn bio_menu(&mut self, row: usize) -> Task<Message> {
        let pressed = self.pressed.get();
        let link = self
            .timeline
            .pressed_link
            .take()
            .filter(|(_, at)| *at == pressed)
            .map(|(link, _)| link);
        let Some(shown) = crate::profile::body::shown_at(&self.profiles, row) else {
            return Task::none();
        };
        let Some(bio) = shown.look.bio.as_deref() else {
            return Task::none();
        };
        let whole = crate::timeline::selection::copied_whole(bio, row);
        let user = shown.look.profile().id.clone();
        let mut rows = Vec::new();
        if let Some(selected) = crate::timeline::selection::bio_selection(self, row, &user) {
            rows.push(copy_row(
                backcord_iced_kit::i18n::tr("Copy"),
                crate::pictures::Icon::Copy,
                selected,
            ));
        }
        rows.push(copy_row(
            backcord_iced_kit::i18n::tr("Copy Text"),
            crate::pictures::Icon::Copy,
            whole,
        ));
        let task = self.copy_menu(rows);
        if let Some(link) = link {
            crate::menus::add_link_rows(self, &link);
        }
        task
    }

    /// A menu of what a profile's text copies, at the right press.
    fn copy_menu(&mut self, rows: Vec<crate::menus::MenuRow>) -> Task<Message> {
        let at = self.pressed.get();
        self.win.menu = Some(
            crate::menus::Menu::new(iced::Point::new(at.x + 4.0, at.y - 8.0), rows)
                .width(crate::menus::FIELD_WIDTH),
        );
        iced::widget::operation::focus(crate::app::NOBODY)
    }

    /// The info cards': someone on a role's card opens their card, and a
    /// mutual server's or a sticker's opens at the press.
    pub fn info_event(&mut self, event: crate::info_cards::Event) -> Task<Message> {
        use crate::info_cards::{Event, Expression};
        match event {
            Event::RoleMember(user) => {
                let at = self.pressed.get();
                self.open_card(user, iced::Point::new(at.x + 8.0, at.y))
            }
            Event::Server(server) => {
                self.cards.server = Some((server, self.pressed.get()));
                self.ask()
            }
            Event::Sticker(item, index) => self.show_expression(Expression::Sticker(item, index)),
            event => {
                if matches!(event, Event::GoToServer(_)) {
                    self.profiles.card = None;
                }
                let mut cx = cx!(self);
                self.cards.update(event, &mut cx)
            }
        }
    }

    /// A role mention clicked at `at`: its card there.
    pub fn show_role(&mut self, role: String, at: iced::Point) -> Task<Message> {
        let mut cx = cx!(self);
        let task = self.cards.show_role(role, at, &mut cx);
        Task::batch([task, self.settle()])
    }

    /// An emoji's or sticker's card, under what was pressed
    /// (`App::link_spot`, from the press).
    pub fn show_expression(&mut self, expression: crate::info_cards::Expression) -> Task<Message> {
        let spot = self.pressed_spot(self.link_spot.get());
        let mut cx = cx!(self);
        let task = self.cards.show_expression(expression, spot, &mut cx);
        Task::batch([task, self.settle()])
    }

    /// A place noted from the press (`widgets::Spot::by_press`, a link's
    /// in text), in the window.
    pub fn pressed_spot(&self, from_press: iced::Rectangle) -> iced::Rectangle {
        from_press + (self.pressed.get() - iced::Point::ORIGIN)
    }
}

/// A menu row that copies `words`, which it carries in its key.
fn copy_row(
    label: &'static str,
    icon: crate::pictures::Icon,
    words: String,
) -> crate::menus::MenuRow {
    crate::menus::MenuRow::new(crate::menus::MenuAct::CopyWords, label, icon).key(words)
}
