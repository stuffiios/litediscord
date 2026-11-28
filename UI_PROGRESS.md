# UI progress (matching the Discord desktop layout)

Rules we follow: real data only (the demo screens are debug-only), no buttons that do nothing, everything below keeps working together.

## A. Server rail
Done: rounded squares on hover/selected, Home button, separator, unread pill, selected pill, mention badges, **tooltips with delay**, **right-click menu (Mark As Read, Copy Server ID)**.
Todo: Add server, Explore, server folders.

## B. Channel sidebar
Done: server name header, collapsible categories, text/announcement channels (voice hidden until voice exists), unread bold, selected highlight, **right-click menu (Mark As Read, Copy Link, Copy ID)**, user card with status picker, resizable width.
Todo: server dropdown menu, create channel, drag to reorder, forum channels, voice channels (needs voice).

## C. Chat
Done: header with name, **channel topic** and members toggle, history with scroll-up paging, date dividers, grouping, avatars, role-colored names (member list), timestamps, edited marks, replies, mentions, markdown, code blocks, images, files, reactions (click to toggle), hover toolbar, right-click menu, reply/edit bars.
Todo: search, pins, notification settings button, embeds, video attachments, threads, pinned indicator, message arrival animation.

## D. Composer
Done: Enter to send, reply state, editing state.
Todo: attachment button and upload progress, emoji/GIF/sticker pickers in the box, mention and slash autocomplete, Shift+Enter newline (needs a multi-line input).

## E. Member list
Done: role groups, colors, status dots, activity, crown, platform icons, context menu, profile card, resizable, hide/show.
Todo: custom status text, more than 100 members, scrolling to load more.

## F. DMs and friends
Done: Friends tabs, Active Now, DM list with search, group DMs, status and activity, hover X, badges, context menu, **Ctrl+K quick switcher** (DMs, servers and channels of servers you've opened), Esc closes popups.
Todo: new message button, call buttons (voice).

## Voice UI
Todo, all of it. It will be built together with voice itself so no button is decorative.

## Menus and popovers
Done: user, message, DM, server, channel menus, status menu, emoji picker, profile card, switcher.
Todo: category menu, notification menus.

## Settings
Done: Appearance (theme, text size, UI scale), Plugins, Account (notifications).
Todo: Privacy, Devices, Voice and video, Keybinds, Accessibility, Advanced.

## Design system
Done: palette-based themes (11 presets + custom), type scale via the text-size slider, consistent radii and hover states.
Todo: transitions and animations (iced has no CSS transitions, so these are limited).

## Window sizes
Resizable, UI scale and text size sliders, panel widths saved. Not yet checked at 1366x768 on a real screen.
