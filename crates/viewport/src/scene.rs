//! What a picture of the model shows, independent of how it is drawn: meshes in colours, lines,
//! the background, a section cut and a surface analysis. The GPU draws it with the viewport's
//! pipelines (`solidcraft_viewport_gpu::capture`).

use std::sync::Arc;

use solidcore_record::Vec3;
use solidcore_tess::Mesh;

use crate::SceneAnalysis;
use crate::hatch::{HATCH_COLOURS, Hatch};
use crate::vec::Vec3Ops;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// The colour as 0..1 per channel.
    pub fn f(self) -> [f64; 3] {
        [self.0 as f64 / 255.0, self.1 as f64 / 255.0, self.2 as f64 / 255.0]
    }
}

pub struct SceneMesh {
    pub mesh: Arc<Mesh>,
    pub color: Rgb,
    /// Faces in colours of their own: (B-rep face index, colour).
    pub face_colors: Vec<(u32, Rgb)>,
    /// How opaque the body is (an appearance's opacity): 1 is solid, below [`SEE_THROUGH`] it is
    /// drawn see-through, so what lies inside it shows, as the viewport draws glass. A body
    /// without an appearance of its own is solid.
    pub opacity: f32,
    /// The body encloses a volume (a solid, a closed mesh); an open one (a surface body, a solid
    /// with faces left out) has no inside, so a section gives it no cap.
    pub closed: bool,
    /// The hatch of its cut face when the scene hatches by part ([`Scene::part_hatch`]).
    pub hatch: Hatch,
    /// A value at each of the mesh's positions, in order (a measured curvature, say), that
    /// [`crate::AnalysisMode::Values`] colours the body by; `None` for a body without.
    pub values: Option<Arc<Vec<f32>>>,
    /// The body's material finish (its look's metallic, roughness and IOR), shown when the
    /// scene's [`SceneLook::studio`] is on; `None`: a plain satin face, as the viewport shows a
    /// body without one.
    pub finish: Option<Finish>,
    /// Faces with a finish of their own: (B-rep face index, finish).
    pub face_finishes: Vec<(u32, Finish)>,
}

/// An opaque surface's material finish, as a PBR look gives it: metallic fraction, perceptual
/// roughness (both 0..1) and the dielectric's index of refraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    pub metallic: f32,
    pub roughness: f32,
    pub ior: f32,
}

/// How a picture lights and outlines the model: the window's Graphics preferences and visual
/// style, so a picture can show the model as the window does. The default is the plain picture
/// of old (key light, outlines, no studio, no occlusion, no supersampling), which thumbnails and
/// the command line keep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLook {
    /// Opaque faces take their material finish ([`SceneMesh::finish`]), lit by the studio
    /// environment (image-based lighting), as the viewport with Preferences › Graphics ›
    /// material finish on.
    pub studio: bool,
    /// Dark parts shaded in linear light with a sky fill (Preferences › Graphics).
    pub dark_parts: bool,
    /// The world's up: the studio's floor and sky follow it.
    pub up: Vec3,
    /// Ambient occlusion radius in world units; 0 draws none.
    pub ao_radius: f32,
    /// Silhouette outlines around the model (the visual styles with edges).
    pub outline: bool,
    /// Supersampling: drawn this many times the picture's pixels each way and filtered down
    /// (1: off). It smooths edges where the device has no multisampling.
    pub ssaa: f32,
    /// How dark full ambient occlusion is, 0 to 1 ([`AO_STRENGTH`] before it could be chosen).
    pub ao_strength: f32,
    /// The key light, whose shadows are drawn; `None`: the light of old, without shadows.
    pub key: Option<KeyLight>,
    /// The ground under the model, which takes its occlusion and shadows; `None`: no ground.
    pub ground: Option<Ground>,
}

/// How dark full ambient occlusion is, unless the look says otherwise ([`SceneLook::ao_strength`]).
pub const AO_STRENGTH: f32 = 0.85;

/// A far light fixed in the world, like the sun: it lights the faces turned toward it, and what
/// lies between it and a face casts a shadow there (Preferences › Graphics › Shadows).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLight {
    /// Toward the light, in the world.
    pub toward: Vec3,
    /// Its share of the light, 0 to 1: a face it doesn't reach (turned away, or in a shadow)
    /// keeps the rest. How dark a shadow is.
    pub share: f32,
    /// How soft its shadows' edges are, 0 (sharp) to 1 (soft).
    pub softness: f32,
}

impl KeyLight {
    /// Toward the light at `azimuth` degrees round the up axis (from the frame's X toward its
    /// Y) and `elevation` degrees above the ground, in the world whose up is `up`.
    pub fn direction(up: crate::UpAxis, azimuth: f64, elevation: f64) -> Vec3 {
        let (a, e) = (azimuth.to_radians(), elevation.to_radians());
        up.from_frame(Vec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin()))
    }

    /// The light as the shader can use it: a direction, a share in 0..=1 and a softness in
    /// 0..=1; `None` for one without a direction or a share (it would light nothing).
    pub fn checked(&self) -> Option<KeyLight> {
        let toward = self.toward.normalized().filter(|t| t.is_finite())?;
        let unit = |x: f32| if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        let share = unit(self.share);
        (share > 0.0).then_some(KeyLight { toward, share, softness: unit(self.softness) })
    }
}

/// The ground the model stands on, which the viewport draws only where the model darkens it:
/// its occlusion and the key light's shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// The shown bodies' box in the camera's Z-up frame (the ground is its XY plane).
    pub bounds: crate::vec::Bounds,
    /// The ground's height in that frame.
    pub height: f64,
    /// The key light's shadows fall on it (the view's Ground shadow switch); without, it takes
    /// only the model's occlusion.
    pub shadows: bool,
}

impl Default for SceneLook {
    fn default() -> Self {
        SceneLook {
            studio: false,
            dark_parts: false,
            up: Vec3::Z,
            ao_radius: 0.0,
            outline: true,
            ssaa: 1.0,
            ao_strength: AO_STRENGTH,
            key: None,
            ground: None,
        }
    }
}

impl SceneLook {
    /// The shader's sky word: the up direction, then 1 for dark-part shading plus 2 for the
    /// studio finish (as the viewport's `sky_uniform`). A non-finite or zero up falls back to Z.
    pub fn sky(&self) -> [f32; 4] {
        let up = self.up.normalized().unwrap_or(Vec3::Z);
        let w = f32::from(u8::from(self.dark_parts) + 2 * u8::from(self.studio));
        [up.x as f32, up.y as f32, up.z as f32, w]
    }
}

impl SceneMesh {
    /// A solid body in `color`, with no face of its own look.
    pub fn solid(mesh: Arc<Mesh>, color: Rgb) -> SceneMesh {
        SceneMesh {
            mesh,
            color,
            face_colors: Vec::new(),
            opacity: 1.0,
            closed: true,
            hatch: Hatch(0),
            values: None,
            finish: None,
            face_finishes: Vec::new(),
        }
    }

    /// An open sheet in `color` (not [`SceneMesh::closed`]).
    pub fn sheet(mesh: Arc<Mesh>, color: Rgb) -> SceneMesh {
        SceneMesh { closed: false, ..SceneMesh::solid(mesh, color) }
    }

    /// Is the body drawn see-through? (Its opacity is below [`SEE_THROUGH`].)
    pub fn glass(&self) -> bool {
        self.opacity < SEE_THROUGH
    }

    /// The alpha the body is blended with: its opacity, never so low that it vanishes
    /// altogether, and 1 when it is solid.
    pub fn alpha(&self) -> f64 {
        if self.glass() { f64::from(self.opacity).clamp(MIN_ALPHA, 1.0) } else { 1.0 }
    }
}

/// At or above this opacity a body is drawn solid: an appearance a hair under 1 is not worth a
/// see-through pass, and the viewport draws the same bodies as glass.
pub const SEE_THROUGH: f32 = 0.999;

/// The lowest alpha a see-through body is drawn with, so opacity 0 still leaves a trace of the
/// body rather than an invisible one (as the viewport clamps it).
pub const MIN_ALPHA: f64 = 0.05;

pub struct SceneLine {
    pub points: Vec<Vec3>,
    pub color: Rgb,
    /// How opaque the line is: 1 is solid, below 1 it is blended with what is under it (the
    /// grid fades out with the distance, #4214).
    pub alpha: f32,
    /// Width in output pixels.
    pub width: f64,
    /// Draw over everything (sketch geometry being edited).
    pub on_top: bool,
}

#[derive(Default)]
pub struct Scene {
    pub meshes: Vec<SceneMesh>,
    pub lines: Vec<SceneLine>,
    /// The ground grid: drawn under everything (the model hides it; it never hides the model).
    pub grid: Vec<SceneLine>,
    /// Background gradient top → bottom.
    pub background: Option<(Rgb, Rgb)>,
    /// Scene radius for clipping planes.
    pub radius: f64,
    /// A section cut by up to [`MAX_SECTION_PLANES`] planes, each (normal, d): what lies where
    /// normal·p > d for any one of them is cut away, and the inside shows as a hatched cap.
    pub clip: Vec<(Vec3, f64)>,
    /// Each clip plane's hatch, an index into [`SECTION_HATCH_ANGLES`] ([`section_hatch_of`]);
    /// one missing: its place in `clip`.
    pub clip_hatch: Vec<usize>,
    /// The colour the section cap is tinted toward (default: [`SECTION_CAP`]).
    pub cap: Option<Rgb>,
    /// The section cap without its hatch: plain, in the body's own colour.
    pub plain_cap: bool,
    /// Each cut body hatched its own way ([`SceneMesh::hatch`]), in these colours (the first
    /// the cap's own); `None`: every cut face in [`Scene::cap`] at 45 degrees.
    pub part_hatch: Option<[Rgb; HATCH_COLOURS]>,
    /// A surface analysis shading the meshes (zebra, draft, curvature map, ...).
    pub analysis: Option<SceneAnalysis>,
    /// How the picture lights and outlines the model ([`SceneLook`]; the default: as before).
    pub look: SceneLook,
}

/// The most planes a section cuts with: the viewport shader's fixed array of clip planes.
pub const MAX_SECTION_PLANES: usize = 6;

/// The section cap's default tint, as in the viewport.
pub const SECTION_CAP: Rgb = Rgb(214, 128, 72);

/// The section hatch's other colours by default, as in the viewport: a steel and a sage that tint
/// a cut face about as strongly as the cap does, so the cut stays calm.
pub const SECTION_HATCH: [Rgb; HATCH_COLOURS - 1] = [Rgb(84, 138, 168), Rgb(108, 180, 126)];

/// The angle (degrees) each plane's cut faces are hatched at, by the plane's id
/// ([`section_hatch_of`]), in the plane's own frame ([`section_hatch_line`]).
pub const SECTION_HATCH_ANGLES: [f64; MAX_SECTION_PLANES] = [45.0, 135.0, 30.0, 60.0, 120.0, 150.0];

/// The hatch of the section plane with id `id` (from 1): an index into [`SECTION_HATCH_ANGLES`],
/// the same whichever other planes are on show.
pub fn section_hatch_of(id: u64) -> usize {
    (id.saturating_sub(1) % MAX_SECTION_PLANES as u64) as usize
}

/// The section plane's own frame (right, up) as seen from the side its normal `n` points to,
/// world Z up: fixed by the plane alone, so its hatch keeps its direction as the camera moves.
pub fn section_plane_frame(n: Vec3) -> (Vec3, Vec3) {
    let n = n.normalized().unwrap_or(Vec3::Z);
    let right = if n.z.abs() < 0.9 { Vec3::Z.cross(n) } else { Vec3::X - n * n.x };
    let right = right.normalized().unwrap_or_else(|| n.any_perp());
    (right, n.cross(right))
}

/// The direction of the hatch lines on the `index`-th plane (normal `n`) of a section.
pub fn section_hatch_line(n: Vec3, index: usize) -> Vec3 {
    let (right, up) = section_plane_frame(n);
    let a = SECTION_HATCH_ANGLES[index % MAX_SECTION_PLANES].to_radians();
    right * a.cos() + up * a.sin()
}

/// The `index`-th section plane's hatch on a `w × h` picture through `view_proj`: the stripe
/// phase is `x·s[0] + y·s[1]` (pixels, y down), a stripe every 9/√2 pixels, the lines running
/// as the plane's hatch line looks at the centre of the picture. Face on, the first plane's
/// hatch is the 45 degree stripes of old: `(x + y) / 9`.
pub fn section_hatch(view_proj: &crate::Mat4, n: Vec3, index: usize, w: f64, h: f64) -> [f64; 2] {
    let (l, o) = (view_proj.apply(section_hatch_line(n, index)), view_proj.apply(Vec3::ZERO));
    let (dx, dy) = ((l[0] - o[0]) * w, (o[1] - l[1]) * h);
    let len = dx.hypot(dy);
    let across = if len > 1e-12 && len.is_finite() { [-dy / len, dx / len] } else { [std::f64::consts::FRAC_1_SQRT_2; 2] };
    across.map(|c| c * std::f64::consts::SQRT_2 / 9.0)
}

/// RGBA pixels (`w × h`) to PNG bytes.
pub fn png(w: usize, h: usize, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(u32::try_from(w).ok()?, u32::try_from(h).ok()?, rgba)?;
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).ok()?;
    Some(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{AO_STRENGTH, KeyLight, SceneLook};
    use crate::UpAxis;
    use crate::vec::Vec3Ops;
    use solidcore_record::Vec3;

    /// A picture's look by default is the look of old: no key light, no ground, occlusion as dark
    /// as it always was.
    #[test]
    fn the_default_look_has_no_key_light_or_ground() {
        let look = SceneLook::default();
        assert_eq!((look.key, look.ground, look.ao_strength), (None, None, AO_STRENGTH));
        assert_eq!(AO_STRENGTH, 0.85);
    }

    /// Azimuth turns round the up axis from the frame's X toward its Y, elevation lifts toward up,
    /// whichever axis is up.
    #[test]
    fn the_key_light_points_where_its_angles_say_in_both_up_axes() {
        let near = |a: Vec3, b: Vec3| (a - b).len() < 1e-9;
        assert!(near(KeyLight::direction(UpAxis::Z, 0.0, 0.0), Vec3::X));
        assert!(near(KeyLight::direction(UpAxis::Z, 90.0, 0.0), Vec3::Y));
        assert!(near(KeyLight::direction(UpAxis::Z, 123.0, 90.0), Vec3::Z));
        assert!(near(KeyLight::direction(UpAxis::Y, 0.0, 90.0), Vec3::Y));
        assert!(near(KeyLight::direction(UpAxis::Y, 90.0, 0.0), UpAxis::Y.from_frame(Vec3::Y)));
        let d = KeyLight::direction(UpAxis::Z, 300.0, 55.0);
        assert!((d.len() - 1.0).abs() < 1e-12 && (d.z - 55f64.to_radians().sin()).abs() < 1e-12);
    }

    /// Hostile values never reach the shader: no direction or no share is no light, the rest is
    /// clamped into range.
    #[test]
    fn a_key_light_is_checked_before_it_is_drawn() {
        let light = KeyLight { toward: Vec3::new(0.0, 0.0, 2.0), share: 0.5, softness: 0.25 };
        assert_eq!(light.checked(), Some(KeyLight { toward: Vec3::Z, ..light }));
        assert_eq!(KeyLight { share: 7.0, softness: -1.0, ..light }.checked(), Some(KeyLight { toward: Vec3::Z, share: 1.0, softness: 0.0 }));
        assert_eq!(KeyLight { softness: f32::NAN, ..light }.checked().map(|k| k.softness), Some(0.0));
        for bad in [
            KeyLight { toward: Vec3::ZERO, ..light },
            KeyLight { toward: Vec3::new(f64::NAN, 0.0, 1.0), ..light },
            KeyLight { share: 0.0, ..light },
            KeyLight { share: f32::NAN, ..light },
            KeyLight { share: -0.5, ..light },
        ] {
            assert_eq!(bad.checked(), None, "{bad:?}");
        }
    }
}
