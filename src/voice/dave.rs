use anyhow::{Context, Result, bail};
use davey::{DAVE_PROTOCOL_VERSION, Codec, DaveSession, MediaType, ProposalsOperationType};
use serde_json::{Value, json};
use std::{borrow::Cow, collections::HashSet, num::NonZeroU16};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
pub struct Encryption {
    session: Option<DaveSession>,
    roster: HashSet<u64>,
    established: bool,
    external_sender: Option<Vec<u8>>,
    recovery_pending: bool,
    prepared: bool,
}

impl Encryption {
    pub fn ready(&self) -> bool {
        self.established && self.session.as_ref().is_some_and(DaveSession::can_encrypt)
    }

    pub fn start(&mut self, version: u16, user: u64, channel: u64) -> Result<Message> {
        let version = NonZeroU16::new(version)
            .filter(|version| version.get() <= DAVE_PROTOCOL_VERSION)
            .context("voice server did not negotiate a supported DAVE version")?;
        self.established = false;
        self.prepared = false;
        self.recovery_pending = false;
        self.roster.insert(user);
        if let Some(session) = &mut self.session {
            session.reinit(version, user, channel, None)?;
        } else {
            let mut session = DaveSession::new(version, user, channel, None)?;
            if let Some(sender) = &self.external_sender {
                session.set_external_sender(sender)?;
            }
            self.session = Some(session);
        }

        let session = self.session.as_mut().context("missing DAVE session")?;
        Ok(binary(26, &session.create_key_package()?))
    }

    pub fn has_peer(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            self.roster.iter().any(|&user| user != session.user_id())
        })
    }

    pub fn add_participants(&mut self, data: &Value) {
        if let Some(users) = data["user_ids"].as_array() {
            self.roster.extend(users.iter().filter_map(user_id));
        }
    }

    pub fn participant_ids(&self) -> Vec<String> {
        self.roster.iter().map(u64::to_string).collect()
    }

    pub fn remove_participant(&mut self, id: u64) {
        self.roster.remove(&id);
    }

    pub fn prepare(&mut self, version: u16, transition: u16) -> Result<Option<Message>> {
        let session = self.session.as_mut().context("missing DAVE session")?;
        if version != session.protocol_version().get() {
            bail!("Voice server requested an unsupported DAVE protocol transition");
        }
        session.prepare_transition(transition, version)?;
        self.prepared = true;
        if transition == 0 {
            self.established = true;
            Ok(None)
        } else {
            Ok(Some(transition_message(23, transition)))
        }
    }

    pub fn execute(&mut self, transition: u16) -> Result<()> {
        let session = self.session.as_mut().context("missing DAVE session")?;
        if session.execute_transition(transition)? {
            self.established = true;
        }
        Ok(())
    }

    pub fn setup_reason(&self) -> &'static str {
        if self.recovery_pending {
            "Discord did not complete the encryption key retry"
        } else if self.external_sender.is_none() {
            "Discord did not supply the stream encryption sender key"
        } else if self.prepared {
            "Discord did not activate the stream encryption keys"
        } else {
            "The stream encryption group did not finish forming"
        }
    }

    pub fn handle_binary(&mut self, opcode: u8, payload: &[u8]) -> Result<Vec<Message>> {
        if opcode == 25 {
            // A gateway can deliver the sender package before Session Description.
            if self.external_sender.as_deref() == Some(payload) {
                return Ok(Vec::new());
            }
            if let Some(session) = &mut self.session {
                session.set_external_sender(payload)?;
            }
            self.external_sender = Some(payload.to_vec());
            return Ok(Vec::new());
        }
        let Some(session) = &mut self.session else {
            if matches!(opcode, 27 | 29 | 30) {
                bail!("DAVE message received before session description");
            }
            return Ok(Vec::new());
        };
        match opcode {
            27 => {
                let (operation, proposals) = payload.split_first().context("empty DAVE proposal")?;
                let operation = match operation {
                    0 => ProposalsOperationType::APPEND,
                    1 => ProposalsOperationType::REVOKE,
                    _ => bail!("unknown DAVE proposal operation"),
                };
                let roster: Vec<_> = self.roster.iter().copied().collect();
                if let Some(commit) = session.process_proposals(operation, proposals, Some(&roster))? {
                    let mut bytes = commit.commit;
                    if let Some(welcome) = commit.welcome {
                        bytes.extend(welcome);
                    }
                    return Ok(vec![binary(28, &bytes)]);
                }
            }
            29 | 30 => {
                let (header, body) = payload.split_at_checked(2).context("short DAVE transition")?;
                let transition = u16::from_be_bytes([header[0], header[1]]);
                let accepted = if opcode == 29 {
                    session.process_commit(body).map_err(anyhow::Error::from)
                } else {
                    let roster: Vec<_> = self.roster.iter().copied().collect();
                    session.process_welcome(body, Some(&roster))
                        .map(|()| true)
                        .map_err(anyhow::Error::from)
                };
                let version = session.protocol_version().get();
                match accepted {
                    Ok(false) => {}
                    Ok(true) => {
                        self.recovery_pending = false;
                        return Ok(self.prepare(version, transition)?.into_iter().collect());
                    }
                    // Queued commits for the previous key package can still arrive during recovery.
                    Err(_) if self.recovery_pending => {}
                    Err(_) => {
                        let (user, channel) = (session.user_id(), session.channel_id());
                        let key_package = self.start(version, user, channel)?;
                        self.recovery_pending = true;
                        return Ok(vec![transition_message(31, transition), key_package]);
                    }
                }
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    pub fn encrypt<'a>(&mut self, opus: &'a [u8]) -> Result<Cow<'a, [u8]>> {
        let session = self.session.as_mut().context("missing DAVE session")?;
        Ok(session.encrypt_opus(opus)?)
    }

    pub fn encrypt_screen<'a>(&mut self, frame: &'a [u8]) -> Result<Cow<'a, [u8]>> {
        let session = self.session.as_mut().context("missing DAVE session")?;
        Ok(session.encrypt(MediaType::VIDEO, Codec::H264, frame)?)
    }

    pub fn decrypt(&mut self, user: u64, frame: &[u8]) -> Option<Vec<u8>> {
        self.session.as_mut()?.decrypt(user, MediaType::AUDIO, frame).ok()
    }
}

pub fn user_id(value: &Value) -> Option<u64> {
    value.as_str()?.parse().ok()
}

pub fn number(data: &Value, key: &str) -> Result<u16> {
    data[key].as_u64().and_then(|value| value.try_into().ok())
        .with_context(|| format!("invalid DAVE {key}"))
}

fn transition_message(opcode: u8, transition: u16) -> Message {
    Message::text(json!({ "op": opcode, "d": { "transition_id": transition } }).to_string())
}

fn binary(opcode: u8, payload: &[u8]) -> Message {
    let mut bytes = Vec::with_capacity(1 + payload.len());
    bytes.push(opcode);
    bytes.extend_from_slice(payload);
    Message::binary(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn participant_snapshot_reflects_gateway_joins_and_departures() {
        let mut encryption = Encryption::default();
        encryption.add_participants(&json!({ "user_ids": ["1", "2", "2"] }));
        encryption.remove_participant(1);
        assert_eq!(encryption.participant_ids(), vec!["2".to_string()]);
    }

    #[test]
    fn accepts_a_sender_package_before_session_description_and_after_replay() {
        let public = davey::SigningKeyPair::generate().public;
        let mut sender = vec![0x40, public.len() as u8];
        sender.extend(public);
        sender.extend([0, 1, 1, 7]);
        let mut encryption = Encryption::default();
        assert!(encryption.handle_binary(25, &sender).unwrap().is_empty());
        encryption.start(DAVE_PROTOCOL_VERSION, 1, 2).unwrap();
        assert!(encryption.handle_binary(25, &sender).unwrap().is_empty());
        assert!(!encryption.ready());
    }

    #[test]
    fn retains_the_new_key_package_when_a_stale_welcome_arrives() {
        let mut encryption = Encryption::default();
        encryption.start(DAVE_PROTOCOL_VERSION, 1, 2).unwrap();
        let invalid_welcome = [0, 1, 0];
        assert_eq!(encryption.handle_binary(30, &invalid_welcome).unwrap().len(), 2);
        assert!(encryption.handle_binary(30, &invalid_welcome).unwrap().is_empty());
        assert!(!encryption.ready());
    }

    #[test]
    fn publishes_a_key_package_and_waits_to_encrypt_until_transition() {
        let mut encryption = Encryption::default();
        let message = encryption.start(DAVE_PROTOCOL_VERSION, 1, 2).unwrap();
        let Message::Binary(data) = message else { panic!("expected binary key package") };
        assert_eq!(data[0], 26);
        assert!(data.len() > 1);
        assert!(!encryption.ready());
        assert!(encryption.handle_binary(30, &[0]).is_err());
    }
}
