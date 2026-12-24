# 0117. Asset packs from network shares on Android

- Status: Proposed
- Date: 2026-12-24
- Refines: [0116](0116-packs-read-through-an-address.md) (another source of pack files), [0111](0111-api-keys-and-certificates-on-android.md) (another kind of secret)

## Context
Packs often lie on a home server, and a tablet has little room for many gigabytes of them. Android can't mount a Windows (SMB) share. On the desktop the operating system does that, and MapSloth sees ordinary paths.

## Considered Options
1. **An SMB client in the Kotlin app:** smbj (Apache-2.0, SMB 2 and 3, broadly used on Android).
2. jcifs-ng: LGPL, against 0057.
3. An SMB client in Rust: the pure Rust ones are young, `libsmbclient` is GPL and has to be built for Android.
4. Leaving it to other apps through the file picker (0116): those that serve SMB often only stream, which can't be read in parts.

## Decision
Option 1.
- **Ports:** `ShareClient` in `bridge` (list, size, read), `SmbShareClient` in `platform`. `NetworkShares` in `bridge` knows the shares and answers for addresses that start with `smb://`.
- **In the app:** *Network share…* in the library, with address (`server/share/folder`), user (empty: guest) and password. Connecting imports all packs in the folder and its subfolders. A share is kept only once that worked.
- **Logins** are kept in the vault of 0111, all shares as one secret. They never reach Rust.
- **Images already used:** the asset adapter keeps images it reads from any remote file by content hash in `<assets>/cache`, up to 1 GiB; the least recently used go first. This holds for the packs of 0116 too.
- **Server gone:** it isn't asked again for 30 seconds, since each try takes seconds and a map has many images. The app says once that it can't be reached. Importing again asks at once and tries the missing images again; for that, an import now forgets failed images, on the desktop too.
- **Tests** run against a real Samba server that CI starts (`android/test-samba.sh`); without `MAPSLOTH_TEST_SMB` that one test is skipped.

## Consequences
- The first import reads every pack in full to hash its images, which takes long on slow Wi-Fi.
- smbj brings Bouncy Castle, mbassador, asn-one and slf4j; all licences are permissive. The APK grows by some megabytes.
- No search for servers in the network: the address has to be typed.
- SMB 1 isn't supported, nor Kerberos logins.
- The desktop needs nothing: a declared Android feature without a session intent.
