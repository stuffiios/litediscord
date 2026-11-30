use super::*;

fn begins_group(previous: Option<&Message>, message: &Message) -> bool {
    let Some(previous) = previous else { return true };
    if previous.kind == 3 || previous.kind == 7 || message.kind == 3 || message.kind == 7
        || message.kind == 19 || message.referenced_message.is_some() || previous.author.id != message.author.id
    {
        return true;
    }
    let (Some(before), Some(after)) = (previous.local_time(), message.local_time()) else {
        return true;
    };
    let elapsed = (after - before).num_milliseconds();
    !(0..420_000).contains(&elapsed)
}

impl App {
    fn conversation_heading(&self, channel: &Channel) -> Element<'_, Msg> {
        let p = self.palette;
        let label = typography::username_header(channel.label(), ts(1.0), p.text_header)
            .wrapping(iced::widget::text::Wrapping::None);
        let icon = if channel.is_dm() { icons::Icon::Message } else { icons::Icon::Channel };
        let mut heading = iced::widget::row![icons::icon(icon, 17.0, p.text_muted)].spacing(7).align_y(Alignment::Center);
        if channel.is_dm() && channel.recipients.len() == 1 {
            let user = &channel.recipients[0];
            let status = self.presence.get(&user.id).map_or("offline", |info| info.status.as_str());
            let user = iced::widget::row![self.status_avatar(user, 24.0, status, p.bg_primary), label]
                .spacing(7).align_y(Alignment::Center);
            heading = heading.push(button(user).padding(0)
                .on_press(Msg::OpenProfile(channel.recipients[0].clone()))
                .style(self.sidebar_button_style(false, p.text_header)));
        } else {
            heading = heading.push(label);
        }
        container(heading).max_width(280).clip(true).into()
    }

    fn history_search_field<'a>(&self, value: &'a str, placeholder: &'static str) -> iced::widget::TextInput<'a, Msg> {
        let p = self.palette;
        text_input(placeholder, value).id(iced::widget::Id::new("chat-search"))
            .on_input(Msg::MessageSearchChanged).padding([4, 7]).size(ts(13.0))
            .style(input_style(Palette { input_bg: p.bg_tertiary, ..p }))
    }

    pub(super) fn chat_column(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let Some(ch) = self.active_channel() else {
            let notice = typography::message_body(
                self.chat_error.as_deref().unwrap_or("Select a channel to start chatting"), ts(1.0), p.text_muted,
            );
            return container(iced::widget::column![
                workspace_header(text("Conversations").size(ts(16.0)).font(semibold()).color(p.text_header), p.bg_primary, p.border_subtle),
                container(notice).center(Length::Fill),
            ]).width(Length::Fill).height(Length::Fill).style(bg(p.bg_primary)).into();
        };

        let title = if ch.is_dm() {
            format!("@ {}", ch.label())
        } else {
            format!("# {}", ch.label())
        };
        let in_guild = matches!(self.section, Section::Guild(_)) && !ch.is_dm();
        let mut head_row = iced::widget::Row::new()
            .spacing(8)
            .width(Length::Fill)
            .align_y(Alignment::Center);
        head_row = head_row.push(self.conversation_heading(ch));
        if let Some(topic) = ch.topic.as_deref().filter(|t| !t.trim().is_empty() && in_guild) {
            head_row = head_row.push(
                container(Space::new())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fixed(22.0))
                    .style(bg(p.bg_modifier_selected)),
            );
            head_row = head_row.push(
                container(
                    text(topic.replace('\n', " "))
                        .size(ts(14.0))
                        .color(p.text_muted)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            );
            head_row = head_row.spacing(12);
        } else {
            head_row = head_row.push(Space::new().width(Length::Fill));
        }
        if in_guild {
            let room = self.room_for_right_panel();
            let on = self.show_members && room;
            head_row = head_row.push(
                button(icons::icon(icons::Icon::Person, 20.0, if on { p.text_header } else { p.text_muted }))
                    .padding(4)
                    .on_press_maybe(room.then_some(Msg::ToggleMembers))
                    .style(move |_, st| button::Style {
                        background: matches!(st, button::Status::Hovered)
                            .then(|| Background::Color(p.bg_modifier_hover)),
                        border: border::rounded(4),
                        ..Default::default()
                    }),
            );
        }
        if ch.is_dm() {
            if !self.voice.as_ref().is_some_and(|call| call.channel.id == ch.id) {
                head_row = head_row.push(self.chat_header_action(
                    icons::Icon::Phone, "Join voice", false,
                    self.gw.is_some().then(|| Msg::JoinVoice(ch.clone())),
                ));
                if !ch.id.is_empty() && ch.id.bytes().all(|byte| byte.is_ascii_digit()) {
                    head_row = head_row.push(self.chat_header_action(
                        icons::Icon::Link, "Open in Discord", false,
                        Some(Msg::OpenLink(format!("https://discord.com/channels/@me/{}", ch.id))),
                    ));
                }
            }
            if ch.recipients.len() == 1 {
                let profile_open = self.profile.as_ref().is_some_and(|profile| profile.in_sidebar);
                head_row = head_row.push(self.chat_header_action(
                    icons::Icon::Person, if profile_open { "Close profile" } else { "View profile" },
                    profile_open, Some(Msg::ToggleDmProfile),
                ));
            }
        }
        let pins_open = self.pins.is_some();
        head_row = head_row.push(self.chat_header_action(
            icons::Icon::Pin, if pins_open { "Close pins" } else { "Pinned messages" }, pins_open,
            self.api.is_some().then_some(Msg::TogglePins),
        ));
        let search_open = self.message_search.is_some();
        if ch.is_dm() {
            if let Some(query) = &self.message_search {
                head_row = head_row.push(container(self.history_search_field(query, "Search messages"))
                    .width(144));
            } else {
                head_row = head_row.push(
                    button(iced::widget::row![icons::icon(icons::Icon::Search, 15.0, p.text_muted),
                        text("Search").size(ts(12.0)).color(p.text_muted)].spacing(6).align_y(Alignment::Center))
                        .width(110).padding([5, 8]).on_press(Msg::OpenMessageSearch)
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(p.bg_tertiary)),
                            border: border::rounded(5),
                            ..Default::default()
                        }),
                );
            }
        }
        if !ch.is_dm() || search_open {
            head_row = head_row.push(self.chat_header_action(
                if search_open { icons::Icon::Close } else { icons::Icon::Search },
                if search_open { "Close search" } else { "Search messages" },
                search_open, Some(Msg::ToggleMessageSearch),
            ));
        }
        let header = workspace_header(head_row, p.bg_primary, p.border_subtle);

        let needle = self.message_search.as_deref().unwrap_or("").trim().to_lowercase();
        let filtering = !needle.is_empty();
        let body: Element<'_, Msg> = match self.messages.get(&ch.id) {
            Some(list) => {
                let mut col = Column::new().spacing(1).padding([8, 14]);

                if !filtering && self.exhausted.contains(&ch.id) {
                    col = col.push(
                        iced::widget::column![
                            text(format!("Welcome to {title}!"))
                                .size(ts(26.0))
                                .font(bold())
                                .color(p.text_header),
                            text("This is the beginning of the conversation.")
                                .size(ts(14.0))
                                .color(p.text_muted),
                        ]
                        .spacing(6)
                        .padding([24, 0]),
                    );
                } else if self.loading_older.contains(&ch.id) {
                    col = col.push(
                        container(text("Loading older messages...").size(ts(13.0)).color(p.text_muted))
                            .center_x(Length::Fill)
                            .padding(8),
                    );
                }

                let now = Local::now();
                let mut prev: Option<&Message> = None;
                for m in list {
                    if filtering && !message_matches(m, &needle) {
                        continue;
                    }
                    let time = m.local_time();
                    let day_changed = match (prev.and_then(|p| p.local_time()), time) {
                        (Some(a), Some(b)) => a.date_naive() != b.date_naive(),
                        (None, Some(_)) => true,
                        _ => false,
                    };
                    if day_changed {
                        if let Some(t) = &time {
                            col = col.push(day_divider(p, &model::day_label(t)));
                        }
                    }
                    let group_start = filtering || day_changed || begins_group(prev, m);
                    col = col.push(self.message_view(m, group_start, &now));
                    prev = Some(m);
                }
                if filtering && prev.is_none() {
                    col = col.push(text("No matches in loaded history.").size(ts(14.0)).color(p.text_muted));
                }
                let history = scrollable(col).height(Length::Fill).width(Length::Fill);
                if filtering {
                    history.into()
                } else {
                    history.anchor_bottom().on_scroll(Msg::Scrolled).into()
                }
            }
            None => container(text("Loading messages...").color(p.text_muted))
                .center(Length::Fill)
                .into(),
        };

        let placeholder = format!("Message {title}");
        let plus = button(icons::icon(icons::Icon::Plus, 20.0, p.text_muted))
            .padding([0, 10])
            .on_press_maybe(self.editing.is_none().then_some(Msg::PickFiles))
            .style(|_, _| button::Style::default());
        let draft_text = self.input.text();
        let candidates = composer_mention(&self.input)
            .map(|(_, _, _, query)| self.mention_candidates(ch, &query))
            .unwrap_or_default();
        let selected_index = self.composer_mentions.selected(candidates.len());
        let selected_user = selected_index.map(|index| candidates[index].0.id.clone());
        #[cfg(windows)]
        let can_paste_media = self.editing.is_none();
        let field = text_editor(&self.input)
            .id(iced::widget::Id::new("chat-composer"))
            .placeholder(placeholder)
            .on_action(Msg::ComposerAction)
            .key_binding(move |press| {
                use iced::keyboard::{Key, key::Named};
                #[cfg(windows)]
                if can_paste_media
                    && ((press.modifiers.command() && matches!(&press.key, Key::Character(key) if key.eq_ignore_ascii_case("v")))
                        || (press.modifiers.shift() && matches!(&press.key, Key::Named(Named::Insert))))
                    && clipboard_media::has_media()
                {
                    return Some(text_editor::Binding::Custom(Msg::PasteMedia));
                }
                if press.modifiers.is_empty() {
                    let message = match (&press.key, &selected_user) {
                        (Key::Named(Named::ArrowUp), Some(_)) => Some(Msg::MoveComposerMention(-1)),
                        (Key::Named(Named::ArrowDown), Some(_)) => Some(Msg::MoveComposerMention(1)),
                        (Key::Named(Named::Tab | Named::Enter), Some(id)) => {
                            Some(Msg::InsertUserMention(id.clone()))
                        }
                        (Key::Named(Named::Escape), Some(_)) => return None,
                        (Key::Named(Named::Enter), None) => Some(Msg::Send),
                        _ => None,
                    };
                    if let Some(message) = message {
                        return Some(text_editor::Binding::Custom(message));
                    }
                }
                text_editor::Binding::from_key_press(press)
            })
            .min_height(32.0)
            .max_height(160.0)
            .padding([8, 2])
            .size(ts(CHAT_TEXT_SIZE))
            .line_height(iced::widget::text::LineHeight::Relative(CHAT_LINE_HEIGHT))
            .style(move |_, _| text_editor::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                placeholder: p.text_muted,
                value: p.text_normal,
                selection: Color { a: 0.4, ..p.brand_blurple },
            });
        let pending = self.pending_sends.get(&ch.id);
        let failed = self.failed_sends.get(&ch.id);
        let can_send = self.api.is_some()
            && (self.editing.is_some() || (pending.is_none() && failed.is_none()))
            && (!draft_text.trim().is_empty()
                || (!self.staged.is_empty() && self.editing.is_none()));
        let send = button(
            text(if self.editing.is_some() { "Save" } else { "Send" })
                .size(ts(13.0))
                .font(bold()),
        )
        .padding([7, 12])
        .on_press_maybe(can_send.then_some(Msg::Send))
        .style(move |_, status| {
            if matches!(status, button::Status::Disabled) {
                button::Style {
                    text_color: p.text_muted,
                    ..Default::default()
                }
            } else {
                solid_button(p.brand_blurple, status)
            }
        });
        let emoji_button = button(icons::icon(icons::Icon::Smile, 20.0, p.text_muted))
            .padding(6)
            .on_press(Msg::Context(Menu::ComposerEmoji))
            .style(self.sidebar_button_style(false, p.text_normal));
        let mut composer = Column::new();
        if !self.staged.is_empty() {
            let mut chips = iced::widget::Row::new().spacing(8);
            for (i, attachment) in self.staged.iter().enumerate() {
                let name = attachment.name();
                chips = chips.push(
                    container(
                        iced::widget::row![
                            text(name.chars().take(28).collect::<String>())
                                .size(ts(13.0))
                                .color(p.text_normal),
                            button(icons::icon(icons::Icon::Close, 12.0, p.text_muted))
                                .padding(2)
                                .on_press(Msg::RemoveStaged(i))
                                .style(|_, _| button::Style::default()),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.bg_tertiary)),
                        border: border::rounded(6),
                        ..Default::default()
                    }),
                );
            }
            composer = composer.push(
                container(chips.wrap())
                .padding([8, 12])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary_alt)),
                    border: border::rounded(iced::border::Radius::default().top(8)),
                    ..Default::default()
                }),
            );
        } else {
            composer = composer.push(Space::new());
        }
        composer = composer.push(
            container(iced::widget::row![plus, field, emoji_button, send].spacing(8).align_y(Alignment::Center))
                .padding([4, 7])
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.input_bg)),
                    border: Border {
                        color: p.bg_modifier_selected,
                        width: 1.0,
                        radius: if self.staged.is_empty() {
                            8.0.into()
                        } else {
                            iced::border::Radius::default().bottom(8)
                        },
                    },
                    ..Default::default()
                }),
        );
        let input = container(composer).padding([0, 16]);

        let typing_line = self.typing_text(&ch.id);

        let mut col = Column::new().push(header);
        if ch.is_dm() && self.voice.as_ref().is_some_and(|call| call.channel.id == ch.id) {
            if self.call_expanded {
                return col.push(self.call_stage(ch, true)).width(Length::Fill)
                    .height(Length::Fill).into();
            }
            col = col.push(self.call_stage(ch, false));
        }
        if let Some(query) = &self.message_search {
            let mut controls = iced::widget::row![].spacing(8).align_y(Alignment::Center);
            if !ch.is_dm() {
                controls = controls.push(self.history_search_field(query, "Search loaded history by text or author"));
            }
            let has_history = self.messages.get(&ch.id).is_some_and(|list| !list.is_empty());
            if self.api.is_some() && has_history && !self.exhausted.contains(&ch.id) {
                let loading = self.loading_older.contains(&ch.id);
                controls = controls.push(
                    button(text(if loading { "Loading…" } else { "Load older" }).size(ts(13.0)))
                        .padding(8)
                        .on_press_maybe((!loading).then_some(Msg::LoadMoreSearchHistory))
                        .style(self.sidebar_button_style(false, p.text_normal)),
                );
            }
            if !ch.is_dm() || (self.api.is_some() && has_history && !self.exhausted.contains(&ch.id)) {
                col = col.push(container(controls).padding([4, 16]));
            }
        }
        if let Some(pins) = &self.pins {
            col = col.push(self.pins_panel(ch, pins));
        }
        col = col.push(body);
        if let Some(pending) = pending {
            let label = if pending.draft.staged.is_empty() { "Sending…" } else { "Uploading…" };
            col = col.push(container(text(label).size(ts(13.0)).color(p.text_muted)).padding([4, 16]));
        }
        if let Some(failed) = failed {
            col = col.push(self.failed_send_panel(failed));
        }
        if let Some(e) = &self.chat_error {
            col = col.push(container(text(e.clone()).size(ts(13.0)).color(p.status_dnd)).padding([4, 16]));
        }
        if let Some((_, name)) = &self.reply_to {
            col = col.push(self.input_bar(format!("Replying to {name}"), Msg::CancelReply));
        }
        if self.editing.is_some() {
            col = col.push(self.input_bar("Editing message".into(), Msg::CancelEdit));
        }
        if let Some(selected) = selected_index {
            let mut suggestions = Column::new().spacing(2);
            for (index, (user, label)) in candidates.into_iter().enumerate() {
                let name = if label == user.username.as_str() {
                    format!("@{}", user.username)
                } else {
                    format!("{label}  ·  @{}", user.username)
                };
                suggestions = suggestions.push(
                    button(text(name).size(ts(13.0)).color(p.text_normal))
                        .width(Length::Fill)
                        .padding([5, 8])
                        .on_press(Msg::InsertUserMention(user.id.clone()))
                        .style(self.sidebar_button_style(index == selected, p.text_normal)),
                );
            }
            col = col.push(
                container(
                    container(suggestions)
                        .width(Length::Fill)
                        .padding(4)
                        .style(bg(p.bg_secondary_alt)),
                )
                .padding([4, 16]),
            );
        }
        let typing = container(text(typing_line).size(ts(12.0)).color(p.text_muted))
            .padding([2, 16]).height(Length::Fixed(24.0));

        // Keep the editor at a stable tree position as send notices and reply bars change.
        container(iced::widget::column![col.height(Length::Fill), input, typing])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(bg(p.bg_primary))
            .into()
    }

    fn message_view<'a>(
        &'a self,
        m: &'a Message,
        group_start: bool,
        now: &chrono::DateTime<Local>,
    ) -> Element<'a, Msg> {
        let p = self.palette;
        let is_dm = self.active_channel().is_some_and(Channel::is_dm);
        let avatar_size = if is_dm { 40.0 } else { MESSAGE_AVATAR_SIZE };
        let gap = if is_dm { 16.0 } else { MESSAGE_GAP };
        let hovered = self.hover_msg.as_deref() == Some(m.id.as_str());
        let tint = m.deleted;
        let mentions_me = m.mentions.iter().any(|user| self.is_me(&user.id));
        let surface = if tint {
            Color { a: 0.12, ..p.status_dnd }
        } else if mentions_me {
            Color { a: 0.14, ..p.brand_blurple }
        } else if hovered {
            Color { a: 0.06, ..p.text_normal }
        } else {
            Color::TRANSPARENT
        };
        let mix = |top: f32, base: f32| top * surface.a + base * (1.0 - surface.a);
        let row_color = Color::from_rgb(
            mix(surface.r, p.bg_primary.r), mix(surface.g, p.bg_primary.g), mix(surface.b, p.bg_primary.b),
        );
        if m.kind == 7 {
            return self.join_row(m, now);
        }
        if m.kind == 3 {
            let time = m.local_time().map(|time| model::clock(&time, self.on("clock24"))).unwrap_or_default();
            return iced::widget::row![
                container(icons::icon(icons::Icon::Phone, 16.0, p.status_online)).width(32),
                text(format!("{} started a call", m.author.display())).size(ts(CHAT_TEXT_SIZE)).color(p.text_muted),
                text(time).size(ts(11.0)).color(p.text_muted),
            ].spacing(7).align_y(Alignment::Center).padding([4, 0]).into();
        }
        let embedded_images: HashSet<_> = m.embeds.iter()
            .filter(|embed| embed.kind == "image")
            .filter_map(|embed| {
                let image = embed.image.as_ref().or(embed.thumbnail.as_ref())?;
                (!m.previews_suppressed() && image.trusted_url().is_some_and(|url| self.media.contains_key(url)))
                    .then(|| embed.url.as_deref().unwrap_or(&image.url).split('?').next().unwrap_or(""))
            })
            .collect();
        let mut direct_images = Vec::new();
        let mut content_lines = Vec::new();
        for line in m.content.lines() {
            let value = line.trim();
            if model::discord_image_link(value) && !m.previews_suppressed() {
                if embedded_images.contains(value.split('?').next().unwrap_or("")) {
                    continue;
                }
                if self.media.contains_key(value) {
                    direct_images.push(value);
                    continue;
                }
            }
            content_lines.push(line);
        }

        let content = markdown::resolve_tokens(
            &content_lines.join("\n"),
            |id| self.message_user_name(m, id),
            |id| {
                self.channels
                    .values()
                    .flatten()
                    .find(|c| c.id == id)
                    .and_then(|c| c.name.clone())
            },
        );

        let mut body = Column::new().spacing(1).width(Length::Fill);

        if group_start {
            let use_24h = self.on("clock24");
            let timestamp: Element<'a, Msg> = if let Some(time) = m.local_time() {
                let shown = if is_dm { model::group_stamp(&time, now, use_24h) } else { model::clock(&time, use_24h) };
                let short = text(shown).size(ts(if is_dm { 12.0 } else { 11.0 })).color(p.text_muted);
                let full = format!("{} · {}", model::day_label(&time), model::clock(&time, use_24h));
                iced::widget::tooltip(
                    short,
                    container(text(full).size(ts(12.0)).color(p.text_normal)).padding([5, 8]).style(bg(p.bg_secondary_alt)),
                    iced::widget::tooltip::Position::Top,
                )
                .into()
            } else {
                Space::new().into()
            };
            let mut head = iced::widget::row![
                mouse_area(
                    typography::username_header(m.author.display().to_owned(), ts(1.0), p.text_header)
                )
                .on_press(Msg::OpenProfile(m.author.clone()))
                .interaction(iced::mouse::Interaction::Pointer),
                timestamp,
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if self.on("show_me_your_name") && m.author.display() != m.author.username {
                head = head.push(
                    text(format!("({})", m.author.username))
                        .size(ts(11.0))
                        .color(p.text_muted),
                );
            }
            if self.on("force_owner_crown") {
                let is_owner = match &self.section {
                    Section::Guild(g) => self.owners.get(g).is_some_and(|o| *o == m.author.id),
                    Section::Home => false,
                };
                if is_owner {
                    head = head.push(icons::icon(
                        icons::Icon::Crown,
                        19.0,
                        Color::from_rgb8(250, 166, 26),
                    ));
                }
            }
            if self.on("platform_indicators") {
                if let Some(ic) = self.platform_icons(&m.author.id) {
                    head = head.push(ic);
                }
            }
            if m.deleted {
                head = head.push(text("(deleted)").size(ts(11.0)).color(p.status_dnd));
            }
            body = body.push(head);
        }

        let large_emoji = if m.attachments.is_empty() && m.embeds.is_empty() {
            emoji::standalone(&content)
        } else {
            None
        };
        if let Some(emoji) = large_emoji {
            let mut icons = iced::widget::row![].spacing(5);
            for glyph in emoji {
                icons = icons.push(self.emoji_el(&glyph, ts(LARGE_EMOJI_SIZE)));
            }
            body = body.push(icons);
        } else if let Some(emojis) = (m.attachments.is_empty() && m.embeds.is_empty())
            .then(|| markdown::standalone_custom_emojis(&content)).flatten()
        {
            let icons = emojis.iter().fold(iced::widget::row![].spacing(5), |icons, emoji| {
                icons.push(self.custom_emoji(&emoji.id, &emoji.name, ts(LARGE_EMOJI_SIZE)))
            });
            body = body.push(icons);
        } else {
            for block in markdown::parse(&content) {
                match block {
                    Block::Text(spans) => {
                        if !spans.is_empty() {
                            body = body.push(self.rich(&spans, ts(CHAT_TEXT_SIZE)));
                        }
                    }
                    Block::Blank | Block::Spacer => {
                        body = body.push(Space::new().height(Length::Fixed(ts(CHAT_TEXT_SIZE) * CHAT_LINE_HEIGHT)));
                    }
                    Block::Heading(level, mut spans) => {
                        for sp in &mut spans {
                            sp.style.bold = true;
                        }
                        let size = match level {
                            1 => 28.0,
                            2 => 22.0,
                            _ => 18.0,
                        };
                        body = body.push(
                            container(self.rich_colored(&spans, ts(size), Some(p.text_header)))
                                .padding(iced::Padding::ZERO.top(6.0).bottom(2.0)),
                        );
                    }
                    Block::Subtext(spans) => {
                        body = body.push(self.rich_colored(&spans, ts(12.0), Some(p.text_muted)));
                    }
                    Block::Bullet(level, spans) => {
                        body = body.push(
                            iced::widget::row![
                                Space::new().width(Length::Fixed(8.0 + 18.0 * level as f32)),
                                icons::icon(icons::Icon::Bullet, if level % 2 == 0 { 13.0 } else { 9.0 }, p.text_muted),
                                self.rich(&spans, ts(CHAT_TEXT_SIZE)),
                            ]
                            .spacing(8),
                        );
                    }
                    Block::Quote(spans) => {
                        // The bar is an overlay so it takes the quote's height.
                        body = body.push(iced::widget::stack![
                            container(self.rich(&spans, ts(CHAT_TEXT_SIZE)))
                                .padding(iced::Padding::ZERO.left(14.0)),
                            container(Space::new())
                                .width(Length::Fixed(4.0))
                                .height(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(Color { a: 0.6, ..p.text_muted })),
                                    border: border::rounded(2),
                                    ..Default::default()
                                }),
                        ]);
                    }
                    Block::Code(code) => {
                        body = body.push(
                            container(text(code).font(FONT_MONO).size(ts(13.0)).color(p.text_normal))
                                .padding(8)
                                .width(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(p.bg_secondary_alt)),
                                    border: Border {
                                        color: p.bg_tertiary,
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                }),
                        );
                    }
                }
            }
        }
        if m.edited_timestamp.is_some() && !m.content.is_empty() {
            body = body.push(text("(edited)").size(ts(10.0)).color(p.text_muted));
        }

        for a in &m.attachments {
            if a.is_image() {
                let (w, h) = a.display_size();
                match self.media.get(&a.thumb_url()) {
                    Some(handle) => {
                        body = body.push(
                            iced::widget::mouse_area(
                                image(handle.clone())
                                    .width(Length::Fixed(w))
                                    .height(Length::Fixed(h))
                                    .border_radius(6.0),
                            )
                            .interaction(iced::mouse::Interaction::Pointer)
                            .on_press(Msg::ViewImage(a.url.clone(), a.filename.clone())),
                        );
                    }
                    None => {
                        let ph = h.min(120.0);
                        body = body.push(
                            container(
                                text(format!("Loading {}...", a.filename))
                                    .size(ts(12.0))
                                    .color(p.text_muted),
                            )
                            .width(Length::Fixed(w))
                            .height(Length::Fixed(ph))
                            .center_y(Length::Fixed(ph))
                            .padding(8)
                            .style(bg(p.bg_secondary_alt)),
                        );
                    }
                }
            } else {
                body = body.push(
                    button(text(a.filename.clone()).size(ts(14.0)).color(p.text_link))
                        .padding([8, 12])
                        .on_press(Msg::OpenLink(a.url.clone()))
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(p.bg_secondary)),
                            text_color: p.text_link,
                            border: Border {
                                color: p.bg_tertiary,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }),
                );
            }
        }

        if !m.previews_suppressed() {
            for url in direct_images {
                if let Some(preview) = self.inline_preview(url, 400.0, 240.0) {
                    body = body.push(preview);
                }
            }
            let mut cards = Column::new().spacing(7);
            let mut has_cards = false;
            for (index, embed) in m.embeds.iter().take(10).enumerate() {
                if let Some(card) = self.embed_card(embed, m, index, now) {
                    cards = cards.push(card);
                    has_cards = true;
                }
            }
            if has_cards {
                body = body.push(container(cards).padding(iced::Padding::ZERO.top(4.0)));
            }
        }

        if !m.reactions.is_empty() {
            let mut chips = iced::widget::row![].spacing(4);
            for reaction in &m.reactions {
                let label = reaction.emoji.name.as_deref().unwrap_or("?");
                let face: Element<'a, Msg> = if reaction.emoji.id.is_none() {
                    self.emoji_el(label, ts(20.0))
                } else if let Some(handle) = reaction_image_url(&reaction.emoji)
                    .and_then(|url| self.images.get(&url))
                {
                    image(handle.clone())
                        .width(Length::Fixed(ts(16.0)))
                        .height(Length::Fixed(ts(16.0)))
                        .into()
                } else {
                    text(format!(":{label}:")).size(ts(12.0)).color(p.text_normal).into()
                };
                let mine = reaction.me;
                chips = chips.push(
                    button(
                        iced::widget::row![
                            face,
                            text(reaction.count.to_string()).size(ts(12.0))
                                .color(if mine { p.text_header } else { p.text_muted }),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([3, 7])
                    .on_press(Msg::React(
                        m.channel_id.clone(), m.id.clone(), reaction.emoji.clone(), !mine,
                    ))
                    .style(move |_, state| {
                        let hovered = matches!(state, button::Status::Hovered | button::Status::Pressed);
                        let background = match (mine, hovered) {
                            (true, true) => Color { a: 0.30, ..p.brand_blurple },
                            (true, false) => Color { a: 0.19, ..p.brand_blurple },
                            (false, true) => p.bg_modifier_selected,
                            (false, false) => p.input_bg,
                        };
                        button::Style {
                            background: Some(Background::Color(background)),
                            text_color: p.text_normal,
                            border: Border {
                                color: if mine { p.brand_blurple } else { p.bg_modifier_hover },
                                width: 1.0,
                                radius: 7.0.into(),
                            },
                            ..Default::default()
                        }
                    }),
                );
            }
            let add_reaction = button(icons::icon(icons::Icon::Smile, ts(16.0), p.text_muted))
                .padding([4, 7])
                .on_press(Msg::Context(Menu::Emoji(m.channel_id.clone(), m.id.clone())))
                .style(self.sidebar_button_style(false, p.text_normal));
            chips = chips.push(iced::widget::tooltip(
                add_reaction,
                container(text("Add reaction").size(ts(12.0)).color(p.text_normal))
                    .padding([5, 8])
                    .style(bg(p.bg_secondary_alt)),
                iced::widget::tooltip::Position::Top,
            ));
            body = body.push(container(chips.wrap()).padding([3, 0]));
        }

        let gutter: Element<'a, Msg> = if group_start {
            let face = if is_dm {
                let status = if self.is_me(&m.author.id) {
                    self.my_status.as_str()
                } else {
                    self.presence.get(&m.author.id).map_or("offline", |p| p.status.as_str())
                };
                self.status_avatar(&m.author, avatar_size, status, row_color)
            } else {
                self.avatar(&m.author, avatar_size)
            };
            mouse_area(face).on_press(Msg::OpenProfile(m.author.clone()))
                .interaction(iced::mouse::Interaction::Pointer).into()
        } else if is_dm && hovered {
            let timestamp = m.local_time().map(|stamp| model::clock(&stamp, true)).unwrap_or_default();
            container(text(timestamp).size(ts(11.0)).color(p.text_muted)
                .wrapping(iced::widget::text::Wrapping::None))
                .width(Length::Fixed(avatar_size)).align_x(Alignment::End).clip(true).into()
        } else {
            Space::new().width(Length::Fixed(avatar_size)).into()
        };

        let mut outer = Column::new();
        if group_start {
            if let Some(r) = &m.referenced_message {
                let who = r
                    .author
                    .as_ref()
                    .map(|u| u.display().to_string())
                    .unwrap_or_else(|| "Unknown".into());
                let mut preview: String = r.content.replace('\n', " ").chars().take(90).collect();
                if preview.is_empty() && !r.attachments.is_empty() {
                    preview = "Attachment".into();
                }
                let face: Element<'a, Msg> = match r.author.as_ref() {
                    Some(u) => self.avatar(u, 16.0),
                    None => Space::new().width(Length::Fixed(16.0)).into(),
                };
                let connector = container(
                    iced::widget::column![
                        container(Space::new())
                            .width(Length::Fixed(avatar_size / 2.0 + gap))
                            .height(1).style(bg(p.text_muted)),
                        container(Space::new()).width(1).height(7).style(bg(p.text_muted)),
                    ],
                )
                .width(Length::Fixed(avatar_size + gap))
                .align_x(iced::alignment::Horizontal::Right);
                outer = outer.push(
                    iced::widget::row![
                        connector,
                        face,
                        text(format!("@{who}")).size(ts(13.0)).font(bold()).color(p.text_muted),
                        container(text(preview).size(ts(13.0)).color(p.text_muted)
                            .wrapping(iced::widget::text::Wrapping::None)).width(Length::Fill).clip(true),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
        }
        let top_pad = if group_start { if is_dm { 15.0 } else { 9.0 } } else { 0.0 };
        outer = outer.push(iced::widget::row![gutter, body].spacing(gap));
        let inner = container(outer)
            .padding(iced::Padding::ZERO.top(top_pad))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(surface)),
                ..Default::default()
            });
        // The stack constrains overlays to the height of its base layer.
        // Reserve the same room before hover so single-line messages don't jump.
        let base = iced::widget::row![
            inner,
            Space::new().height(Length::Fixed(MESSAGE_ACTION_HEIGHT + 2.0 * MESSAGE_ACTION_INSET)),
        ];
        let shown: Element<'a, Msg> = if hovered {
            iced::widget::stack![
                base,
                container(self.hover_bar(m))
                    .width(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .padding(iced::Padding::ZERO.right(12.0))
            ]
            .into()
        } else {
            base.into()
        };
        mouse_area(shown)
            .on_enter(Msg::HoverMsg(m.id.clone(), true))
            .on_exit(Msg::HoverMsg(m.id.clone(), false))
            .on_right_press(Msg::Context(Menu::Message(m.channel_id.clone(), m.id.clone())))
            .into()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(timestamp: &str, author: &str, kind: u8) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": "1", "channel_id": "c", "type": kind,
            "timestamp": timestamp, "author": { "id": author, "username": "Test" }
        })).unwrap()
    }

    #[test]
    fn grouping_requires_the_same_author_and_a_forward_gap_below_seven_minutes() {
        let first = msg("2026-11-30T08:00:00Z", "1", 0);
        let near = msg("2026-11-30T08:06:59.999Z", "1", 0);
        let limit = msg("2026-11-30T08:07:00Z", "1", 0);
        let reply = msg("2026-11-30T08:01:00Z", "1", 19);
        let other = msg("2026-11-30T08:01:00Z", "2", 0);
        assert!(!begins_group(Some(&first), &near));
        assert!(begins_group(Some(&first), &limit));
        assert!(begins_group(Some(&limit), &near));
        assert!(begins_group(Some(&first), &reply));
        assert!(begins_group(Some(&first), &other));
    }
}
