//! Android tablet spike: MapSloth on Slint's Android backend.

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("mapsloth"),
    );
    log::info!("android_main started");
    slint::android::init(app).expect("Slint's Android backend");
    hello();
}

#[cfg(target_os = "android")]
fn hello() {
    slint::slint! {
        export component Hello inherits Window {
            background: #1d2a1f;
            Rectangle {
                width: 60%; height: 40%;
                background: #6cbf6c;
                border-radius: 24px;
                Text { text: "MapSloth spike: Slint on Android"; font-size: 32px; color: #10170f; }
            }
        }
    }
    let ui = Hello::new().expect("window");
    log::info!("window scale factor {}", slint::ComponentHandle::window(&ui).scale_factor());
    ui.run().expect("event loop");
}
