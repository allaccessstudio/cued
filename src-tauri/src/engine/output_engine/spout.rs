//! Spout sender (Windows): publishes frames as a DirectX 11 shared texture
//! registered the way the Spout 2 SDK does (BSD-2, github.com/leadedge/Spout2,
//! SpoutSenderNames.cpp / SpoutSharedMemory.cpp / SpoutFrameCount.cpp), so
//! any Spout receiver — Resolume, TouchDesigner, OBS, MadMapper, NDI bridges —
//! lists it.
//!
//! Protocol, as implemented by the SDK:
//! * "SpoutSenderNames": shared memory of MaxSenders (64) × 256-byte
//!   NUL-terminated names, kept sorted, ended by an empty entry; guarded by
//!   the named mutex "SpoutSenderNames_mutex" (67 ms waits).
//! * A map named after the sender holding `SharedTextureInfo` (280 bytes):
//!   share handle, width, height, DXGI format, usage, 256-byte description
//!   (the program path), partner id (bit 31 = CPU sharing).
//! * "ActiveSenderName": 256 bytes, the most recent sender.
//! * "<name>_SpoutAccessMutex" around texture writes, and the
//!   "<name>_Count_Semaphore" frame counter (released by 2 per new frame).
//!
//! Frames arrive on the CPU (the compositor's read-back) and are uploaded
//! to the shared texture with `UpdateSubresource`, which works on every
//! GPU without GL/DX interop.

use std::collections::BTreeSet;
use std::ffi::CString;

use anyhow::{anyhow, Context, Result};
use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, HMODULE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIResource;
use windows::Win32::System::Memory::{
    CreateFileMappingA, MapViewOfFile, UnmapViewOfFile, VirtualQuery, FILE_MAP_ALL_ACCESS,
    MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateMutexA, CreateSemaphoreA, ReleaseMutex, ReleaseSemaphore, WaitForSingleObject,
};

/// SpoutMaxSenderNameLen.
pub(crate) const NAME_LEN: usize = 256;
/// Default MaxSenders (Spout 2.007).
pub(crate) const MAX_SENDERS: usize = 64;
/// sizeof(SharedTextureInfo).
pub(crate) const INFO_LEN: usize = 280;
/// Mutex wait used throughout the SDK.
const WAIT_MS: u32 = 67;

fn cstr(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| anyhow!("name contains a NUL"))
}

/// A named shared-memory block with the SDK's companion "<name>_mutex".
pub(crate) struct NamedMap {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    mutex: HANDLE,
    len: usize,
}

// The handles are process-wide kernel objects; access is serialised by the
// named mutex.
unsafe impl Send for NamedMap {}

impl NamedMap {
    /// Create, or open if another app made it, the map `name` of `size` bytes.
    pub(crate) fn create(name: &str, size: usize) -> Result<Self> {
        let cname = cstr(name)?;
        let mname = cstr(&format!("{name}_mutex"))?;
        unsafe {
            let map = CreateFileMappingA(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                PCSTR(cname.as_ptr() as _),
            )
            .with_context(|| format!("CreateFileMapping {name}"))?;
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
            if view.Value.is_null() {
                let _ = CloseHandle(map);
                return Err(anyhow!("MapViewOfFile {name}: {:?}", GetLastError()));
            }
            // An existing map keeps the size its creator chose.
            let mut info = MEMORY_BASIC_INFORMATION::default();
            let got = VirtualQuery(
                Some(view.Value),
                &mut info,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            let len = if got == 0 {
                size
            } else {
                info.RegionSize.min(size.max(info.RegionSize))
            };
            let mutex = CreateMutexA(None, false, PCSTR(mname.as_ptr() as _))
                .with_context(|| format!("mutex {name}"))?;
            Ok(Self {
                map,
                view,
                mutex,
                len,
            })
        }
    }

    /// Run `f` on the bytes while holding the mutex. `None` if it timed out.
    pub(crate) fn with<R>(&mut self, f: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
        unsafe {
            let w = WaitForSingleObject(self.mutex, WAIT_MS);
            if w != WAIT_OBJECT_0 && w != WAIT_ABANDONED {
                return None;
            }
            let bytes = std::slice::from_raw_parts_mut(self.view.Value as *mut u8, self.len);
            let r = f(bytes);
            let _ = ReleaseMutex(self.mutex);
            Some(r)
        }
    }
}

impl Drop for NamedMap {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
            let _ = CloseHandle(self.mutex);
        }
    }
}

/// Names in a "SpoutSenderNames" buffer (up to the first empty entry).
pub(crate) fn read_names(buf: &[u8]) -> BTreeSet<Vec<u8>> {
    let mut out = BTreeSet::new();
    for entry in buf.as_chunks::<NAME_LEN>().0.iter().take(MAX_SENDERS) {
        let end = entry.iter().position(|&b| b == 0).unwrap_or(NAME_LEN - 1);
        if end == 0 {
            break;
        }
        out.insert(entry[..end].to_vec());
    }
    out
}

/// Write `names` (sorted, like std::set) and the terminating empty entry.
pub(crate) fn write_names(buf: &mut [u8], names: &BTreeSet<Vec<u8>>) {
    let slots = (buf.len() / NAME_LEN).min(MAX_SENDERS);
    let mut i = 0;
    for n in names.iter().take(slots) {
        let e = &mut buf[i * NAME_LEN..(i + 1) * NAME_LEN];
        e.fill(0);
        let len = n.len().min(NAME_LEN - 1);
        e[..len].copy_from_slice(&n[..len]);
        i += 1;
    }
    if i < slots {
        buf[i * NAME_LEN] = 0;
    }
}

/// Encode a SharedTextureInfo.
pub(crate) fn encode_info(
    share: u32,
    w: u32,
    h: u32,
    format: u32,
    description: &str,
    partner: u32,
) -> [u8; INFO_LEN] {
    let mut b = [0u8; INFO_LEN];
    b[0..4].copy_from_slice(&share.to_le_bytes());
    b[4..8].copy_from_slice(&w.to_le_bytes());
    b[8..12].copy_from_slice(&h.to_le_bytes());
    b[12..16].copy_from_slice(&format.to_le_bytes());
    // usage (16..20) = 0
    let d = description.as_bytes();
    let n = d.len().min(255);
    b[20..20 + n].copy_from_slice(&d[..n]);
    b[276..280].copy_from_slice(&partner.to_le_bytes());
    b
}

/// A D3D11 device: the GPU, or WARP (software) where there is none.
pub(crate) fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let try_type = |t: D3D_DRIVER_TYPE| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                None,
                t,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        Ok((device.context("no device")?, context.context("no context")?))
    };
    try_type(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| try_type(D3D_DRIVER_TYPE_WARP))
}

/// One Spout sender.
pub struct SpoutSender {
    name: String,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    texture: Option<(ID3D11Texture2D, u32, u32)>,
    names: NamedMap,
    info: NamedMap,
    active: NamedMap,
    access: HANDLE,
    frames: HANDLE,
}

unsafe impl Send for SpoutSender {}

impl SpoutSender {
    /// Register `name` (made unique with "_1", "_2"… like the SDK).
    pub fn new(name: &str) -> Result<Self> {
        let (device, context) = create_device().context("Direct3D 11 is not available")?;
        let mut names = NamedMap::create("SpoutSenderNames", MAX_SENDERS * NAME_LEN)?;
        let unique = names
            .with(|buf| {
                let mut set = read_names(buf);
                if set.len() >= MAX_SENDERS {
                    return Err(anyhow!("Spout already has {MAX_SENDERS} senders"));
                }
                let mut chosen = name.to_string();
                let mut i = 1;
                while set.contains(chosen.as_bytes()) {
                    chosen = format!("{name}_{i}");
                    i += 1;
                }
                set.insert(chosen.as_bytes().to_vec());
                write_names(buf, &set);
                Ok(chosen)
            })
            .context("Spout sender list is busy")??;
        let info = NamedMap::create(&unique, INFO_LEN)?;
        let mut active = NamedMap::create("ActiveSenderName", NAME_LEN)?;
        active.with(|b| {
            b.fill(0);
            let n = unique.len().min(NAME_LEN - 1);
            b[..n].copy_from_slice(&unique.as_bytes()[..n]);
        });
        let (access, frames) = unsafe {
            let a = cstr(&format!("{unique}_SpoutAccessMutex"))?;
            let f = cstr(&format!("{unique}_Count_Semaphore"))?;
            (
                CreateMutexA(None, false, PCSTR(a.as_ptr() as _))?,
                CreateSemaphoreA(None, 1, i32::MAX, PCSTR(f.as_ptr() as _))?,
            )
        };
        Ok(Self {
            name: unique,
            device,
            context,
            texture: None,
            names,
            info,
            active,
            access,
            frames,
        })
    }

    /// The name receivers list (may carry a "_1" suffix).
    pub fn name(&self) -> &str {
        &self.name
    }

    fn ensure_texture(&mut self, w: u32, h: u32) -> Result<()> {
        if matches!(self.texture, Some((_, tw, th)) if tw == w && th == h) {
            return Ok(());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut tex = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex)) }
            .context("shared texture")?;
        let tex = tex.context("no texture")?;
        let handle = unsafe { tex.cast::<IDXGIResource>()?.GetSharedHandle()? };
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        // Legacy share handles are 32-bit values, as the SDK stores them.
        let info = encode_info(
            handle.0 as usize as u32,
            w,
            h,
            DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            &exe,
            0x8000_0000,
        );
        self.info
            .with(|b| b[..INFO_LEN].copy_from_slice(&info))
            .context("Spout sender info is busy")?;
        self.texture = Some((tex, w, h));
        Ok(())
    }
}

impl super::video_tap::FrameSink for SpoutSender {
    fn send(&mut self, w: u32, h: u32, bgra: &[u8]) -> Result<()> {
        self.ensure_texture(w, h)?;
        let Some((tex, _, _)) = &self.texture else {
            return Ok(());
        };
        unsafe {
            let wait = WaitForSingleObject(self.access, WAIT_MS);
            let locked = wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED;
            self.context
                .UpdateSubresource(tex, 0, None, bgra.as_ptr() as _, w * 4, 0);
            self.context.Flush();
            if locked {
                let _ = ReleaseMutex(self.access);
            }
            // New-frame signal for receivers that count frames.
            if WaitForSingleObject(self.frames, 0) == WAIT_OBJECT_0 {
                let _ = ReleaseSemaphore(self.frames, 2, None);
            }
        }
        Ok(())
    }

    fn describe(&self) -> String {
        format!("Spout sender \"{}\"", self.name())
    }

    fn wants_bgra(&self) -> bool {
        true
    }
}

impl Drop for SpoutSender {
    fn drop(&mut self) {
        let me = self.name.as_bytes().to_vec();
        let mut first = None;
        self.names.with(|buf| {
            let mut set = read_names(buf);
            set.remove(&me);
            write_names(buf, &set);
            first = set.iter().next().cloned();
        });
        self.active.with(|b| {
            let current = b
                .iter()
                .position(|&c| c == 0)
                .map(|n| b[..n].to_vec())
                .unwrap_or_default();
            if current == me {
                b.fill(0);
                if let Some(f) = &first {
                    let n = f.len().min(NAME_LEN - 1);
                    b[..n].copy_from_slice(&f[..n]);
                }
            }
        });
        unsafe {
            let _ = CloseHandle(self.access);
            let _ = CloseHandle(self.frames);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::video_tap::FrameSink;
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_USAGE_STAGING,
    };

    #[test]
    fn name_list_round_trips_sorted_and_terminated() {
        let mut buf = vec![0xAAu8; 4 * NAME_LEN];
        let set: BTreeSet<Vec<u8>> = [b"b".to_vec(), b"a".to_vec()].into();
        write_names(&mut buf, &set);
        assert_eq!(&buf[..2], b"a\0");
        assert_eq!(buf[2 * NAME_LEN], 0, "terminated after the last name");
        assert_eq!(read_names(&buf), set);
    }

    /// Acts as a Spout receiver would: finds the sender in the registry,
    /// reads its info, opens the shared texture on another device and
    /// checks the pixels.
    #[test]
    fn a_receiver_finds_the_sender_and_reads_its_pixels() {
        let base = format!("Cued test {}", std::process::id());
        let mut sender = SpoutSender::new(&base).expect("sender");
        // Second sender with the same name gets the SDK's "_1" suffix.
        let twin = SpoutSender::new(&base).expect("twin");
        assert_eq!(twin.name(), format!("{base}_1"));

        // 2×2 BGRA: blue, green / red, white.
        let px: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        sender.send(2, 2, &px).expect("send");

        let mut names = NamedMap::create("SpoutSenderNames", MAX_SENDERS * NAME_LEN).unwrap();
        let listed = names.with(|b| read_names(b)).unwrap();
        assert!(
            listed.contains(base.as_bytes()) && listed.contains(format!("{base}_1").as_bytes())
        );

        let mut info = NamedMap::create(&base, INFO_LEN).unwrap();
        let raw = info.with(|b| b[..INFO_LEN].to_vec()).unwrap();
        let u = |o: usize| u32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
        assert_eq!(
            (u(4), u(8), u(12)),
            (2, 2, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)
        );
        assert_eq!(u(276), 0x8000_0000);

        let (device, context) = create_device().unwrap();
        let mut shared: Option<ID3D11Texture2D> = None;
        unsafe { device.OpenSharedResource(HANDLE(u(0) as usize as *mut _), &mut shared) }
            .expect("open shared texture");
        let shared = shared.unwrap();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 2,
            Height: 2,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging)) }.unwrap();
        let staging = staging.unwrap();
        let mut got = Vec::new();
        unsafe {
            context.CopyResource(&staging, &shared);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            for row in 0..2 {
                let p = (m.pData as *const u8).add(row * m.RowPitch as usize);
                got.extend_from_slice(std::slice::from_raw_parts(p, 8));
            }
            context.Unmap(&staging, 0);
        }
        assert_eq!(got, px, "receiver sees exactly the sent pixels");

        drop(twin);
        drop(sender);
        let after = names.with(|b| read_names(b)).unwrap();
        assert!(!after.contains(base.as_bytes()), "unregistered on drop");
    }
}
