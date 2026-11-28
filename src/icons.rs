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
}

const DESKTOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M3 4h18a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1h-7v2h3v2H7v-2h3v-2H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4 6v9h16V6z"/></svg>"##;
const MOBILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm0 2v14h8V4zm2.5 15h3v1.5h-3z"/></svg>"##;
const WEB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M3 12h18" stroke-width="1.6"/><path d="M12 3c3.5 3.2 3.5 14.8 0 18M12 3c-3.5 3.2-3.5 14.8 0 18" stroke-width="1.6"/></g></svg>"##;
const GAME: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M7 6h10a5 5 0 0 1 5 5v3a3 3 0 0 1-5.3 1.9L15 14H9l-1.7 1.9A3 3 0 0 1 2 14v-3a5 5 0 0 1 5-5zM7 9v1.5H5.5v2H7V14h2v-1.5h1.5v-2H9V9zm9.5 1a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm2.5 2a1 1 0 1 0 0 2 1 1 0 0 0 0-2z"/></svg>"##;
const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M2.5 7.5l4.7 4.3L12 4l4.8 7.8 4.7-4.3-1.9 11H4.4z"/></svg>"##;

fn handles() -> &'static [Handle; 5] {
    static CELL: OnceLock<[Handle; 5]> = OnceLock::new();
    CELL.get_or_init(|| {
        [DESKTOP, MOBILE, WEB, GAME, CROWN].map(|s| Handle::from_memory(s.as_bytes().to_vec()))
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
