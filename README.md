# winc-calendar

A native Rust code plugin for [Winc](https://winc.si) providing an Obsidian-style monthly calendar in the right panel (`where: "panel"`).

## Build

```bash
cargo build --release
mkdir -p plugins/calendar/bin
rm -f plugins/calendar/bin/winc-calendar
cp target/release/winc-calendar plugins/calendar/bin/winc-calendar
```

## Validate & Pack

```bash
/Applications/winc.app/Contents/MacOS/winc plugin check plugins/calendar
/Applications/winc.app/Contents/MacOS/winc plugin pack plugins/calendar -o dist/local.calendar-0.1.0.zip
```
