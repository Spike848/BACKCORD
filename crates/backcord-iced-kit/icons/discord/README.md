# Discord's own icons

These SVGs are Discord's own button icons (ScreenX, MoreHorizontal,
Microphone, Headphones, Video, PhoneHangUp, FullscreenEnter, Chat,
MagnifyingGlassPlus, ...), taken
from the icon bundle inside Discord Phoenix's Discord.exe (a zstd archive
with its own dictionary, next to the `icons/<Name>.svg` table), unchanged
but for their file names.

They are Discord's artwork, not ours and not under this repository's
licences. Every theme draws them in place of BACKCORD's own drawings of the
same buttons (the `discord()` layer in `src/icons.rs`); without this folder
and that layer, BACKCORD's own come back by themselves.

`clips.svg` is Discord's Clips, its Save Clip button.

`skip-backward.svg` and `skip-forward.svg` are Discord's SkipBackward and
SkipForward, its video player's Rewind 10 seconds and Skip ahead 10
seconds.

`bookmark.svg` and `bookmark-filled.svg` are Discord's BookmarkOutline and
Bookmark, its Bookmark Message and inbox Bookmarks icons; with no drawing of
BACKCORD's own, they are the icons' only drawing. So is `filter.svg`,
Discord's Filter, its inbox Mentions' filters button.

`flag.svg` is Discord's Flag, its Report Message and Report User rows; with
no drawing of BACKCORD's own, it is the icon's only drawing.

`camera.svg` is Discord's Camera, its Save Screenshot button; with no drawing
of BACKCORD's own, it is the icon's only drawing.

`quests.svg` and `orbs.svg` are Discord's Quests and Orbs: the rail's
Quests, which opens the Quests page, and the Orbs a quest gives.
