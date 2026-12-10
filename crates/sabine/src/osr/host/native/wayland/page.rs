use std::sync::Arc;

use super::{CompositorOutcome, DmabufFrame, LayerId, SoftwareFrame, WaylandCompositor};
use crate::osr::control::SlotRelease;
use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::types::{OsrHostEvent, SurfaceGeometry};
use crate::osr::protocol::OsrAccelFrame;
use crate::render::{BgraImage, ImageId};

impl OsrNativeHost {
    pub(in crate::osr::host) fn start_wayland_compositor(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let sender = self.sender.clone();
        let proxy = self.proxy.clone();
        let generation = self.window_generation;
        match WaylandCompositor::start(
            window.as_ref(),
            self.config.transparent,
            self.input_latency.clone(),
            move |outcome| {
                let event = OsrHostEvent::WaylandCompositor(generation, outcome);
                if sender.send(event).is_ok() {
                    proxy.wake_up();
                }
            },
        ) {
            Ok(compositor) => {
                let supports_dmabuf = compositor.supports_dmabuf();
                self.wayland = Some(compositor);
                if !supports_dmabuf {
                    self.paint_in_software("the Wayland compositor does not support linux-dmabuf");
                }
                if self.config.visible
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            Err(error) => {
                self.fail(format!(
                    "Could not initialize Wayland presentation: {error}"
                ));
                self.mark_closed();
            }
        }
    }

    pub(in crate::osr::host) fn wayland_compositor_changed(
        &mut self,
        generation: u64,
        outcome: CompositorOutcome,
    ) {
        if generation != self.window_generation {
            return;
        }
        match outcome {
            CompositorOutcome::Shown => {
                crate::osr::host::trace_host(&self.config, "wayland.shown");
            }
            CompositorOutcome::DmabufFailed(reason) => {
                self.paint_in_software(&reason);
            }
            CompositorOutcome::Error(reason) => {
                sabine_runtime::report_error("render", reason);
            }
        }
    }

    pub(in crate::osr::host) fn present_wayland_dmabuf(
        &mut self,
        frame: &OsrAccelFrame,
        image: &ImageId,
        release: SlotRelease,
    ) -> bool {
        let Some(dmabuf) = frame.resource.clone() else {
            return false;
        };
        let Some(wayland) = &self.wayland else {
            return false;
        };
        let scale = self.scale();
        let top = self.titlebar_height();
        let (layer_id, transparent, position, source, destination) = match image {
            ImageId::Main => {
                let page_h = (f64::from(self.logical_height()) - f64::from(top)).max(1.0);
                let max_w = self.surface_size.width;
                let max_h = (page_h * scale).round().max(1.0) as u32;
                (
                    LayerId::Main,
                    self.config.transparent,
                    (0, top.round() as i32),
                    (
                        frame.visible_x,
                        frame.visible_y,
                        frame.visible_width.min(max_w),
                        frame.visible_height.min(max_h),
                    ),
                    (
                        self.logical_width().round().max(1.0) as i32,
                        page_h.round() as i32,
                    ),
                )
            }
            ImageId::Overlay(id) => (
                LayerId::Overlay(Arc::clone(id)),
                true,
                (
                    frame.x,
                    (f64::from(top) + f64::from(frame.y)).round() as i32,
                ),
                (
                    frame.visible_x,
                    frame.visible_y,
                    frame.visible_width,
                    frame.visible_height,
                ),
                (
                    (f64::from(frame.visible_width) / scale).round().max(1.0) as i32,
                    (f64::from(frame.visible_height) / scale).round().max(1.0) as i32,
                ),
            ),
        };
        let inputs = if matches!(image, ImageId::Main) {
            self.painted_inputs()
        } else {
            Vec::new()
        };
        wayland.present_dmabuf(
            layer_id,
            DmabufFrame {
                dmabuf,
                resource_id: frame.resource_id,
                format: frame.format,
                transparent,
                source,
                position,
                destination,
                damage: frame.damage,
                sequence: frame.sequence,
                release,
                inputs,
            },
        )
    }

    pub(in crate::osr::host) fn present_wayland_software(
        &mut self,
        image: &ImageId,
        geometry: SurfaceGeometry,
        pixels: BgraImage,
    ) -> bool {
        let Some(wayland) = &self.wayland else {
            return false;
        };
        let scale = self.scale();
        let top = self.titlebar_height();
        let (layer_id, transparent, position, destination) = match image {
            ImageId::Main => {
                let page_h = (f64::from(self.logical_height()) - f64::from(top)).max(1.0);
                (
                    LayerId::Main,
                    self.config.transparent,
                    (0, top.round() as i32),
                    (
                        self.logical_width().round().max(1.0) as i32,
                        page_h.round() as i32,
                    ),
                )
            }
            ImageId::Overlay(id) => (
                LayerId::Overlay(Arc::clone(id)),
                true,
                (
                    geometry.x,
                    (f64::from(top) + f64::from(geometry.y)).round() as i32,
                ),
                (
                    (f64::from(geometry.width) / scale).round().max(1.0) as i32,
                    (f64::from(geometry.height) / scale).round().max(1.0) as i32,
                ),
            ),
        };
        let inputs = if matches!(image, ImageId::Main) {
            self.painted_inputs()
        } else {
            Vec::new()
        };
        wayland.present_software(
            layer_id,
            SoftwareFrame {
                pixels,
                position,
                destination,
                transparent,
                inputs,
            },
        )
    }

    pub(in crate::osr::host) fn sync_wayland_overlay_order(&self) {
        if let Some(wayland) = &self.wayland {
            let order = self
                .overlays
                .in_drawing_order()
                .map(|(id, _)| Arc::clone(id))
                .collect();
            wayland.stack_overlays(order);
        }
    }
}
