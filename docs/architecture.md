# Architecture

```
apps/mdesk-desktop ──► app ──► ui ──► link      discovery, encrypted connection, wire protocol
                                  ├─► capture   screen capture, H.264 encoding and decoding (depends on link)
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

## Limits of this stage

- Local network only, IPv4 only, found through Bonjour only (no manual address).
- Viewing only: no remote mouse or keyboard, no sound.
- The main display only, scaled to at most 1920 pixels on the longest side.
- Nothing is remembered between sessions: every connection is allowed by hand.
