use super::*;

impl App {
    pub(super) fn close_account_manager(&mut self) {
        self.account_open = false;
        self.account_adding = false;
        self.account_target = None;
        self.account_show_token = false;
        self.account_label.clear();
        self.token_input.clear();
        self.bot_login = false;
    }

    pub(super) fn switch_account(&mut self, id: String) -> Task<Msg> {
        self.account_open = true;
        self.account_target = Some(id.clone());
        self.account_error = None;
        match account_store::get(&id) {
            Ok(Some(token)) => {
                let bot = self.accounts.accounts.iter().any(|account| account.user.id == id && account.bot);
                self.start_login(token, bot)
            }
            Ok(None) => {
                if let Some(account) = self.accounts.accounts.iter_mut().find(|a| a.user.id == id) {
                    account.token_valid = false;
                    let _ = self.accounts.save();
                }
                self.account_error = Some("The saved token is missing. Enter it again.".into());
                Task::none()
            }
            Err(_) => {
                self.account_error = Some("Couldn't read the token from Windows Credential Manager.".into());
                Task::none()
            }
        }
    }

    pub(super) fn save_login(&mut self, user: &User, token: &str, bot: bool) -> bool {
        if self.account_store_unreadable {
            self.account_error = Some("Saved accounts couldn't be read. Sign in without saving to continue.".into());
            return false;
        }
        if account_store::put(&user.id, token).is_err() {
            self.account_error = Some("Windows Credential Manager couldn't save the token.".into());
            return false;
        }
        let mut next = self.accounts.clone();
        let existing = next.accounts.iter().position(|account| account.user.id == user.id);
        let previous_label = existing.map(|index| next.accounts.remove(index).label).unwrap_or_default();
        next.accounts.insert(0, account_store::SavedAccount {
            user: user.clone(),
            bot,
            label: if self.account_adding { self.account_label.trim().to_owned() } else { previous_label },
            last_used: Local::now().timestamp(),
            token_valid: true,
        });
        next.active_user_id = Some(user.id.clone());
        if next.save().is_err() {
            if existing.is_none() {
                let _ = account_store::remove(&user.id);
            }
            self.account_error = Some("Couldn't save the account list.".into());
            return false;
        }
        self.accounts = next;
        true
    }

    pub(super) fn remove_saved(&mut self, id: &str) -> bool {
        if account_store::remove(id).is_err() {
            self.account_error = Some("Couldn't remove the saved Windows credential.".into());
            return false;
        }
        self.accounts.accounts.retain(|account| account.user.id != id);
        if self.accounts.active_user_id.as_deref() == Some(id) {
            self.accounts.active_user_id = None;
        }
        if self.accounts.save().is_err() {
            self.account_error = Some("The token was removed. Windows couldn't update the account list on disk.".into());
        }
        true
    }

    pub(super) fn manage_accounts_button(&self) -> Element<'_, Msg> {
        if !cfg!(windows) {
            return Space::new().into();
        }
        let p = self.palette;
        button(iced::widget::row![
            icons::icon(icons::Icon::Person, 17.0, p.text_muted),
            text("Switch accounts").size(ts(14.0)).color(p.text_normal),
            Space::new().width(Length::Fill),
            icons::icon(icons::Icon::ChevronRight, 13.0, p.text_muted),
        ].spacing(8).align_y(Alignment::Center))
            .width(Length::Fill).padding([7, 9]).on_press(Msg::ManageAccounts)
            .style(self.sidebar_button_style(false, p.text_normal)).into()
    }

    pub(super) fn account_notice_view<'a>(&self, notice: &'a str) -> Element<'a, Msg> {
        let p = self.palette;
        container(container(text(notice).size(ts(13.0)).color(p.text_header))
            .padding([8, 12]).style(move |_| container::Style {
                background: Some(Background::Color(p.bg_floating)),
                border: Border { color: p.border_subtle, width: 1.0, radius: 8.0.into() },
                ..Default::default()
            })).width(Length::Fill).align_x(Alignment::Center).padding(12).into()
    }

    pub(super) fn account_layer(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let heading = if self.account_adding { "Add or update account" } else { "Saved accounts" };
        let mut content = Column::new().spacing(12).push(iced::widget::row![
            text(heading).size(ts(21.0)).font(bold()).color(p.text_header).width(Length::Fill),
            self.chat_header_action(icons::Icon::Close, "Close accounts", false,
                (!self.account_busy).then_some(Msg::CloseAccounts)),
        ].align_y(Alignment::Center));
        if let Some(error) = &self.account_error {
            content = content.push(text(error).size(ts(13.0)).color(p.status_dnd));
        }
        if self.account_adding {
            let token = text_input(if self.bot_login { "Bot token" } else { "Account token" }, &self.token_input)
                .secure(!self.account_show_token).on_input(Msg::TokenChanged)
                .on_submit(Msg::Login).padding(9).style(input_style(p));
            content = content
                .push(if self.account_target.is_none() {
                    checkbox(self.bot_login).label("Sign in as a bot").on_toggle(Msg::BotLoginToggled)
                } else {
                    checkbox(self.bot_login).label("Sign in as a bot")
                })
                .push(section_label("Authentication token", p.text_muted))
                .push(iced::widget::row![
                    token,
                    button(text(if self.account_show_token { "Hide" } else { "Show" }))
                        .on_press(Msg::ToggleAccountToken).padding(8)
                        .style(self.sidebar_button_style(false, p.text_normal)),
                ].spacing(6))
                .push(section_label("Account label (optional)", p.text_muted))
                .push(text_input("e.g. Main", &self.account_label).on_input(Msg::AccountLabel)
                    .padding(9).style(input_style(p)))
                .push(iced::widget::row![
                    button(text("Back")).on_press_maybe((!self.account_busy).then_some(Msg::ManageAccounts))
                        .padding(8).style(self.sidebar_button_style(false, p.text_normal)),
                    Space::new().width(Length::Fill),
                    button(text(if self.account_busy { "Checking…" } else { "Log in and save" }).color(Color::WHITE))
                        .on_press_maybe((!self.account_busy).then_some(Msg::Login))
                        .padding(8).style(move |_, state| solid_button(p.brand_blurple, state)),
                ]);
        } else {
            let mut list = Column::new().spacing(5);
            for account in &self.accounts.accounts {
                let id = &account.user.id;
                let active = self.me.as_ref().is_some_and(|user| &user.id == id);
                let subtitle = if account.token_valid {
                    format!("@{}{}", account.user.username, if account.bot { " · Bot" } else { "" })
                } else { "Session expired or missing".to_owned() };
                let name = if account.label.is_empty() { account.user.display().to_owned() }
                    else { format!("{} · {}", account.user.display(), account.label) };
                let mut controls = iced::widget::row![
                    letter_avatar(id, &initials(account.user.display()), 34.0),
                    iced::widget::column![
                        text(name).size(ts(15.0)).font(semibold()).color(p.text_header),
                        text(subtitle).size(ts(12.0)).color(if account.token_valid { p.text_muted } else { p.status_dnd }),
                    ].width(Length::Fill),
                ].spacing(7).align_y(Alignment::Center);
                if active {
                    controls = controls.push(text("Active").size(ts(12.0)).color(p.status_online));
                } else {
                    let (label, action) = if account.token_valid {
                        ("Switch", Msg::SwitchAccount(id.clone()))
                    } else { ("Re-enter token", Msg::ReplaceAccount(id.clone())) };
                    controls = controls.push(button(text(label).size(ts(12.0)))
                        .on_press_maybe((!self.account_busy).then_some(action))
                        .padding(7).style(self.sidebar_button_style(false, p.text_normal)));
                }
                controls = controls.push(self.chat_header_action(
                    icons::Icon::Trash, "Remove saved account", false,
                    (!self.account_busy).then(|| Msg::RemoveSavedAccount(id.clone())),
                ));
                list = list.push(container(controls).width(Length::Fill).padding(7).style(bg(p.bg_secondary)));
            }
            if self.accounts.accounts.is_empty() {
                list = list.push(text("No saved accounts yet.").size(ts(13.0)).color(p.text_muted));
            }
            content = content.push(container(scrollable(list).height(Length::Shrink)).max_height(260))
                .push(button(text(if self.account_busy { "Checking session…" } else { "Add an account" }).color(Color::WHITE))
                    .on_press_maybe((!self.account_busy).then_some(Msg::AddAccount))
                    .padding(9).style(move |_, state| solid_button(p.brand_blurple, state)));
        }
        let card = container(content).width(Length::Fill).max_width(490).padding(18)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_floating)),
                border: Border { width: 1.0, color: p.border_subtle, radius: 12.0.into() },
                ..Default::default()
            });
        let scrim = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill)
            .style(bg(Color { a: 0.58, ..Color::BLACK }))).on_press(Msg::CloseAccounts);
        iced::widget::stack![
            scrim, container(mouse_area(card).on_press(Msg::Noop)).center(Length::Fill).padding(12),
        ].into()
    }
}
