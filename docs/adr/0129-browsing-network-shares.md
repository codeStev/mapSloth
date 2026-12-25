# 0129. Browsing network shares

- Status: Proposed
- Date: 2026-12-25
- Refines: [0117](0117-asset-packs-from-network-shares.md) (how a share is named, and what is kept of it)

## Context
Under 0117 a share is typed as one address, `server/share/folder`, and connecting imports all packs in it. Typing a long path on a tablet is cumbersome, a mistake shows only as an error, and another folder on the same server needs the whole form again, login included.

Folders are listed by smbj. A server's *shares* aren't files, though: they are asked for with a remote procedure call (`NetrShareEnum` of MS-SRVS, over DCE/RPC in the pipe `srvsvc`), which smbj lacks.

## Considered Options
1. **Our own call** over smbj's pipes: two requests and one answer to read.
2. smbj-rpc (`com.rapid7.client:dcerpc`, BSD-3-Clause, before 1.0): maintained, but built against smbj 0.12 (we use 0.15), and it brings Guava, commons-io and commons-lang3 into the APK for this one call.
3. The share's name stays typed, only folders are browsed.

## Decision
Option 1, in `platform/ShareNames.kt`.
- **In the app:** server (name or IP address), port (empty: 445), user and password; *Connect* shows the server's shares. A tap opens a share or folder. Folders and single `.dungeondraft_pack` files are ticked, also in several folders, and imported together; a ticked folder brings all packs in it and its subfolders.
- **Kept per server**, once connecting worked: its login, and the folders and packs imported from it. *Browse* goes on without typing anything, *Refresh* imports those again (new packs, missing images). Entries of 0117 are read and become one per server, with the login added last.
- **Servers that don't tell their shares:** the name can be added to the server (`nas/maps`), and shares packs came from are offered.
- **Ports:** `ShareClient` takes a `Server` and paths that start with the share: `list` (one folder, or the shares), `find` (packs in subfolders), `size`, `read`. Addresses of packs stay as they were, so packs already imported are still found.

## Consequences
- One login per server: shares of one server with different users aren't supported at the same time.
- Hidden shares (`C$`) aren't listed, but can be typed.
- Reading a binary answer is our own code: lengths are checked, and it is tested with made-up answers and against Samba.
- Still no search for servers in the network.
