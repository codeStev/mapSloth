#!/bin/sh
# Builds and installs the spike APK on the tablet (adb device in $DEVICE),
# signed with the Android debug keystore.
set -e
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_ROOT="${ANDROID_NDK_ROOT:-$(ls -d "$ANDROID_HOME"/ndk/* | tail -1)}"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
export CARGO_APK_RELEASE_KEYSTORE="${CARGO_APK_RELEASE_KEYSTORE:-$HOME/.android/debug.keystore}"
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD="${CARGO_APK_RELEASE_KEYSTORE_PASSWORD:-android}"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")"
cargo apk build --lib --release --target aarch64-linux-android "$@"
adb ${DEVICE:+-s "$DEVICE"} install -r target/release/apk/mapsloth-spike.apk
