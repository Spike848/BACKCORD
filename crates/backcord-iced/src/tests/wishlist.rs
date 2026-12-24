//! The full profile's Wishlist tab: its count, its tiles, what plays while it
//! shows, and an item opening in the Shop.

use std::sync::Arc;

use backcord_core::{
    application::{Action, AppState, DmScreen},
    chat::{EffectLayer, Profile, ProfileEffect, Wishlist, WishlistPlace},
};

use super::{change, preview, shows, tabs_to};
use crate::{
    app::{App, Message},
    profile::{Event, look::Tab},
};

fn profile(state: &mut AppState) -> &mut Profile {
    &mut state
        .profile
        .as_mut()
        .map(Arc::make_mut)
        .expect("the profile")
        .profile
}

/// This account's own full profile, on its wishlist: what the preview's Shop
/// sells.
fn wishlist() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    app.client
        .dispatch(Action::ShowProfile { user, large: true });
    change(&mut app, |state| {
        state.discord_user = Some("77".into());
        profile(state).id = "77".into();
    });
    let _ = app.update(Message::Profile(Event::Tab(Tab::Wishlist)));
    (app, folder)
}

#[test]
fn a_wishlist_counts_its_items_and_one_opens_in_the_shop() {
    let (mut app, _folder) = wishlist();
    assert!(shows(&app, "5 Items"));
    assert!(shows(&app, "Browse the Shop"));
    assert!(tabs_to(&app, "Haunted"), "a tile takes the keys");
    let _ = app.update(Message::Profile(Event::OpenShop(Some("13".into()))));
    let state = app.client.state();
    assert!(state.profile.is_none(), "the profile closes");
    assert_eq!(state.dm_screen, Some(DmScreen::Shop));
    assert_eq!(state.shop.details.as_deref(), Some("13"));
    assert!(shows(&app, "Haunted"));
}

#[test]
fn a_wishlist_says_when_it_is_empty_private_or_failed() {
    let (mut app, _folder) = wishlist();
    for (wishlist, words) in [
        (
            Wishlist::Loaded(Vec::new()),
            "Nothing on your wishlist yet.",
        ),
        (Wishlist::Hidden, "This wishlist is private."),
        (Wishlist::Failed, "Couldn't load the wishlist."),
    ] {
        change(&mut app, |state| profile(state).wishlist = wishlist);
        assert!(shows(&app, words), "{words}");
    }
    assert!(shows(&app, "Try Again"));
}

#[test]
fn its_effects_clock_runs_only_while_their_tile_shows() {
    let (mut app, _folder) = wishlist();
    assert!(!app.pointed.shop_effect.running(), "no effect has layers");
    change(&mut app, |state| {
        let profile = profile(state);
        profile.wishlist_place = Some(WishlistPlace {
            id: "90".into(),
            private: false,
        });
        let Wishlist::Loaded(items) = &mut profile.wishlist else {
            panic!("the preview's wishlist");
        };
        let glitter = items
            .iter_mut()
            .find(|item| item.product.sku == "21")
            .expect("Glitter");
        glitter.product.items[0].effect = Some(ProfileEffect {
            sku: "21".into(),
            still: None,
            layers: vec![EffectLayer {
                src: "https://cdn.discordapp.com/loop#effect-preview".into(),
                x: 0,
                y: 0,
                start: 0,
                duration: 1000,
                looped: true,
                loop_delay: 500,
            }],
        });
    });
    assert!(app.pointed.shop_effect.running());
    assert_eq!(app.pointed.wishlist.pictures().len(), 1, "its layer");
    let _ = app.update(Message::Profile(Event::Tab(Tab::Activity)));
    assert!(!app.pointed.shop_effect.running());
    assert!(app.pointed.wishlist.pictures().is_empty());
}

#[test]
fn ones_own_items_drag_into_another_order_that_stays() {
    let (mut app, _folder) = wishlist();
    let shown = |app: &App| -> Vec<String> { crate::profile::wishlist::skus(app.ctx()) };
    let before = shown(&app);
    let _ = app.update(Message::Profile(Event::WishLifted(Some(0))));
    assert_eq!(app.pointed.wishlist.lifted, Some(0));
    let _ = app.update(Message::Profile(Event::WishMoved(0, 2)));
    assert_eq!(app.pointed.wishlist.lifted, None);
    let after = shown(&app);
    assert_eq!(
        after[..3],
        [&before[1], &before[2], &before[0]].map(Clone::clone)
    );
    assert_eq!(after[3..], before[3..]);
    let kept = crate::layout::Layout::read(app.client.root());
    let own = app
        .client
        .state()
        .discord_user
        .clone()
        .expect("this account");
    assert_eq!(kept.wishlist_order[&own], after);
    // Someone else's stays as Discord lists it.
    change(&mut app, |state| {
        state.discord_user = Some("78".into());
        state.discord_friends = vec!["77".into()].into();
        profile(state).wishlist_place = Some(WishlistPlace {
            id: "90".into(),
            private: false,
        });
    });
    assert_eq!(shown(&app), before);
    let _ = app.update(Message::Profile(Event::WishMoved(0, 1)));
    assert_eq!(shown(&app), before);
}
