//! Coalesce vertical wheel input into one cursor-anchored resize per frame.

use super::*;
use crate::resize_drag::{MAXIMUM_RESIZE_DRAG_SCALE_PERCENT, MINIMUM_RESIZE_DRAG_SCALE_PERCENT};
use std::sync::mpsc::TrySendError;
use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

const STEP: i32 = 5;
const SETTLE: Duration = Duration::from_millis(160);

#[derive(Default)]
pub(crate) struct WheelZoom {
    delta: i32,
    anchor: (i32, i32),
    pending: Option<(u16, Duration)>,
}

impl WheelZoom {
    pub(crate) fn cancel_pending_save(&mut self) {
        // Keep partial notches and messages received since the previous frame.
        self.pending = None;
    }

    pub(crate) fn push(&mut self, x: i32, y: i32, delta: i16) {
        self.delta = self.delta.saturating_add(i32::from(delta));
        self.anchor = (x, y);
    }

    fn publish_if_settled(
        &mut self,
        now: Duration,
        sender: Option<&SyncSender<OverlayResizeOutcome>>,
    ) {
        if let Some((scale_percent, changed)) = self.pending
            && now.saturating_sub(changed) >= SETTLE
        {
            if let Some(sender) = sender
                && let Err(TrySendError::Full(_)) =
                    sender.try_send(OverlayResizeOutcome { scale_percent })
            {
                return; // Retry on the next frame without blocking the window thread.
            }
            self.pending = None;
        }
    }
}

impl OverlayWindow {
    pub(crate) fn apply_wheel_zoom(
        &mut self,
        now: Duration,
        configured_scale: u16,
    ) -> Result<(), OverlayError> {
        let wheel = &mut self._state.wheel;
        let steps = wheel.delta / WHEEL_DELTA as i32;
        // Precision wheels can deliver a notch in several messages.
        wheel.delta %= WHEEL_DELTA as i32;
        if steps != 0 && self._state.drag.is_none() && self._state.resize_start_bounds.is_none() {
            let (x, y) = wheel.anchor;
            let previous = wheel.pending.map_or(configured_scale, |(scale, _)| scale);
            let bounds = self.bounds()?;
            let sizing = self._state.sizing;
            // SAFETY: the live overlay is resized only by its HWND owner.
            let dpi = unsafe { GetDpiForWindow(self.hwnd) };
            let measured = sizing
                .scale_percent_for_width(dpi, bounds.width)
                .ok_or_else(|| OverlayError::new("GetDpiForWindow returned zero"))?;
            // Several percentages can share the minimum pixel size. Preserve
            // the exact scale there, but honor a different saved window width.
            let current = if sizing.dimensions_for_scale(dpi, previous).0 == bounds.width {
                previous
            } else {
                measured
            };
            let scale = (i32::from(current) + steps * STEP).clamp(
                i32::from(MINIMUM_RESIZE_DRAG_SCALE_PERCENT),
                i32::from(MAXIMUM_RESIZE_DRAG_SCALE_PERCENT),
            ) as u16;
            if scale != current {
                let (width, height) = sizing.dimensions_for_scale(dpi, scale);
                self.resize(OverlayWindowBounds::new(
                    anchored_origin(x, bounds.x, bounds.width, width),
                    anchored_origin(y, bounds.y, bounds.height, height),
                    width,
                    height,
                ))?;
                self._state.wheel.pending = Some((scale, now));
            }
        }
        self._state
            .wheel
            .publish_if_settled(now, self._state.resize_sender.as_ref());
        Ok(())
    }
}

fn anchored_origin(pointer: i32, origin: i32, before: u32, after: u32) -> i32 {
    let fraction = (f64::from(pointer) - f64::from(origin)) / f64::from(before);
    pointer.saturating_sub((fraction * f64::from(after)).round() as i32)
}
