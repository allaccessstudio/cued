//! Main/Backup wire format: frames of `u32` big-endian length + one kind byte
//! + payload. Kind `J` = a JSON [`Msg`], kind `D` = raw file bytes.

use std::io::{Read, Write};

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// Bumped on any incompatible change; main and backup must match.
pub const PROTOCOL_VERSION: u32 = 2;
/// Largest frame accepted (a snapshot of a very large show, or a data chunk).
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

/// A media file the main's show references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaEntry {
    /// The main's absolute path.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// Modification time, seconds since the Unix epoch.
    pub mtime: u64,
}

/// A transport action mirrored from main to backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransportEvent {
    /// A cue was fired (GO, go-to-cue, or a trigger).
    GoCue {
        list_id: uuid::Uuid,
        cue_id: uuid::Uuid,
    },
    /// Stop All (with fades).
    StopAll,
    /// Hard Stop All (panic).
    HardStopAll,
    /// Stop one cue.
    StopCue { cue_id: uuid::Uuid },
    /// Pause one cue.
    PauseCue { cue_id: uuid::Uuid },
    /// Resume one cue.
    ResumeCue { cue_id: uuid::Uuid },
    /// Playhead moved.
    Playhead {
        list_id: uuid::Uuid,
        cue_id: Option<uuid::Uuid>,
    },
    /// Another Cue List became active.
    ActiveList { list_id: uuid::Uuid },
}

/// Control messages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum Msg {
    /// Backup → main, first frame on each connection.
    Hello {
        passcode: String,
        channel: String,
        version: u32,
        /// This computer's name, shown to the others (editors).
        #[serde(default)]
        name: String,
    },
    /// Main → backup: accepted.
    Welcome { main_name: String },
    /// Main → backup: refused, with the reason to show.
    Denied { reason: String },
    /// Main → backup: the whole show (absolute paths) and its media.
    Snapshot {
        workspace: String,
        media: Vec<MediaEntry>,
        /// How many editors' edits the main had merged when it took this
        /// snapshot (editors use it to know which of their edits it holds).
        #[serde(default)]
        rev: u64,
        /// Editors: number of this version; the next [`Msg::Delta`] builds on it.
        #[serde(default)]
        seq: u64,
    },
    /// Main → editor: what changed since version `prev` (editors only; a
    /// backup always gets whole snapshots). `media` is sent when it changed.
    Delta {
        seq: u64,
        prev: u64,
        patch: super::collab::EditPatch,
        #[serde(default)]
        media: Option<Vec<MediaEntry>>,
        rev: u64,
    },
    /// Editor → main: missed a version (or could not apply it); send the
    /// whole show.
    NeedSnapshot,
    /// Editor → main: the cue this editor has selected (`None`: nothing).
    Select { cue: Option<String> },
    /// Main → backup: mirror this transport action now.
    Transport { event: TransportEvent },
    /// Main → backup: still here.
    Heartbeat,
    /// Backup → main (files channel): send this file.
    FileRequest { path: String },
    /// Main → backup: file follows as `D` frames, then `FileEnd`.
    FileBegin { path: String, size: u64, mtime: u64 },
    /// Main → backup: end of file.
    FileEnd { path: String },
    /// Main → backup: not available (or not part of the show).
    FileMissing { path: String },
    /// Editor → main: an edit. Files listed in `uploads` were sent just before
    /// (as `FileBegin` / data / `FileEnd`) and are referenced by these paths.
    Edit {
        seq: u64,
        patch: super::collab::EditPatch,
        #[serde(default)]
        uploads: Vec<String>,
    },
    /// Main → editor: edit `seq` is merged; snapshots with `rev` or later hold
    /// it. `uploads` says where each uploaded file now lives on the main.
    EditApplied {
        seq: u64,
        rev: u64,
        #[serde(default)]
        uploads: Vec<Uploaded>,
    },
    /// Main → editors: who else is editing, and on which cue.
    Peers { peers: Vec<Peer> },
}

/// Someone editing the show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    /// Their computer's name.
    pub name: String,
    /// The cue they have selected.
    #[serde(default)]
    pub cue: Option<String>,
}

/// Where an editor's uploaded file landed on the main.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    /// The editor's own path.
    pub local: String,
    /// The file on the main.
    pub main: MediaEntry,
}

/// One frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// A control message.
    Msg(Msg),
    /// A chunk of file data.
    Data(Vec<u8>),
}

/// Write one frame and flush.
pub fn write_frame(w: &mut impl Write, frame: &Frame) -> Result<()> {
    let (kind, payload) = match frame {
        Frame::Msg(m) => (b'J', serde_json::to_vec(m)?),
        Frame::Data(d) => (b'D', d.clone()),
    };
    if payload.len() + 1 > MAX_FRAME {
        bail!("frame too large ({} bytes)", payload.len());
    }
    w.write_all(&((payload.len() + 1) as u32).to_be_bytes())?;
    w.write_all(&[kind])?;
    w.write_all(&payload)?;
    w.flush()?;
    Ok(())
}

/// Read one frame.
pub fn read_frame(r: &mut impl Read) -> Result<Frame> {
    read_frame_max(r, MAX_FRAME)
}

/// Largest frame accepted before the peer has proved it knows the passcode
/// (a `Hello` is a few hundred bytes).
pub const MAX_HELLO_FRAME: usize = 16 * 1024;

/// Read one frame of at most `max` bytes. The buffer grows as data actually
/// arrives, so a peer announcing a huge frame and sending nothing costs no
/// memory.
pub fn read_frame_max(r: &mut impl Read, max: usize) -> Result<Frame> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > max {
        bail!("bad frame length {len}");
    }
    let mut buf = Vec::with_capacity(len.min(256 * 1024));
    r.take(len as u64).read_to_end(&mut buf)?;
    if buf.len() != len {
        bail!("frame cut short ({} of {len} bytes)", buf.len());
    }
    match buf[0] {
        b'J' => Ok(Frame::Msg(serde_json::from_slice(&buf[1..])?)),
        b'D' => {
            buf.remove(0);
            Ok(Frame::Data(buf))
        }
        k => bail!("unknown frame kind {k}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_auth_frames_are_small_and_lengths_are_not_trusted() {
        // A Hello fits.
        let mut b = Vec::new();
        write_frame(
            &mut b,
            &Frame::Msg(Msg::Hello {
                passcode: "pw".into(),
                channel: "control".into(),
                version: PROTOCOL_VERSION,
                name: "Sam".into(),
            }),
        )
        .unwrap();
        assert!(read_frame_max(&mut &b[..], MAX_HELLO_FRAME).is_ok());
        // A big frame before the passcode is refused outright.
        let mut big = ((MAX_HELLO_FRAME + 1) as u32).to_be_bytes().to_vec();
        big.push(b'J');
        assert!(read_frame_max(&mut &big[..], MAX_HELLO_FRAME).is_err());
        // Announcing 64 MB and sending 3 bytes is an error, not a 64 MB buffer.
        let mut liar = (MAX_FRAME as u32).to_be_bytes().to_vec();
        liar.extend_from_slice(b"Dab");
        assert!(read_frame(&mut &liar[..]).is_err());
    }

    #[test]
    fn frames_roundtrip() {
        let frames = vec![
            Frame::Msg(Msg::Hello {
                passcode: "pw".into(),
                channel: "control".into(),
                version: PROTOCOL_VERSION,
                name: "Sam".into(),
            }),
            Frame::Msg(Msg::Edit {
                seq: 3,
                patch: crate::sync::collab::EditPatch::default(),
                uploads: vec!["/a.wav".into()],
            }),
            Frame::Msg(Msg::EditApplied {
                seq: 3,
                rev: 7,
                uploads: vec![Uploaded {
                    local: "/a.wav".into(),
                    main: MediaEntry {
                        path: "/show/a.wav".into(),
                        size: 1,
                        mtime: 2,
                    },
                }],
            }),
            Frame::Msg(Msg::Transport {
                event: TransportEvent::GoCue {
                    list_id: uuid::Uuid::new_v4(),
                    cue_id: uuid::Uuid::new_v4(),
                },
            }),
            Frame::Msg(Msg::Transport {
                event: TransportEvent::Playhead {
                    list_id: uuid::Uuid::nil(),
                    cue_id: None,
                },
            }),
            Frame::Data(vec![0, 1, 2, 255]),
            Frame::Msg(Msg::Heartbeat),
        ];
        let mut buf = Vec::new();
        for f in &frames {
            write_frame(&mut buf, f).unwrap();
        }
        let mut r = std::io::Cursor::new(buf);
        for f in &frames {
            assert_eq!(&read_frame(&mut r).unwrap(), f);
        }
        assert!(read_frame(&mut r).is_err(), "end of stream");
    }

    #[test]
    fn rejects_garbage_lengths() {
        let mut r = std::io::Cursor::new(vec![0xFF, 0xFF, 0xFF, 0xFF, b'J']);
        assert!(read_frame(&mut r).is_err());
        let mut r = std::io::Cursor::new(vec![0, 0, 0, 0]);
        assert!(read_frame(&mut r).is_err());
    }
}
