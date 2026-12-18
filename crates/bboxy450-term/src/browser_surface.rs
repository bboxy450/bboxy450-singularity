// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Private Mach right transfer for immutable CEF frame copies.
use bbt_mux::Ulid;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained};
use objc2_io_surface::{
    IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfacePixelFormat,
    kIOSurfaceWidth,
};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder,
    MTLCommandQueue, MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor,
    MTLTextureUsage,
};
use std::{ffi::CString, io, mem::size_of};

type Port = libc::mach_port_t;
type Kernel = libc::kern_return_t;
const COMPLEX: u32 = 0x8000_0000;
const MAKE_SEND: u32 = 20;
const COPY_SEND: u32 = 19;
const SEND_RIGHT: u8 = 17;
const SEND_NOW: u32 = 0x11;
const RECEIVE: u32 = 2;
const PORT_DESCRIPTOR: u8 = 0;
const MESSAGE_ID: i32 = 0x42425846;
const INVALID_DEST: Kernel = 0x1000_0003;
#[cfg(feature = "desktop")]
const RECEIVE_TOO_LARGE: Kernel = 0x1000_4004;
const BGRA: i32 = i32::from_be_bytes(*b"BGRA");
const RGBA: i32 = i32::from_be_bytes(*b"RGBA");

#[repr(C)]
#[derive(Default)]
struct Header {
    bits: u32,
    size: u32,
    remote: Port,
    local: Port,
    voucher: Port,
    id: i32,
}

#[repr(C)]
#[derive(Default)]
struct Descriptor {
    name: Port,
    pad: u32,
    padding: u16,
    disposition: u8,
    kind: u8,
}

#[repr(C)]
#[derive(Default)]
struct FrameMessage {
    header: Header,
    descriptors: u32,
    surface: Descriptor,
    ticket: [u8; 16],
}

const _: () = assert!(size_of::<FrameMessage>() == 56);

unsafe extern "C" {
    static bootstrap_port: Port;
    static mach_task_self_: Port;
    fn bootstrap_register(bootstrap: Port, name: *const libc::c_char, send: Port) -> Kernel;
    fn bootstrap_look_up(bootstrap: Port, name: *const libc::c_char, send: &mut Port) -> Kernel;
    fn mach_port_allocate(task: Port, right: u32, name: &mut Port) -> Kernel;
    fn mach_port_insert_right(task: Port, name: Port, right: Port, disposition: u32) -> Kernel;
    fn mach_port_destroy(task: Port, name: Port) -> Kernel;
    fn mach_port_set_attributes(
        task: Port,
        name: Port,
        flavor: i32,
        info: &mut u32,
        count: u32,
    ) -> Kernel;
    fn mach_port_deallocate(task: Port, name: Port) -> Kernel;
    fn mach_msg(
        msg: *mut Header,
        options: u32,
        send_size: u32,
        receive_limit: u32,
        receive: Port,
        timeout: u32,
        notify: Port,
    ) -> Kernel;
    fn mach_msg_destroy(msg: *mut Header);
}

fn task_self() -> Port {
    // SAFETY: libSystem installs the task's own port name at process startup.
    unsafe { mach_task_self_ }
}

fn check(result: Kernel) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Mach browser frames: {result:#x}"
        )))
    }
}

pub struct SendRight(Port);

impl Drop for SendRight {
    fn drop(&mut self) {
        // SAFETY: this owns one send user reference in our task.
        unsafe { mach_port_deallocate(task_self(), self.0) };
    }
}

pub struct Publisher {
    destination: SendRight,
    ticket: Ulid,
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

impl Publisher {
    pub fn connect(name: &str, ticket: Ulid) -> Option<Self> {
        let name = CString::new(name).ok()?;
        let mut port = 0;
        // SAFETY: lookup writes one send reference into port for this local service.
        check(unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &mut port) }).ok()?;
        let destination = SendRight(port);
        let device = objc2_metal::MTLCreateSystemDefaultDevice()?;
        let queue = device.newCommandQueue()?;
        Some(Self {
            destination,
            ticket,
            device,
            queue,
        })
    }

    /// Returns false when the window's receive right has gone away.
    pub fn paint(&self, source: &IOSurfaceRef, bgra: bool) -> bool {
        let Some(copy) = self.copy(source, if bgra { BGRA } else { RGBA }) else {
            return true;
        };
        let right = SendRight(copy.create_mach_port());
        let mut message = FrameMessage {
            header: Header {
                bits: COMPLEX | COPY_SEND,
                size: size_of::<FrameMessage>() as u32,
                remote: self.destination.0,
                id: MESSAGE_ID,
                ..Default::default()
            },
            descriptors: 1,
            surface: Descriptor {
                name: right.0,
                disposition: COPY_SEND as u8,
                ..Default::default()
            },
            ticket: self.ticket.to_bytes(),
        };
        // SAFETY: repr(C) matches mach_msg_header_t/body/port_descriptor in the
        // macOS SDK. COPY_SEND leaves both of our rights owned here. The kernel
        // owns one queued reference on success. A full queue drops this frame.
        let result = unsafe {
            mach_msg(
                &mut message.header,
                SEND_NOW,
                message.header.size,
                0,
                0,
                0,
                0,
            )
        };
        result != INVALID_DEST
    }

    fn copy(&self, source: &IOSurfaceRef, format: i32) -> Option<CFRetained<IOSurfaceRef>> {
        let (width, height) = (source.width(), source.height());
        if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 8_000_000
        {
            return None;
        }
        // SAFETY: these are immutable system-owned CFStrings.
        let keys = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let properties = CFDictionary::from_slices(
            &keys,
            &[
                &*CFNumber::new_i32(width as i32),
                &*CFNumber::new_i32(height as i32),
                &*CFNumber::new_i32(4),
                &*CFNumber::new_i32(format),
            ],
        );
        // SAFETY: the dictionary describes one checked four-byte plane.
        let copy = unsafe { IOSurfaceRef::new(properties.as_ref()) }?;
        let desc = texture_descriptor(width, height, format)?;
        let input = self
            .device
            .newTextureWithDescriptor_iosurface_plane(&desc, source, 0)?;
        let output = self
            .device
            .newTextureWithDescriptor_iosurface_plane(&desc, &copy, 0)?;
        let commands = self.queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        // SAFETY: both textures have the same size, format and device.
        unsafe { blit.copyFromTexture_toTexture(&input, &output) };
        blit.endEncoding();
        commands.commit();
        // CEF reuses its source as soon as the callback returns. Finish that
        // single GPU copy here so the receiver never samples recycled memory.
        commands.waitUntilCompleted();
        (commands.status() == MTLCommandBufferStatus::Completed).then_some(copy)
    }
}

fn texture_descriptor(
    width: usize,
    height: usize,
    format: i32,
) -> Option<Retained<MTLTextureDescriptor>> {
    let pixel = match format {
        BGRA => MTLPixelFormat::BGRA8Unorm,
        RGBA => MTLPixelFormat::RGBA8Unorm,
        _ => return None,
    };
    let desc = MTLTextureDescriptor::new();
    // SAFETY: a nonzero, bounded 2D IOSurface of this exact format backs it.
    unsafe {
        desc.setWidth(width);
        desc.setHeight(height);
        desc.setPixelFormat(pixel);
        desc.setStorageMode(MTLStorageMode::Shared);
        desc.setUsage(MTLTextureUsage::ShaderRead);
    }
    Some(desc)
}

#[cfg(feature = "desktop")]
pub use receiver::{Receiver, Surface};

#[cfg(feature = "desktop")]
mod receiver {
    use super::*;

    pub struct Receiver(std::sync::atomic::AtomicU32);

    #[derive(Clone)]
    pub struct Surface(std::sync::Arc<SendRight>);

    impl Receiver {
        pub fn register(name: &str) -> io::Result<Self> {
            let name = CString::new(name)?;
            let mut port = 0;
            // SAFETY: the name output becomes our receive right on success.
            check(unsafe { mach_port_allocate(task_self(), 1, &mut port) })?;
            let receiver = Self(port.into());
            let mut queue_limit = 2;
            // SAFETY: MACH_PORT_LIMITS_INFO is a single mach_port_msgcount_t.
            check(unsafe { mach_port_set_attributes(task_self(), port, 1, &mut queue_limit, 1) })?;
            // SAFETY: make a send right from the receive right we just allocated.
            check(unsafe { mach_port_insert_right(task_self(), port, port, MAKE_SEND) })?;
            let send = SendRight(port);
            // SAFETY: register the window's unique name with this login's launchd.
            check(unsafe { bootstrap_register(bootstrap_port, name.as_ptr(), send.0) })?;
            Ok(receiver)
        }

        pub fn receive(&self) -> io::Result<Option<(Ulid, Surface)>> {
            #[repr(C)]
            struct ReceiveBuffer {
                message: FrameMessage,
                trailer: [u32; 16],
            }
            let mut buffer = ReceiveBuffer {
                message: FrameMessage::default(),
                trailer: [0; 16],
            };
            // SAFETY: the pointer is derived from the whole writable buffer,
            // including the space where the kernel appends a trailer.
            let port = self.0.load(std::sync::atomic::Ordering::Relaxed);
            let result = unsafe {
                mach_msg(
                    std::ptr::addr_of_mut!(buffer).cast::<Header>(),
                    RECEIVE,
                    0,
                    size_of::<ReceiveBuffer>() as u32,
                    port,
                    0,
                    0,
                )
            };
            if result == RECEIVE_TOO_LARGE {
                return Ok(None);
            }
            check(result)?;
            let message = &mut buffer.message;
            if message.header.id != MESSAGE_ID
                || message.header.bits & COMPLEX == 0
                || message.header.size as usize != size_of::<FrameMessage>()
                || message.descriptors != 1
                || message.surface.kind != PORT_DESCRIPTOR
                || message.surface.disposition != SEND_RIGHT
                || message.surface.name == 0
                || message.header.remote != 0
                || message.header.voucher != 0
            {
                // SAFETY: release any kernel-delivered rights on the malformed message.
                unsafe { mach_msg_destroy(&mut message.header) };
                return Ok(None);
            }
            Ok(Some((
                Ulid::from_bytes(message.ticket),
                Surface(SendRight(message.surface.name).into()),
            )))
        }

        pub fn close(&self) {
            let port = self.0.swap(0, std::sync::atomic::Ordering::Relaxed);
            if port != 0 {
                // SAFETY: the exchange transfers our one receive reference;
                // destroying it also wakes the blocked receiver.
                unsafe { mach_port_destroy(task_self(), port) };
            }
        }
    }

    impl Drop for Receiver {
        fn drop(&mut self) {
            self.close();
        }
    }

    impl Surface {
        pub fn texture(&self, device: &wgpu::Device) -> Option<wgpu::TextureView> {
            let surface = IOSurfaceRef::lookup_from_mach_port(self.0.0)?;
            let format = surface.pixel_format() as i32;
            let (width, height) = (surface.width(), surface.height());
            let limit = device.limits().max_texture_dimension_2d.min(4096) as usize;
            if width == 0
                || height == 0
                || width > limit
                || height > limit
                || width * height > 8_000_000
            {
                return None;
            }
            let desc = texture_descriptor(width, height, format)?;
            // The compositor's Rgba8Unorm target stores display RGB bytes.
            // Keep Chromium's display RGB values through Metal sampling.
            let format = match format {
                BGRA => wgpu::TextureFormat::Bgra8Unorm,
                RGBA => wgpu::TextureFormat::Rgba8Unorm,
                _ => return None,
            };
            let size = wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            };
            // SAFETY: macOS wgpu and this IOSurface texture use the same
            // device. The retained Metal texture keeps the surface live.
            let hal = unsafe {
                let metal = device.as_hal::<wgpu::hal::api::Metal>()?;
                let texture = metal
                    .raw_device()
                    .newTextureWithDescriptor_iosurface_plane(&desc, &surface, 0)?;
                wgpu::hal::metal::Device::texture_from_raw(
                    texture,
                    format,
                    objc2_metal::MTLTextureType::Type2D,
                    1,
                    1,
                    wgpu::hal::CopyExtent {
                        width: size.width,
                        height: size.height,
                        depth: 1,
                    },
                    None,
                )
            };
            // SAFETY: the descriptor matches the sampled Metal texture.
            Some(
                unsafe {
                    device.create_texture_from_hal::<wgpu::hal::api::Metal>(
                        hal,
                        &wgpu::TextureDescriptor {
                            label: Some("Chromium IOSurface"),
                            size,
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        },
                        wgpu::TextureUses::RESOURCE,
                    )
                }
                .create_view(&Default::default()),
            )
        }
    }
}
