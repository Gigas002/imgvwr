//! GPU texture readback to Wayland premultiplied ARGB8888 (`[B, G, R, A]`)
//! using a reusable `wgpu` staging buffer and writing directly into the
//! caller's destination slice.

#[cfg(test)]
mod tests;

/// Compute the `wgpu`-aligned row stride in bytes for an RGBA8 row of `width`
/// pixels.
pub(crate) const fn padded_row_bytes(width: u32) -> u32 {
    const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row_bytes = width * 4;
    row_bytes.div_ceil(ALIGN) * ALIGN
}

/// Reusable CPU-readable `wgpu` staging buffer, resized only when frame
/// dimensions change.
#[derive(Default)]
pub(crate) struct ReadbackStaging {
    buffer: Option<wgpu::Buffer>,
    size: (u32, u32),
    padded_row: u32,
}

impl ReadbackStaging {
    /// Read `tex` (`w × h` `Rgba8Unorm`) directly into `dst` (Wayland
    /// premultiplied little-endian ARGB8888, `w × h × 4` bytes).
    pub(crate) fn read_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tex: &wgpu::Texture,
        w: u32,
        h: u32,
        dst: &mut [u8],
    ) {
        let row_bytes = (w * 4) as usize;
        assert_eq!(
            dst.len(),
            row_bytes * h as usize,
            "destination slice length must match w * h * 4"
        );
        if w == 0 || h == 0 {
            return;
        }

        if self.buffer.is_none() || self.size != (w, h) {
            let padded_row = padded_row_bytes(w);
            let buf_size = u64::from(padded_row) * u64::from(h);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("imgvwr_readback_staging"),
                size: buf_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            self.size = (w, h);
            self.padded_row = padded_row;
        }

        let staging = self.buffer.as_ref().expect("staging buffer just ensured");
        let padded_row = self.padded_row;

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let (sender, receiver) = std::sync::mpsc::channel();
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |v| sender.send(v).unwrap());
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .ok();
        receiver.recv().unwrap().unwrap();

        let raw = slice.get_mapped_range().expect("mapped staging buffer");
        for (row, dst_row) in dst.chunks_exact_mut(row_bytes).enumerate() {
            let start = row * padded_row as usize;
            let row_data = &raw[start..start + row_bytes];
            for (out, chunk) in dst_row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row_data.as_chunks::<4>().0)
            {
                // vello writes straight RGBA8 into Rgba8Unorm; wl_shm ARGB8888
                // requires premultiplied little-endian [B, G, R, A].
                let a = chunk[3];
                if a == 255 {
                    *out = [chunk[2], chunk[1], chunk[0], 255];
                } else if a == 0 {
                    *out = [0, 0, 0, 0];
                } else {
                    let af = u16::from(a);
                    let r = ((u16::from(chunk[0]) * af + 127) / 255) as u8;
                    let g = ((u16::from(chunk[1]) * af + 127) / 255) as u8;
                    let b = ((u16::from(chunk[2]) * af + 127) / 255) as u8;
                    *out = [b, g, r, a];
                }
            }
        }
        drop(raw);
        staging.unmap();
    }
}
