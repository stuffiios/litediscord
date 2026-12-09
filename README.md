# Discord Lite

A lightweight, native Rust client for Discord, built with [iced](https://iced.rs). Dark Discord-style layout, live messages, DMs and game activity detection, without Electron.

> **Warning:** using a third-party client with a user account is against Discord's Terms of Service and can get the account disabled. Use it on an account you can afford to lose. Never share your token.

## What works

- Home screen like Discord's: a Friends page (Online / All / Pending / Blocked tabs, an Active Now panel, status dots, click a friend to open a DM), a DM list with a search box, activity text under names, and a floating user card
- Collapsible channel categories, "joined the server" rows, Discord-style timestamps
- Game detection uses Discord's own list of detectable games (thousands, with icons). The icon shows next to "Playing ..." and other people see it too. The list is cached for a week in `%APPDATA%\discord-lite\detectable.json`
- Customization (Settings > Appearance): text size and interface size sliders, and draggable panel edges (sidebar and right panel) that you can make wider or narrower. Sizes are saved. "Reset size and layout" restores defaults
- App icons: any detected app shows its icon next to "Playing ...". Games use Discord's icon; other apps use the icon extracted from the exe (Windows, via PowerShell), and fall back to a lettered tile
- Status switcher: click your name at the bottom left to pick Online, Idle, Do Not Disturb or Invisible (saved, and re-applied on every connect)
- Notifications: DMs and @mentions show red badges on the server rail and DM list, the window title shows a count, and Windows toasts appear when the window isn't focused or the message is in another channel. Muted in Do Not Disturb; toggle and test button under Settings > Account
- Message actions: hover a message for the toolbar (quick reactions, add reaction, reply, edit and delete on your own messages, more), or right click for Reply, Edit, Copy Text, Pin, Copy Link, Copy ID, Profile, Delete. Click a reaction to add or remove yours
- DM list: hover a DM for the X to close it, right click for Mark As Read, Profile, Copy ID, Remove Friend, Block, Close DM. Friends rows have the same right click menu
- Profiles: click any avatar or name to see About Me, member since, mutual servers and friends, connections
- AppleEmoji plugin (off by default): draws every emoji with an Apple emoji font so they look like iPhone emoji, in messages, reactions and pickers. It needs a font file: use the Download font button under Settings > Plugins > AppleEmoji, or put an Apple emoji `.ttf` with `emoji` in its name into `%APPDATA%\discord-lite`. The font is large and stays in memory while the app runs; the emoji artwork belongs to Apple
- Member list: right panel in servers with role groups, role colors, activity text, status dots, optional platform icons and owner crown. Toggle with the person icon in the channel header, drag its edge to resize. Shows the first 100 members (online first)
- Ctrl+K quick switcher (DMs, servers, channels of servers you've opened), Esc closes popups, tooltips on the server rail, right-click menus for servers and channels, channel topic in the header
- Default theme "Discord" uses colors sampled from Discord's current dark theme

- Token login (optionally remembered), server rail with icons, channel categories, DMs with avatars
- History loads 50 messages at a time; scroll up and older messages load automatically until the start of the channel
- Sending, live updates, edits, deletes, typing indicators, unread markers
- Discord-style messages: avatars, grouped messages, "Today at" stamps, date dividers, reply previews, reactions, inline images, file buttons, markdown (bold, italic, underline, strikethrough, `#`/`##`/`###` headers, `-#` small text, bullet and nested lists, `[masked](links)`, `\\escapes`, code, code blocks, `>` and `>>>` quotes, links, @mentions, #channels). Blank lines keep their gap like Discord
- Themes: 8 built-in (Dark, Ash, Onyx, Light, Nord, Catppuccin Mocha, Dracula, Midnight Blue, Discord Light) plus your own
- Plugins (Settings > Plugins, all off by default, searchable): MessageLogger, PlatformIndicators, FakeNitro, ForceOwnerCrown (gold crown icon), 24HourClock, ShowMeYourName, ClearURLs, TextReplace, CustomRPC. A disabled plugin is skipped entirely. FakeNitro sends emoji as image links and unlocks no real Nitro feature.
- Game / app detection: scans running processes every 15s and shows "Playing X" on your account

## Not built yet

- Voice, video, and screen sharing (see notes below)
- Custom emoji images, uploads, search, threads, forums

## Themes

Settings > Appearance lists every theme. To add more, click "Open themes folder" and drop files in:

- **BetterDiscord / Vencord themes (.css):** the colors are imported by reading the theme's color variables (`--background-primary`, `--text-normal`, `--brand-experiment`, ...). Layout, fonts and effects in the CSS are ignored. Themes that don't define those variables won't import.
- **JSON themes:** `{"name": "Mine", "chat": "#000000", "sidebar": "#111111", "accent": "#ff0055"}`. Keys: rail, sidebar, panel, chat, input, hover, selected, text, muted, header, accent, link, green, red. Missing keys use the Dark colors.

Press "Reload themes" after adding files.

## Plugins

Vencord and BetterDiscord plugins are JavaScript that patch Discord's web app, so they cannot run in a native client. Useful ones are reimplemented in Rust instead.

## Build and run (Windows)

1. Install Rust from https://rustup.rs (accept the defaults; you also need the "Desktop development with C++" build tools if rustup asks).
2. In this folder:

   ```
   cargo run --release
   ```

   The binary ends up at `target\release\discord-lite.exe`.

## Getting your token

Open Discord in a browser, press F12, go to the Network tab, send any message or reload, click a request to `discord.com/api`, and copy the `authorization` request header value. Treat it like a password. You can also set the `DISCORD_TOKEN` environment variable instead of typing it.

## Lower RAM

The default renderer uses the GPU, which adds a fixed memory overhead. If you want the lightest setup, try the software renderer:

```
set ICED_BACKEND=tiny-skia
discord-lite.exe
```

## Custom games

Add your own games by creating `games.json` next to the exe (or in `%APPDATA%\discord-lite\`):

```json
{
  "mygame.exe": "My Game",
  "anotherone.exe": "Another One"
}
```

Process names are matched case-insensitively. The built-in list lives in `src/games.rs`.

## Files

- `src/gateway.rs` WebSocket gateway (heartbeat, identify, events, presence updates)
- `src/api.rs` REST calls (guilds, channels, messages, send)
- `src/games.rs` process scanning and the built-in game list
- `src/main.rs` the iced UI and app state
- Config is stored in `%APPDATA%\discord-lite\config.json` (the token is saved there in plain text only if "Remember me" is ticked)

## No Visual Studio? Build on GitHub instead

1. Create a free GitHub account and a new **private** repository.
2. Upload the contents of this folder (including the hidden `.github` folder) to it.
3. Open the repository's **Actions** tab. The "Build Windows exe" job starts by itself (about 10 minutes on the first run).
4. When it finishes, open the run and download `discord-lite-windows` under **Artifacts**. Unzip it to get `discord-lite.exe`.

## Credits

UI layout ideas (Friends tabs, Active Now, quick switcher) are inspired by the MIT-licensed [rediscord](https://github.com/igorm84/rediscord) project. No code or assets were copied. Discord's name and branding belong to Discord Inc.

### UI font assets

Builds use the bundled Noto Sans and JetBrains Mono fonts. To restore the assets from their pinned upstream versions, run `powershell -File scripts/fetch-fonts.ps1` from the repository root (use `pwsh` on other platforms). Pass `-Force` to replace existing files. If a font family is unavailable at build time, LiteDiscord uses Iced's default sans-serif or monospace font. Licenses are in `assets/fonts/`.

Custom JSON themes accept the semantic names in `src/theme.rs`, including `bg_primary`, `bg_floating`, `border_subtle`, and `status_idle`. Existing keys such as `chat`, `panel`, and `green` remain supported. A valid semantic value takes precedence when both keys are present.
