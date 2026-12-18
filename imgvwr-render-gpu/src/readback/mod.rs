//! GPU texture readback to Wayland ARGB8888 (`[B, G, R, A]`) bytes.

#[cfg(test)]
mod tests;

/// Compute the `wgpu`-aligned row stride in bytes for an RGBA8 row of `width`
/// pixels.
pub(crate) const fn padded_row_bytes(width: u32) -> u32 {
    const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row_bytes = width * 4;
    row_bytes.div_ceil(ALIGN) * ALIGN
}

/// Read back a GPU texture as a Wayland-compatible ARGB8888 byte buffer.
pub(crate) fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    w: u32,
    h: u32,
) -> Vec<u8> {
    let row_bytes = w * 4;
    let padded_row = padded_row_bytes(w);
    let buf_size = u64::from(padded_row) * u64::from(h);

    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: buf_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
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
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let start = (row * padded_row) as usize;
        let row_data = &raw[start..start + row_bytes as usize];
        for chunk in row_data.as_chunks::<4>().0 {
            // vello writes straight RGBA8 into Rgba8Unorm; wl_shm ARGB8888
            // requires premultiplied little-endian [B, G, R, A].
            let a = chunk[3];
            if a == 255 {
                out.extend_from_slice(&[chunk[2], chunk[1], chunk[0], 255]);
            } else if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let af = u16::from(a);
                let r = ((u16::from(chunk[0]) * af + 127) / 255) as u8;
                let g = ((u16::from(chunk[1]) * af + 127) / 255) as u8;
                let b = ((u16::from(chunk[2]) * af + 127) / 255) as u8;
                out.extend_from_slice(&[b, g, r, a]);
            }
        }
    }
    drop(raw);
    staging.unmap();
    out
}
