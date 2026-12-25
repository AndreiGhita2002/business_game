#[cfg(not(target_arch = "wasm32"))]
use crate::Gpu;

/// The format pictures are taken in.
pub const CAPTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Runs `draw` on a picture of this size and reads it back as RGB. Native only:
/// a browser does not let anyone wait for the GPU.
#[cfg(not(target_arch = "wasm32"))]
pub fn capture(gpu: &Gpu, size: [u32; 2], draw: impl FnOnce(&wgpu::TextureView)) -> Vec<u8> {
    let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
    let picture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CAPTURE,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    draw(&picture.create_view(&Default::default()));
    let row = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture"),
        size: (row * size[1]) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        picture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
        },
        extent,
    );
    gpu.queue.submit([encoder.finish()]);
    let bytes = read_back(gpu, &buffer);
    bytes
        .chunks(row as usize)
        .flat_map(|r| r[..size[0] as usize * 4].as_chunks::<4>().0)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// Everything in a mappable buffer, once the GPU is done with it.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_back(gpu: &Gpu, buffer: &wgpu::Buffer) -> Vec<u8> {
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("the buffer to map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU to finish");
    buffer.slice(..).get_mapped_range().expect("the buffer is mapped").to_vec()
}
