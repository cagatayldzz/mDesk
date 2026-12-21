# mDesk

Screen sharing between two Macs on the same Wi-Fi network, written in Rust with [GPUI Kit](https://gpui-kit.com).

**Status:** early development. Viewing works over the local network; there is no remote control or sound yet.

## Use

1. Open the app on both Macs, connected to the same Wi-Fi.
2. On the Mac to be seen, switch **Share my screen** on.
3. On the other Mac, press **View screen** next to its name.
4. The first Mac shows a request with six digits. Press **Allow** if the other Mac shows the same digits.

The first time, macOS asks for access to the local network and, on the shared Mac, for screen recording
(System Settings → Privacy & Security → Screen & System Audio Recording; restart the app after allowing it).

The connection is encrypted. See [docs/architecture.md](docs/architecture.md).

## Settings and updates

⌘, opens Settings: the appearance, sharing at launch, and the version with its updates. Release builds update themselves from
GitHub releases after verifying them; see [docs/releasing.md](docs/releasing.md).

## Requirements

The app is for Macs only. There is no Windows or Linux version, and none is planned.

- A Mac with Apple Silicon, running macOS 15 or later (releases are built for Apple Silicon)
- Xcode (the screen capture library is bridged through Swift)
- The Rust toolchain named in `rust-toolchain.toml`, and [Bun](https://bun.sh) for the script shortcuts

## Run from source

```sh
bun run dev     # debug build, then launch dist/mDesk.app
bun run check   # formatting, lints and tests
```

## License

[Apache License 2.0](LICENSE)
