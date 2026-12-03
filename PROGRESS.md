# Progress

Discord Lite is a native Rust client (iced) that logs in with your account token and talks to Discord's normal client API and gateway. Using it breaks Discord's Terms of Service. Use an account you can afford to lose.

Status key: **Done** = built and checked in screenshots/tests here. **Untested live** = built, but never run against real Discord by me. **Todo** = not built yet.

## HTTP request reliability

- Authenticated reads time out after 15 seconds per attempt. An HTTP 429 with a valid retry delay of at most five seconds triggers one retry. Longer waits are shown as an error. Message sends and other write requests retain their existing behavior.
- Added a unit test for parsing retry delays. Rust build and live verification are pending.
- LiteDiscord uses iced and Discord's services. Existing token login is retained by request. The legacy account integration requires a separate compatibility review against Discord's officially supported interfaces.

## Messaging
| Feature | Status |
|---|---|
| Servers, channels, categories, DMs, group DMs | Done (live use confirmed by you early on) |
| Message history, loads older when you scroll up | Done |
| Send, live updates, edits, deletes, typing indicator | Done |
| Reply, edit, delete, pin/unpin, copy text/link/ID | Implemented. Live Discord checks pending. |
| Browse and page through pinned messages in channels and DMs | Implemented in the draft PR. Live Discord checks pending. |
| Reactions: add/remove, live counts, picker | Untested live |
| Mentions, channel links, markdown, code blocks, quotes | Done |
| Inline images, file buttons | Done |
| Upload attachments and paste Windows clipboard images or files | Implemented. Windows clipboard smoke test pending. |
| Embeds (link previews, rich embeds) | Text, fields, images, and themed cards implemented. |
| Custom server emoji images | Static artwork in chat, embeds, and the server composer picker. |
| Threads and forums | Todo |
| Search loaded channel and DM history by message text or author | Implemented in the draft PR. Windows build and live checks pending. |
| Full-history server search and advanced filters | Todo |

## Composer tools

- The composer opens the shared Unicode emoji picker. Choosing an emoji inserts it at the cursor without sending the draft.
- Press Shift+Enter to add a line and Enter to send. Draft text, reply targets, and staged files stay with the channel while the app is open. Cancelling an edit restores the unsent draft.
- Typing `@` suggests people from the current conversation at the cursor. Use Up and Down to highlight a person, Tab or Enter to insert the mention, and Esc to dismiss the list.
- Ctrl+F (Command+F on macOS) opens and focuses loaded-history search. Esc closes chat search and returns focus to the composer when no other control is open.
- Settings → Appearance offers Reduce motion, which keeps unread DMs visible and disables their rail animation.
- Failed sends keep the original text, reply, and file list in the source channel. Restore the failed draft after clearing the composer, copy its text, or discard it. A send proceeds only on user confirmation.
- The Windows workflow runs the Rust test suite after uploading the build artifact. Composer tests cover draft switching, edit cancellation, emoji insertion, mention insertion, and keyboard selection.

## People
| Feature | Status |
|---|---|
| Friends page (Online / All / Pending / Blocked), Active Now | Untested live |
| Presence and status dots, platform icons | Untested live |
| Set your status (Online / Idle / DND / Invisible) | Untested live |
| Profiles (bio, member since, mutual servers/friends) | Untested live |
| Member list: role groups, colors, activity, crown | Untested live |
| Right-click menus (messages, DMs, people) | Untested live |
| Roles and permissions shown (role colors) | Partly: colors and groups only |
| Hide channels you can't access / permission checks | Todo |

## Desktop
| Feature | Status |
|---|---|
| Themes (11 built-in, BetterDiscord/Vencord CSS colors, JSON) | Done |
| Text size, UI scale, draggable panels | Done |
| Game and app detection with icons | Untested live |
| Notifications: badges, window title count, Windows toasts, DND mutes | Untested live |
| Plugins (off by default): MessageLogger, PlatformIndicators, FakeNitro, ForceOwnerCrown, 24HourClock, ShowMeYourName, ClearURLs, TextReplace, CustomRPC, AppleEmoji | Done / untested live |
| Ctrl+K quick switcher, keyboard shortcuts | Todo |
| Image viewer, video player | Todo |
| Round app icon | Untested on Windows |

## Voice and video
| Feature | Status |
|---|---|
| Join voice channels / calls | Todo (next big step) |
| Mic and speaker selection, mute/deafen, push-to-talk, voice activity | Todo |
| Camera, screen share, watching streams | Todo |

Voice needs Discord's voice gateway, UDP audio, Opus, and Discord's end-to-end encryption (DAVE). It will be built in stages and tested by you, since it can't be tested without a real call.

## Notes
- Windows builds come from GitHub Actions (see README).
- Big files and fonts (AppleEmoji) are never bundled; they download or are supplied by you.

## Uploads and image viewer
- Composer has a + button (Windows file picker via rfd), staged file chips with X, drag-and-drop onto the window (up to 10 files), multipart upload with optional reply.
- Clicking an image attachment opens a full-size viewer (Esc or click outside to close, "Open original" link).
- Untested on real Windows: the rfd picker and live upload.

## Voice, stage 1 (signaling only, no audio yet)
- Voice/stage channels appear in the sidebar with speaker icon; click to join, hang-up button in the "Voice Connected" panel.
- Live participant list under each voice channel (from READY/GUILD_CREATE/VOICE_STATE_UPDATE) with muted/deafened icons.
- Mute / deafen / settings buttons in the user panel (sent to Discord as op 4).
- Next: voice gateway + UDP + Opus audio, then DAVE end-to-end encryption (Discord now requires it), then screen share.

## Voice, stage 2 (transport + audio)
- `voice.rs`: voice gateway v8 handshake, UDP IP discovery, RTP + xchacha20-poly1305 (rtpsize) encryption, Opus encode/decode, speaking events. Tested end to end against a fake local voice server (both audio directions).
- `audio.rs`: resampler, mixer, voice-activity gate; real mic/speaker streams via cpal on Windows only (not compile-checked here).
- UI: "Connecting..." / "Voice Connected" panel, green ring on whoever is speaking, errors shown in the sidebar.
- Prior builds advertise DAVE version 0 and can be rejected with close code 4017.


## DAVE voice and Windows taskbar icon

- Added DAVE negotiation, MLS group updates, and encrypted Opus media using davey. A voice connection waits for usable encryption keys before reporting ready or sending microphone audio.
- Windows applies the embedded icon to the main window for taskbar and Alt+Tab. A resource-compiler error now fails the build.
- Validation pending: Windows compilation, taskbar icon on a fresh launch, and two-way audio with a participant joining and leaving.


## Windows notification badge and compact layout

- Added a taskbar overlay for unread DMs and mentions, including counts up to 99+ and clearing when those conversations are read or the user logs out.
- Added a compact layout preset and an active DM call panel with mute, deafen, and disconnect controls.
- Windows build and live checks pending.


## Desktop typography and spacing

- Tightened the server rail, channel and DM rows, chat header, message typography, and composer with the existing theme colors and platform font.
- Added a theme-colored highlight for messages that mention the signed-in user.
- Visual verification on Windows is pending.


## AppleEmoji plugin repair

- Download the standalone Apple Color Emoji font build with a distinct family name. Validate color font tables, skip broken local font candidates, and discard incomplete downloads.
- Show a preview for skin tones, combined emoji, and flags after the font loads. Windows visual verification is pending.


## Narrow chat layout and reactions

- Keep the sidebar compact at half-screen width while retaining the saved width for wider windows.
- Show short group timestamps and the full date and time on hover.
- Wrap reaction chips on narrow chats, add a reaction picker button, and render custom reactions as static emoji images with a text fallback.
- Added unit tests for sidebar sizing and reaction URL generation. Windows visual verification is pending.


## Detected app activity card

- The account menu shows the current detected app with a larger icon and elapsed time. The account strip uses the same icon lookup.
- Use Discord application artwork when available, then locally extracted executable artwork, then a letter tile. Extraction works even when the app has a CDN icon URL that fails to load.
- Windows activity card verification is pending.


## Voice setup and DM controls

- Separate waiting for a participant from stalled voice transport and stalled DAVE negotiation. Wait for keys before sending microphone audio.
- Add Join voice in the DM and group DM header using the existing voice connection flow. Open in Discord opens the conversation to ring a recipient from Discord.
- Windows compilation and a two-client Discord call still need verification.


## DM call roster and message controls

- Populate DM call participants from voice gateway joins and departures, with the conversation's avatars and names when available.
- Give the message action bar full-size click targets on short and long messages. Keep row height stable when hovering.
- Windows build and live checks pending.


## Rich channel messages

- Decode Discord embed data from history and live message updates. Show embed title, markdown description, fields, footer, and image previews. Signed Discord image links also get a preview when the media loads.
- Respect suppressed previews and keep original links visible when image downloads fail.
- Member sections use the visible membership as a lower bound for counts, and low-contrast role colors fall back to the theme text color.
- Windows build and side-by-side checks pending.


## Unread DM rail

- Animate unread DM avatars into the server rail. Additional messages update the count, and reading the conversation clears the tile.
- Load Discord channel details for DMs that were absent from the initial list.
- Windows visual and live verification pending.


## Windows taskbar count fix

- Put the unread count directly on the window icon so its upper-right badge does not depend on Windows taskbar overlays. Clear the badge by restoring the packaged icon at zero.
- Windows runtime verification is pending. The count uses unread DMs and mentions LiteDiscord tracks in the active session.


## Message scale and density

- Display standalone messages of up to three Unicode emoji at a larger size. Keep emoji inside regular messages at the text size.
- Reduce vertical space between short messages and retain visible hover toolbar controls.
- Added Rust coverage for standalone emoji detection. Windows visual verification is pending.


## Voice audio and settings

- Keep CPAL devices alive on a dedicated thread, independent of the network call. Start the mic and speakers independently and report audio device errors in the UI.
- Settings → Voice lets you choose and refresh Windows devices, adjust live volume, test either device, and select a noise gate or no processing. Live calls expose input and output meters.
- Krisp requires a commercial SDK license. Echo cancellation, push-to-talk, and video settings are still pending.
- Windows compilation and two-way call testing pending.

## Feature backlog

| Priority | Feature | Next step |
| --- | --- | --- |
| 1 | Voice reliability | Verify Windows device tests, two-way guild and DM audio, mute and deafen, and changing devices during a call. |
| 2 | Push-to-talk | Implemented in this draft with F7, F8, or F9 while focused. Verify release and focus loss. Global hotkeys are still pending. |
| 3 | Voice controls and recovery | Per-participant gain and receive diagnostics are implemented. Verify them in a live call and add reconnect handling. Evaluate local noise suppression and echo cancellation. |
| 4 | Composer | Multiline input, per-channel drafts, and keyboard mention selection are implemented. Verify the Windows interaction. |
| 5 | Chat tools | Verify the pinned-message panel with a DM and a server channel. Add search filters, full-history search where supported, and thread navigation. |
| 6 | Accessibility and testing | Reduced motion and keyboard focus for message search are implemented. Confirm the complete Windows test suite and test the shortcuts in the app. |
| 7 | Video and screen sharing | Verify supported capture and Discord transport options before adding controls. |

Settings → Voice offers push-to-talk with F8 as the default. Releasing the key or leaving the window closes the microphone gate. Mute and deafen take precedence. Windows call testing is pending.

### Participant volume and receive diagnostics

Open Voice settings from the call panel to adjust each connected person's volume from 0–200%. Values are local and saved by participant. Voice settings also shows how many UDP packets arrived and how many audio frames decoded, to help distinguish network or decoding problems from speaker playback problems. Windows call verification is pending.

### Discord voice close code 4022

Show that Discord ended the call and clear the terminated voice session. Try again starts a fresh join when clicked, without resuming the closed connection. Windows live verification is pending.

### Solo voice connection status

After voice transport is established, show Voice Connected even in an empty channel. Audio waits for DAVE media keys when another participant joins. Windows live verification is pending.
