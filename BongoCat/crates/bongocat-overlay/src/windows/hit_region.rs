//! Use a native region so an empty pixel passes through even to a different
//! process. HTTRANSPARENT alone only continues the search on the same thread.

use super::*;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, ExtCreateRegion, RDH_RECTANGLES, RGNDATAHEADER, SetWindowRgn,
};

// Store the header and ordered horizontal runs in one reusable, aligned buffer.
const HEADER: usize = size_of::<RGNDATAHEADER>() / size_of::<RECT>();
const _: () = assert!(
    HEADER * size_of::<RECT>() == size_of::<RGNDATAHEADER>()
        && align_of::<RECT>() >= align_of::<RGNDATAHEADER>()
);

#[derive(Default, PartialEq)]
pub(super) struct HitRegion {
    data: Vec<RECT>,
}

impl HitRegion {
    pub(super) fn contains(&self, x: i32, y: i32) -> bool {
        // Framed windows and windows before their first presentation have no region.
        if self.data.is_empty() {
            return true;
        }
        let runs = &self.data[HEADER..];
        let index = runs.partition_point(|r| r.top < y || (r.top == y && r.right <= x));
        runs.get(index).is_some_and(|r| r.top == y && r.left <= x)
    }

    fn begin(&mut self) {
        self.data.clear();
        self.data.resize(HEADER, RECT::default());
    }

    fn row(&mut self, y: i32, bgra: &[u8]) {
        // Preserve antialiased edges and gaps between limbs. Row padding must
        // never count as pixels. Only transitions produce a rectangle.
        let mut start = None;
        let mut i = 3;
        while i < bgra.len() {
            if bgra[i] != 0 {
                if start.is_none() {
                    start = Some((i / 4) as i32);
                }
            } else if let Some(left) = start.take() {
                self.data.push(RECT {
                    left,
                    top: y,
                    right: (i / 4) as i32,
                    bottom: y + 1,
                });
            }
            i += 4;
        }
        if let Some(left) = start {
            self.data.push(RECT {
                left,
                top: y,
                right: (bgra.len() / 4) as i32,
                bottom: y + 1,
            });
        }
    }

    fn finish(&mut self) {
        let runs = &self.data[HEADER..];
        let Some(first) = runs.first() else { return };
        let mut bounds = *first;
        for r in runs {
            bounds.left = bounds.left.min(r.left);
            bounds.right = bounds.right.max(r.right);
            bounds.bottom = r.bottom;
        }
        let header = RGNDATAHEADER {
            dwSize: size_of::<RGNDATAHEADER>() as u32,
            iType: RDH_RECTANGLES,
            nCount: runs.len() as u32,
            nRgnSize: size_of_val(runs) as u32,
            rcBound: bounds,
        };
        // SAFETY: the reserved prefix is exactly one aligned header. Both Win32
        // structs consist entirely of initialized 32-bit integer fields.
        unsafe { self.data.as_mut_ptr().cast::<RGNDATAHEADER>().write(header) };
    }

    pub(super) fn apply(&self, hwnd: HWND, redraw: bool) -> Result<(), OverlayError> {
        // SAFETY: the nonempty buffer contains the native header followed by
        // sorted, non-overlapping RECTs. GDI copies it synchronously.
        let region = unsafe {
            if self.data.len() <= HEADER {
                CreateRectRgn(0, 0, 0, 0)
            } else {
                ExtCreateRegion(
                    None,
                    size_of_val(self.data.as_slice()) as u32,
                    self.data.as_ptr().cast(),
                )
            }
        };
        if region.is_invalid() {
            return Err(OverlayError::new("create pet window region"));
        }
        // SAFETY: the live popup owns the region only on success. No reference
        // into the callback state is held while user32 sends position messages.
        if unsafe { SetWindowRgn(hwnd, Some(region), redraw) } == 0 {
            // SAFETY: the failed call left this handle with us.
            let _ = unsafe { DeleteObject(region.into()) };
            return Err(OverlayError::new("apply pet window region"));
        }
        Ok(())
    }
}

impl Renderer {
    pub(super) fn read_hit_region(&self, region: &mut HitRegion) -> Result<(), OverlayError> {
        self.assert_owner_thread();
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| OverlayError::new("missing pet render targets"))?;
        let texture = &targets.staging_texture;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: this is the renderer's own CPU-readable copy made immediately
        // before Present, on its immediate context's owner thread.
        unsafe {
            self.context
                .Map(texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(windows_error("map pet window alpha"))?;
        let stride = mapped.RowPitch as usize;
        let bytes = self.width as usize * 4;
        let valid = !mapped.pData.is_null() && stride >= bytes;
        if valid {
            region.begin();
            for y in 0..self.height as usize {
                // SAFETY: the staging texture matches the current back buffer.
                // Read only initialized pixels of this row, before Unmap.
                let row = unsafe {
                    std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(y * stride), bytes)
                };
                region.row(y as i32, row);
            }
        }
        // SAFETY: the mapping succeeded and no borrowed rows remain.
        unsafe { self.context.Unmap(texture, 0) };
        if !valid {
            return Err(OverlayError::new("invalid pet alpha mapping"));
        }
        region.finish();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_runs_include_faint_edges_and_exclude_gaps_and_blank_frames() {
        let mut mask = HitRegion::default();
        mask.begin();
        mask.row(
            0,
            &[
                0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 255,
            ],
        );
        mask.row(1, &[0; 20]);
        mask.row(2, &[255; 20]);
        mask.finish();
        assert_eq!(
            (0..5).map(|x| mask.contains(x, 0)).collect::<Vec<_>>(),
            [false, true, true, false, true]
        );
        assert!(!mask.contains(0, 1));
        assert!(mask.contains(0, 2));
        assert!(!mask.contains(5, 2));
        mask.begin();
        mask.finish();
        assert!(!mask.contains(1, 0));
    }
}
