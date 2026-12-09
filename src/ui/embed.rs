use super::*;

impl App {
    fn embed_image(&self, image: &model::EmbedImage, width: f32, height: f32) -> Option<Element<'_, Msg>> {
        let url = image.trusted_url()?;
        let (width, height) = image.display_size(width, height);
        self.inline_preview(url, width, height)
    }

    pub(super) fn message_user_name(&self, message: &Message, id: &str) -> Option<String> {
        let members = match &self.section {
            Section::Guild(guild) => self.member_lists.get(guild),
            Section::Home => None,
        };
        message.mentions.iter()
            .chain(self.me.iter())
            .chain(std::iter::once(&message.author))
            .find(|user| user.id == id)
            .map(|user| user.display().to_owned())
            .or_else(|| members.into_iter().flatten().flatten().find_map(|item| match item {
                ListItem::Member(member) if member.user.id == id =>
                    Some(member.nick.as_deref().unwrap_or_else(|| member.user.display()).to_owned()),
                _ => None,
            }))
            .or_else(|| self.messages.get(&message.channel_id).into_iter().flatten().rev()
                .find(|other| other.author.id == id).map(|other| other.author.display().to_owned()))
    }

    fn embed_rich(
        &self, spans: &[markdown::Span], key: &str, size: f32, color: Color,
    ) -> Element<'static, Msg> {
        if !spans.iter().any(|span| span.spoiler) {
            return self.rich_colored(spans, size, Some(color));
        }
        let p = self.palette;
        let mut line = iced::widget::Row::new().align_y(Alignment::Center);
        let mut start = 0;
        for (index, span) in spans.iter().enumerate().filter(|(_, span)| span.spoiler) {
            if start < index {
                line = line.push(self.rich_colored(&spans[start..index], size, Some(color)));
            }
            let key = format!("{key}/{index}/{}", span.text);
            let revealed = self.revealed_embed_spoilers.contains(&key);
            let label = if revealed { span.text.clone() } else { "Reveal spoiler".into() };
            line = line.push(
                button(text(label).size(size).color(p.text_normal))
                    .padding([1, 5])
                    .on_press_maybe((!revealed).then_some(Msg::RevealEmbedSpoiler(key)))
                    .style(move |_, status| button::Style {
                        background: Some(Background::Color(if revealed || matches!(status, button::Status::Hovered) {
                            p.bg_modifier_selected
                        } else {
                            p.bg_tertiary
                        })),
                        border: border::rounded(4),
                        ..Default::default()
                    }),
            );
            start = index + 1;
        }
        if start < spans.len() {
            line = line.push(self.rich_colored(&spans[start..], size, Some(color)));
        }
        line.wrap().into()
    }

    fn embed_markdown(&self, content: &str, message: &Message, key: &str) -> Element<'static, Msg> {
        let p = self.palette;
        let content = markdown::resolve_tokens(
            content,
            |id| self.message_user_name(message, id),
            |id| self.channels.values().flatten().find(|channel| channel.id == id)
                .and_then(|channel| channel.name.clone()),
        );
        let mut lines = Column::new().spacing(3).width(Length::Fill);
        for (index, block) in markdown::parse(&content).into_iter().enumerate() {
            let size = ts(14.0);
            let key = format!("{key}/{index}");
            lines = lines.push(match block {
                Block::Text(spans) => self.embed_rich(&spans, &key, size, p.text_normal),
                Block::Blank | Block::Spacer => Space::new()
                    .height(Length::Fixed(size * CHAT_LINE_HEIGHT)).into(),
                Block::Heading(_, spans) => self.embed_rich(&spans, &key, ts(16.0), p.text_header),
                Block::Subtext(spans) => self.embed_rich(&spans, &key, ts(12.0), p.text_muted),
                Block::Bullet(_, spans) => iced::widget::row![
                    icons::icon(icons::Icon::Bullet, 12.0, p.text_muted), self.embed_rich(&spans, &key, size, p.text_normal)
                ].spacing(7).into(),
                Block::Quote(spans) => {
                    let quote = self.embed_rich(&spans, &key, size, p.text_muted);
                    iced::widget::stack![
                        container(quote).padding(iced::Padding::ZERO.left(12.0)),
                        container(Space::new()).width(3).height(Length::Fill).style(bg(p.text_muted)),
                    ].into()
                }
                Block::Code(code) => container(text(code).font(FONT_MONO).size(ts(13.0)).color(p.text_normal))
                    .padding(8).style(bg(p.input_bg)).into(),
            });
        }
        lines.into()
    }

    fn embed_label(&self, label: String, url: Option<&str>, size: f32) -> Element<'static, Msg> {
        let p = self.palette;
        let url = url.and_then(model::web_link).map(str::to_owned);
        let label = text(label).size(size).font(bold()).color(if url.is_some() { p.text_link } else { p.text_header });
        if let Some(url) = url {
            button(label).on_press(Msg::OpenLink(url)).padding(0)
                .style(|_, _| button::Style::default()).into()
        } else {
            label.into()
        }
    }

    fn embed_icon(&self, url: Option<&str>, size: f32) -> Option<Element<'static, Msg>> {
        let handle = self.media.get(url?)?.clone();
        Some(image(handle).width(Length::Fixed(size)).height(Length::Fixed(size))
            .content_fit(iced::ContentFit::Cover).border_radius(size / 2.0).into())
    }

    pub(super) fn embed_card(
        &self, embed: &model::Embed, message: &Message, index: usize, now: &chrono::DateTime<Local>,
    ) -> Option<Element<'_, Msg>> {
        let p = self.palette;
        if embed.kind == "image" && embed.title.is_none() && embed.description.is_none() {
            let image = embed.image.as_ref().or(embed.thumbnail.as_ref())?;
            return self.embed_image(image, 400.0, 300.0);
        }
        let key = format!("{}/{}/{index}", message.channel_id, message.id);
        let [author_icon, footer_icon] = embed.icons();
        let mut content = Column::new().spacing(8).width(Length::Fill);
        if let Some(author) = &embed.author {
            let mut author_row = iced::widget::Row::new().spacing(7).align_y(Alignment::Center);
            if let Some(icon) = self.embed_icon(author_icon, 24.0) {
                author_row = author_row.push(icon);
            }
            content = content.push(author_row.push(self.embed_label(
                author.name.chars().take(256).collect(), author.url.as_deref(), ts(14.0),
            )));
        }
        if let Some(title) = &embed.title {
            content = content.push(self.embed_label(
                title.chars().take(256).collect(), embed.url.as_deref(), ts(16.0),
            ));
        }
        if let Some(description) = &embed.description {
            let description: String = description.chars().take(4096).collect();
            content = content.push(self.embed_markdown(&description, message, &format!("{key}/description")));
        }
        let mut field_index = 0;
        for fields in embed.field_rows() {
            let mut group = iced::widget::Row::new().spacing(8);
            for field in fields {
                let name: String = field.name.chars().take(256).collect();
                let value: String = field.value.chars().take(1024).collect();
                let field_key = format!("{key}/field/{field_index}");
                field_index += 1;
                let title = self.embed_markdown(&format!("**{name}**"), message, &format!("{field_key}/name"));
                let value = if value.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{200b}').is_empty() {
                    Space::new().height(Length::Fixed(ts(14.0) * CHAT_LINE_HEIGHT)).into()
                } else {
                    self.embed_markdown(&value, message, &field_key)
                };
                group = group.push(iced::widget::column![title, value].spacing(3).width(Length::FillPortion(1)));
            }
            content = content.push(group);
        }

        let mut has_content = embed.author.is_some() || embed.title.is_some()
            || embed.description.is_some() || !embed.fields.is_empty();
        let mut header = iced::widget::row![content].spacing(12);
        if let Some(view) = embed.thumbnail.as_ref().and_then(|image| self.embed_image(image, 80.0, 80.0)) {
            has_content = true;
            header = header.push(view);
        }
        let mut card = Column::new().spacing(9);
        let available = load_f(&WIN_W) - RAIL_WIDTH - self.sidebar_width() - 120.0;
        let media_width = if self.profile.as_ref().is_some_and(|profile| profile.in_sidebar)
            && self.room_for_dm_profile()
        {
            available - super::profile::DOCKED_WIDTH
        } else if matches!(self.section, Section::Guild(_)) && self.show_members && self.room_for_right_panel() {
            available - self.right_w
        } else {
            available
        }.clamp(100.0, 462.0);
        if has_content {
            card = card.push(header);
        }
        if let Some(view) = embed.image.as_ref().and_then(|image| self.embed_image(image, media_width, 300.0)) {
            has_content = true;
            card = card.push(view);
        }
        let timestamp = embed.timestamp_label(now, self.on("clock24"));
        if embed.footer.is_some() || timestamp.is_some() {
            has_content = true;
            let mut footer = iced::widget::Row::new().spacing(6).align_y(Alignment::Center);
            if let Some(icon) = self.embed_icon(footer_icon, 20.0) {
                footer = footer.push(icon);
            }
            let mut label: String = embed.footer.iter().flat_map(|footer| footer.text.chars()).take(2048).collect();
            if let Some(timestamp) = timestamp {
                if !label.is_empty() {
                    label.push_str(" · ");
                }
                label.push_str(&timestamp);
            }
            card = card.push(footer.push(text(label).size(ts(12.0)).color(p.text_muted)));
        }
        if !has_content {
            return None;
        }
        let accent = embed.color.filter(|color| *color <= 0xff_ffff)
            .map(|color| Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8))
            .unwrap_or(p.bg_tertiary);
        let surface = container(card).padding([10, 15]).width(Length::Fill);
        let rule = container(Space::new()).width(Length::Fixed(4.0)).height(Length::Fill).style(bg(accent));
        Some(
            container(iced::widget::stack![surface, rule])
                .width(Length::Fill)
                .max_width(500.0)
                .clip(true)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary)),
                    border: Border { color: p.border_subtle, width: 1.0, radius: 6.0.into() },
                    ..Default::default()
                })
                .into(),
        )
    }

}
