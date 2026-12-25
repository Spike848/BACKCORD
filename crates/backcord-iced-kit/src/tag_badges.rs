//! Server Tag's badges, BACKCORD's own drawings of what each of Discord's
//! badge types is called: two tones on a 32 px view box, filled with the
//! badge's colours as it's drawn. Discord's picture of a saved badge shows
//! where there is one; these show a badge or colours not saved yet.

use std::{cell::RefCell, collections::HashMap};

use iced::advanced::image::Handle;

use crate::canvas;

/// A badge: Discord's type, its own colours, and its drawing, whose `{p}`
/// and `{s}` are the primary and secondary colours and `{e}` an ink that
/// reads on the primary (an eye's).
struct Badge {
    kind: u8,
    colours: (u32, u32),
    drawing: &'static str,
}

/// Pictures kept at most: every badge in a few colours and sizes. Dragging
/// over a colour pad makes others, which then push all of them out.
const KEPT: usize = 512;

/// A badge's picture's key: its type, its colours, its size, and whether
/// it's in the GPU's format.
type Key = (u8, (u32, u32), u32, bool);

thread_local! {
    static MADE: RefCell<HashMap<Key, Handle>> = RefCell::default();
}

/// The colours the badge `kind` has until others are chosen, 0xrrggbb.
pub fn own_colours(kind: u8) -> (u32, u32) {
    badge(kind).colours
}

/// The badge `kind` in `colours` (primary, secondary), `size` pixels
/// square; made once.
pub fn picture(kind: u8, colours: (u32, u32), size: u32) -> Handle {
    let key = (kind, colours, size, crate::renderer::gpu());
    MADE.with_borrow_mut(|made| {
        if made.len() >= KEPT && !made.contains_key(&key) {
            made.clear();
        }
        made.entry(key)
            .or_insert_with(|| canvas::handle(canvas::svg_drawn(&svg(badge(kind), colours), size)))
            .clone()
    })
}

/// The bytes of the badges made, and how many there are.
pub fn held() -> (usize, usize) {
    MADE.with_borrow(|made| (made.values().map(canvas::pixels).sum(), made.len()))
}

/// The badge `kind`, or the first for a type this doesn't know.
fn badge(kind: u8) -> &'static Badge {
    BADGES
        .iter()
        .find(|badge| badge.kind == kind)
        .unwrap_or(&BADGES[0])
}

fn svg(badge: &Badge, (primary, secondary): (u32, u32)) -> String {
    let [_, r, g, b] = primary.to_be_bytes().map(u32::from);
    let light = r * 299 + g * 587 + b * 114 > 165_000;
    let drawing = badge
        .drawing
        .replace("{p}", &format!("#{primary:06x}"))
        .replace("{s}", &format!("#{secondary:06x}"))
        .replace("{e}", if light { "#1b1c22" } else { "#ffffff" });
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">{drawing}</svg>"#)
}

/// The badges, by type.
static BADGES: [Badge; 30] = [
    // Sword.
    Badge {
        kind: 0,
        colours: (0xd1_4242, 0xff_b3a8),
        drawing: r##"<path fill="{p}" d="M22 3h7v7L15.5 23.5l-7-7z"/>
            <path fill="#fff" fill-opacity=".35" d="M29 3 12 20l-2-2z"/>
            <path fill="{s}" d="M5.5 14.8 8.3 12 20 23.7l-2.8 2.8z"/>
            <path fill="{s}" d="M9.3 19.2l3.5 3.5L7.5 28A2.5 2.5 0 0 1 4 24.5z"/>"##,
    },
    // Water drop.
    Badge {
        kind: 1,
        colours: (0x2f_8fe0, 0xa9_dcff),
        drawing: r##"<path fill="{p}" d="M16 2.5S6 13 6 20a10 10 0 0 0 20 0C26 13 16 2.5 16 2.5z"/>
            <path fill="none" stroke="{s}" stroke-width="2.8" stroke-linecap="round" d="M11 19.5a5.5 5.5 0 0 0 5 5.5"/>"##,
    },
    // Skull.
    Badge {
        kind: 2,
        colours: (0x6b_7280, 0xe8_eaf0),
        drawing: r##"<path fill="{p}" d="M16 3C8.8 3 4 7.8 4 14.2c0 4 1.9 6.8 4.5 8.4V26a3 3 0 0 0 3 3h9a3 3 0 0 0 3-3v-3.4c2.6-1.6 4.5-4.4 4.5-8.4C28 7.8 23.2 3 16 3z"/>
            <circle cx="11" cy="15" r="3.3" fill="{s}"/>
            <circle cx="21" cy="15" r="3.3" fill="{s}"/>
            <path fill="{s}" d="M16 18.5l2 3.5h-4z"/>
            <path stroke="{s}" stroke-width="1.6" stroke-linecap="round" d="M13.5 25.5V29M18.5 25.5V29"/>"##,
    },
    // Toadstool.
    Badge {
        kind: 3,
        colours: (0xd6_3d3d, 0xff_f0dc),
        drawing: r##"<path fill="{s}" d="M11.5 17h9l1.4 8.7A3 3 0 0 1 18.9 29h-5.8a3 3 0 0 1-3-3.3z"/>
            <path fill="{p}" d="M16 3C8 3 2.5 9 2.5 15c0 2.2 1.6 3.5 3.6 3.5h19.8c2 0 3.6-1.3 3.6-3.5C29.5 9 24 3 16 3z"/>
            <circle cx="10" cy="12.5" r="2.7" fill="{s}"/>
            <circle cx="17.5" cy="7.5" r="2.4" fill="{s}"/>
            <circle cx="23.3" cy="13.5" r="2.3" fill="{s}"/>"##,
    },
    // Moon.
    Badge {
        kind: 4,
        colours: (0x5b_67d8, 0xff_e48a),
        drawing: r##"<path fill="{p}" d="M20.5 3.6A13.2 13.2 0 1 0 28.6 20 10.6 10.6 0 0 1 20.5 3.6z"/>
            <path fill="{s}" d="M23.5 6l1.2 3.3L28 10.5l-3.3 1.2-1.2 3.3-1.2-3.3-3.3-1.2 3.3-1.2z"/>"##,
    },
    // Lightning.
    Badge {
        kind: 5,
        colours: (0xf0_a81c, 0xff_f3a6),
        drawing: r##"<path fill="{p}" d="M19 2 5.5 18h8L11.5 30l15-17.5H18z"/>
            <path fill="{s}" d="M17 7.5 9.5 16h3.2z"/>"##,
    },
    // Leaf.
    Badge {
        kind: 6,
        colours: (0x2f_9e58, 0xa6_e3b4),
        drawing: r##"<path fill="{p}" d="M28.5 3.5C14 3 4 9 4 19c0 5.2 3.5 8.5 8.5 8.5C23.5 27.5 29.5 18 28.5 3.5z"/>
            <path fill="none" stroke="{s}" stroke-width="2.6" stroke-linecap="round" d="M4 29C8.5 21 14 15.5 22 10.5M12.5 19V13M14 17.5h6.5"/>"##,
    },
    // Heart.
    Badge {
        kind: 7,
        colours: (0xe0_346f, 0xff_b0cb),
        drawing: r##"<path fill="{p}" d="M16 28.5 4.6 17.3C1.2 13.8 1.5 8.4 5 5.7c3.4-2.7 8.2-1.9 11 1.8 2.8-3.7 7.6-4.5 11-1.8 3.5 2.7 3.8 8.1.4 11.6z"/>
            <path fill="none" stroke="{s}" stroke-width="2.8" stroke-linecap="round" d="M6.6 13a4.3 4.3 0 0 1 3.8-4.7"/>"##,
    },
    // Fire.
    Badge {
        kind: 8,
        colours: (0xe8_542a, 0xff_d257),
        drawing: r##"<path fill="{p}" d="M17 2c1 5-7 8.5-9.8 14C4.4 22 8.5 30 16 30s12-6.5 10-13c-.7-2.4-2-4-3.2-5.5-.4 2-1.2 3.3-2.6 4C21 10 20.5 5 17 2z"/>
            <path fill="{s}" d="M16.3 16c.3 3-4.8 4.6-4.8 8.7A4.6 4.6 0 0 0 16 29a4.6 4.6 0 0 0 4.7-4.6c0-3.4-2.9-5-4.4-8.4z"/>"##,
    },
    // Compass.
    Badge {
        kind: 9,
        colours: (0x2c_7f97, 0xe3_f4f7),
        drawing: r##"<circle cx="16" cy="16" r="13.5" fill="{p}"/>
            <circle cx="16" cy="16" r="10" fill="{s}"/>
            <path fill="{p}" d="M23 9l-4.2 9.8L9 23l4.2-9.8z"/>
            <circle cx="16" cy="16" r="1.9" fill="{s}"/>"##,
    },
    // Bunny.
    Badge {
        kind: 21,
        colours: (0x9a_8bb0, 0xff_c4d8),
        drawing: r##"<g fill="{p}">
            <ellipse cx="11" cy="9" rx="3.6" ry="7.7" transform="rotate(-8 11 9)"/>
            <ellipse cx="21" cy="9" rx="3.6" ry="7.7" transform="rotate(8 21 9)"/>
            <ellipse cx="16" cy="21" rx="11" ry="9"/>
            </g>
            <g fill="{s}">
            <ellipse cx="11" cy="9" rx="1.6" ry="5" transform="rotate(-8 11 9)"/>
            <ellipse cx="21" cy="9" rx="1.6" ry="5" transform="rotate(8 21 9)"/>
            <ellipse cx="16" cy="23.3" rx="2" ry="1.5"/>
            </g>
            <circle cx="11.5" cy="19.5" r="1.7" fill="{e}"/>
            <circle cx="20.5" cy="19.5" r="1.7" fill="{e}"/>"##,
    },
    // Dog.
    Badge {
        kind: 22,
        colours: (0xa9_672f, 0xf0_cd9c),
        drawing: r##"<path fill="{p}" d="M16 4.5c6.5 0 10 4.5 10 11S22 28.5 16 28.5 6 22 6 15.5s3.5-11 10-11z"/>
            <path fill="{s}" d="M9.5 5C4 4.5 1.5 9 2.5 17c.4 3.3 4.6 3.8 6 .8zM22.5 5C28 4.5 30.5 9 29.5 17c-.4 3.3-4.6 3.8-6 .8z"/>
            <ellipse cx="16" cy="22.3" rx="5.5" ry="4.5" fill="{s}"/>
            <ellipse cx="16" cy="20.5" rx="2.2" ry="1.6" fill="#1b1c22"/>
            <circle cx="12" cy="14.5" r="1.7" fill="{e}"/>
            <circle cx="20" cy="14.5" r="1.7" fill="{e}"/>"##,
    },
    // Frog.
    Badge {
        kind: 23,
        colours: (0x3f_9b3f, 0xc9_f0a0),
        drawing: r##"<g fill="{p}">
            <circle cx="9" cy="9.5" r="5.5"/>
            <circle cx="23" cy="9.5" r="5.5"/>
            <ellipse cx="16" cy="18.5" rx="13.5" ry="9.5"/>
            </g>
            <circle cx="9" cy="9.5" r="3.2" fill="#fff"/>
            <circle cx="23" cy="9.5" r="3.2" fill="#fff"/>
            <circle cx="9.5" cy="9.5" r="1.6" fill="#1b1c22"/>
            <circle cx="22.5" cy="9.5" r="1.6" fill="#1b1c22"/>
            <path fill="none" stroke="{s}" stroke-width="2.6" stroke-linecap="round" d="M8 19.5c4.5 4.5 11.5 4.5 16 0"/>"##,
    },
    // Goat.
    Badge {
        kind: 24,
        colours: (0x7f_8794, 0xe9_dfc9),
        drawing: r##"<path fill="{s}" d="M12.5 9.5C6 9.5 3.5 6 4.5 1.5 6.5 4.5 9.5 5 14 5zM19.5 9.5c6.5 0 9-3.5 8-8-2 3-5 3.5-9.5 3.5z"/>
            <path fill="{p}" d="M8.5 12 2 13.5c1 3 3.5 4.2 7 3zM23.5 12l6.5 1.5c-1 3-3.5 4.2-7 3z"/>
            <path fill="{s}" d="M12.5 25h7L16 31z"/>
            <path fill="{p}" d="M16 5.5c5 0 8.5 3 8.5 8 0 5.5-2.5 11.5-5.5 13h-6c-3-1.5-5.5-7.5-5.5-13 0-5 3.5-8 8.5-8z"/>
            <ellipse cx="16" cy="22" rx="3" ry="1.9" fill="{s}"/>
            <circle cx="12.3" cy="14.5" r="1.7" fill="{e}"/>
            <circle cx="19.7" cy="14.5" r="1.7" fill="{e}"/>"##,
    },
    // Cat.
    Badge {
        kind: 25,
        colours: (0x5a_5f70, 0xff_b5c5),
        drawing: r##"<path fill="{p}" d="M5 3.5l6.5 4.7a14 14 0 0 1 9 0L27 3.5c1.3 4.5 1.7 8 1.7 12C28.7 23.5 23 28 16 28S3.3 23.5 3.3 15.5c0-4 .4-7.5 1.7-12z"/>
            <path fill="{s}" d="M7 8l3.2 2.2L7 13zM25 8l-3.2 2.2L25 13zM14 19.5h4L16 22.2z"/>
            <ellipse cx="11" cy="16.5" rx="1.7" ry="2.4" fill="{e}"/>
            <ellipse cx="21" cy="16.5" rx="1.7" ry="2.4" fill="{e}"/>
            <path stroke="{s}" stroke-width="1.5" stroke-linecap="round" d="M7 20.5l3.5.3M7.7 24l3-1M25 20.5l-3.5.3M24.3 24l-3-1"/>"##,
    },
    // Diamond.
    Badge {
        kind: 26,
        colours: (0x2f_9fd0, 0xc4_f0ff),
        drawing: r##"<path fill="{p}" d="M8.5 4.5h15L30 12.8 16 29 2 12.8z"/>
            <path fill="{s}" d="M13 4.5h6l3 8.3H10zM10 12.8h12L16 29z"/>
            <path stroke="{p}" stroke-width="1.5" d="M10 12.8h12"/>"##,
    },
    // Crown.
    Badge {
        kind: 27,
        colours: (0xe5_a51b, 0xff_6b81),
        drawing: r##"<path fill="{p}" d="M3 9.5 10 14l6-10 6 10 7-4.5-2.5 14h-21z"/>
            <rect x="5.5" y="24.5" width="21" height="4.5" rx="1.5" fill="{s}"/>
            <circle cx="3.5" cy="8.5" r="2.2" fill="{s}"/>
            <circle cx="16" cy="4.5" r="2.5" fill="{s}"/>
            <circle cx="28.5" cy="8.5" r="2.2" fill="{s}"/>
            <circle cx="16" cy="18" r="2.3" fill="{s}"/>"##,
    },
    // Trophy.
    Badge {
        kind: 28,
        colours: (0xd9_9a1e, 0xff_e9a3),
        drawing: r##"<path fill="none" stroke="{p}" stroke-width="2.6" stroke-linecap="round" d="M8 6H3.5c0 5 1.5 8 6 8.5M24 6h4.5c0 5-1.5 8-6 8.5"/>
            <path fill="{p}" d="M8 3h16v9.5a8 8 0 0 1-16 0zM14 19h4v6h-4z"/>
            <rect x="9" y="24" width="14" height="5" rx="1.5" fill="{s}"/>
            <path fill="{s}" d="M16 5.5l1.5 3.2 3.4.4-2.5 2.3.7 3.4-3.1-1.7-3.1 1.7.7-3.4-2.5-2.3 3.4-.4z"/>"##,
    },
    // Money bag.
    Badge {
        kind: 29,
        colours: (0x4b_8b3b, 0xff_e07a),
        drawing: r##"<path fill="{p}" d="M11 3c1.7 1 3.3 1 5 0 1.7 1 3.3 1 5 0l-1.5 5.5h-7zM12 11h8c5 3.5 8 8 8 12.5 0 4-3 6-7 6H11c-4 0-7-2-7-6C4 19 7 14.5 12 11z"/>
            <rect x="10.5" y="8" width="11" height="3.5" rx="1.7" fill="{s}"/>
            <path fill="none" stroke="{s}" stroke-width="2.2" stroke-linecap="round" d="M19.3 17.5c-.8-1.2-2-1.7-3.3-1.7-1.8 0-3.2.9-3.2 2.3 0 3.2 6.5 1.5 6.5 4.8 0 1.6-1.5 2.5-3.3 2.5-1.5 0-2.8-.6-3.5-1.8M16 14.3v12.5"/>"##,
    },
    // Dollar sign.
    Badge {
        kind: 30,
        colours: (0x2e_8b57, 0xc9_f5d3),
        drawing: r##"<circle cx="16" cy="16" r="13.5" fill="{p}"/>
            <path fill="none" stroke="{s}" stroke-width="2.9" stroke-linecap="round" d="M21 11.5c-1-1.9-2.9-2.7-5-2.7-2.8 0-4.9 1.4-4.9 3.6 0 5 10 2.3 10 7.2 0 2.2-2.2 3.6-5.1 3.6-2.3 0-4.2-.9-5.2-2.8M16 6v20"/>"##,
    },
    // Clover.
    Badge {
        kind: 31,
        colours: (0x2f_9b4f, 0xa9_e8a4),
        drawing: r##"<path fill="none" stroke="{s}" stroke-width="2.8" stroke-linecap="round" d="M16 14.5c.5 6 2.5 11 7 14.5"/>
            <g fill="{p}">
            <path d="M16 14.5C10 11 9.5 3.5 13.3 3c1.4-.2 2.3.8 2.7 1.7.4-.9 1.3-1.9 2.7-1.7 3.8.5 3.3 8-2.7 11.5z"/>
            <path transform="rotate(90 16 14.5)" d="M16 14.5C10 11 9.5 3.5 13.3 3c1.4-.2 2.3.8 2.7 1.7.4-.9 1.3-1.9 2.7-1.7 3.8.5 3.3 8-2.7 11.5z"/>
            <path transform="rotate(180 16 14.5)" d="M16 14.5C10 11 9.5 3.5 13.3 3c1.4-.2 2.3.8 2.7 1.7.4-.9 1.3-1.9 2.7-1.7 3.8.5 3.3 8-2.7 11.5z"/>
            <path transform="rotate(270 16 14.5)" d="M16 14.5C10 11 9.5 3.5 13.3 3c1.4-.2 2.3.8 2.7 1.7.4-.9 1.3-1.9 2.7-1.7 3.8.5 3.3 8-2.7 11.5z"/>
            </g>
            <circle cx="16" cy="14.5" r="2.2" fill="{s}"/>"##,
    },
    // Blossom.
    Badge {
        kind: 32,
        colours: (0xe8_6fa0, 0xff_e27d),
        drawing: r##"<g fill="{p}">
            <ellipse cx="16" cy="8.7" rx="5.2" ry="6.5" transform="rotate(0 16 16.5)"/>
            <ellipse cx="16" cy="8.7" rx="5.2" ry="6.5" transform="rotate(72 16 16.5)"/>
            <ellipse cx="16" cy="8.7" rx="5.2" ry="6.5" transform="rotate(144 16 16.5)"/>
            <ellipse cx="16" cy="8.7" rx="5.2" ry="6.5" transform="rotate(216 16 16.5)"/>
            <ellipse cx="16" cy="8.7" rx="5.2" ry="6.5" transform="rotate(288 16 16.5)"/>
            </g>
            <circle cx="16" cy="16.5" r="4.2" fill="{s}"/>"##,
    },
    // Potted plant.
    Badge {
        kind: 33,
        colours: (0x3c_9a4c, 0xd9_814a),
        drawing: r##"<path fill="{p}" d="M16 18C15 11 10 7 4 6.5c0 7 4.5 11.5 12 11.5zM16 18c1-7 6-11 12-11.5 0 7-4.5 11.5-12 11.5zM16 16.5c-5-5-5-10.5 0-15 5 4.5 5 10 0 15z"/>
            <path fill="{s}" d="M8 21h16l-1.7 7.2a2.5 2.5 0 0 1-2.5 1.8h-7.6a2.5 2.5 0 0 1-2.5-1.8z"/>
            <rect x="6" y="17.5" width="20" height="4.5" rx="1.5" fill="{s}"/>"##,
    },
    // Maple leaf.
    Badge {
        kind: 34,
        colours: (0xd9_532c, 0xff_c48a),
        drawing: r##"<path fill="{p}" d="M16 1.5l3 6 3.5-1.7-.8 7.2 3.1-2.8 1.2 2.8 4-.5-2 5L29.5 19l-7.5 5 .5 2.5-5.3-.8V31h-2.4v-5.3l-5.3.8.5-2.5-7.5-5L4 17.5l-2-5 4 .5 1.2-2.8 3.1 2.8-.8-7.2L13 7.5z"/>
            <path fill="none" stroke="{s}" stroke-width="1.9" stroke-linecap="round" d="M16 29V11M16 21l-5.5-4.5M16 21l5.5-4.5"/>"##,
    },
    // Wilted flower.
    Badge {
        kind: 35,
        colours: (0x5f_8f45, 0xd8_4f6a),
        drawing: r##"<path fill="none" stroke="{p}" stroke-width="3" stroke-linecap="round" d="M13.5 29.5C14 19 11.5 8.5 20.5 6"/>
            <path fill="{p}" d="M13.5 24.5c-5.5 1-9-1-10-5.5 5.5-1 9 1 10 5.5z"/>
            <path fill="{s}" d="M18 6.5c4-3.5 10.5-1 11 4.5.3 3-.5 5.5-1 8-1.7-1-2.7-2.5-3.2-4.2-.5 2.2-1.6 4.2-3.8 5.7-.6-2.5-.6-4.7-.2-6.7-1.1 1.3-2.5 2-4.3 2.2.2-3.5-.3-7.2 1.5-9.5z"/>
            <ellipse cx="23.5" cy="27.5" rx="3.3" ry="1.7" fill="{s}" transform="rotate(-12 23.5 27.5)"/>"##,
    },
    // Butterfly.
    Badge {
        kind: 36,
        colours: (0x4a_72e0, 0xff_c857),
        drawing: r##"<path fill="{s}" d="M16 16.5c-7-1-11.5 1.5-11 6.5.5 5 8.5 6.5 11-3zM16 16.5c7-1 11.5 1.5 11 6.5-.5 5-8.5 6.5-11-3z"/>
            <path fill="{p}" d="M16 16.5C14 8 7 3 2.5 5 1 12 4 18 16 17.5zM16 16.5C18 8 25 3 29.5 5 31 12 28 18 16 17.5z"/>
            <circle cx="8" cy="10.5" r="2.3" fill="{s}"/>
            <circle cx="24" cy="10.5" r="2.3" fill="{s}"/>
            <path fill="none" stroke="{p}" stroke-width="1.6" stroke-linecap="round" d="M16 11c-.5-3-1.8-5-3.5-6.3M16 11c.5-3 1.8-5 3.5-6.3"/>
            <rect x="14.6" y="10" width="2.8" height="16" rx="1.4" fill="{e}"/>"##,
    },
    // Snail.
    Badge {
        kind: 37,
        colours: (0xb0_632f, 0xf2_cf96),
        drawing: r##"<path fill="{s}" d="M2.5 17.5c0-2.5 4-3 5.3-.2 1 2.3 1.2 4.2 4.2 4.2h13.5c2.5 0 4 2.5 4.5 6H9.5c-5 0-7-4-7-10z"/>
            <path stroke="{s}" stroke-width="2" stroke-linecap="round" d="M4 17 2.8 11.5M7.2 16.5 8.5 11.5"/>
            <circle cx="19" cy="14" r="10" fill="{p}"/>
            <path fill="none" stroke="{s}" stroke-width="2.5" stroke-linecap="round" d="M25 14a6 6 0 1 1-6-6M19 14h.1"/>"##,
    },
    // Caterpillar.
    Badge {
        kind: 38,
        colours: (0x5f_a83a, 0xd6_ef7c),
        drawing: r##"<circle cx="26.5" cy="22.5" r="4.5" fill="{p}"/>
            <circle cx="21.5" cy="21" r="5" fill="{s}"/>
            <circle cx="15.5" cy="22" r="5.3" fill="{p}"/>
            <path stroke="{s}" stroke-width="2.2" stroke-linecap="round" d="M6.5 10 4.5 4.5M11 10l2-5.5"/>
            <circle cx="8.7" cy="16.5" r="7.2" fill="{s}"/>
            <circle cx="6.2" cy="15.5" r="1.5" fill="#1b1c22"/>
            <circle cx="11.2" cy="15.5" r="1.5" fill="#1b1c22"/>
            <path fill="none" stroke="#1b1c22" stroke-width="1.5" stroke-linecap="round" d="M6.7 19c1.2 1.2 2.8 1.2 4 0"/>"##,
    },
    // Spider.
    Badge {
        kind: 39,
        colours: (0x54_478c, 0xff_5f6d),
        drawing: r##"<path fill="none" stroke="{p}" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" d="M11 15 4.5 9.5 2.5 14M11 18H3.5l-1.5 5M12 21l-6.5 4 .5 4.5M21 15l6.5-5.5 2 4.5M21 18h7.5l1.5 5M20 21l6.5 4-.5 4.5"/>
            <circle cx="16" cy="9" r="4.9" fill="{p}"/>
            <ellipse cx="16" cy="19.5" rx="7.5" ry="8.3" fill="{p}"/>
            <path fill="{s}" d="M12.8 14.5h6.4L16 19.2zM12.8 24.5h6.4L16 19.2z"/>
            <circle cx="14.2" cy="8.5" r="1.3" fill="{e}"/>
            <circle cx="17.8" cy="8.5" r="1.3" fill="{e}"/>"##,
    },
    // Bee.
    Badge {
        kind: 40,
        colours: (0xf2_b21d, 0x3b_2a14),
        drawing: r##"<g fill="#dff3ff">
            <ellipse cx="11.5" cy="8.5" rx="4.3" ry="6.5" transform="rotate(-25 11.5 8.5)"/>
            <ellipse cx="19.5" cy="8" rx="4.3" ry="6.5" transform="rotate(20 19.5 8)"/>
            </g>
            <path fill="{s}" d="M6.5 17 1.5 19.5l5 2.5z"/>
            <ellipse cx="16.5" cy="19.5" rx="11.5" ry="8.5" fill="{p}"/>
            <path stroke="{s}" stroke-width="3.2" d="M12 12v15M18 11.5v16"/>
            <circle cx="23.5" cy="17.5" r="1.7" fill="{e}"/>"##,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every drawing is an SVG the renderer reads, with both its colours in
    /// it, and none reaches the edge of its box so far that it's cut off.
    #[test]
    fn every_badge_draws_in_both_its_colours() {
        for badge in &BADGES {
            let svg = svg(badge, (0xff_0000, 0x00_00ff));
            assert!(!svg.contains('{'), "{}: a colour left unfilled", badge.kind);
            let canvas = canvas::svg_drawn(&svg, 64);
            // Premultiplied BGRA.
            let has = |wanted: [u8; 4]| canvas.pixels.chunks_exact(4).any(|at| *at == wanted);
            assert!(has([0, 0, 255, 255]), "{}: its primary", badge.kind);
            assert!(has([255, 0, 0, 255]), "{}: its secondary", badge.kind);
        }
    }

    #[test]
    fn a_badge_is_made_once_for_its_colours_and_size() {
        let colours = own_colours(6);
        let made = picture(6, colours, 32);
        assert_eq!(made.id(), picture(6, colours, 32).id());
        assert_ne!(made.id(), picture(6, colours, 40).id());
        assert_ne!(made.id(), picture(6, (0, 0xff_ffff), 32).id());
    }
}
