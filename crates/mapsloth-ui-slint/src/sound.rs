//! Door sound previews (ADR-0085, ADR-0086): the VTT's own audio, fetched
//! through a VTT connection's relay, decoded (Ogg Vorbis, `lewton`) and played (`rodio`) on
//! a background thread: opening, a moment, closing.

use std::{
    collections::HashMap,
    io::Cursor,
    num::NonZero,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use lewton::inside_ogg::OggStreamReader;
use mapsloth_session::domain::door::DoorSound;
use mapsloth_session::plugin_api::DoorSoundFiles;
use rodio::{DeviceSinkBuilder, Float, Player, buffer::SamplesBuffer};
use slint::ComponentHandle;

use crate::{MainWindow, State, generated::ExportState};

/// Sounds fetched so far, and whether one is playing.
#[derive(Default)]
pub struct Sounds {
    cache: Arc<Mutex<HashMap<DoorSound, Arc<DoorSoundFiles>>>>,
    playing: Arc<AtomicBool>,
}

/// Plays `sound` as the VTT of the connection sent with last plays it.
pub fn preview(ui: &MainWindow, s: &mut State, sound: DoorSound) {
    if s.sounds.playing.swap(true, Ordering::SeqCst) {
        return;
    }
    let cached = s
        .sounds
        .cache
        .lock()
        .ok()
        .and_then(|c| c.get(&sound).cloned());
    let source = s.session.vtt_sound_source();
    if cached.is_none() && source.is_none() {
        s.sounds.playing.store(false, Ordering::SeqCst);
        s.status = "Door sound previews come from your VTT: send a map to an open world once (File › VTT connections… sets up the connection)".into();
        return;
    }
    s.status = format!("Playing “{}”…", sound.label());
    let (cache, playing, weak) = (
        Arc::clone(&s.sounds.cache),
        Arc::clone(&s.sounds.playing),
        ui.as_weak(),
    );
    thread::spawn(move || {
        let result = (|| {
            let files = match cached {
                Some(files) => files,
                None => {
                    let (link, connection, world) = source.ok_or("no VTT connection")?;
                    let files = Arc::new(
                        link.door_sound(&connection, &world, sound)
                            .map_err(|e| e.to_string())?,
                    );
                    if let Ok(mut c) = cache.lock() {
                        c.insert(sound, Arc::clone(&files));
                    }
                    files
                }
            };
            play(&[&files.open, &files.close])
        })();
        playing.store(false, Ordering::SeqCst);
        let message = match result {
            Ok(()) => String::new(),
            Err(e) => format!("Could not play the door sound: {e}"),
        };
        if !message.is_empty() {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.global::<ExportState>()
                    .invoke_vtt_progress(message.into())
            });
        }
    });
}

/// Plays the Ogg Vorbis `files` one after the other, a moment apart;
/// returns when they are done.
fn play(files: &[&[u8]]) -> Result<(), String> {
    let sink = DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
    let player = Player::connect_new(sink.mixer());
    for (i, file) in files.iter().enumerate() {
        if i > 0 {
            thread::sleep(Duration::from_millis(400));
        }
        player.append(decode(file)?);
        player.sleep_until_end();
    }
    Ok(())
}

/// Ogg Vorbis `file` as samples.
fn decode(file: &[u8]) -> Result<SamplesBuffer, String> {
    let mut reader = OggStreamReader::new(Cursor::new(file)).map_err(|e| e.to_string())?;
    let channels = NonZero::new(u16::from(reader.ident_hdr.audio_channels))
        .ok_or("the sound has no channels")?;
    let rate = NonZero::new(reader.ident_hdr.audio_sample_rate).ok_or("the sound has no rate")?;
    let mut samples: Vec<Float> = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? {
        samples.extend(packet.into_iter().map(|s| Float::from(s) / 32768.0));
    }
    Ok(SamplesBuffer::new(channels, rate, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_files_are_reported_not_played() {
        assert!(decode(b"not a sound").is_err());
    }

    /// Decodes a real door sound: set `MAPSLOTH_DOOR_SOUND` to an Ogg
    /// Vorbis file (e.g. one of Foundry's `sounds/doors/…`) and run with
    /// `--ignored`.
    #[test]
    #[ignore = "needs a sound file"]
    fn a_vtt_door_sound_decodes() {
        let Ok(path) = std::env::var("MAPSLOTH_DOOR_SOUND") else {
            return;
        };
        let file = std::fs::read(path).unwrap();
        let samples = decode(&file).unwrap();
        assert!(rodio::Source::total_duration(&samples).is_some_and(|d| d.as_millis() > 100));
    }

    /// Plays `MAPSLOTH_DOOR_SOUND` twice (opening, closing) on the default
    /// output, with `--ignored`. It sounds: point it at a silent output
    /// (e.g. `PIPEWIRE_NODE=<null sink>`).
    #[test]
    #[ignore = "plays a sound"]
    fn a_vtt_door_sound_plays() {
        let Ok(path) = std::env::var("MAPSLOTH_DOOR_SOUND") else {
            return;
        };
        let file = std::fs::read(path).unwrap();
        play(&[&file, &file]).unwrap();
    }
}
