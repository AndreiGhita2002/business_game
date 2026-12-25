use std::sync::{Arc, Mutex};

use crate::Gpu;

const MOST: u32 = 64;

/// How long the GPU takes over each pass. Read back when it is ready, some
/// frames later, so that measuring does not hold anything up.
pub struct Timing {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    back: wgpu::Buffer,
    /// Nanoseconds in one step of the GPU's clock
    period: f32,
    names: Vec<&'static str>,
    /// The names that go with what is being read back
    reading: Vec<&'static str>,
    state: Arc<Mutex<State>>,
    last: Vec<(&'static str, f32)>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Free,
    Copied,
    Waiting,
    Ready,
}

pub struct Watch<'a> {
    queries: &'a wgpu::QuerySet,
    names: &'a mut Vec<&'static str>,
}

impl<'a> Watch<'a> {
    pub fn pass(&mut self, name: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
        let first = self.names.len() as u32 * 2;
        if first + 2 > MOST {
            return None;
        }
        self.names.push(name);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: self.queries,
            beginning_of_pass_write_index: Some(first),
            end_of_pass_write_index: Some(first + 1),
        })
    }
}

impl Timing {
    pub fn new(gpu: &Gpu) -> Option<Timing> {
        if !gpu.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buffer = |usage| {
            let size = MOST as u64 * 8;
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("times"),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Timing {
            queries: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("times"),
                ty: wgpu::QueryType::Timestamp,
                count: MOST,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            back: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            period: gpu.queue.get_timestamp_period(),
            names: vec![],
            reading: vec![],
            state: Arc::new(Mutex::new(State::Free)),
            last: vec![],
        })
    }

    pub fn frame(&mut self) -> Watch<'_> {
        self.names.clear();
        Watch { queries: &self.queries, names: &mut self.names }
    }

    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        self.take();
        let mut state = self.state.lock().unwrap();
        if *state == State::Free && !self.names.is_empty() {
            encoder.resolve_query_set(&self.queries, 0..self.names.len() as u32 * 2, &self.resolved, 0);
            encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.back, 0, self.back.size());
            self.reading.clone_from(&self.names);
            *state = State::Copied;
        }
    }

    /// After the frame has been handed in.
    pub fn collect(&mut self) {
        let mut state = self.state.lock().unwrap();
        if *state == State::Copied {
            *state = State::Waiting;
            let done = self.state.clone();
            self.back.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                *done.lock().unwrap() = if r.is_ok() { State::Ready } else { State::Free };
            });
        }
    }

    fn take(&mut self) {
        let mut state = self.state.lock().unwrap();
        if *state != State::Ready {
            return;
        }
        if let Ok(bytes) = self.back.slice(..).get_mapped_range() {
            let ticks: Vec<u64> = bytes.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
            let mut sums: Vec<(&'static str, f32)> = Vec::new();
            for (name, t) in self.reading.iter().zip(ticks.as_chunks::<2>().0) {
                let ms = t[1].saturating_sub(t[0]) as f32 * self.period / 1e6;
                match sums.iter_mut().find(|s| s.0 == *name) {
                    Some(s) => s.1 += ms,
                    None => sums.push((name, ms)),
                }
            }
            self.last = sums;
        }
        self.back.unmap();
        *state = State::Free;
    }

    pub fn milliseconds(&self) -> Vec<(&'static str, f32)> {
        self.last.clone()
    }
}
