//! The key light's shadows (Preferences › Graphics › Shadows). The key light is far away and
//! fixed in the world, like the sun ([`Lighting`]). Its shadow map holds the depth of what lies
//! nearest the light, seen along it over the box of everything that casts; the lit pass looks each
//! opaque fragment up in it (`sun_light` in the shader) on a fixed disc of taps, each filtered
//! over 2 × 2 texels by a comparison sampler, so shadow edges are soft and hold still from frame
//! to frame. The map is drawn again only when what it holds changes (the scenes, the section, the
//! light), never for a new view, and every caster is drawn, those out of the view too: their
//! shadows can fall into it. It works on GL: a depth-only pass writes an ordinary depth
//! attachment, which the lit pass reads with `textureSampleCompareLevel` on a 2D depth texture
//! (GLSL's `textureLod` on a `sampler2DShadow`).

use std::hash::{Hash, Hasher};

use solidcore_record::Vec3;
use solidcraft_viewport::vec::{Bounds, Vec3Ops};
use solidcraft_viewport::{AO_STRENGTH, KeyLight};

use super::{Batches, Frame, InstanceLook, TriClass, color_layout, instance_layout, planned_layout, shared_layout, tri_layout};

/// The shadow map's side in texels (the device's largest texture, where that is smaller).
pub const SHADOW_MAP: u32 = 4096;
/// Taps on the filter's disc for each point looked up.
pub const SHADOW_TAPS: u32 = 40;
/// The same in the bare studio, whose filter is narrower ([`crate::set_floor_light`] off).
const SHADOW_TAPS_BARE: u32 = 16;
/// The filter's radius in texels without softness, and what full softness adds to it.
const SHARPEST: f32 = 0.75;
const SOFTER: f32 = 1.5;
/// How much wider a shadow's edge gets per unit of distance to what casts it, without softness and
/// what full softness adds (`spread_light` in the shader), and the widest it gets, in texels.
const SPREAD: f32 = 0.06;
const SPREADS: f32 = 0.4;
const WIDEST: f32 = 64.0;
/// The same in the bare studio, as before ([`crate::set_floor_light`] off).
const SOFTER_BARE: f32 = 6.0;
/// How bright the key light may get beside the studio's light on a face turned up: it lights the
/// ground as brightly as the studio did (1 / sine of its elevation), up to this for a low light.
const BRIGHTEST: f32 = 1.5;

/// How a frame is lit beyond the studio of old: a key light and its shadows, and how dark ambient
/// occlusion is. [`Lighting::default`] is the look before them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// Toward the key light, in the world (unit); zero: no key light.
    pub toward: [f32; 3],
    /// The key light's share of the light, 0 (no key light) to 1 ([`KeyLight::share`]).
    pub share: f32,
    /// How soft its shadows' edges are, 0 to 1.
    pub softness: f32,
    /// The world's up: the key light is as bright as it takes to light the ground as the studio did.
    pub up: [f32; 3],
    /// The world box around everything that casts a shadow; `None`: no shadows (a key light still
    /// lights the faces turned toward it).
    pub casters: Option<[[f32; 3]; 2]>,
    /// The shadows fall on the scene's virtual ground too ([`super::GpuScene::ground_ao`]), as
    /// the view's Ground shadow switch says.
    pub ground: bool,
    /// How dark full ambient occlusion is, 0 to 1.
    pub ao_strength: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting { toward: [0.0; 3], share: 0.0, softness: 0.0, up: [0.0, 0.0, 1.0], casters: None, ground: false, ao_strength: AO_STRENGTH }
    }
}

impl Lighting {
    /// A look's lighting: its key light (as [`KeyLight::checked`] leaves it) and how dark its
    /// occlusion is, in a world whose up is `up`, with shadows cast by what lies in `casters`
    /// (world; an empty or unbounded box casts none). The window and pictures both light through
    /// this, so a picture shows what the window does. Its shadows stay off the ground
    /// ([`Lighting::ground`]).
    pub fn new(key: Option<KeyLight>, up: Vec3, ao_strength: f32, casters: Bounds) -> Lighting {
        let ao_strength = if ao_strength.is_finite() { ao_strength.clamp(0.0, 1.0) } else { AO_STRENGTH };
        let up = up.normalized().filter(|u| u.is_finite()).unwrap_or(Vec3::Z).to_f32();
        let Some(key) = key.and_then(|k| k.checked()) else { return Lighting { up, ao_strength, ..Lighting::default() } };
        let bounded = !casters.is_empty() && casters.min.is_finite() && casters.max.is_finite();
        Lighting {
            toward: key.toward.to_f32(),
            share: key.share,
            softness: key.softness,
            up,
            casters: bounded.then(|| [casters.min.to_f32(), casters.max.to_f32()]),
            ground: false,
            ao_strength,
        }
    }

    /// Whether the frame draws the key light's shadows: a key light and something to cast them.
    pub fn shadows(&self) -> bool {
        light_space(self).is_some()
    }

    /// Whether the key light's shadows fall on the virtual ground.
    pub fn ground_shadows(&self) -> bool {
        self.ground && self.shadows()
    }
}

/// A unit vector along `v`, if it has a direction.
fn unit(v: [f32; 3]) -> Option<Vec3> {
    Vec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2])).normalized().filter(|u| u.is_finite())
}

/// Where the key light sees the world: its shadow map's projection (columns, world to clip; x and
/// y across the light's rays, depth 0 nearest the light and 1 farthest), and how much of the world
/// the map covers: half its width and height, and its depth (world units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LightSpace {
    pub view_proj: [[f32; 4]; 4],
    pub half: [f32; 2],
    pub depth: f32,
}

/// The key light's view of `lighting`'s casters, with a margin for the filter's disc; `None`
/// without a key light, without casters, or for a box without size.
pub(crate) fn light_space(lighting: &Lighting) -> Option<LightSpace> {
    if !(lighting.share > 0.0) {
        return None;
    }
    let t = unit(lighting.toward)?;
    let [lo, hi] = lighting.casters?;
    // The light's frame: x and y across its rays, t toward it.
    let x = (if t.z.abs() < 0.9 { Vec3::Z } else { Vec3::X }).cross(t).normalized()?;
    let y = t.cross(x);
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for i in 0..8 {
        let pick = |k: usize, bit: usize| f64::from(if i & bit == 0 { lo[k] } else { hi[k] });
        let p = Vec3::new(pick(0, 1), pick(1, 2), pick(2, 4));
        for (k, d) in [p.dot(x), p.dot(y), p.dot(t)].into_iter().enumerate() {
            min[k] = min[k].min(d);
            max[k] = max[k].max(d);
        }
    }
    let extent = [0, 1, 2].map(|k| max[k] - min[k]);
    let largest = extent.iter().copied().fold(0.0, f64::max);
    if !(largest > 0.0 && largest.is_finite()) {
        return None;
    }
    // Room for the filter's widest disc and a texel's rounding at the edges, and a little depth
    // in front of the nearest caster and behind the farthest (the ground lies just under it).
    let pad = largest * f64::from(WIDEST + 2.0) / f64::from(SHADOW_MAP);
    let half = [extent[0] * 0.5 + pad, extent[1] * 0.5 + pad];
    let centre = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let near = max[2] + largest * 0.01;
    let depth = extent[2] + largest * 0.02;
    let rows = [
        [x.x / half[0], x.y / half[0], x.z / half[0], -centre[0] / half[0]],
        [y.x / half[1], y.y / half[1], y.z / half[1], -centre[1] / half[1]],
        [-t.x / depth, -t.y / depth, -t.z / depth, near / depth],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let view_proj: [[f32; 4]; 4] = std::array::from_fn(|c| std::array::from_fn(|r| rows[r][c] as f32));
    let finite = view_proj.iter().flatten().all(|v| v.is_finite());
    finite.then_some(LightSpace { view_proj, half: [half[0] as f32, half[1] as f32], depth: depth as f32 })
}

/// The filter's taps in the studio in use: enough that a thin rod's soft shadow does not break up
/// into stripes over the wider disc.
fn taps() -> u32 {
    if crate::environment::floor_light() { SHADOW_TAPS } else { SHADOW_TAPS_BARE }
}

/// The shader's key light words for `lighting`: its shadow map's projection (`U.light_vp`), the
/// direction toward it as long as it is bright and its share (`U.key`), the map's taps (0: no
/// shadows), half its width and height and its depth in the world (`U.shadow`), the filter's
/// radius in texels and 1 when the shadows fall on the ground (`U.soft`). All zeros without a key
/// light: the look of old.
pub(super) fn uniform_words(lighting: &Lighting) -> [f32; 28] {
    let mut v = [0.0; 28];
    let Some(t) = unit(lighting.toward).filter(|_| lighting.share > 0.0 && lighting.share.is_finite()) else { return v };
    let up = unit(lighting.up).unwrap_or(Vec3::Z);
    // Brightest where the light is low, so the ground it lights is as bright as before.
    let bright = (1.0 / up.dot(t).max(1.0 / f64::from(BRIGHTEST))).min(f64::from(BRIGHTEST));
    let space = light_space(lighting);
    if let Some(s) = space {
        for (slot, value) in v.iter_mut().zip(s.view_proj.iter().flatten()) {
            *slot = *value;
        }
    }
    v[16..20].copy_from_slice(&[(t.x * bright) as f32, (t.y * bright) as f32, (t.z * bright) as f32, lighting.share.clamp(0.0, 1.0)]);
    if let Some(s) = space {
        v[20..24].copy_from_slice(&[taps() as f32, s.half[0], s.half[1], s.depth]);
        let soft = if lighting.softness.is_finite() { lighting.softness.clamp(0.0, 1.0) } else { 0.0 };
        v[24] = SHARPEST + if crate::environment::floor_light() { SOFTER } else { SOFTER_BARE } * soft;
        if crate::environment::floor_light() {
            v[26] = SPREAD + SPREADS * soft;
            v[27] = WIDEST;
        }
        v[25] = if lighting.ground { 1.0 } else { 0.0 };
    }
    v
}

/// What the shadow map holds for `frame`: its scenes (and where the dragged ones are), the
/// section, and the light over its casters. The view is not in it: a new view draws no shadows
/// again, nor does a softer filter. [`Shadows::prepare`] adds the scenes the renderer holds.
pub(super) fn map_key(frame: &Frame) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (frame.key, frame.pv_key, frame.pv_hide).hash(&mut h);
    match &frame.moving {
        Some(m) => {
            m.key.hash(&mut h);
            m.transform.iter().flatten().for_each(|v| v.to_bits().hash(&mut h));
        }
        None => u64::MAX.hash(&mut h),
    }
    frame.clip.iter().flatten().for_each(|v| v.to_bits().hash(&mut h));
    match light_space(&frame.light) {
        Some(s) => s.view_proj.iter().flatten().for_each(|v| v.to_bits().hash(&mut h)),
        None => 0u8.hash(&mut h),
    }
    h.finish()
}

/// The shadow map and what draws it: a depth-only pipeline for each place triangles come from.
pub(super) struct Shadows {
    built: wgpu::RenderPipeline,
    planned: wgpu::RenderPipeline,
    instanced: wgpu::RenderPipeline,
    /// Compares a depth with the map's, filtered over 2 × 2 texels.
    pub sampler: wgpu::Sampler,
    /// The map (a 1 × 1 stand-in without shadows).
    pub view: wgpu::TextureView,
    size: u32,
    /// What the map holds ([`map_key`]); `None`: nothing drawn yet.
    drawn: Option<u64>,
}

fn map(device: &wgpu::Device, size: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("sc_shadow_map"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

impl Shadows {
    /// The pipelines, bound with the frame's group 0 (`uniform`), and a 1 × 1 stand-in map.
    pub fn new(device: &wgpu::Device, uniform: &wgpu::BindGroupLayout, module: &wgpu::ShaderModule) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sc_shadow"),
            bind_group_layouts: &[Some(uniform)],
            immediate_size: 0,
        });
        let built = [Some(tri_layout())];
        let evaluated = [Some(planned_layout()), Some(color_layout())];
        let placed = [Some(shared_layout()), Some(instance_layout())];
        let pipeline = |entry: &str, buffers: &[Option<wgpu::VertexBufferLayout<'static>>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sc_shadow"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some(entry), buffers, compilation_options: Default::default() },
                // Both sides cast: open bodies have only one.
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                // A fragment stage of its own (GL wants one): it drops what the section cuts away.
                fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs_shadow"), targets: &[], compilation_options: Default::default() }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sc_shadow"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Shadows {
            built: pipeline("vs_shadow", &built),
            planned: pipeline("vs_shadow", &evaluated),
            instanced: pipeline("vs_shadow_inst", &placed),
            sampler,
            view: map(device, 1),
            size: 1,
            drawn: None,
        }
    }

    /// Draw the map for `frame` into `encoder` when what it holds changed: the casters of each
    /// scene in `layers` (its group 0 bind and batches) along the key light. Without shadows the
    /// map shrinks to its stand-in. `true` when the map was made anew (what binds it is then out
    /// of date).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        layers: &[(&wgpu::BindGroup, &Batches)],
    ) -> bool {
        let size = if frame.light.shadows() { SHADOW_MAP.min(device.limits().max_texture_dimension_2d).max(2) } else { 1 };
        let remade = size != self.size;
        if remade {
            self.view = map(device, size);
            self.size = size;
            self.drawn = None;
        }
        if size < 2 {
            return remade;
        }
        // The scenes the renderer holds too: a frame's scene can arrive after its key does.
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            map_key(frame).hash(&mut h);
            layers.iter().for_each(|(_, batch)| batch.key.hash(&mut h));
            h.finish()
        };
        if self.drawn == Some(key) {
            return remade;
        }
        self.drawn = Some(key);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sc_shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        self.draw_casters(&mut pass, device, layers);
        remade
    }

    /// Every opaque triangle of each scene in `layers`, whether the view culls it or not, as the
    /// performance overlay does not count them.
    fn draw_casters(&self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, layers: &[(&wgpu::BindGroup, &Batches)]) {
        let uncounted = super::Tally::default();
        for &(bind, batch) in layers {
            pass.set_bind_group(0, bind, &[]);
            pass.set_pipeline(&self.built);
            for tris in [&batch.tris, &batch.open_tris].into_iter().flatten() {
                for (buffer, count) in &tris.parts {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..*count, 0..1);
                }
            }
            for key in &batch.block_order {
                if let Some(block) = batch.blocks.get(key) {
                    block.draw_whole(pass, TriClass::Opaque, &uncounted);
                }
            }
            pass.set_pipeline(&self.planned);
            for draw in batch.planned.iter().filter(|d| d.class == TriClass::Opaque) {
                pass.set_vertex_buffer(0, draw.mesh.vertices.slice(..));
                pass.set_vertex_buffer(1, draw.colors.slice(..));
                pass.set_index_buffer(draw.mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..draw.mesh.index_count, 0, 0..1);
            }
            pass.set_pipeline(&self.instanced);
            for draw in batch.instanced.iter().filter(|d| d.look == InstanceLook::Opaque) {
                draw.draw_every_placement(pass, device, &uncounted);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Lighting, SHADOW_TAPS, light_space, uniform_words};
    use solidcore_record::Vec3;
    use solidcraft_viewport::KeyLight;
    use solidcraft_viewport::vec::Bounds;

    fn apply(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 4] {
        std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
    }

    fn lighting(toward: Vec3) -> Lighting {
        let casters = Bounds { min: Vec3::new(-2000.0, 500.0, 0.0), max: Vec3::new(38000.0, 9000.0, 7000.0) };
        Lighting::new(Some(KeyLight { toward, share: 0.5, softness: 0.5 }), Vec3::Z, 0.85, casters)
    }

    /// The map covers every caster: each corner of their box lands inside it, the corner nearest
    /// the light shallower than the farthest, from any direction the light comes from.
    #[test]
    fn the_shadow_map_covers_every_caster_from_any_light() {
        for toward in [Vec3::new(0.3, -0.4, 0.8), Vec3::Z, Vec3::new(1.0, 0.0, 0.05), Vec3::new(-0.2, 0.1, -1.0), Vec3::X] {
            let l = lighting(toward);
            let s = light_space(&l).unwrap();
            let [lo, hi] = l.casters.unwrap();
            for i in 0..8 {
                let p = [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
                let q = apply(&s.view_proj, p);
                assert!(q[3] == 1.0 && q[0].abs() < 1.0 && q[1].abs() < 1.0, "{toward:?}: {p:?} lands at {q:?}");
                assert!(q[2] > 0.0 && q[2] < 1.0, "{toward:?}: {p:?} at depth {}", q[2]);
            }
            // Nearer the light is shallower.
            let t = toward.to_f32();
            let centre = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
            let toward_light = apply(&s.view_proj, [centre[0] + t[0] * 100.0, centre[1] + t[1] * 100.0, centre[2] + t[2] * 100.0]);
            assert!(toward_light[2] < apply(&s.view_proj, centre)[2], "{toward:?}");
        }
    }

    /// No key light, no share, no casters or a box without size: no shadow map, and the shader's
    /// words are those of old (zeros) without a key light at all.
    #[test]
    fn shadows_need_a_key_light_and_casters() {
        let none = Lighting::new(None, Vec3::Z, 0.85, Bounds { min: Vec3::ZERO, max: Vec3::new(1.0, 1.0, 1.0) });
        assert!(!none.shadows() && light_space(&none).is_none());
        assert_eq!(uniform_words(&none), [0.0; 28]);
        assert_eq!(Lighting::default(), Lighting { ao_strength: 0.85, ..none });
        let lit = lighting(Vec3::new(0.0, -1.0, 1.0));
        assert!(lit.shadows());
        let flat = |b: Bounds| Lighting::new(Some(KeyLight { toward: Vec3::Z, share: 0.5, softness: 0.0 }), Vec3::Z, 0.85, b);
        assert!(!flat(Bounds::EMPTY).shadows());
        assert!(!flat(Bounds { min: Vec3::new(1.0, 2.0, 3.0), max: Vec3::new(1.0, 2.0, 3.0) }).shadows(), "a point");
        assert!(!flat(Bounds { min: Vec3::new(f64::NAN, 0.0, 0.0), max: Vec3::new(1.0, 1.0, 1.0) }).shadows());
        // A key light without casters still lights, without shadows.
        let words = uniform_words(&flat(Bounds::EMPTY));
        assert_eq!(words[19], 0.5);
        assert_eq!(words[20], 0.0, "no taps");
        // A flat box (a plate) casts.
        assert!(flat(Bounds { min: Vec3::ZERO, max: Vec3::new(100.0, 50.0, 0.0) }).shadows());
    }

    /// The key words: the direction toward the light, as long as it must be bright to light the
    /// ground as the studio did (to 1.5 for a low light), and its share; the map's taps, its size
    /// in the world and the filter's radius in texels, softer as softness grows.
    #[test]
    fn the_key_light_words_carry_its_brightness_and_the_filter() {
        let high = uniform_words(&lighting(Vec3::Z));
        assert!(high[16].abs() < 1e-6 && (high[18] - 1.0).abs() < 1e-6 && high[19] == 0.5);
        let e = 30f64.to_radians();
        let low = uniform_words(&lighting(Vec3::new(e.cos(), 0.0, e.sin())));
        let length = (low[16] * low[16] + low[17] * low[17] + low[18] * low[18]).sqrt();
        assert!((length - 1.5).abs() < 1e-5, "{length}");
        let e = 55f64.to_radians();
        let usual = uniform_words(&lighting(Vec3::new(0.0, e.cos(), e.sin())));
        assert!((usual[18] - 1.0).abs() < 1e-5, "lights the ground as before: {}", usual[18]);
        assert_eq!(usual[20], SHADOW_TAPS as f32);
        assert!(usual[21] > 0.0 && usual[22] > 0.0 && usual[23] > 0.0);
        let sharp = uniform_words(&Lighting { softness: 0.0, ..lighting(Vec3::Z) });
        let soft = uniform_words(&Lighting { softness: 1.0, ..lighting(Vec3::Z) });
        assert!(sharp[24] > 0.0 && soft[24] > sharp[24]);
        let hostile = uniform_words(&Lighting { softness: f32::NAN, share: f32::INFINITY, ..lighting(Vec3::Z) });
        assert!(hostile.iter().all(|v| v.is_finite()));
        // The shadows fall on the virtual ground only when asked (the view's Ground shadow).
        assert_eq!(usual[25], 0.0);
        let grounded = Lighting { ground: true, ..lighting(Vec3::Z) };
        assert_eq!(uniform_words(&grounded)[25], 1.0);
        assert!(grounded.ground_shadows() && !lighting(Vec3::Z).ground_shadows());
        assert!(!Lighting { ground: true, ..Lighting::default() }.ground_shadows(), "no key light, no shadows");
    }
}
