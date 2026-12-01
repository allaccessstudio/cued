//! Spout sender (Windows) — filled in next; see video_tap.rs.
use anyhow::{anyhow, Result};

pub struct SpoutSender;

impl SpoutSender {
    pub fn new(_name: &str) -> Result<Self> {
        Err(anyhow!("Spout output is not available in this build yet"))
    }
}

impl super::video_tap::FrameSink for SpoutSender {
    fn send(&mut self, _w: u32, _h: u32, _rgba: &[u8]) -> Result<()> {
        Ok(())
    }
    fn describe(&self) -> String {
        "Spout".into()
    }
}
