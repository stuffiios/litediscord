//! Small vector icons drawn for this app (monitor, phone, globe, gamepad, crown).
//! They are plain SVG shapes tinted at draw time, so any color works.

use iced::widget::svg::{self, Handle};
use iced::{Color, Element, Length};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum Icon {
    Desktop,
    Mobile,
    Web,
    Game,
    Crown,
    Reply,
    Edit,
    Trash,
    Copy,
    Pin,
    Link,
    More,
    Smile,
    Close,
    Person,
    Check,
    Plus,
    Speaker,
    Mic,
    MicOff,
    Headset,
    HeadsetOff,
    Hangup,
    Gear,
    Discord,
    Search,
    Phone,
    Back,
    Forward,
    Inbox,
    Help,
    Message,
    MoreVertical,
    Channel,
    ChevronDown,
    ChevronRight,
    Friends,
    Signal,
    Bullet,
    Minimize,
    Maximize,
}

const DESKTOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M3 4h18a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1h-7v2h3v2H7v-2h3v-2H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4 6v9h16V6z"/></svg>"##;
const MOBILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm0 2v14h8V4zm2.5 15h3v1.5h-3z"/></svg>"##;
const WEB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M3 12h18" stroke-width="1.6"/><path d="M12 3c3.5 3.2 3.5 14.8 0 18M12 3c-3.5 3.2-3.5 14.8 0 18" stroke-width="1.6"/></g></svg>"##;
const GAME: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M7 6h10a5 5 0 0 1 5 5v3a3 3 0 0 1-5.3 1.9L15 14H9l-1.7 1.9A3 3 0 0 1 2 14v-3a5 5 0 0 1 5-5zM7 9v1.5H5.5v2H7V14h2v-1.5h1.5v-2H9V9zm9.5 1a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm2.5 2a1 1 0 1 0 0 2 1 1 0 0 0 0-2z"/></svg>"##;
const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M2.5 7.5l4.7 4.3L12 4l4.8 7.8 4.7-4.3-1.9 11H4.4z"/></svg>"##;


fn path(d: &str) -> String {
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="{d}"/></svg>"##)
}

fn stroke_path(d: &str) -> String {
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{d}" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##)
}

fn shapes() -> [String; 19] {
    [
        path("M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1-5-4-10-11-11z"),
        path("M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z"),
        path("M6 19a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z"),
        path("M16 1H4a2 2 0 0 0-2 2v14h2V3h12V1zm3 4H8a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2zm0 16H8V7h11v14z"),
        path("M16 9V4h1c.55 0 1-.45 1-1s-.45-1-1-1H7c-.55 0-1 .45-1 1s.45 1 1 1h1v5c0 1.66-1.34 3-3 3v2h5.97v7l1 1 1-1v-7H19v-2c-1.66 0-3-1.34-3-3z"),
        path("M3.9 12c0-1.71 1.39-3.1 3.1-3.1h4V7H7a5 5 0 0 0 0 10h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1zM8 13h8v-2H8v2zm9-6h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1s-1.39 3.1-3.1 3.1h-4V17h4a5 5 0 0 0 0-10z"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="5" cy="12" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="19" cy="12" r="2"/></g></svg>"##.to_string(),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M8 14c1 1.8 2.3 2.5 4 2.5s3-.7 4-2.5"/></g><circle cx="9" cy="10" r="1.2" fill="#fff"/><circle cx="15" cy="10" r="1.2" fill="#fff"/></svg>"##.to_string(),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round"/></svg>"##.to_string(),
        path("M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zm0 2c-3 0-8 1.5-8 4.5V21h16v-2.5c0-3-5-4.5-8-4.5z"),
        path("M9 16.2L4.8 12l-1.4 1.4L9 19 21 7l-1.4-1.4z"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm1 5h-2v4H7v2h4v4h2v-4h4v-2h-4z"/></svg>"##.to_string(),
        path("M3 9v6h4l5 5V4L7 9H3zm13.5 3A4.5 4.5 0 0 0 14 7.97v8.05c1.48-.73 2.5-2.25 2.5-4.02z"),
        path("M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3zm5.3-3c0 3-2.54 5.1-5.3 5.1S6.7 14 6.7 11H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c3.28-.48 6-3.3 6-6.72h-1.7z"),
        path("M19 11h-1.7c0 .74-.16 1.43-.43 2.05l1.23 1.23c.56-.98.9-2.09.9-3.28zm-4.02.17c0-.06.02-.11.02-.17V5c0-1.66-1.34-3-3-3S9 3.34 9 5v.18l5.98 5.99zM4.27 3L3 4.27l6.01 6.01V11c0 1.66 1.33 3 2.99 3 .22 0 .44-.03.65-.08l1.66 1.66c-.71.33-1.5.52-2.31.52-2.76 0-5.3-2.1-5.3-5.1H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c.91-.13 1.77-.45 2.54-.9L19.73 21 21 19.73 4.27 3z"),
        path("M12 1a9 9 0 0 0-9 9v7a3 3 0 0 0 3 3h3v-8H5v-2a7 7 0 0 1 14 0v2h-4v8h3a3 3 0 0 0 3-3v-7a9 9 0 0 0-9-9z"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M12 1a9 9 0 0 0-9 9v7a3 3 0 0 0 3 3h3v-8H5v-2a7 7 0 0 1 14 0v2h-4v8h3a3 3 0 0 0 3-3v-7a9 9 0 0 0-9-9z"/><path d="M3 3l18 18" stroke="#fff" stroke-width="2.4" stroke-linecap="round"/></svg>"##.to_string(),
        path("M12 9c-1.6 0-3.15.25-4.6.72v3.1c0 .39-.23.74-.56.9-.98.49-1.87 1.12-2.66 1.85-.18.18-.43.28-.7.28-.28 0-.53-.11-.71-.29L.29 13.08a.956.956 0 0 1-.29-.7c0-.28.11-.53.29-.71C3.34 8.78 7.46 7 12 7s8.66 1.78 11.71 4.67c.18.18.29.43.29.71 0 .28-.11.53-.29.71l-2.48 2.48c-.18.18-.43.29-.71.29-.27 0-.52-.11-.7-.28a11.27 11.27 0 0 0-2.67-1.85.996.996 0 0 1-.56-.9v-3.1A15.9 15.9 0 0 0 12 9z"),
        path("M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58a.49.49 0 0 0 .12-.61l-1.92-3.32a.488.488 0 0 0-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54a.484.484 0 0 0-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58a.49.49 0 0 0-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"),
    ]
}

// Foreground from the app's packaged Discord mark. The rail draws the themed tile.
const DISCORD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="49 66 158 124"><path fill="#fff" fill-rule="evenodd" d="M74 78Q89 72 105 69L110 78Q127 75 142 78L147 69Q164 72 178 78Q204 118 202 166Q185 179 164 186L154 173Q163 170 168 166L165 163Q127 182 91 163L87 166Q92 170 101 173L92 186Q71 180 52 166Q49 121 74 78ZM115 133a13 15 0 1 0-26 0 13 15 0 1 0 26 0Zm50 0a13 15 0 1 0-26 0 13 15 0 1 0 26 0Z"/></svg>"##;

fn handles() -> &'static Vec<Handle> {
    static CELL: OnceLock<Vec<Handle>> = OnceLock::new();
    CELL.get_or_init(|| {
        let mut v: Vec<Handle> = [DESKTOP, MOBILE, WEB, GAME, CROWN]
            .iter()
            .map(|s| Handle::from_memory(s.as_bytes().to_vec()))
            .collect();
        v.extend(shapes().into_iter().map(|s| Handle::from_memory(s.into_bytes())));
        v.push(Handle::from_memory(DISCORD.as_bytes().to_vec()));
        v.push(Handle::from_memory(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="white" stroke-width="2" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="6"/><path d="m15 15 5 5"/></g></svg>"#.to_vec()));
        v.push(Handle::from_memory(
            path("M5 3h4l2 5-2.6 2a14.3 14.3 0 0 0 5.7 5.7l2-2.6 5 2v4c0 1.1-.9 2-2 2C10.2 20.5 3.5 13.8 3 5c0-1.1.9-2 2-2z").into_bytes()
        ));
        let controls = [
            stroke_path("M10 5 3 12l7 7M4 12h17"),
            stroke_path("m14 5 7 7-7 7M20 12H3"),
            stroke_path("M5 4h14l3 10v5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1v-5L5 4ZM2 14h5l2 2h6l2-2h5"),
            stroke_path("M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM9.5 9a2.5 2.5 0 1 1 4 2c-1 .7-1.5 1.2-1.5 2.5M12 17h.01"),
            stroke_path("M20.5 11.5c0 4.1-3.8 7.5-8.5 7.5-1.2 0-2.3-.2-3.4-.6L4 20l1.3-3.6a7 7 0 0 1-1.8-4.9C3.5 7.4 7.3 4 12 4s8.5 3.4 8.5 7.5Z"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="12" cy="5" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="12" cy="19" r="1.8"/></g></svg>"##.into(),
            stroke_path("M9 4 6 20M17 4l-3 16M4 9h16M3 15h16"),
            stroke_path("m5 9 7 7 7-7"),
            stroke_path("m9 5 7 7-7 7"),
            stroke_path("M15 20v-2a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v2M13 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM21 20v-2a4 4 0 0 0-3-3.9M17 4.2a4 4 0 0 1 0 7.6"),
            stroke_path("M5 19v-4m5 4v-8m5 8V7m5 12V3"),
            path("M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6z"),
            stroke_path("M5 12h14"),
            stroke_path("M5 5h14v14H5z"),
        ];
        v.extend(controls.into_iter().map(|svg| Handle::from_memory(svg.into_bytes())));
        v
    })
}

pub fn icon<'a, M: 'a>(icon: Icon, size: f32, color: Color) -> Element<'a, M> {
    svg(handles()[icon as usize].clone())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

fn svg(handle: Handle) -> iced::widget::Svg<'static> {
    iced::widget::svg(handle)
}
