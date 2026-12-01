//! Syphon sender (macOS): publishes frames through Syphon's own framework
//! (BSD licence, github.com/Syphon/Syphon-Framework), so every Syphon client
//! — Resolume, MadMapper, Millumin, OBS, NDI bridges — lists the output.
//!
//! The framework is loaded at run time from the app bundle
//! (`Contents/Frameworks/Syphon.framework`) or `CUED_SYPHON_FRAMEWORK`, and
//! driven through the Objective-C runtime: `SyphonMetalServer` takes a Metal
//! texture we fill from the compositor's read-back. Two textures alternate so
//! a frame is never overwritten while Syphon is still copying it.

use std::ffi::{c_void, CString};
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send, msg_send_id};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

#[repr(C)]
#[derive(Clone, Copy)]
struct MtlOrigin {
    x: usize,
    y: usize,
    z: usize,
}
unsafe impl Encode for MtlOrigin {
    const ENCODING: Encoding =
        Encoding::Struct("?", &[usize::ENCODING, usize::ENCODING, usize::ENCODING]);
}
#[repr(C)]
#[derive(Clone, Copy)]
struct MtlSize {
    w: usize,
    h: usize,
    d: usize,
}
unsafe impl Encode for MtlSize {
    const ENCODING: Encoding =
        Encoding::Struct("?", &[usize::ENCODING, usize::ENCODING, usize::ENCODING]);
}
#[repr(C)]
#[derive(Clone, Copy)]
struct MtlRegion {
    origin: MtlOrigin,
    size: MtlSize,
}
unsafe impl Encode for MtlRegion {
    const ENCODING: Encoding = Encoding::Struct("?", &[MtlOrigin::ENCODING, MtlSize::ENCODING]);
}
unsafe impl RefEncode for MtlRegion {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

/// MTLPixelFormatBGRA8Unorm.
const BGRA8: usize = 80;
/// MTLTextureUsageShaderRead.
const USAGE_SHADER_READ: usize = 1;

#[link(name = "Metal", kind = "framework")]
extern "C" {
    fn MTLCreateSystemDefaultDevice() -> *mut AnyObject;
}

/// Load Syphon.framework once; `Err` explains where it looked.
pub(crate) fn load_framework() -> Result<(), String> {
    static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            let mut candidates = Vec::new();
            if let Some(p) = std::env::var_os("CUED_SYPHON_FRAMEWORK") {
                candidates.push(std::path::PathBuf::from(p));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(contents) = exe.parent().and_then(|p| p.parent()) {
                    candidates.push(contents.join("Frameworks/Syphon.framework"));
                }
            }
            for fw in &candidates {
                let bin = fw.join("Syphon");
                let Ok(c) = CString::new(bin.to_string_lossy().as_bytes()) else {
                    continue;
                };
                let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
                if !h.is_null() && AnyClass::get("SyphonMetalServer").is_some() {
                    return Ok(());
                }
            }
            Err("Syphon.framework was not found in the app".into())
        })
        .clone()
}

pub(crate) fn system_device() -> Result<Retained<AnyObject>> {
    let raw = unsafe { MTLCreateSystemDefaultDevice() };
    unsafe { Retained::from_raw(raw) }.ok_or_else(|| anyhow!("no Metal device"))
}

/// A Metal BGRA8 texture of `w`×`h`.
pub(crate) fn new_texture(device: &AnyObject, w: u32, h: u32) -> Result<Retained<AnyObject>> {
    unsafe {
        let desc: Retained<AnyObject> = msg_send_id![
            class!(MTLTextureDescriptor),
            texture2DDescriptorWithPixelFormat: BGRA8,
            width: w as usize,
            height: h as usize,
            mipmapped: Bool::NO
        ];
        let _: () = msg_send![&desc, setUsage: USAGE_SHADER_READ];
        let tex: Option<Retained<AnyObject>> =
            msg_send_id![device, newTextureWithDescriptor: &*desc];
        tex.ok_or_else(|| anyhow!("could not create a {w}×{h} Metal texture"))
    }
}

fn region(w: u32, h: u32) -> MtlRegion {
    MtlRegion {
        origin: MtlOrigin { x: 0, y: 0, z: 0 },
        size: MtlSize {
            w: w as usize,
            h: h as usize,
            d: 1,
        },
    }
}

/// A texture and the command buffer that last published it.
type FrameSlot = Option<(Retained<AnyObject>, Option<Retained<AnyObject>>)>;

/// One Syphon server.
pub struct SyphonSender {
    name: String,
    device: Retained<AnyObject>,
    queue: Retained<AnyObject>,
    server: Retained<AnyObject>,
    /// Two textures (and the command buffer that last used each).
    textures: [FrameSlot; 2],
    size: (u32, u32),
    next: usize,
}

// Metal and Syphon objects may be used from any one thread at a time; the
// sender lives on its output's render thread.
unsafe impl Send for SyphonSender {}

impl SyphonSender {
    pub fn new(name: &str) -> Result<Self> {
        load_framework().map_err(|e| anyhow!(e))?;
        let device = system_device()?;
        unsafe {
            let queue: Option<Retained<AnyObject>> = msg_send_id![&device, newCommandQueue];
            let queue = queue.ok_or_else(|| anyhow!("no Metal command queue"))?;
            let cls = AnyClass::get("SyphonMetalServer")
                .ok_or_else(|| anyhow!("SyphonMetalServer missing"))?;
            let alloc: Allocated<AnyObject> = msg_send_id![cls, alloc];
            let server: Option<Retained<AnyObject>> = msg_send_id![
                alloc,
                initWithName: &*NSString::from_str(name),
                device: &*device,
                options: std::ptr::null::<AnyObject>()
            ];
            let server = server.ok_or_else(|| anyhow!("Syphon server could not start"))?;
            Ok(Self {
                name: name.into(),
                device,
                queue,
                server,
                textures: [None, None],
                size: (0, 0),
                next: 0,
            })
        }
    }

    /// The server's description (what clients connect with).
    #[cfg(test)]
    pub(crate) fn server_description(&self) -> Retained<AnyObject> {
        unsafe { msg_send_id![&self.server, serverDescription] }
    }
}

impl super::video_tap::FrameSink for SyphonSender {
    fn send(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<()> {
        if self.size != (w, h) {
            self.textures = [None, None];
            self.size = (w, h);
        }
        autoreleasepool(|_| unsafe {
            let slot = &mut self.textures[self.next];
            if slot.is_none() {
                *slot = Some((new_texture(&self.device, w, h)?, None));
            }
            let (tex, last_cmd) = slot.as_mut().expect("texture");
            // Wait (rarely, briefly) until Syphon finished copying this one.
            if let Some(cmd) = last_cmd.take() {
                let _: () = msg_send![&cmd, waitUntilCompleted];
            }
            let _: () = msg_send![
                &**tex,
                replaceRegion: region(w, h),
                mipmapLevel: 0usize,
                withBytes: bgra.as_ptr() as *const c_void,
                bytesPerRow: (w as usize) * 4
            ];
            let cmd: Option<Retained<AnyObject>> = msg_send_id![&self.queue, commandBuffer];
            let cmd = cmd.ok_or_else(|| anyhow!("no Metal command buffer"))?;
            let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64));
            let _: () = msg_send![
                &self.server,
                publishFrameTexture: &**tex,
                onCommandBuffer: &*cmd,
                imageRegion: rect,
                flipped: Bool::NO
            ];
            let _: () = msg_send![&cmd, commit];
            *last_cmd = Some(cmd);
            self.next = 1 - self.next;
            Ok(())
        })
    }

    fn describe(&self) -> String {
        format!("Syphon server \"{}\"", self.name)
    }

    fn wants_bgra(&self) -> bool {
        true
    }
}

impl Drop for SyphonSender {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![&self.server, stop];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::video_tap::FrameSink;
    use super::*;

    /// Acts as a Syphon client would: connects to the server's description
    /// and reads back the published pixels. Needs Syphon.framework
    /// (CI builds it and sets CUED_SYPHON_FRAMEWORK); without it the test
    /// says so and checks only that the sender reports the missing framework.
    #[test]
    fn a_client_receives_the_published_pixels() {
        if std::env::var_os("CUED_SYPHON_FRAMEWORK").is_none() {
            let err = SyphonSender::new("Cued test")
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
            assert!(err.contains("Syphon.framework"), "{err}");
            eprintln!("CUED_SYPHON_FRAMEWORK not set: client round-trip not run");
            return;
        }
        let mut sender = SyphonSender::new("Cued test").expect("Syphon server");
        // 2×2 BGRA: blue, green / red, white.
        let px: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        sender.send(2, 2, &px).expect("publish");

        autoreleasepool(|_| unsafe {
            let desc = sender.server_description();
            let cls = AnyClass::get("SyphonMetalClient").expect("SyphonMetalClient");
            let alloc: Allocated<AnyObject> = msg_send_id![cls, alloc];
            let client: Option<Retained<AnyObject>> = msg_send_id![
                alloc,
                initWithServerDescription: &*desc,
                device: &*sender.device,
                options: std::ptr::null::<AnyObject>(),
                newFrameHandler: None::<&block2::Block<dyn Fn(*mut AnyObject)>>
            ];
            let client = client.expect("client");
            let mut got = Vec::new();
            for _ in 0..40 {
                sender.send(2, 2, &px).expect("publish");
                std::thread::sleep(std::time::Duration::from_millis(50));
                let frame: Option<Retained<AnyObject>> = msg_send_id![&client, newFrameImage];
                if let Some(tex) = frame {
                    let mut buf = vec![0u8; 16];
                    let _: () = msg_send![
                        &tex,
                        getBytes: buf.as_mut_ptr() as *mut c_void,
                        bytesPerRow: 8usize,
                        fromRegion: region(2, 2),
                        mipmapLevel: 0usize
                    ];
                    got = buf;
                    if got == px {
                        break;
                    }
                }
            }
            let _: () = msg_send![&client, stop];
            assert_eq!(got, px, "client sees exactly the published pixels");
        });
    }
}
