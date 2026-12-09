use iced::{Color, Font, font::Weight, widget::{Text, text}};

#[cfg(bundled_noto_sans)]
pub const FONT_REGULAR: Font = Font::with_name("Noto Sans");
#[cfg(not(bundled_noto_sans))]
pub const FONT_REGULAR: Font = Font::DEFAULT;

pub const FONT_MEDIUM: Font = Font { weight: Weight::Medium, ..FONT_REGULAR };
pub const FONT_SEMIBOLD: Font = Font { weight: Weight::Semibold, ..FONT_REGULAR };
pub const FONT_BOLD: Font = Font { weight: Weight::Bold, ..FONT_REGULAR };

#[cfg(bundled_jetbrains_mono)]
pub const FONT_MONO: Font = Font::with_name("JetBrains Mono");
#[cfg(not(bundled_jetbrains_mono))]
pub const FONT_MONO: Font = Font::MONOSPACE;

pub const MESSAGE_SIZE: f32 = 15.0;
pub const MESSAGE_LINE_HEIGHT: f32 = 1.375;

fn styled<'a>(value: impl text::IntoFragment<'a>, scale: f32, size: f32, line: f32, font: Font, color: Color) -> Text<'a> {
    text(value).size(size * scale).font(font).line_height(line).color(color)
}

pub fn section_header<'a>(value: impl AsRef<str>, scale: f32, color: Color) -> Text<'a> {
    styled(value.as_ref().to_uppercase(), scale, 12.0, 1.33, FONT_BOLD, color)
}

pub fn channel_item<'a>(value: impl text::IntoFragment<'a>, scale: f32, color: Color) -> Text<'a> {
    styled(value, scale, 15.0, 1.25, FONT_MEDIUM, color)
}

pub fn username_header<'a>(value: impl text::IntoFragment<'a>, scale: f32, color: Color) -> Text<'a> {
    styled(value, scale, 16.0, MESSAGE_LINE_HEIGHT, FONT_SEMIBOLD, color)
}

pub fn message_body<'a>(value: impl text::IntoFragment<'a>, scale: f32, color: Color) -> Text<'a> {
    styled(value, scale, MESSAGE_SIZE, MESSAGE_LINE_HEIGHT, FONT_REGULAR, color)
}

pub fn subtext_muted<'a>(value: impl text::IntoFragment<'a>, scale: f32, color: Color) -> Text<'a> {
    styled(value, scale, 12.0, 1.33, FONT_MEDIUM, color)
}
