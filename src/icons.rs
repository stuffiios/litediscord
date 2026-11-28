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
}

const DESKTOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M3 4h18a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1h-7v2h3v2H7v-2h3v-2H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4 6v9h16V6z"/></svg>"##;
const MOBILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm0 2v14h8V4zm2.5 15h3v1.5h-3z"/></svg>"##;
const WEB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M3 12h18" stroke-width="1.6"/><path d="M12 3c3.5 3.2 3.5 14.8 0 18M12 3c-3.5 3.2-3.5 14.8 0 18" stroke-width="1.6"/></g></svg>"##;
const GAME: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M7 6h10a5 5 0 0 1 5 5v3a3 3 0 0 1-5.3 1.9L15 14H9l-1.7 1.9A3 3 0 0 1 2 14v-3a5 5 0 0 1 5-5zM7 9v1.5H5.5v2H7V14h2v-1.5h1.5v-2H9V9zm9.5 1a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm2.5 2a1 1 0 1 0 0 2 1 1 0 0 0 0-2z"/></svg>"##;
const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M2.5 7.5l4.7 4.3L12 4l4.8 7.8 4.7-4.3-1.9 11H4.4z"/></svg>"##;


fn path(d: &str) -> String {
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="{d}"/></svg>"##)
}

fn shapes() -> [String; 11] {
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
    ]
}

fn handles() -> &'static Vec<Handle> {
    static CELL: OnceLock<Vec<Handle>> = OnceLock::new();
    CELL.get_or_init(|| {
        let mut v: Vec<Handle> = [DESKTOP, MOBILE, WEB, GAME, CROWN]
            .iter()
            .map(|s| Handle::from_memory(s.as_bytes().to_vec()))
            .collect();
        v.extend(shapes().into_iter().map(|s| Handle::from_memory(s.into_bytes())));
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
