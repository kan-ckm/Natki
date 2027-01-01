# Natki Mobile

The Android app of [Natki](../README.md). It shares its core with the desktop app and has an interface of its own.

## How it is built

- **Interface, playback and storage:** Kotlin, Jetpack Compose, Media3 for playback in the background, WorkManager for downloads, SQLite for the library
- **Shared core:** YouTube, song links and lyrics come from [`core/`](../core), the same Rust code the desktop app runs on. [`ffi/`](./ffi) turns it into a library Kotlin can call, using [UniFFI](https://mozilla.github.io/uniffi-rs/)

## Building

You need JDK 17, Gradle 8.11.1, the Android SDK with NDK 27.2, and Rust with:

```bash
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
```

Then:

```bash
mobile/scripts/check.sh               # tests and a debug APK, the Rust part is built along the way
mobile/scripts/run-emulator.sh --build
```

Releases use tags like `mobile-beta-0.9`, apart from the desktop app's `v2.10.0`.

## Credits & License

The Android architecture takes ideas from [Mochy Music](https://github.com/The-Mochy-Projects/Mochy-Music) (GPL-3.0).
Licensed under the GNU General Public License v3.0, see [LICENSE](../LICENSE).
