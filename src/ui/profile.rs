use super::*;

pub(super) const DOCKED_WIDTH: f32 = 340.0;
const POPOUT_WIDTH: f32 = 306.0;

impl App {
    pub(super) fn room_for_dm_profile(&self) -> bool {
        load_f(&WIN_W) >= RAIL_WIDTH + self.sidebar_width() + DIVIDER_WIDTH + MIN_CHAT_WIDTH + DOCKED_WIDTH
    }

    fn profile_banner<'a>(&'a self, profile: &'a ProfileView, docked: bool) -> Element<'a, Msg> {
        let p = self.palette;
        let cover_height = if docked { 116.0 } else { 66.0 };
        let surface = if docked { p.bg_secondary_alt } else { p.bg_floating };
        let status = if self.is_me(&profile.user.id) {
            self.my_status.as_str()
        } else {
            self.presence.get(&profile.user.id).map_or("offline", |p| p.status.as_str())
        };
        let data = profile.data.as_ref();
        let cover: Element<'_, Msg> = match data.and_then(|data| data.banner_url.as_ref())
            .and_then(|url| self.images.get(url))
        {
            Some(handle) => image(handle.clone()).width(Length::Fill)
                .height(Length::Fixed(cover_height)).content_fit(iced::ContentFit::Cover).into(),
            None => {
                let tint = data.and_then(|data| data.accent).map_or(p.bg_modifier_selected, |color| {
                    Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8)
                });
                container(Space::new()).width(Length::Fill)
                    .height(Length::Fixed(cover_height)).style(bg(tint)).into()
            }
        };
        let face = container(self.status_avatar_with_image(&profile.user, 80.0, status, surface, profile.avatar_url.as_deref()))
            .padding(5).style(move |_| container::Style {
                background: Some(Background::Color(surface)),
                border: border::rounded(45),
                ..Default::default()
            });
        let face: Element<'_, Msg> = if profile.full_tab.is_none() {
            mouse_area(face).on_press(Msg::SetProfileTab(ProfileTab::Info))
                .interaction(iced::mouse::Interaction::Pointer).into()
        } else {
            face.into()
        };
        let custom = self.presence.get(&profile.user.id)
            .and_then(|info| info.custom_status.as_deref()).filter(|status| !status.trim().is_empty());
        let mut foreground = iced::widget::row![face].spacing(8).align_y(Alignment::Center);
        if let Some(status) = custom {
            foreground = foreground.push(container(
                typography::subtext_muted(status.chars().take(100).collect::<String>(), ts(1.0), p.text_normal),
            ).padding([6, 8]).max_width(164).style(move |_| container::Style {
                background: Some(Background::Color(p.bg_floating)),
                border: Border { width: 1.0, color: p.border_subtle, radius: 10.0.into() },
                ..Default::default()
            }));
        }
        iced::widget::stack![
            container(Space::new()).width(Length::Fill).height(Length::Fixed(cover_height + 55.0)),
            cover,
            container(foreground).padding(iced::Padding::ZERO.top(cover_height - 36.0).left(14.0)),
        ].into()
    }

    fn profile_game<'a>(&'a self, user: &User) -> Option<Element<'a, Msg>> {
        let p = self.palette;
        let activity = self.presence.get(&user.id)?.game.as_ref()?;
        let art: Element<'a, Msg> = if let Some(handle) = activity.artwork.as_ref().and_then(|url| self.images.get(url)) {
            image(handle.clone()).width(60).height(60).content_fit(iced::ContentFit::Cover).border_radius(7.0).into()
        } else {
            container(icons::icon(icons::Icon::Game, 25.0, p.text_muted)).center(60)
                .style(bg(p.input_bg)).into()
        };
        let mut details = iced::widget::column![
            typography::channel_item(activity.name.clone(), ts(1.0), p.text_header).font(semibold()),
        ].spacing(3);
        if let Some(description) = &activity.details {
            details = details.push(typography::subtext_muted(description.clone(), ts(1.0), p.text_muted));
        }
        if let Some(started) = activity.started_at.and_then(model::local_from_millis) {
            let secs = (Local::now() - started).num_seconds();
            if secs >= 0 {
                details = details.push(typography::subtext_muted(
                    format!("{}:{:02}:{:02} elapsed", secs / 3600, secs / 60 % 60, secs % 60),
                    ts(1.0), p.status_online,
                ));
            }
        }
        Some(iced::widget::column![
            typography::section_header("Playing a game", ts(1.0), p.text_muted),
            iced::widget::row![art, details].spacing(8).align_y(Alignment::Center),
        ].spacing(6).into())
    }

    fn profile_info<'a>(&'a self, profile: &'a ProfileView) -> Element<'a, Msg> {
        let p = self.palette;
        let user = &profile.user;
        let section = |label: &'static str, body: String| {
            iced::widget::column![
                typography::section_header(label, ts(1.0), p.text_muted),
                typography::message_body(body, ts(1.0), p.text_normal),
            ].spacing(4)
        };
        let mut username = format!("@{}", user.username);
        if let Some(pronouns) = profile.data.as_ref().map(|data| data.pronouns.trim()).filter(|pronouns| !pronouns.is_empty()) {
            username.push_str(" · ");
            username.push_str(pronouns);
        }
        let mut info = iced::widget::column![
            text(user.display()).font(bold()).size(ts(20.0)).color(p.text_header),
            typography::subtext_muted(username, ts(1.0), p.text_muted),
            container(Space::new()).width(Length::Fill).height(1).style(bg(p.border_subtle)),
        ].spacing(8);
        if let Some(data) = &profile.data {
            if !data.bio.trim().is_empty() {
                info = info.push(section("About me", data.bio.clone()));
            }
            if !data.mutual_servers.is_empty() {
                let names = self.guilds.iter().filter(|guild| data.mutual_servers.contains(&guild.id))
                    .map(|guild| guild.name.as_str()).collect::<Vec<_>>();
                let label = if names.is_empty() { data.mutual_servers.len().to_string() } else { names.join(", ") };
                info = info.push(section("Mutual servers", label));
            }
            if data.mutual_friends > 0 {
                info = info.push(section("Mutual friends", data.mutual_friends.to_string()));
            }
            if !data.connections.is_empty() {
                let connections = data.connections.iter().map(|(service, handle)| {
                    format!("{service} · {handle}")
                }).collect::<Vec<_>>().join("\n");
                info = info.push(section("Connections", connections));
            }
        }
        if let Some(date) = model::created_at(&user.id) {
            info = info.push(section("Member since", date.format("%b %-d, %Y").to_string()));
        }
        if let Some(game) = self.profile_game(user) {
            info = info.push(game);
        }
        if let Some(error) = &profile.error {
            info = info.push(typography::subtext_muted(error.as_str(), ts(1.0), p.text_muted));
        }
        container(info).width(Length::Fill).padding(12).style(move |_| container::Style {
            background: Some(Background::Color(p.bg_floating)),
            border: Border { width: 1.0, color: p.border_subtle, radius: 8.0.into() },
            ..Default::default()
        }).into()
    }

    pub(super) fn dm_profile_panel<'a>(&'a self, profile: &'a ProfileView) -> Element<'a, Msg> {
        let p = self.palette;
        let header = workspace_header(iced::widget::row![
            typography::username_header("Profile", ts(1.0), p.text_header),
            Space::new().width(Length::Fill),
            self.chat_header_action(icons::Icon::Close, "Close profile", false, Some(Msg::CloseProfile)),
        ].align_y(Alignment::Center), p.bg_secondary_alt, p.border_subtle);
        let details = iced::widget::column![
            self.profile_banner(profile, true),
            container(self.profile_info(profile)).padding([4, 12]),
            container(button(text("View full profile").size(ts(13.0)).color(p.text_normal))
                .on_press(Msg::SetProfileTab(ProfileTab::Info)).padding([7, 10])
                .style(self.sidebar_button_style(false, p.text_normal))).padding([3, 12]),
        ].spacing(4);
        container(iced::widget::column![header, scrollable(details).height(Length::Fill)])
            .width(Length::Fixed(DOCKED_WIDTH)).height(Length::Fill).style(bg(p.bg_secondary_alt)).into()
    }

    fn full_profile_body<'a>(&'a self, profile: &'a ProfileView, tab: ProfileTab) -> Element<'a, Msg> {
        let p = self.palette;
        match tab {
            ProfileTab::Info => {
                let note = self.profile_notes.get(&profile.user.id).map_or("", String::as_str);
                let user_id = profile.user.id.clone();
                iced::widget::column![
                    self.profile_info(profile),
                    typography::section_header("Note", ts(1.0), p.text_muted),
                    text_input("Add a note for this session", note)
                        .on_input(move |note| Msg::ProfileNoteChanged(user_id.clone(), note))
                        .padding(7).style(input_style(p)),
                ].spacing(6).into()
            }
            ProfileTab::Servers => {
                let Some(data) = &profile.data else {
                    return text(profile.error.as_deref().unwrap_or("Loading profile…")).color(p.text_muted).into();
                };
                let mut servers = Column::new().spacing(5);
                let mut found = false;
                for server in self.guilds.iter().filter(|server| data.mutual_servers.contains(&server.id)) {
                    found = true;
                    let joined = Msg::SwitcherGo(Target::Guild(server.id.clone()));
                    let icon: Element<'_, Msg> = if let Some(handle) = server.icon_url().and_then(|url| self.images.get(&url)) {
                        image(handle.clone()).width(36).height(36).border_radius(8.0).into()
                    } else {
                        letter_avatar(&server.id, &initials(&server.name), 36.0)
                    };
                    servers = servers.push(button(iced::widget::row![
                        icon, text(server.name.as_str()).size(ts(14.0)).color(p.text_normal),
                    ].spacing(8).align_y(Alignment::Center))
                        .width(Length::Fill).padding(6).on_press(joined)
                        .style(self.sidebar_button_style(false, p.text_normal)));
                }
                if !found {
                    servers = servers.push(text("No mutual servers to display.").color(p.text_muted));
                }
                servers.into()
            }
            ProfileTab::Friends => {
                let label = match profile.data.as_ref() {
                    Some(data) if data.mutual_friends == 0 => "No mutual friends.".to_owned(),
                    Some(data) => format!("{} mutual friends. Discord supplied the count only.", data.mutual_friends),
                    None => profile.error.clone().unwrap_or_else(|| "Loading profile…".into()),
                };
                text(label).size(ts(14.0)).color(p.text_muted).into()
            }
        }
    }

    pub(super) fn profile_layer<'a>(&'a self, profile: &'a ProfileView) -> Element<'a, Msg> {
        let p = self.palette;
        let mut controls = iced::widget::row![Space::new().width(Length::Fill)];
        if profile.full_tab.is_none() {
            controls = controls.push(button(text("View full profile").size(ts(13.0)).color(p.text_normal))
                .on_press(Msg::SetProfileTab(ProfileTab::Info)).padding([6, 8])
                .style(self.sidebar_button_style(false, p.text_normal)));
        } else {
            controls = controls.push(self.chat_header_action(
                icons::Icon::More, "More actions", false,
                Some(Msg::Context(Menu::User(profile.user.clone()))),
            ));
        }
        if !self.is_me(&profile.user.id) {
            controls = controls.push(button(text("Message").size(ts(13.0)).color(p.text_normal))
                .on_press(Msg::OpenDm(profile.user.id.clone())).padding([6, 8])
                .style(self.sidebar_button_style(false, p.text_normal)));
        }
        let controls = controls.push(self.chat_header_action(
            icons::Icon::Close, "Close profile", false, Some(Msg::CloseProfile),
        ));
        let full = profile.full_tab.is_some();
        let mut body = Column::new().spacing(4).push(self.profile_banner(profile, full));
        if let Some(tab) = profile.full_tab {
            let counts = profile.data.as_ref().map(|data| (data.mutual_servers.len(), data.mutual_friends));
            let filters = [
                (ProfileTab::Info, "User info".to_owned()),
                (ProfileTab::Servers, counts.map_or("Mutual servers".into(), |counts| format!("Mutual servers ({})", counts.0))),
                (ProfileTab::Friends, counts.map_or("Mutual friends".into(), |counts| format!("Mutual friends ({})", counts.1))),
            ];
            let mut tabs = iced::widget::Row::new().spacing(5);
            for (choice, label) in filters {
                tabs = tabs.push(button(text(label).size(ts(13.0)).color(p.text_normal))
                    .on_press(Msg::SetProfileTab(choice)).padding([6, 10])
                    .style(self.sidebar_button_style(tab == choice, p.text_normal)));
            }
            body = body.push(container(tabs).padding([3, 10]));
            body = body.push(container(scrollable(self.full_profile_body(profile, tab))
                .height(Length::Shrink)).max_height(300).padding([4, 10]));
        } else {
            body = body.push(container(scrollable(self.profile_info(profile)).height(Length::Shrink))
                .max_height(330).padding([4, 10]));
        }
        let card = container(body.push(container(controls).padding([4, 10])))
            .width(Length::Fill).max_width(if full { 586.0 } else { POPOUT_WIDTH })
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_floating)),
                border: Border { width: 1.0, color: p.border_subtle, radius: 11.0.into() },
                ..Default::default()
            });
        let scrim = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill)
            .style(bg(Color { a: 0.38, ..Color::BLACK }))).on_press(Msg::CloseProfile);
        iced::widget::stack![scrim, container(mouse_area(card).on_press(Msg::Noop)).center(Length::Fill).padding(10)].into()
    }
}
