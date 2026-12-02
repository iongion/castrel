//! One running pipeline, as a recording and a broadcast run it: the bus watch, Stop by end of
//! stream within a deadline, and the end, reached once. Never blocks the UI: Stop waits on the bus
//! watch and a timeout instead of `gst_bus_timed_pop_filtered`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use castrel_core::pipeline::Launch;
use gst::prelude::*;
use gtk::glib;

use crate::log;

type Done = Box<dyn FnOnce(Option<String>)>;
/// Gets a run's error and its debug text.
type OnError = Box<dyn Fn(&glib::Error, &str)>;

/// Count each buffer through `pad` in `count`; `first`, when given, is the log line at the first.
pub(crate) fn count_buffers(pad: &gst::Pad, count: &Arc<AtomicU64>, first: Option<FirstLine>) {
    let count = count.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
        if count.fetch_add(1, Ordering::Relaxed) == 0
            && let Some(first) = &first
        {
            log::line(first());
        }
        gst::PadProbeReturn::Ok
    });
}

/// Parse `launch` (a `what` line: "recording", "broadcast") and set its properties on the named elements; a
/// string is set as it is (a path or a URL keeps every character), anything else from its text.
pub(crate) fn parse(launch: &Launch, what: &str) -> Result<gst::Element> {
    let pipeline = gst::parse::launch(&launch.line).with_context(|| format!("the {what} line does not parse"))?;
    let bin = pipeline.downcast_ref::<gst::Bin>().with_context(|| format!("the {what} line is not a pipeline"))?;
    for (name, property, value) in &launch.properties {
        let element = bin.by_name(name).with_context(|| format!("the {what} line has no {name}"))?;
        let spec = element.find_property(property).with_context(|| format!("{name} has no {property}"))?;
        if spec.value_type() == String::static_type() {
            element.set_property(property, value.as_str());
        } else {
            element.set_property_from_str(property, value);
        }
    }
    Ok(pipeline)
}

/// A pipeline error as logged and shown: the error, then its debug text in brackets.
pub(crate) fn error_text(err: &gst::message::Error) -> String {
    format!("{} ({})", err.error(), err.debug().unwrap_or_default())
}

/// The log line at a pad's first buffer.
pub(crate) type FirstLine = Box<dyn Fn() -> String + Send + Sync>;

/// What differs between a recording and a broadcast run.
pub(crate) struct Kind {
    /// The first word of every log line ("Recording", "Broadcast").
    pub name: &'static str,
    /// How long Stop waits for the end of stream before closing anyway.
    pub deadline: Duration,
    /// Take the pipeline down on a thread of its own, so a sink stuck on a dead connection never
    /// freezes the window; else here, so the file is closed when `done` runs.
    pub off_thread: bool,
}

/// How a run reports: errors (text masked), and its end, before `done`.
pub(crate) struct Hooks {
    /// The text as it may be logged and shown (secrets masked).
    pub mask: Box<dyn Fn(&str) -> String>,
    /// The first error while running: the error itself and its debug text.
    pub on_error: OnError,
    /// Called once at the end, before `done` (counts for the log, a feed detached).
    pub ended: Option<Box<dyn FnOnce()>>,
}

struct State {
    pipeline: gst::Element,
    done: Option<Done>,
    finished: bool,
    ended: Option<Box<dyn FnOnce()>>,
    kind: &'static Kind,
}

/// A pipeline set to PLAYING and watched until it ends.
#[derive(Clone)]
pub(crate) struct Run {
    state: Rc<RefCell<State>>,
    _watch: Rc<gst::bus::BusWatchGuard>,
}

impl Run {
    /// Watch `pipeline`'s bus and set it PLAYING. An error ends the run as if stopped.
    pub fn start(pipeline: gst::Element, kind: &'static Kind, hooks: Hooks) -> Result<Self> {
        let Hooks { mask, on_error, ended } = hooks;
        let mask: Rc<dyn Fn(&str) -> String> = Rc::from(mask);
        let bus = pipeline.bus().context("pipeline has no bus")?;
        let state =
            Rc::new(RefCell::new(State { pipeline: pipeline.clone(), done: None, finished: false, ended, kind }));
        let weak = Rc::downgrade(&state);
        let masked = mask.clone();
        let watch = bus.add_watch_local(move |_, message| {
            let mask = &masked;
            let Some(state) = weak.upgrade() else { return glib::ControlFlow::Break };
            match message.view() {
                gst::MessageView::Eos(_) => {
                    log::line(format!("{}: end of stream", kind.name));
                    finish(&state, None);
                }
                gst::MessageView::Error(err) => {
                    let source = message.src().map(|src| src.name().to_string()).unwrap_or_default();
                    let text = mask(&error_text(err));
                    log::line(format!("{} error from {source}: {text}", kind.name));
                    if !state.borrow().finished {
                        on_error(&err.error(), &mask(&err.debug().unwrap_or_default()));
                    }
                    finish(&state, Some(text));
                }
                gst::MessageView::Warning(warning) => {
                    log::line(format!("{} warning: {}", kind.name, mask(&warning.error().to_string())));
                }
                gst::MessageView::StateChanged(change)
                    if message.src() == Some(state.borrow().pipeline.upcast_ref()) =>
                {
                    log::line(format!("{} state changed from {:?} to {:?}", kind.name, change.old(), change.current()));
                }
                _ => {}
            }
            glib::ControlFlow::Continue
        })?;
        if let Err(err) = pipeline.set_state(gst::State::Playing) {
            // The element that failed posted why ("Could not open file for writing", "address in use"): say that,
            // and take the pipeline down so its PipeWire connections close.
            state.borrow_mut().finished = true;
            let reason = bus.pop_filtered(&[gst::MessageType::Error]).and_then(|message| match message.view() {
                gst::MessageView::Error(error) => Some(mask(&error_text(error))),
                _ => None,
            });
            let _ = pipeline.set_state(gst::State::Null);
            let reason = reason.unwrap_or_else(|| format!("unable to set the pipeline to the playing state: {err}"));
            log::line(format!("{} did not start: {reason}", kind.name));
            anyhow::bail!(reason);
        }
        Ok(Self { state, _watch: Rc::new(watch) })
    }

    pub fn pipeline(&self) -> gst::Element {
        self.state.borrow().pipeline.clone()
    }

    /// An element of the pipeline by name.
    pub fn element(&self, name: &str) -> Option<gst::Element> {
        self.state.borrow().pipeline.downcast_ref::<gst::Bin>()?.by_name(name)
    }

    pub fn finished(&self) -> bool {
        self.state.borrow().finished
    }

    pub fn set_state(&self, state: gst::State) {
        let _ = self.state.borrow().pipeline.set_state(state);
    }

    /// Send end of stream and call `done` once it is through (or after the deadline, or on error).
    pub fn stop(&self, done: impl FnOnce(Option<String>) + 'static) {
        let deadline = {
            let mut state = self.state.borrow_mut();
            if state.finished {
                drop(state);
                done(None);
                return;
            }
            state.done = Some(Box::new(done));
            state.pipeline.send_event(gst::event::Eos::new());
            // The camera pacer keeps sending the last capture frame after upstream EOS.
            if let Some(pad) = state
                .pipeline
                .downcast_ref::<gst::Bin>()
                .and_then(|bin| bin.by_name(castrel_core::pipeline::CAMERA_PACER))
                .and_then(|pacer| pacer.static_pad("src"))
            {
                state.pipeline.call_async(move |_| {
                    pad.push_event(gst::event::Eos::new());
                });
            }
            state.kind.deadline
        };
        let weak = Rc::downgrade(&self.state);
        glib::timeout_add_local_once(deadline, move || {
            if let Some(state) = weak.upgrade()
                && !state.borrow().finished
            {
                let name = state.borrow().kind.name;
                log::line(format!("{name}: no end of stream within {} s; closing", deadline.as_secs()));
                finish(&state, None);
            }
        });
    }

    /// End now, without an end of stream (a lost link).
    pub fn abandon(&self) {
        finish(&self.state, None);
    }
}

fn finish(state: &Rc<RefCell<State>>, error: Option<String>) {
    let (pipeline, off_thread, ended, done) = {
        let mut state = state.borrow_mut();
        if state.finished {
            return;
        }
        state.finished = true;
        (state.pipeline.clone(), state.kind.off_thread, state.ended.take(), state.done.take())
    };
    if let Some(ended) = ended {
        ended();
    }
    if off_thread {
        std::thread::spawn(move || {
            let _ = pipeline.set_state(gst::State::Null);
        });
    } else {
        for next in [gst::State::Paused, gst::State::Ready, gst::State::Null] {
            let _ = pipeline.set_state(next);
        }
    }
    if let Some(done) = done {
        done(error);
    }
}
