# winc-calendar

Right-panel monthly calendar plugin (`jax-lifu.calendar`) for [Winc](https://github.com/DEEIX-AI/Winc), written in Rust.

See [`plugins/calendar/README.md`](plugins/calendar/README.md) ([简体中文](plugins/calendar/README.zh-CN.md)) for user documentation and data/privacy details.

## Development

```bash
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

## License

MIT — see [`plugins/calendar/LICENSE`](plugins/calendar/LICENSE).
