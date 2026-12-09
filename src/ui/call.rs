use super::*;

const THEATER: Color = Color::from_rgb8(19, 24, 31);
const TILE: Color = Color::from_rgb8(32, 42, 53);
const INK: Color = Color::from_rgb8(233, 242, 246);
const CONNECTED: Color = Color::from_rgb8(71, 214, 154);

impl App {
    pub(super) fn call_is_visible(&self, call: &VoiceSession) -> bool {
        !self.settings_open && if let Some(guild) = &call.guild_id {
            self.server_call_stage && matches!(&self.section, Section::Guild(current) if current == guild)
        } else {
            self.active_channel().is_some_and(|channel| channel.id == call.channel.id)
        }
    }

    fn call_status(&self) -> &str {
        if !self.voice_status.is_empty() && !self.voice_ready {
            &self.voice_status
        } else if self.voice_joined {
            "Voice connected"
        } else {
            "Connecting to voice…"
        }
    }

    fn call_action(&self, icon: icons::Icon, label: &'static str, action: Msg, size: f32, fill: Color) -> Element<'_, Msg> {
        let control = button(container(icons::icon(icon, 19.0, INK)).center(Length::Fill))
            .on_press(action).width(Length::Fixed(size)).height(Length::Fixed(size))
            .padding(0).style(move |_, state| button::Style {
                background: Some(Background::Color(if matches!(state, button::Status::Hovered) {
                    Color::from_rgb(fill.r * 0.8, fill.g * 0.8, fill.b * 0.8)
                } else { fill })),
                border: border::rounded(15),
                ..Default::default()
            });
        iced::widget::tooltip(control, container(text(label).size(ts(12.0)).color(INK))
            .padding(6).style(bg(THEATER)), iced::widget::tooltip::Position::Top).into()
    }

    fn call_mic(&self, size: f32) -> Element<'_, Msg> {
        let (icon, label, fill) = if self.mic_muted {
            (icons::Icon::MicOff, "Unmute microphone", self.palette.status_dnd)
        } else {
            (icons::Icon::Mic, "Mute microphone", TILE)
        };
        self.call_action(icon, label, Msg::ToggleMute, size, fill)
    }

    fn call_button(&self, label: &'static str, action: Msg) -> Element<'_, Msg> {
        button(text(label).size(ts(12.0)).color(INK)).on_press(action)
            .padding([5, 9]).style(move |_, state| button::Style {
                background: Some(Background::Color(if matches!(state, button::Status::Hovered) {
                    Color::from_rgb8(45, 62, 76)
                } else { TILE })),
                border: border::rounded(6),
                ..Default::default()
            }).into()
    }

    pub(super) fn live_stream_badge(&self) -> Element<'_, Msg> {
        container(text("LIVE").size(ts(10.0)).font(bold()).color(Color::WHITE))
            .padding([2, 5])
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb8(166, 38, 59))),
                border: border::rounded(4),
                ..Default::default()
            })
            .into()
    }

    #[cfg(windows)]
    pub(super) fn stop_screen_preview(&mut self) {
        self.screen_preview = None;
        self.screen_preview_frame = None;
        self.screen_preview_error = None;
        self.screen_preview_generation = self.screen_preview_generation.wrapping_add(1);
    }

    fn participant_tile<'a>(&'a self, channel: &'a Channel, id: &str) -> Element<'a, Msg> {
        let local = self.is_me(id);
        let state = self.voice_users.get(id);
        let (user, avatar_url) = self.voice_identity(channel, id);
        let user = user.or_else(|| channel.recipients.iter().find(|user| user.id == id));
        let name = state.map(|state| state.name.as_str()).filter(|name| !name.is_empty())
            .or_else(|| user.map(User::display))
            .unwrap_or("Participant");
        let speaking = self.speaking.contains(id);
        let color = if speaking { CONNECTED } else { Color::TRANSPARENT };
        let avatar = user.map_or_else(
            || letter_avatar(id, &initials(name), 74.0),
            |user| self.avatar_with_image(user, 74.0, avatar_url.as_deref()),
        );
        let profile = voice_profile_user(user, id, name);
        let avatar = container(mouse_area(avatar).on_press(Msg::OpenMemberProfile(profile, avatar_url))).padding(3).style(move |_| container::Style {
            border: Border { color, width: 2.0, radius: 42.0.into() },
            ..Default::default()
        });
        let mut label = iced::widget::row![].spacing(6).align_y(Alignment::Center);
        if (local && self.mic_muted) || state.is_some_and(|state| state.muted) {
            label = label.push(icons::icon(icons::Icon::MicOff, 14.0, self.palette.status_dnd));
        }
        if (local && self.deafened) || state.is_some_and(|state| state.deafened) {
            label = label.push(icons::icon(icons::Icon::HeadsetOff, 14.0, self.palette.status_dnd));
        }
        let mut label = label.push(text(name.to_owned()).size(ts(13.0)).font(semibold()).color(INK));
        if state.is_some_and(|state| state.channel_id.as_deref() == Some(channel.id.as_str()) && state.streaming) {
            label = label.push(self.live_stream_badge());
        }
        container(iced::widget::column![
            container(avatar).center(Length::Fill),
            container(label).padding([4, 8]).style(bg(THEATER)),
        ].height(Length::Fill))
            .padding(8).width(Length::FillPortion(1)).height(170).style(move |_| container::Style {
                background: Some(Background::Color(TILE)),
                border: Border { color, width: 2.0, radius: 12.0.into() },
                ..Default::default()
            }).into()
    }

    pub(super) fn call_stage<'a>(&'a self, channel: &'a Channel, expanded: bool) -> Element<'a, Msg> {
        let mut ids: Vec<_> = self.voice_users.values()
            .filter(|state| state.channel_id.as_deref() == Some(channel.id.as_str()))
            .map(|state| state.user_id.as_str()).collect();
        ids.extend(self.call_roster.iter().flatten().map(String::as_str));
        ids.extend(self.me.iter().map(|user| user.id.as_str()));
        ids.sort_unstable();
        ids.dedup();
        if self.call_focus {
            ids.sort_by_key(|id| (!self.speaking.contains(*id), self.is_me(id)));
            ids.truncate(1);
        }
        let mut grid = Column::new().spacing(8);
        for pair in ids.chunks(2) {
            let mut row = iced::widget::Row::new().spacing(8);
            for id in pair {
                row = row.push(self.participant_tile(channel, id));
            }
            grid = grid.push(row);
        }
        let mut header = iced::widget::row![
            text(channel.label()).size(ts(16.0)).font(semibold()).color(INK),
            Space::new().width(Length::Fill),
            self.call_button(if self.call_focus { "Grid" } else { "Focus" }, Msg::ToggleCallFocus),
        ].spacing(8).align_y(Alignment::Center);
        if channel.is_dm() {
            header = header.push(self.call_button(if expanded { "Show chat" } else { "Expand" }, Msg::ToggleCallExpanded));
        }
        if !channel.is_dm() && self.active_channel().is_some() {
            header = header.push(self.call_button(
                if self.server_call_chat { "Hide text channel" } else { "Show text channel" },
                Msg::ToggleServerCallChat,
            ));
        }
        let (audio_icon, label) = if self.deafened { (icons::Icon::HeadsetOff, "Undeafen") }
            else { (icons::Icon::Headset, "Deafen") };
        let controls = iced::widget::row![
            self.call_mic(44.0),
            self.call_action(audio_icon, label, Msg::ToggleDeafen, 44.0,
                if self.deafened { self.palette.status_dnd } else { TILE }),
        ].spacing(10);
        #[cfg(windows)]
        let controls = if self.voice_joined {
            let title = if self.screen_preview.is_some() { "Stop local preview" } else { "Local preview" };
            let share = if self.screen_share.is_some() { "Stop sharing" } else { "Share primary screen" };
            let controls = if self.bot_session() {
                controls
            } else {
                controls.push(self.call_button(share, Msg::ToggleScreenShare))
            };
            if self.screen_share.is_none() {
                controls.push(self.call_button(title, Msg::ToggleScreenPreview))
            } else {
                controls
            }
        } else {
            controls
        };
        let controls = controls.push(self.call_action(
            icons::Icon::Hangup, "Disconnect", Msg::LeaveVoice, 44.0, self.palette.status_dnd,
        ));
        #[cfg(windows)]
        if let Some(error) = &self.screen_preview_error {
            grid = grid.push(text(error).size(ts(12.0)).color(INK));
        }
        #[cfg(windows)]
        if self.screen_preview.as_deref() == Some(channel.id.as_str()) {
            let preview: Element<'_, Msg> = match &self.screen_preview_frame {
                Some(frame) => image(frame.clone()).height(Length::Fixed(180.0)).into(),
                None => text("Starting screen capture…").size(ts(13.0)).color(INK).into(),
            };
            grid = Column::new().spacing(8)
                .push(text("Primary screen · Local preview only").size(ts(13.0)).color(INK))
                .push(preview)
                .push(grid);
        }
        let body = iced::widget::column![
            header,
            text(self.call_status()).size(ts(12.0)).color(if self.voice_joined { CONNECTED } else { INK }),
        ].spacing(8);
        #[cfg(windows)]
        let body = match (&self.screen_share, &self.screen_share_error) {
            (Some(share), _) => body.push(text(&share.status).size(ts(12.0)).color(INK)),
            (_, Some(error)) => body.push(text(error).size(ts(12.0)).color(self.palette.status_dnd)),
            _ => body,
        };
        container(body
            .push(scrollable(grid).height(Length::Fill))
            .push(container(controls).center_x(Length::Fill)))
            .padding(12).width(Length::Fill)
            .height(if expanded { Length::Fill } else { Length::Fixed(306.0) })
            .style(bg(THEATER)).into()
    }

    pub(super) fn mini_call(&self, call: &VoiceSession) -> Element<'_, Msg> {
        let speaker = self.voice_users.values()
            .filter(|state| state.channel_id.as_deref() == Some(call.channel.id.as_str()))
            .filter(|state| self.speaking.contains(&state.user_id))
            .min_by(|left, right| left.user_id.cmp(&right.user_id));
        let (participant, avatar_url) = speaker
            .map(|state| self.voice_identity(&call.channel, &state.user_id))
            .unwrap_or_default();
        let participant = participant.or_else(|| {
            speaker.and_then(|state| call.channel.recipients.iter().find(|user| user.id == state.user_id))
        }).or_else(|| call.channel.recipients.first()).or(self.me.as_ref());
        let avatar = participant.map_or_else(
            || letter_avatar(&call.channel.id, &initials(&call.channel.label()), 32.0),
            |user| {
                let preferred = speaker.filter(|state| state.user_id == user.id)
                    .and(avatar_url.as_deref());
                self.avatar_with_image(user, 32.0, preferred)
            },
        );
        let speaking = participant.is_some_and(|user| self.speaking.contains(&user.id));
        let face = container(avatar).padding(2).style(move |_| container::Style {
            border: Border { color: if speaking { CONNECTED } else { TILE }, width: 2.0, radius: 18.0.into() },
            ..Default::default()
        });
        let card = container(iced::widget::column![
            iced::widget::row![
                face,
                text(call.channel.label()).size(ts(13.0)).font(semibold()).color(INK).width(Length::Fill),
                self.call_action(icons::Icon::Close, "Hide preview", Msg::ToggleCallPreview, 27.0, TILE),
            ].spacing(6).align_y(Alignment::Center),
            text(self.call_status()).size(ts(12.0)).color(INK),
            iced::widget::row![
                self.call_button("Return to call", Msg::ShowActiveCall),
                self.call_mic(32.0),
                self.call_action(icons::Icon::Hangup, "Disconnect", Msg::LeaveVoice, 32.0, self.palette.status_dnd),
            ].spacing(5).align_y(Alignment::Center),
        ].spacing(6)).width(236).padding(10).style(|_| container::Style {
            background: Some(Background::Color(THEATER)),
            border: Border { color: TILE, width: 1.0, radius: 12.0.into() },
            ..Default::default()
        });
        container(card).width(Length::Fill).height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom).padding(12).into()
    }
    #[cfg(debug_assertions)]
    pub(super) fn demo_incoming_layer(&self) -> Element<'_, Msg> {
        let avatar = match self.friends.first().or(self.me.as_ref()) {
            Some(user) => self.avatar(user, 74.0),
            None => letter_avatar("demo", "V", 74.0),
        };
        let card = container(iced::widget::column![
            avatar,
            text("Incoming call demo").size(ts(17.0)).font(semibold()).color(INK),
            iced::widget::row![
                self.call_action(icons::Icon::Hangup, "Decline", Msg::AnswerDemoCall(false), 44.0, self.palette.status_dnd),
                self.call_action(icons::Icon::Phone, "Accept", Msg::AnswerDemoCall(true), 44.0, CONNECTED),
            ].spacing(12),
        ].spacing(10).align_x(Alignment::Center)).padding(20).width(250)
            .style(|_| container::Style {
                background: Some(Background::Color(THEATER)),
                border: border::rounded(12),
                ..Default::default()
            });
        let scrim = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill)
            .style(bg(Color { a: 0.45, ..Color::BLACK })))
            .on_press(Msg::ShowDemoIncomingCall(false));
        iced::widget::stack![
            scrim,
            container(mouse_area(card).on_press(Msg::Noop)).center(Length::Fill),
        ].into()
    }

}
