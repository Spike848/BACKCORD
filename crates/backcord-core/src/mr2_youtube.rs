//! YouTube Ad Block (mr2, `settings/pages/mr2_plugins.rs`): YouTube's
//! embedded player, as a message's card plays it in the web view
//! (`web_video.rs`) and as Watch Together shows it in an Activity's
//! window, without its ads, and a video its owner keeps out of other
//! sites' players (as record labels do) played somewhere else.
//!
//! Both web views are WebView2, which runs a script of BACKCORD's in each
//! frame as it starts ([`frame_script`]); in YouTube's frames alone, it
//! takes the ads out of the player's answers before the player reads them
//! (as uBlock Origin's `json-prune` does), answers the ad and tracking
//! requests with nothing, hides what's left of them, and skips an ad that
//! still plays. When the player says the video can't play in an embed, it
//! tells the page holding it ([`page_script`]), which plays it on an
//! Invidious instance instead, or else opens it in the browser. It only
//! changes what runs in the web view; nothing is sent anywhere.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::web_video::{Site, WebVideo};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// What each frame of a web view runs as it starts, while it's on.
pub fn frame_script() -> Option<&'static str> {
    on().then_some(FRAME_SCRIPT)
}

/// The script, which does nothing outside YouTube's own frames.
pub const FRAME_SCRIPT: &str = r#"(()=>{try{
if(!/(^|\.)(youtube\.com|youtube-nocookie\.com)$/.test(location.hostname))return;
if(window.__backcordMr2)return;window.__backcordMr2=1;
const ADS=['adPlacements','playerAds','adSlots','adBreakHeartbeatParams'];
let told=false;
const tell=()=>{if(told||window.top===window)return;told=true;
try{window.top.postMessage({backcordMr2:'unplayable'},'*')}catch(_){}};
const prune=o=>{try{if(!o||typeof o!=='object')return o;
for(const k of ADS)if(k in o)delete o[k];
if(o.playerResponse&&typeof o.playerResponse==='object')prune(o.playerResponse);
const p=o.playabilityStatus;
if(p&&p.status&&p.status!=='OK'&&p.status!=='LIVE_STREAM_OFFLINE'&&p.status!=='LOGIN_REQUIRED')tell();
}catch(_){}return o};
const parse=JSON.parse;JSON.parse=function(){return prune(parse.apply(this,arguments))};
const json=Response.prototype.json;
Response.prototype.json=function(){return json.apply(this,arguments).then(prune)};
let initial;try{Object.defineProperty(window,'ytInitialPlayerResponse',
{configurable:true,get:()=>initial,set:v=>{initial=prune(v)}})}catch(_){}
const AD=/\/pagead\/|\/api\/stats\/ads|\/get_midroll_|\/ptracking|doubleclick\.net|googlesyndication\.com|googleadservices\.com/;
const fetched=window.fetch;
window.fetch=function(i){const u=String(i&&i.url||i);
if(AD.test(u))return Promise.resolve(new Response('',{status:204}));
return fetched.apply(this,arguments)};
const opened=XMLHttpRequest.prototype.open;
XMLHttpRequest.prototype.open=function(m,u){if(AD.test(String(u)))
arguments[1]='data:text/plain,';return opened.apply(this,arguments)};
const style=document.createElement('style');
style.textContent='.ytp-ad-module,.ytp-ad-overlay-container,.ytp-ad-image-overlay,.video-ads,#player-ads,.ytp-ad-text-overlay,.ytp-ad-player-overlay,.ytp-paid-content-overlay{display:none!important}';
const styled=()=>{(document.head||document.documentElement).appendChild(style)};
if(document.documentElement)styled();else document.addEventListener('DOMContentLoaded',styled);
let muted=null;
setInterval(()=>{
const player=document.querySelector('.html5-video-player');
const video=player&&player.querySelector('video');
if(player&&video&&player.classList.contains('ad-showing')){
if(muted===null)muted=video.muted;video.muted=true;video.playbackRate=16;
if(isFinite(video.duration)&&video.duration>0)video.currentTime=video.duration;
}else if(video&&muted!==null){video.muted=muted;video.playbackRate=1;muted=null}
for(const b of document.querySelectorAll('.ytp-ad-skip-button,.ytp-ad-skip-button-modern,.ytp-skip-ad-button'))b.click();
const error=document.querySelector('.ytp-error');
if(error&&error.offsetParent!==null)tell();
},250);
}catch(_){}})();"#;

/// What the page holding `video`'s player adds while it's on: where the
/// video plays when YouTube's own player says it can't, one after another,
/// and at last its page in the browser. Nothing for another site's video.
pub fn page_script(video: &WebVideo) -> String {
    page_script_when(on(), video)
}

fn page_script_when(on: bool, video: &WebVideo) -> String {
    if !on || video.site != Site::YouTube {
        return String::new();
    }
    let elsewhere: Vec<String> = invidious()
        .map(|host| video.player_on(Some(&host)))
        .into_iter()
        .collect();
    script_for(&elsewhere, &video.page())
}

/// The page's script, trying `elsewhere` in order, then opening `page`
/// (which the web view hands to the browser).
pub fn script_for(elsewhere: &[String], page: &str) -> String {
    let list = serde_json::to_string(elsewhere).unwrap_or_else(|_| "[]".into());
    let page = serde_json::to_string(page).unwrap_or_else(|_| "\"\"".into());
    // Neither can end the script early: the addresses are built from the
    // video's checked id and a cleaned host, and "<" is escaped anyway.
    let (list, page) = (list.replace('<', "\\u003c"), page.replace('<', "\\u003c"));
    format!(
        "<script>(()=>{{const elsewhere={list};let next=0;\
         addEventListener('message',e=>{{const d=e.data;\
         if(!d||d.backcordMr2!=='unplayable')return;\
         const frame=document.querySelector('iframe');\
         if(frame&&next<elsewhere.length){{frame.src=elsewhere[next++]}}\
         else{{location.href={page}}}}})}})()</script>"
    )
}

/// An Invidious instance to play on: Invidious Embeds' own, or the fastest
/// found, a search for which starts the first time none is known.
fn invidious() -> Option<String> {
    if let Some(host) = crate::mp5_invidious::host() {
        return Some(host);
    }
    let (found, looking) = crate::mp5_invidious::found();
    if found.is_none() && !looking {
        crate::mp5_invidious::find_again();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No test turns it on, as it's the whole process's: on, the page's
    /// script would look for an Invidious instance on the internet.
    #[test]
    fn the_scripts_are_there_only_while_on() {
        let video = WebVideo::of("https://youtu.be/dQw4w9WgXcQ").unwrap();
        assert!(!on());
        assert_eq!(frame_script(), None);
        assert_eq!(page_script(&video), "");
        assert!(!video.frame_page().contains("backcordMr2"));
        let tiktok = WebVideo::of("https://www.tiktok.com/@a/video/7212345678901234567").unwrap();
        assert_eq!(page_script_when(true, &tiktok), "", "another site's video");
        assert!(FRAME_SCRIPT.contains("adPlacements"));
    }

    #[test]
    fn the_page_tries_each_player_then_the_browser() {
        let script = script_for(
            &["https://inv.example/embed/dQw4w9WgXcQ?autoplay=1".into()],
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        );
        assert!(script.starts_with("<script>") && script.ends_with("</script>"));
        assert!(
            script
                .contains("const elsewhere=[\"https://inv.example/embed/dQw4w9WgXcQ?autoplay=1\"]")
        );
        assert!(script.contains("location.href=\"https://www.youtube.com/watch?v=dQw4w9WgXcQ\""));
        let hostile = script_for(&["</script><b>".into()], "x");
        assert!(!hostile.contains("</script><b>"));
    }

    #[test]
    fn the_frame_script_keeps_to_youtube() {
        assert!(FRAME_SCRIPT.contains("youtube-nocookie"));
        assert!(!FRAME_SCRIPT.contains("</script>"));
    }
}
