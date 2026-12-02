//! Base-colour images of textured mesh bodies on the GPU: one `texture_2d_array` per palette
//! (group 0, bindings 7 and 8), a layer per image. A textured triangle vertex carries its layer
//! (1-based) in the top byte of its palette word ([`LAYER_SHIFT`]) and its texture coordinates as
//! two 16-bit fixed-point numbers in its value word ([`pack_uv`]); `vs_tri` takes them apart. Untextured triangles have
//! layer 0 and draw as before.

use std::sync::Arc;

use solidcraft_viewport::SceneTexture;

/// Where a triangle vertex's palette word keeps its texture layer (1-based; 0: untextured).
/// Palette indices stay below `1 << 20` ([`crate::view::MAX_PALETTE`]).
pub const LAYER_SHIFT: u32 = 24;
/// Most images a scene draws textured (the layer's byte); past it, bodies draw untextured.
pub const MAX_LAYERS: usize = 255;
/// Longest edge of a layer: images are resampled to one square edge, the smallest power of two
/// that holds the largest of them, up to this.
const MAX_EDGE: u32 = 1024;
/// Most bytes the layers of one scene take; the edge shrinks to stay under it.
const MAX_BYTES: u64 = 256 << 20;

/// The sampler and the stand-in image every group-0 bind group without textures binds (1 × 1,
/// which the shader reads as "no images": a textured vertex drawn in a palette without its
/// image, as a highlight's, takes its plain colour).
#[derive(Clone)]
pub(crate) struct MeshTextures {
    pub sampler: wgpu::Sampler,
    pub dummy: wgpu::TextureView,
}

impl MeshTextures {
    pub fn new(device: &wgpu::Device) -> MeshTextures {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sc_mesh_textures"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let dummy = layers_texture(device, 1, 2).create_view(&array_view());
        MeshTextures { sampler, dummy }
    }

    /// The group-0 layout entries (bindings 7 and 8).
    pub fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 2] {
        [
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ]
    }

    /// The group-0 entries for `layers` (the stand-in when `None`).
    pub fn entries<'a>(&'a self, layers: Option<&'a wgpu::TextureView>) -> [wgpu::BindGroupEntry<'a>; 2] {
        [
            wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(layers.unwrap_or(&self.dummy)) },
            wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&self.sampler) },
        ]
    }
}

fn array_view() -> wgpu::TextureViewDescriptor<'static> {
    wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() }
}

/// An RGBA8 array of `layers` square layers (at least two: on GL a one-layer texture is made a
/// plain 2D one, which an array view cannot see).
fn layers_texture(device: &wgpu::Device, edge: u32, layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sc_mesh_textures"),
        size: wgpu::Extent3d { width: edge.max(1), height: edge.max(1), depth_or_array_layers: layers.max(2) },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // The bytes as they are (sRGB): the shader multiplies them into the sRGB base colour, as
        // the software raster does.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The square edge `images` are resampled to.
pub(crate) fn layer_edge(images: &[Arc<SceneTexture>]) -> u32 {
    // At least 2: the shader tells the 1 × 1 stand-in from real images by its edge.
    let largest = images.iter().map(|t| t.width.max(t.height)).max().unwrap_or(2).clamp(2, MAX_EDGE);
    let mut edge = largest.next_power_of_two().min(MAX_EDGE);
    let layers = images.len().max(2) as u64;
    while edge > 2 && layers * u64::from(edge) * u64::from(edge) * 4 > MAX_BYTES {
        edge /= 2;
    }
    edge
}

/// `image` resampled to `edge` × `edge` (bilinear, wrapping, as the shader samples it), RGBA8.
pub(crate) fn resampled(image: &SceneTexture, edge: u32) -> Vec<u8> {
    if image.width == edge && image.height == edge && image.rgba.len() == (edge as usize) * (edge as usize) * 4 {
        return image.rgba.to_vec();
    }
    let e = edge.max(1) as f32;
    let mut out = Vec::with_capacity((edge as usize) * (edge as usize) * 4);
    for y in 0..edge {
        for x in 0..edge {
            let texel = image.sample((x as f32 + 0.5) / e, (y as f32 + 0.5) / e);
            out.extend(texel.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    out
}

/// The layers of `images` on the GPU, or `None` when there are none.
pub(crate) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    images: &[Arc<SceneTexture>],
    written: &mut u64,
) -> Option<(wgpu::Texture, wgpu::TextureView)> {
    if images.is_empty() {
        return None;
    }
    let edge = layer_edge(images);
    let texture = layers_texture(device, edge, images.len() as u32);
    for (layer, image) in images.iter().enumerate() {
        let bytes = resampled(image, edge);
        *written += bytes.len() as u64;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(edge * 4), rows_per_image: Some(edge) },
            wgpu::Extent3d { width: edge, height: edge, depth_or_array_layers: 1 },
        );
    }
    let view = texture.create_view(&array_view());
    Some((texture, view))
}

/// Texture coordinates' fixed point: steps of 1 / [`UV_STEPS`] from [`UV_LOW`], 16 bits each, so
/// -8 up to 24 ([`near_origin`] brings a triangle's into 0..1 first). The shader reads them back
/// in `vs_tri`.
pub const UV_LOW: f32 = -8.0;
pub const UV_STEPS: f32 = 2048.0;

/// One coordinate in the fixed point (clamped to its range; not a number: 0).
fn fixed(x: f32) -> u32 {
    let k = ((x - UV_LOW) * UV_STEPS).round();
    if k.is_nan() { (-UV_LOW * UV_STEPS) as u32 } else { k.clamp(0.0, 65535.0) as u32 }
}

/// Texture coordinates as the value word `vs_tri` reads them: u low, v high.
pub fn pack_uv(uv: [f32; 2]) -> u32 {
    fixed(uv[0]) | (fixed(uv[1]) << 16)
}

/// [`pack_uv`] read back, as the shader does.
pub fn unpack_uv(word: u32) -> [f32; 2] {
    [(word & 0xffff) as f32 / UV_STEPS + UV_LOW, (word >> 16) as f32 / UV_STEPS + UV_LOW]
}

/// A triangle's texture coordinates moved by whole repeats so the smallest lands in 0..1: the
/// image repeats, so it looks the same, and the fixed point's range holds them.
pub fn near_origin(uv: [[f32; 2]; 3]) -> [[f32; 2]; 3] {
    let shift = |k: usize| {
        let low = uv.iter().map(|c| c[k]).fold(f32::INFINITY, f32::min);
        if low.is_finite() { low.floor() } else { 0.0 }
    };
    let (su, sv) = (shift(0), shift(1));
    uv.map(|[u, v]| [u - su, v - sv])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_coordinates_round_trip_to_a_step() {
        for uv in [[0.0f32, 1.0], [0.5, 0.25], [-3.75, 17.125], [0.123, 0.987]] {
            let back = unpack_uv(pack_uv(uv));
            assert!((back[0] - uv[0]).abs() <= 0.5 / UV_STEPS && (back[1] - uv[1]).abs() <= 0.5 / UV_STEPS, "{uv:?} came back {back:?}");
        }
        assert_eq!(unpack_uv(pack_uv([-100.0, 1e9])), [UV_LOW, 65535.0 / UV_STEPS + UV_LOW], "clamped");
        assert_eq!(unpack_uv(pack_uv([f32::NAN, 0.0])), [0.0, 0.0]);
    }

    #[test]
    fn coordinates_move_by_whole_repeats_toward_the_origin() {
        assert_eq!(near_origin([[10.25, -3.5], [11.0, -3.0], [10.5, -2.0]]), [[0.25, 0.5], [1.0, 1.0], [0.5, 2.0]]);
        assert_eq!(near_origin([[0.2, 0.3]; 3]), [[0.2, 0.3]; 3]);
    }

    #[test]
    fn layers_take_the_largest_image_up_to_the_cap() {
        let image = |w: u32, h: u32| Arc::new(SceneTexture { width: w, height: h, rgba: vec![255; (w * h * 4) as usize].into(), key: u64::from(w) });
        assert_eq!(layer_edge(&[image(2, 2)]), 2);
        assert_eq!(layer_edge(&[image(300, 120), image(2, 2)]), 512);
        assert_eq!(layer_edge(&[image(4096, 16)]), 1024);
        let quadrants =
            SceneTexture { width: 2, height: 2, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255].into(), key: 1 };
        assert_eq!(resampled(&quadrants, 2), quadrants.rgba.to_vec(), "an image of the layer's size goes as it is");
        assert_eq!(resampled(&quadrants, 4).len(), 64);
    }
}
