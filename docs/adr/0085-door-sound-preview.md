# 0085. Door sound preview

- Status: Accepted (where the sounds come from superseded by 0086)
- Date: 2026-12-10
- Amends: [0081](0081-door-sounds.md) (adds a preview)

## Context and problem statement

Door sounds (ADR-0081) are picked by name from Foundry's 21 presets; without hearing them the choice is guesswork. The sounds are Foundry's own files (`sounds/doors/…/*.ogg` in its public data), part of the user's licensed Foundry, so MapSloth must not ship or copy them. Foundry serves them as static files without a login. The relay can't download them (its `/download` fails for Foundry's built-in files), and the world's reported `publicUrl` may use a certificate the system doesn't trust, so MapSloth may need Foundry's own address.

## Decision

- **Where the sounds come from:** `VttLink::door_sound(connection, sound)` returns the opening and closing audio (`DoorSoundFiles`). `FoundryVttLink` maps each preset to Foundry v14's files (`CONFIG.Wall.doorSounds`) and fetches them over HTTP from the connection's **Foundry address** (`Connection::vtt_url`, set in *VTT connections*; e.g. `http://host:30000`), else from the open world's `publicUrl` as the relay reports it. The relay's API key is never sent to Foundry. Links that can't fetch sounds return an error (the trait's default).
- **Playing:** the Door tool's *▶ Play the sound* (new doors and the selected door) asks the host through `ToolContext::preview_sound`; the UI fetches the files through the connection sent with last (else the first one set up), keeps them for the session, decodes them (Ogg Vorbis) and plays opening, a moment, closing, on a background thread; problems show in the status bar.
- **Libraries:** **`rodio`** 0.23 (only its `playback` feature: output through `cpal`, ALSA on Linux, WASAPI on Windows; MIT/Apache-2.0) and **`lewton`** 0.10 (pure-Rust Ogg Vorbis decoder, MIT/Apache-2.0). Both are pre-1.0 and the de-facto standard for this in Rust (ADR-0018). rodio's own decoders aren't used: they come from `symphonia`, which is MPL-2.0. On Linux `cpal` links the system's ALSA library (`libasound`; builds need `libasound2-dev`, as CI and the release job now install).
- **Architecture rule:** only the UI adapter depends on the audio libraries (`external-libraries.adl`: `Audio`).
- *Check connection* also tells whether door sounds can be fetched.

## Consequences

- Door sounds can be heard before choosing, exactly as Foundry plays them.
- The preview needs a VTT connection whose Foundry is reachable; without one it says so.
- Linux builds need `libasound2-dev`; the AppImage uses the system's ALSA library like other desktop libraries.
