// SPDX-License-Identifier: GPL-2.0-or-later

//! A native `PipeWire` capture stream on the default sink's monitor.

use std::cell::Cell;
use std::rc::Rc;

use aether_bands::BandFeed;
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::spa::param::format::{MediaSubtype, MediaType};
use pw::spa::param::format_utils;
use pw::spa::pod::Pod;
use pw::stream::StreamState;

use crate::{Pipeline, RATE, Shared, Status};

struct Data {
    pipeline: Pipeline,
    channels: usize,
    samples: Vec<f32>,
    feed: BandFeed,
}

/// Captures until stopped or the stream fails.
pub(crate) fn run(shared: &Shared, feed: &BandFeed) -> Result<(), String> {
    pw::init();
    let mainloop =
        pw::main_loop::MainLoopRc::new(None).map_err(|error| format!("PipeWire loop: {error}"))?;
    let context = pw::context::ContextRc::new(&mainloop, None)
        .map_err(|error| format!("PipeWire context: {error}"))?;
    let core =
        context.connect_rc(None).map_err(|error| format!("PipeWire is not running ({error})"))?;

    let (sender, receiver) = pw::channel::channel::<()>();
    let quit_loop = mainloop.clone();
    let _quit = receiver.attach(mainloop.loop_(), move |()| quit_loop.quit());
    shared.set_interrupt(Some(Box::new(move || {
        let _ = sender.send(());
    })));
    if shared.stopping() {
        return Ok(());
    }

    let props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Music",
        *pw::keys::STREAM_CAPTURE_SINK => "true",
        // Match PipeWire's default 1024-sample quantum (~21 ms) so Aether does
        // not force the whole desktop audio graph to a shorter wakeup period.
        *pw::keys::NODE_LATENCY => "1024/48000",
        *pw::keys::APP_NAME => "Aether",
        *pw::keys::NODE_NAME => "aether-listen",
    };
    let stream = pw::stream::StreamBox::new(&core, "aether-listen", props)
        .map_err(|error| format!("PipeWire stream: {error}"))?;

    let failure: Rc<Cell<Option<String>>> = Rc::new(Cell::new(None));
    let state_failure = Rc::clone(&failure);
    let state_loop = mainloop.clone();
    let data = Data {
        pipeline: Pipeline::new(RATE),
        channels: 2,
        samples: Vec::new(),
        feed: feed.clone(),
    };
    let _listener = stream
        .add_local_listener_with_user_data(data)
        .state_changed(move |_, _, _, state| {
            if let StreamState::Error(reason) = state {
                state_failure.set(Some(format!("PipeWire stream failed: {reason}")));
                state_loop.quit();
            }
        })
        .param_changed(|_, data, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Ok((MediaType::Audio, MediaSubtype::Raw)) = format_utils::parse_format(param)
            else {
                return;
            };
            let mut info = spa::param::audio::AudioInfoRaw::new();
            if info.parse(param).is_ok() {
                data.channels = usize::try_from(info.channels()).unwrap_or(2).max(1);
                data.pipeline.set_rate(info.rate());
            }
        })
        .process(|stream, data| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let Some(block) = buffer.datas_mut().first_mut() else { return };
            let size = usize::try_from(block.chunk().size()).unwrap_or(0);
            let offset = usize::try_from(block.chunk().offset()).unwrap_or(0);
            let Some(bytes) = block.data() else { return };
            let end = offset.saturating_add(size).min(bytes.len());
            let bytes = &bytes[offset.min(end)..end];
            data.samples.clear();
            data.samples.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            );
            data.pipeline.push(data.channels, &data.samples, &data.feed);
        })
        .register()
        .map_err(|error| format!("PipeWire listener: {error}"))?;

    let bytes = format_pod()?;
    let mut params = [Pod::from_bytes(&bytes).ok_or("PipeWire format did not parse")?];
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|error| format!("PipeWire connect: {error}"))?;

    shared.set_status(Status::PipeWire);
    mainloop.run();
    shared.set_interrupt(None);
    match failure.take() {
        Some(reason) => Err(reason),
        None => Ok(()),
    }
}

/// Asks for 48 kHz stereo float; `PipeWire` converts whatever the sink plays.
fn format_pod() -> Result<Vec<u8>, String> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_rate(RATE);
    info.set_channels(2);
    let object = pw::spa::pod::Object {
        type_: pw::spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: pw::spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    let value = pw::spa::pod::Value::Object(object);
    let (cursor, _) =
        pw::spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &value)
            .map_err(|error| format!("PipeWire format: {error:?}"))?;
    Ok(cursor.into_inner())
}
