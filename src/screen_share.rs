use super::*;
use futures::StreamExt;

pub(super) struct ScreenShare {
    pub(super) key: String,
    pub(super) generation: u64,
    pub(super) server: Option<(String, Option<String>)>,
    pub(super) endpoint: Option<(String, String)>,
    pub(super) transport: Option<tokio::task::AbortHandle>,
    pub(super) status: String,
}

impl Drop for ScreenShare {
    fn drop(&mut self) {
        if let Some(transport) = self.transport.take() {
            transport.abort();
        }
    }
}

impl App {
    pub(super) fn toggle_screen_share(&mut self) -> Task<Msg> {
        if self.bot_session() {
            return Task::none();
        }
        self.screen_share_error = None;
        if self.screen_share.is_some() {
            self.stop_screen_share();
            return Task::none();
        }
        let (Some(call), Some(me), Some(gateway)) = (&self.voice, &self.me, &self.gw) else {
            return Task::none();
        };
        if self.gateway_session_id.is_none() || !self.voice_joined {
            self.screen_share_error = Some("Wait for the call to connect before sharing.".into());
            return Task::none();
        }
        let key = match &call.guild_id {
            Some(guild) => format!("guild:{guild}:{}:{}", call.channel.id, me.id),
            None => format!("call:{}:{}", call.channel.id, me.id),
        };
        if gateway.try_send(GatewayCommand::StartStream {
            guild_id: call.guild_id.clone(), channel_id: call.channel.id.clone(), key: key.clone(),
        }).is_err() {
            self.screen_share_error = Some("Couldn't request screen sharing. Try again.".into());
            return Task::none();
        }
        self.stop_screen_preview();
        self.screen_share_generation = self.screen_share_generation.wrapping_add(1);
        let generation = self.screen_share_generation;
        self.screen_share = Some(ScreenShare {
            key, generation, server: None, endpoint: None, transport: None,
            status: "Requesting screen share…".into(),
        });
        Task::perform(async move {
            tokio::time::sleep(Duration::from_secs(15)).await;
            generation
        }, Msg::ScreenShareTimeout)
    }

    pub(super) fn connect_screen_share(&mut self) -> Task<Msg> {
        let (Some(share), Some(call), Some(user), Some(session_id)) = (
            &mut self.screen_share, &self.voice, &self.me, &self.gateway_session_id,
        ) else { return Task::none() };
        if share.transport.is_some() {
            return Task::none();
        }
        let (Some((server, channel)), Some((endpoint, token))) = (&share.server, &share.endpoint)
            else { return Task::none() };
        let Some(group) = server.parse::<u64>().ok().and_then(|id| id.checked_sub(1)).filter(|id| *id > 0) else {
            self.fail_screen_share("Discord returned an invalid stream ID.".into());
            return Task::none();
        };
        let params = voice::VoiceParams {
            url: voice::voice_url(endpoint), token: token.clone(), server_id: server.clone(),
            channel_id: channel.clone().unwrap_or_else(|| call.channel.id.clone()),
            user_id: user.id.clone(), session_id: session_id.clone(),
        };
        let (transport, events) = voice::screen::start(params, group);
        share.transport = Some(transport);
        share.endpoint = None;
        share.status = "Connecting screen share…".into();
        let generation = share.generation;
        Task::stream(events.map(move |event| Msg::ScreenShareEvent(generation, event)))
    }

    pub(super) fn screen_share_event(&mut self, generation: u64, event: voice::VoiceEvent) {
        let Some(share) = self.screen_share.as_mut().filter(|share| share.generation == generation) else {
            return;
        };
        match event {
            voice::VoiceEvent::Ready => share.status = "Sharing primary screen".into(),
            voice::VoiceEvent::WaitingForPeer => share.status = "Screen share ready · waiting for a viewer".into(),
            voice::VoiceEvent::SettingUp(_) => share.status = "Setting up encrypted screen share…".into(),
            voice::VoiceEvent::Failed(error) => self.fail_screen_share(error),
            voice::VoiceEvent::Terminated => self.end_screen_share(None),
            _ => {}
        }
    }

    pub(super) fn stop_screen_share(&mut self) {
        if let Some(share) = self.screen_share.take() {
            if let Some(gateway) = &self.gw {
                let _ = gateway.try_send(GatewayCommand::StopStream(share.key.clone()));
            }
        }
    }

    pub(super) fn end_screen_share(&mut self, reason: Option<&str>) {
        self.screen_share = None;
        self.screen_share_error = Some(match reason {
            Some("unauthorized") => "Discord didn't allow screen sharing in this call.",
            _ => "The screen share ended.",
        }.into());
    }

    pub(super) fn fail_screen_share(&mut self, error: String) {
        self.stop_screen_share();
        self.screen_share_error = Some(error);
    }
}
