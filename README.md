# mDesk

Screen sharing between two Macs on the same Wi-Fi network, written in Rust with [GPUI Kit](https://gpui-kit.com).

**Status:** early development.

## Requirements

- macOS 15 or later
- Xcode (the screen capture library is bridged through Swift)
- The Rust toolchain named in `rust-toolchain.toml`, and [Bun](https://bun.sh) for the script shortcuts

## Run from source

```sh
bun run dev     # debug build, then launch dist/mDesk.app
bun run check   # formatting, lints and tests
```

## License

[Apache License 2.0](LICENSE)
