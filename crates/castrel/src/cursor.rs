//! Live pointer positions for the cursor halo (`docs/pointer-halo.md`).
//!
//! The recorded stream keeps mutter's embedded cursor. Beside it, a second mutter stream of the
//! same monitor in metadata mode is read here with libpipewire, on its own thread: every buffer
//! carries the cursor meta, including the cursor-only buffers mutter sends when only the pointer
//! moves (pipewiresrc drops those, so its position goes stale on a still screen). Buffers are
//! given back at once, never mapped.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

use gst::prelude::*;
use pipewire as pw;
use pw::spa;
use pw::spa::buffer::meta::MetaCursor;
use pw::spa::pod::deserialize::PodDeserializer;
use pw::spa::pod::{ChoiceValue, Object, Pod, Property, PropertyFlags, Value};
use pw::spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Id};

use crate::log;
use crate::mutter::{MutterCast, MutterError};

/// No position: the pointer is on another monitor, or nothing arrived yet.
const NONE: u64 = u64::MAX;

fn pack(x: i32, y: i32) -> u64 {
    (u64::from(x as u32) << 32) | u64::from(y as u32)
}

fn unpack(packed: u64) -> Option<(i32, i32)> {
    (packed != NONE).then_some(((packed >> 32) as u32 as i32, packed as u32 as i32))
}

/// What the PipeWire thread shares with the rest.
#[derive(Default)]
struct Shared {
    position: AtomicU64,
    /// Buffers seen, and those without video (cursor-only), for the smoke example and the log.
    buffers: AtomicU64,
    cursor_only: AtomicU64,
}

/// A running side stream; [`CursorTracker::stop`] ends it.
pub struct CursorTracker {
    /// The monitor followed ("DP-4").
    pub connector: String,
    shared: Arc<Shared>,
    quit: pw::channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
    cast: Option<MutterCast>,
}

/// The format offer: any common raw RGB layout at any size, so mutter picks what it has. With
/// `modifiers` (mutter's own list, [`producer_modifiers`]), frames stay on the GPU: mutter blits
/// into a DMA-BUF, which is never mapped here. Without, mutter copies each changed frame into
/// shared memory, a second full readback beside the recording's (measured: about five times
/// gnome-shell's CPU on a 4K monitor). mutter test-allocates and drops the modifiers the GPU
/// refuses (on NVIDIA the implicit one), so only its own list matches.
fn format_param(modifiers: &[i64], fps: u32) -> Vec<u8> {
    use pw::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    use pw::spa::param::video::VideoFormat;
    let object = pw::spa::pod::object!(
        pw::spa::utils::SpaTypes::ObjectParamFormat,
        pw::spa::param::ParamType::EnumFormat,
        pw::spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        pw::spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        pw::spa::pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA,
            VideoFormat::xRGB,
            VideoFormat::ARGB,
            VideoFormat::xBGR,
            VideoFormat::ABGR
        ),
        pw::spa::pod::property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            pw::spa::utils::Rectangle { width: 1920, height: 1080 },
            pw::spa::utils::Rectangle { width: 1, height: 1 },
            pw::spa::utils::Rectangle { width: 16384, height: 16384 }
        ),
        pw::spa::pod::property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            pw::spa::utils::Fraction { num: 30, denom: 1 },
            pw::spa::utils::Fraction { num: 0, denom: 1 },
            pw::spa::utils::Fraction { num: 1000, denom: 1 }
        ),
    );
    let mut object = object;
    // mutter paces every buffer, cursor-only ones too, by the stream's maximum frame rate: the
    // recording's rate is enough for the halo, and each buffer costs gnome-shell about 10 ms of
    // CPU on a 4K monitor (measured, DMA-BUF and shared memory alike).
    let fps = i32::try_from(fps.max(1)).unwrap_or(30);
    object.properties.push(Property {
        key: spa::sys::SPA_FORMAT_VIDEO_maxFramerate,
        flags: PropertyFlags::empty(),
        value: Value::Choice(ChoiceValue::Fraction(Choice(
            ChoiceFlags::empty(),
            ChoiceEnum::Range {
                default: pw::spa::utils::Fraction { num: fps as u32, denom: 1 },
                min: pw::spa::utils::Fraction { num: 1, denom: 1 },
                max: pw::spa::utils::Fraction { num: fps as u32, denom: 1 },
            },
        ))),
    });
    if let Some(&first) = modifiers.first() {
        object.properties.push(Property {
            key: spa::sys::SPA_FORMAT_VIDEO_modifier,
            // libspa names DONT_FIXATE only behind a feature flag; the bit is the same.
            flags: PropertyFlags::from_bits_retain(
                spa::sys::SPA_POD_PROP_FLAG_MANDATORY | spa::sys::SPA_POD_PROP_FLAG_DONT_FIXATE,
            ),
            value: Value::Choice(ChoiceValue::Long(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Enum { default: first, alternatives: modifiers.to_vec() },
            ))),
        });
    }
    serialize(Value::Object(object))
}

/// The buffer types to accept: DMA-BUF once a modifier was negotiated, else shared memory.
fn buffers_param(dmabuf: bool) -> Vec<u8> {
    let types = if dmabuf {
        1 << spa::sys::SPA_DATA_DmaBuf
    } else {
        (1 << spa::sys::SPA_DATA_MemFd) | (1 << spa::sys::SPA_DATA_MemPtr)
    };
    param(
        pw::spa::utils::SpaTypes::ObjectParamBuffers,
        pw::spa::param::ParamType::Buffers,
        vec![int_choice(
            spa::sys::SPA_PARAM_BUFFERS_dataType,
            ChoiceEnum::Flags { default: types, flags: vec![types] },
        )],
    )
}

/// A property whose value is a choice of integers.
fn int_choice(key: u32, choice: ChoiceEnum<i32>) -> Property {
    Property {
        key,
        flags: PropertyFlags::empty(),
        value: Value::Choice(ChoiceValue::Int(Choice(ChoiceFlags::empty(), choice))),
    }
}

/// A parameter object of `type_` and `id`, serialized.
fn param(type_: pw::spa::utils::SpaTypes, id: pw::spa::param::ParamType, properties: Vec<Property>) -> Vec<u8> {
    serialize(Value::Object(Object { type_: type_.as_raw(), id: id.as_raw(), properties }))
}

/// The modifiers in a format pod (a single value or a choice), in order, without repeats.
fn modifiers_of(param: &Pod) -> Vec<i64> {
    let Ok((_, Value::Object(object))) = PodDeserializer::deserialize_any_from(param.as_bytes()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for property in object.properties.iter().filter(|property| property.key == spa::sys::SPA_FORMAT_VIDEO_modifier) {
        match &property.value {
            // A fixated modifier comes back as a one-value choice.
            Value::Long(modifier) | Value::Choice(ChoiceValue::Long(Choice(_, ChoiceEnum::None(modifier)))) => {
                found.push(*modifier);
            }
            Value::Choice(ChoiceValue::Long(Choice(_, ChoiceEnum::Enum { default, alternatives }))) => {
                found.push(*default);
                found.extend(alternatives);
            }
            _ => {}
        }
    }
    let mut unique = Vec::new();
    for modifier in found {
        if !unique.contains(&modifier) {
            unique.push(modifier);
        }
    }
    unique
}

/// Wait until the PipeWire daemon has answered everything sent so far, or the connection failed (a daemon that
/// restarts mid-way never answers).
fn roundtrip(mainloop: &pw::main_loop::MainLoopRc, core: &pw::core::CoreRc) {
    let Ok(pending) = core.sync(0) else { return };
    let done = Rc::new(Cell::new(false));
    let _listener = core
        .add_listener_local()
        .done({
            let (done, mainloop) = (done.clone(), mainloop.clone());
            move |id, seq| {
                if id == pw::core::PW_ID_CORE && seq == pending {
                    done.set(true);
                    mainloop.quit();
                }
            }
        })
        .error({
            let (done, mainloop) = (done.clone(), mainloop.clone());
            move |id, _seq, _res, message| {
                if id == pw::core::PW_ID_CORE {
                    log::line(format!("Halo: PipeWire error during setup: {message}"));
                    done.set(true);
                    mainloop.quit();
                }
            }
        })
        .register();
    while !done.get() {
        mainloop.run();
    }
}

/// The DMA-BUF modifiers mutter offers on `node` (its EnumFormat params).
fn producer_modifiers(mainloop: &pw::main_loop::MainLoopRc, core: &pw::core::CoreRc, node: u32) -> Vec<i64> {
    let Ok(registry) = core.get_registry_rc() else { return Vec::new() };
    let modifiers: Rc<RefCell<Vec<i64>>> = Rc::default();
    let bound: Rc<RefCell<Option<(pw::node::Node, pw::node::NodeListener)>>> = Rc::default();
    let _listener = registry
        .add_listener_local()
        .global({
            let (registry, modifiers, bound) = (registry.clone(), modifiers.clone(), bound.clone());
            move |global| {
                if global.id != node || global.type_ != pw::types::ObjectType::Node {
                    return;
                }
                let Ok(proxy) = registry.bind::<pw::node::Node, _>(global) else { return };
                let modifiers = modifiers.clone();
                let listener = proxy
                    .add_listener_local()
                    .param(move |_, _, _, _, param| {
                        if let Some(param) = param {
                            modifiers.borrow_mut().extend(modifiers_of(param));
                        }
                    })
                    .register();
                proxy.enum_params(0, Some(pw::spa::param::ParamType::EnumFormat), 0, u32::MAX);
                *bound.borrow_mut() = Some((proxy, listener));
            }
        })
        .register();
    // The first answer lists the globals (the node gets bound and asked); the node's own answer
    // travels through mutter, so give it a few more.
    for _ in 0..4 {
        roundtrip(mainloop, core);
        if !modifiers.borrow().is_empty() {
            break;
        }
    }
    let mut unique = Vec::new();
    for modifier in modifiers.take() {
        if !unique.contains(&modifier) {
            unique.push(modifier);
        }
    }
    unique
}

/// Ask for the cursor meta, with room for a 384×384 bitmap as pipewiresrc does (mutter writes the
/// sprite after the position when it changes).
fn cursor_meta_param() -> Vec<u8> {
    let cursor = std::mem::size_of::<spa::sys::spa_meta_cursor>();
    let bitmap = std::mem::size_of::<spa::sys::spa_meta_bitmap>();
    let largest = i32::try_from(cursor + bitmap + 384 * 384 * 4).unwrap_or(i32::MAX);
    let smallest = i32::try_from(cursor).unwrap_or(0);
    param(
        pw::spa::utils::SpaTypes::ObjectParamMeta,
        pw::spa::param::ParamType::Meta,
        vec![
            Property {
                key: spa::sys::SPA_PARAM_META_type,
                flags: PropertyFlags::empty(),
                value: Value::Id(Id(spa::sys::SPA_META_Cursor)),
            },
            int_choice(
                spa::sys::SPA_PARAM_META_size,
                ChoiceEnum::Range { default: largest, min: smallest, max: largest },
            ),
        ],
    )
}

fn serialize(value: Value) -> Vec<u8> {
    pw::spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &value)
        .map(|(cursor, _)| cursor.into_inner())
        .unwrap_or_default()
}

/// The PipeWire side: connect to `node`, keep the latest cursor position, until `quit`.
fn run(node: u32, fps: u32, shared: Arc<Shared>, quit: pw::channel::Receiver<()>) -> Result<(), pw::Error> {
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let stream = pw::stream::StreamBox::new(
        &core,
        "castrel-pointer",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let meta = cursor_meta_param();
    let _listener = stream
        .add_local_listener_with_user_data(shared)
        .state_changed(|_, _, _, new| {
            if let pw::stream::StreamState::Error(err) = new {
                log::line(format!("Halo: the pointer stream stopped: {err}"));
            }
        })
        .param_changed(move |stream, _, id, param| {
            let Some(param) = param.filter(|_| id == pw::spa::param::ParamType::Format.as_raw()) else { return };
            let dmabuf = !modifiers_of(param).is_empty();
            let buffers = buffers_param(dmabuf);
            let (Some(meta), Some(buffers)) = (Pod::from_bytes(&meta), Pod::from_bytes(&buffers)) else { return };
            if let Err(err) = stream.update_params(&mut [meta, buffers]) {
                log::line(format!("Halo: can not ask for the cursor meta: {err}"));
            }
        })
        .process(|stream, shared| {
            while let Some(mut buffer) = stream.dequeue_buffer() {
                shared.buffers.fetch_add(1, Ordering::Relaxed);
                let empty = buffer.datas_mut().first_mut().is_none_or(|data| data.chunk().size() == 0);
                if empty {
                    shared.cursor_only.fetch_add(1, Ordering::Relaxed);
                }
                let position = buffer
                    .find_meta::<MetaCursor>()
                    .filter(|cursor| cursor.is_valid())
                    .map_or(NONE, |cursor| pack(cursor.position().x, cursor.position().y));
                shared.position.store(position, Ordering::Relaxed);
            }
        })
        .register()?;
    let modifiers = producer_modifiers(&mainloop, &core, node);
    log::line(format!("Halo: mutter offers {} DMA-BUF modifiers", modifiers.len()));
    let (dmabuf, memory) = (format_param(&modifiers, fps), format_param(&[], fps));
    let (Some(dmabuf), Some(memory)) = (Pod::from_bytes(&dmabuf), Pod::from_bytes(&memory)) else {
        return Err(pw::Error::CreationFailed);
    };
    let flags = pw::stream::StreamFlags::AUTOCONNECT;
    let mut params = if modifiers.is_empty() { vec![memory] } else { vec![dmabuf, memory] };
    stream.connect(spa::utils::Direction::Input, Some(node), flags, &mut params)?;
    let _quit = quit.attach(mainloop.loop_(), {
        let mainloop = mainloop.clone();
        move |()| mainloop.quit()
    });
    mainloop.run();
    let _ = stream.disconnect();
    Ok(())
}

impl CursorTracker {
    /// Start the side stream of monitor `connector`, at most `fps` buffers a second, and read it.
    pub async fn start(connector: &str, fps: u32) -> Result<Self, MutterError> {
        let cast = MutterCast::pointer_of_monitor(connector).await?;
        let shared = Arc::new(Shared { position: AtomicU64::new(NONE), ..Shared::default() });
        let (quit, quit_receiver) = pw::channel::channel();
        let node = cast.node;
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("castrel-pointer".into())
            .spawn(move || {
                pw::init();
                if let Err(err) = run(node, fps, thread_shared, quit_receiver) {
                    log::line(format!("Halo: the pointer stream failed: {err}"));
                }
            })
            .map_err(|err| MutterError::Unavailable(err.to_string()))?;
        log::line(format!("Halo: reading the pointer from {connector} (node {node})"));
        Ok(Self { connector: connector.to_owned(), shared, quit, thread: Some(thread), cast: Some(cast) })
    }

    /// A shared reader of the latest position, for the GStreamer drawing thread.
    pub fn reader(&self) -> PointerReader {
        PointerReader(self.shared.clone())
    }

    /// Buffers seen and the cursor-only ones among them.
    pub fn counts(&self) -> (u64, u64) {
        (self.shared.buffers.load(Ordering::Relaxed), self.shared.cursor_only.load(Ordering::Relaxed))
    }

    pub async fn stop(mut self) {
        let _ = self.quit.send(());
        // Joined on a worker thread: the PipeWire thread may take a moment to leave its loop.
        if let Some(thread) = self.thread.take() {
            let _ = gtk::gio::spawn_blocking(move || thread.join()).await;
        }
        if let Some(cast) = self.cast.take() {
            cast.close().await;
        }
    }
}

/// The latest pointer position, in the monitor stream's pixels; `None` while the pointer is on
/// another monitor.
#[derive(Clone)]
pub struct PointerReader(Arc<Shared>);

impl PointerReader {
    /// A pointer that stays at `(x, y)`, for the off-screen look (`examples/halo_look.rs`).
    pub fn fixed(x: i32, y: i32) -> Self {
        PointerReader(Arc::new(Shared { position: AtomicU64::new(pack(x, y)), ..Shared::default() }))
    }

    pub fn position(&self) -> Option<(i32, i32)> {
        unpack(self.0.position.load(Ordering::Relaxed))
    }
}

/// GStreamer's overlay pixels: ARGB in native order, which is BGRA in memory on little-endian.
#[cfg(target_endian = "little")]
pub const OVERLAY_FORMAT: gst_video::VideoFormat = gst_video::VideoFormat::Bgra;
#[cfg(target_endian = "big")]
pub const OVERLAY_FORMAT: gst_video::VideoFormat = gst_video::VideoFormat::Argb;

/// The line's `overlaycomposition name=halo` (`pipeline::HALO`), when it has one.
pub fn halo_element(pipeline: &gst::Element) -> Option<gst::Element> {
    pipeline.downcast_ref::<gst::Bin>().and_then(|bin| bin.by_name(castrel_core::pipeline::HALO))
}

/// Draw the halo with the line's `overlaycomposition` (`pipeline::HALO`): the ring for a monitor
/// at `scale`, in `rgb`, centred on the pointer each frame; nothing while the pointer is elsewhere.
pub fn draw_halo(element: &gst::Element, reader: PointerReader, scale: f64, rgb: [u8; 3]) -> anyhow::Result<()> {
    let (side, pixels) = castrel_core::halo::ring(scale, rgb);
    let mut buffer = gst::Buffer::from_mut_slice(pixels);
    let writable = buffer.get_mut().ok_or_else(|| anyhow::anyhow!("the halo buffer is shared"))?;
    gst_video::VideoMeta::add(writable, gst_video::VideoFrameFlags::empty(), OVERLAY_FORMAT, side, side)?;
    let ring = gst_video::VideoOverlayRectangle::new_raw(
        &buffer,
        0,
        0,
        side,
        side,
        gst_video::VideoOverlayFormatFlags::PREMULTIPLIED_ALPHA,
    );
    let half = i32::try_from(side / 2).unwrap_or(0);
    let first = std::sync::atomic::AtomicBool::new(true);
    element.connect("draw", false, move |_| {
        let composition = reader.position().and_then(|(x, y)| {
            if first.swap(false, Ordering::Relaxed) {
                log::line(format!("Halo: first ring at ({x}, {y})"));
            }
            let mut placed = ring.copy();
            placed.get_mut()?.set_render_rectangle(x - half, y - half, side, side);
            gst_video::VideoOverlayComposition::new([&placed]).ok()
        });
        Some(composition.to_value())
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_survive_packing() {
        for (x, y) in [(0, 0), (2950, 1908), (-3, 7), (i32::MAX, i32::MIN + 1)] {
            assert_eq!(unpack(pack(x, y)), Some((x, y)));
        }
        assert_eq!(unpack(NONE), None);
    }
}
