// the desktop program; everything lives in the library so the android build can start the same app from android_main

// a release build on windows opens no console window behind the app
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.first().map(String::as_str) == Some("ctl") {
        std::process::exit(natki_native::ctl::run_cli(&raw_args[1..]));
    }
    let mut args = raw_args.into_iter();
    while let Some(arg) = args.next() {
        if arg == natki_native::spotify_webview::LOGIN_FLAG {
            if let Some(out_path) = args.next() {
                natki_native::spotify_webview::run_cli(&out_path);
                return;
            }
        }
        if arg == natki_native::apple_music_webview::LOGIN_FLAG {
            if let Some(out_path) = args.next() {
                natki_native::apple_music_webview::run_cli(&out_path);
                return;
            }
        }
        if arg == natki_native::ytmusic_webview::LOGIN_FLAG {
            if let Some(out_path) = args.next() {
                natki_native::ytmusic_webview::run_cli(&out_path);
                return;
            }
        }
        if arg == natki_native::potoken_webview::MINT_FLAG {
            if let (Some(in_path), Some(out_path)) = (args.next(), args.next()) {
                natki_native::potoken_webview::run_cli(&in_path, &out_path);
                return;
            }
        }
    }
    natki_native::run();
}
