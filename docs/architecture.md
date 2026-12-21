# Architecture

The app is for Macs only (Apple Silicon, macOS 15 or later). Capture uses ScreenCaptureKit, encoding uses the hardware encoder
through VideoToolbox, discovery uses Bonjour, and the executable refuses to build for any other system. No part of the code or the
scripts is written to be portable.

```
apps/mdesk-desktop ──► app ──► ui ──► link      discovery, encrypted connection, wire protocol
                                  ├─► capture   screen capture, H.264 encoding and decoding (depends on link)
                                  ├─► terminal  local shell and SSH sessions in a pseudo terminal
                                  └─► updater   self-update from GitHub releases (see releasing.md)
```

`product` turns `product.toml` into constants and names the data directory (`settings.json`, the launch marker).

Every instance can both share its screen and view another one, so two Macs can look at each other at the same time.

## One connection

1. The host announces `_<name in lower case>._tcp` with Bonjour while sharing is switched on. The viewer lists what it finds.
2. The viewer opens a TCP connection. Both run `Noise_XX_25519_ChaChaPoly_SHA256` with keys made for this connection only.
3. They exchange two random values (commit, challenge, reveal) and derive the same six digits from them and the handshake.
4. The host's person compares the digits and allows or refuses. Nothing is captured before "Allow".
5. The host captures the main display without the windows of this app (which would repeat the screen inside itself), encodes it in hardware and sends H.264 units. The viewer decodes them in software.

## Wire format

A record is a two byte big-endian length followed by a Noise message. After the handshake, the decrypted records form messages:
a four byte big-endian length, one tag byte, then the payload, split over several records when needed (at most 8 MiB).

| Tag | Message | From | Payload |
| --- | --- | --- | --- |
| 1 | Commit | viewer | SHA-256 of the viewer's random value |
| 2 | Challenge | host | the host's random value |
| 3 | Reveal | viewer | the viewer's random value |
| 4 | Accepted | host | empty |
| 5 | Rejected | host | empty |
| 6 | Unavailable | host | reason, UTF-8 |
| 7 | Video | host | one H.264 Annex B unit; key pictures carry SPS and PPS |
| 8 | Ping | host | empty, every 2 s while nothing else is sent |

## Keeping the picture current

H.264 pictures depend on earlier ones, so an encoded picture is never thrown away. When the network is slower than the screen,
the capture keeps only the newest surface and the encoder takes it once the previous picture has been sent.

## Window areas

The window has a rail on the left with two areas. Screen Sharing (the default) holds discovery, pairing approval, viewing and the
sharing switch. Terminal holds shells. Switching areas only changes what is drawn: it never starts or stops sharing or viewing, and
the top band says while the screen is shared or another one is viewed.

## First run on two Macs

Turning sharing on first asks macOS whether the app may see the screen (`ws_capture::screen_access`, which lists displays and
captures nothing). A refusal keeps sharing off and shows the way to System Settings; macOS applies a new permission only to a new
launch, which the page says. Finding other Macs needs the Local Network permission, so the empty list explains the four usual
causes (not installed or open there, different network, sharing off there, Local Network refused) with a button for each.

## Browser tabs

While another screen is viewed, a tab strip over it holds that screen and any number of browser tabs; the `+` button adds one. A
browser tab is a native web view (`wry`, WebKit) of this Mac, not of the other one: pages load here and nothing about them goes
over the link. The view is created on the first address, only `http`, `https` and `about:blank` addresses are loaded, and it is
placed over the page area from the paint pass and hidden whenever Settings, the Terminal or another tab covers it. Browser tabs end
with the connection.

## Terminal sessions

`terminal` runs a child process on a pseudo terminal and reads it with the `alacritty_terminal` emulator. Nothing starts without an
explicit action, and the label of the destination stays visible for as long as the session exists.

- **This Mac** runs the account's login shell (`$SHELL`). It needs no network, and only keystrokes in its own view reach it.
- **Another Mac** runs `/usr/bin/ssh -l <account> -- <address>`. Authentication and host identity checks are SSH's own; no credential
  is stored and the screen-sharing approval grants nothing here. The account and address are validated so that neither can act as an
  option. If SSH fails the session ends with a message (Remote Login off, rejected login, dropped connection); it never falls back to
  a local shell.

The terminal has no part in the wire protocol above.

## Limits of this stage

- Local network only, IPv4 only, found through Bonjour only (no manual address).
- Viewing only: no remote mouse or keyboard, no sound.
- The main display only, scaled to at most 1920 pixels on the longest side.
- Nothing is remembered between sessions: every connection is allowed by hand.

## Session browser and chat

Both Macs can open local browser tabs beside their screen-sharing controls.
Each tab uses a web view on the Mac that opened it. Browser tabs and navigation
are local to that workspace.

An approved viewer can send plain-text chat to the sharing Mac. Chat uses tag 9
on the existing encrypted connection and carries at most 2,048 UTF-8 bytes.
Outgoing messages and the host receive channel are bounded. Each side keeps up
to 100 recent messages in memory for the session. Update both Macs before
using chat.
