//! The base-colour image of a textured mesh body (an imported glTF `baseColorTexture`): the
//! encoded file as it came (PNG or JPEG), base64 in the design, decoded only where it is drawn.
//! The body's colour multiplies it, as glTF's base colour factor does. Admission and decoding go
//! through [`solidcraft_render::texture_input`] (bounded size and edge, 8-bit channels, no ICC
//! profile or orientation), so a design holding a hostile image loads and draws without it.

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use solidcraft_render::texture_input::{DecodedTexture, MapRole, TextureSource};

/// An encoded base-colour image (PNG or JPEG bytes).
#[derive(Clone, Debug)]
pub struct MeshTexture {
    pub image: Arc<[u8]>,
}

impl PartialEq for MeshTexture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image) || self.image == other.image
    }
}

impl MeshTexture {
    /// Admit encoded bytes as a base-colour image: refused unless the texture input accepts them.
    pub fn new(bytes: Vec<u8>) -> crate::Result<MeshTexture> {
        TextureSource::new(bytes.clone(), MapRole::BaseColor).map_err(|e| crate::DocError::Invalid(format!("texture: {e}")))?;
        Ok(MeshTexture { image: bytes.into() })
    }

    /// The decoded RGBA8 pixels (sRGB), or why they could not be read.
    pub fn decode(&self) -> crate::Result<DecodedTexture> {
        let source = TextureSource::new(self.image.to_vec(), MapRole::BaseColor).map_err(|e| crate::DocError::Invalid(format!("texture: {e}")))?;
        source.decode(|| false).map_err(|e| crate::DocError::Invalid(format!("texture: {e}")))
    }

    /// A stable identity for caches (the same image in two bodies is uploaded once).
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.image.hash(&mut h);
        h.finish()
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk.first().copied().unwrap_or(0), chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET.get(((n >> shift) & 63) as usize).copied().unwrap_or(b'A')));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decode standard base64 (padding optional, whitespace ignored); `None` when it is not base64.
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

impl Serialize for MeshTexture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&encode_base64(&self.image))
    }
}

impl<'de> Deserialize<'de> for MeshTexture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        let bytes = decode_base64(&s).ok_or_else(|| serde::de::Error::custom("texture is not base64"))?;
        Ok(MeshTexture { image: bytes.into() })
    }
}

/// Decoded images by key, so a texture shared by many bodies (or drawn every frame) is decoded once.
static DECODED: std::sync::Mutex<Vec<(u64, Arc<solidcraft_viewport::SceneTexture>)>> = std::sync::Mutex::new(Vec::new());
/// Most decoded images kept.
const DECODED_KEPT: usize = 64;

/// The scene image of an encoded base-colour texture (decoded once and kept), or `None` when it
/// does not decode (the body is then drawn in its plain colour).
pub fn scene_texture(image: &Arc<[u8]>) -> Option<Arc<solidcraft_viewport::SceneTexture>> {
    let texture = MeshTexture { image: image.clone() };
    let key = texture.key();
    if let Ok(cache) = DECODED.lock()
        && let Some((_, t)) = cache.iter().find(|(k, _)| *k == key)
    {
        return Some(t.clone());
    }
    let decoded = texture.decode().ok()?;
    let out =
        Arc::new(solidcraft_viewport::SceneTexture { width: decoded.info().width, height: decoded.info().height, rgba: decoded.rgba().into(), key });
    if let Ok(mut cache) = DECODED.lock() {
        if cache.len() >= DECODED_KEPT {
            cache.remove(0);
        }
        cache.push((key, out.clone()));
    }
    Some(out)
}

/// Texture coordinates and image of a kernel body for a scene: both or neither.
pub fn scene_texturing(body: &solidcraft_kernel::Body) -> (Option<Arc<Vec<[f32; 2]>>>, Option<Arc<solidcraft_viewport::SceneTexture>>) {
    match (body.display_uvs(), body.mesh_texture().and_then(scene_texture)) {
        (Some(uvs), Some(t)) => (Some(Arc::new(uvs)), Some(t)),
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_every_length() {
        for n in 0..40usize {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(decode_base64(&encode_base64(&bytes)).as_deref(), Some(bytes.as_slice()), "length {n}");
        }
        assert_eq!(encode_base64(b"Man"), "TWFu");
        assert_eq!(encode_base64(b"Ma"), "TWE=");
        assert_eq!(decode_base64("TWE"), Some(b"Ma".to_vec()));
        assert_eq!(decode_base64("T*E="), None);
    }

    #[test]
    fn a_texture_that_is_not_an_image_is_refused() {
        assert!(MeshTexture::new(b"not an image".to_vec()).is_err());
    }
}
