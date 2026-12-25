# 0136. Packs are read in large pieces when importing

- Status: Proposed
- Date: 2026-12-25
- Refines: [0116](0116-packs-read-through-an-address.md) (`RemoteFiles`), [0117](0117-asset-packs-from-network-shares.md) (packs from network shares), [0023](0023-asset-store-indexes-packs-in-place.md) (importing reads every image)

## Context
An import reads every image of a pack to hash it. It did so on one thread per processor core already, but image by image, and over the network each image took two requests: the file's size and the image. A pack of 8000 images took 16,000 requests, each waiting for the server's answer. On Wi-Fi an answer takes some milliseconds, so most of the import was waiting, not transferring.

Measured with a synthetic pack (8000 images, 376 MB) over a simulated line of 60 MB/s, which needs 6.3 s for the bytes alone:

| Answer time | Image by image | In pieces of 1 MiB |
|---|---|---|
| 2 ms | 12.5 s | 6.7 s |
| 10 ms | 43.9 s | 6.8 s |

Reading alone through smbj from a Samba server, over a line delayed the same way, showed the same: at 20 ms 7.6 MB/s image by image and 55 MB/s in pieces.

## Considered Options
1. **Neighbouring images in one read of up to 1 MiB, in the file's order.**
2. More threads that read image by image: hides some of the waiting, but 16,000 requests stay, and each thread costs the server and the tablet.
3. Several packs at once: the packs would share the same line, progress and errors would be harder to tell, and the index has one writer.
4. Not reading the images when importing, only the pack's file table: the fastest, but maps name images by content hash (0009), which would be missing until an image is first used; maps couldn't find their images.

## Decision
Option 1, for every pack file, local ones too (a hard disk reads fastest in order).
- `runs` in the asset adapter sorts a pack's images by position and puts neighbours together, up to 1 MiB: what SMB servers answer with one request. Threads take the next piece whenever they are free, at least four, so the line stays busy while others hash.
- A remote read of up to 1 MiB no longer asks for the file's size first. It fails by itself past the file's end. Larger ones still ask, so a damaged pack can't make MapSloth reserve any amount of memory. `RemoteFiles::read` therefore reports a missing file as `NotFound`, as both implementations did already.
- The pack's file table is read in pieces of the same size.

## Consequences
- The import is about as fast as the line. All bytes of all packs still have to come over it once: 100 GB at 30 MB/s take about an hour.
- What lies between two images in a piece is read along; pack files hold them back to back.
- Progress moves in steps of a piece, not of an image.
- Importing takes up to 1 MiB per thread, or the size of the largest images.
