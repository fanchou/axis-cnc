//! Spatial supersampling of moving and stationary views. The virtual camera
//! remains centred for picking, telemetry, the shadow map and the inset.
use super::DETAIL;
use glam::{vec3, Mat4};
use rayon::prelude::*;

pub(super) const SHIFT: u32 = 23;
pub(super) const MASK: u32 = 7 << SHIFT;
pub(super) const LIVE: u32 = 1 << 26;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct View {
    pub width: u32,
    pub height: u32,
    pub time: f64,
    pub yaw: f32,
    pub elevation: f32,
    pub zoom: f32,
    pub flags: u32,
}
impl View {
    pub fn scale(self) -> u32 {
        // Reserve the extra 216 rows for the original 384 x 216 tool inset.
        // A large panel gets the same sample sequence at native resolution.
        if self.width <= 2048
            && self.height <= 2048
            && self.width * 2 * (self.height * 2 + DETAIL) <= 4_194_304
        {
            2
        } else {
            1
        }
    }

    // Resolve a single 2x raster. The four texels have equal area, with
    // no contributions from earlier tool poses or the inset.
    pub fn downsample(self, pixels: &mut Vec<u8>, scratch: &mut Vec<u8>) {
        let stride = self.width as usize * 4;
        let base = stride * self.height as usize;
        scratch.resize(base, 0);
        scratch
            .par_chunks_mut(stride)
            .zip(pixels.par_chunks(stride * 4))
            .for_each(|(out, rows)| {
                let (upper, lower) = rows.split_at(stride * 2);
                for ((pixel, u), l) in out
                    .chunks_exact_mut(4)
                    .zip(upper.chunks_exact(8))
                    .zip(lower.chunks_exact(8))
                {
                    for k in 0..4 {
                        let total = u[k] as u16 + u[k + 4] as u16 + l[k] as u16 + l[k + 4] as u16;
                        pixel[k] = ((total + 2) / 4) as u8;
                    }
                }
            });
        pixels[..base].copy_from_slice(scratch);
        pack_inset(pixels, stride, base);
    }
}

fn pack_inset(pixels: &mut Vec<u8>, stride: usize, base: usize) {
    for row in 0..DETAIL as usize {
        let from = base * 4 + row * stride * 2;
        pixels.copy_within(from..from + stride, base + row * stride);
    }
    pixels.truncate(base + DETAIL as usize * stride);
}
const OFFSETS: [(f32, f32); 4] = [(0.25, 0.25), (0.25, -0.25), (0.375, 0.), (0., 0.375)];

pub(super) fn shifts_for(v: View, pairs: usize) -> [Mat4; 2] {
    let (x, y) = OFFSETS[pairs];
    let scale = v.scale() as f32;
    let shift = vec3(2. * x / v.width as f32, 2. * y / v.height as f32, 0.) / scale;
    [
        Mat4::from_translation(shift),
        Mat4::from_translation(-shift),
    ]
}

pub(super) struct Stack {
    view: View,
    pairs: usize,
    sums: Vec<u16>,
    inset: Vec<u8>,
}

impl Stack {
    pub fn begin(previous: Option<Self>, view: View, stage: u32) -> Self {
        if let Some(stack) = previous {
            if stack.view == view && stage as usize == stack.pairs + 1 {
                return stack;
            }
        }
        Self {
            view,
            pairs: 0,
            sums: vec![0; (view.width * view.height * 4) as usize],
            inset: Vec::new(),
        }
    }

    pub fn keep_inset(&mut self, pixels: &[u8]) {
        if self.inset.is_empty() {
            self.inset.extend_from_slice(&pixels[self.sums.len()..]);
        }
    }

    // Opposite samples are resolved together so an intermediate frame
    // never shifts the workpiece as sampling progresses.
    pub fn shifts(&self) -> [Mat4; 2] {
        let (x, y) = OFFSETS[self.pairs];
        let v = self.view;
        let scale = v.scale() as f32;
        let shift = vec3(2. * x / v.width as f32, 2. * y / v.height as f32, 0.) / scale;
        [
            Mat4::from_translation(shift),
            Mat4::from_translation(-shift),
        ]
    }

    pub fn add(&mut self, pixels: &[u8]) {
        let stride = self.view.width as usize * 4;
        if self.view.scale() == 1 {
            self.sums
                .par_chunks_mut(16384)
                .zip(pixels.par_chunks(16384))
                .for_each(|(s, p)| {
                    for (acc, &b) in s.iter_mut().zip(p) {
                        *acc += b as u16;
                    }
                });
        } else {
            self.sums
                .par_chunks_mut(stride)
                .zip(pixels.par_chunks(stride * 4))
                .for_each(|(out, rows)| {
                    let (upper, lower) = rows.split_at(stride * 2);
                    for ((acc, u), l) in out
                        .chunks_exact_mut(4)
                        .zip(upper.chunks_exact(8))
                        .zip(lower.chunks_exact(8))
                    {
                        for k in 0..4 {
                            acc[k] += u[k] as u16 + u[k + 4] as u16 + l[k] as u16 + l[k + 4] as u16;
                        }
                    }
                });
        }
    }

    pub fn resolve(&mut self, pixels: &mut Vec<u8>) {
        self.pairs += 1;
        let scale = self.view.scale() as usize;
        let stride = self.view.width as usize * 4;
        let base = self.sums.len();
        if !self.inset.is_empty() {
            pixels.truncate(base + self.inset.len());
            pixels[base..].copy_from_slice(&self.inset);
        } else if scale == 2 {
            // The detail camera occupies its own bottom strip. It must never
            // take part in downsampling or borrow pixels from the main view.
            pack_inset(pixels, stride, base);
        }
        let n = (2 * self.pairs * scale * scale) as u16;
        pixels[..base]
            .par_chunks_mut(16384)
            .zip(self.sums.par_chunks(16384))
            .for_each(|(out, sum)| {
                for (p, &s) in out.iter_mut().zip(sum) {
                    *p = ((s + n / 2) / n) as u8;
                }
            });
    }
}
