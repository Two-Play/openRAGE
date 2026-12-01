//! The shaders of a GTA V drawable and their parameters.

use super::*;

fn texture_name(res: &Resource, ptr: u64) -> Result<String, ResourceError> {
    string_at(res, res.u64(ptr + 0x28)?)
}

/// Texture `k` of an Enhanced shader's parameter list, or `None` when it is not a set texture slot.
fn read_enhanced_texture(
    res: &Resource,
    ptrs: u64,
    infos: u64,
    k: u64,
) -> Result<Option<(String, OfValue)>, ResourceError> {
    let (hash, slot) = (res.u32(infos + 8 + k * 8)?, res.u32(infos + 12 + k * 8)?);
    if slot & 3 != 0 {
        return Ok(None);
    }
    let p = res.u64(ptrs + u64::from(slot >> 2) * 8)?;
    if p == 0 {
        return Ok(None);
    }
    Ok(Some((legacy_texture_param(&param_name(hash).0), OfValue::Texture(texture_name(res, p)?))))
}

fn read_enhanced_shader(res: &Resource, s: u64) -> Result<OfShader, ResourceError> {
    let mut shader = OfShader { name: shader_name(res.u32(s)?), ..Default::default() };
    let ptrs = res.u64(s + 0x10)?;
    let infos = res.u64(s + 0x20)?;
    if infos != 0 && ptrs != 0 {
        let total = res.u8(infos + 4)? as u64;
        for k in 0..total.min(128) {
            if let Some(param) = read_enhanced_texture(res, ptrs, infos, k)? {
                shader.params.push(param);
            }
        }
    }
    Ok(shader)
}

/// Legacy parameter `p` of type `t` (see [`read_legacy_shader`]), or `None` for an unset texture.
fn read_legacy_param(
    res: &Resource,
    params: u64,
    hashes: u64,
    p: u64,
    t: u64,
) -> Result<Option<(String, OfValue)>, ResourceError> {
    let (name, width) = param_name(res.u32(hashes + p * 4)?);
    let data = res.u64(params + p * 16 + 8)?;
    let value = if t == 0 {
        if data == 0 {
            return Ok(None);
        }
        OfValue::Texture(texture_name(res, data)?)
    } else {
        let mut v = (0..t * 4).map(|k| f(res, data + k * 4)).collect::<Result<Vec<_>, _>>()?;
        if t == 1
            && let Some(w) = width
        {
            v.truncate(w.max(1));
        }
        OfValue::Floats(v)
    };
    Ok(Some((name, value)))
}

fn read_legacy_shader(res: &Resource, s: u64) -> Result<OfShader, ResourceError> {
    let mut shader = OfShader::default();
    // Parameters: 16 bytes each (data type: 0 texture, else the
    // number of float4s; data pointer at 8), then their data, then
    // one name hash per parameter.
    let params = res.u64(s)?;
    shader.name = shader_name(res.u32(s + 0x08)?);
    let n = res.u8(s + 0x10)? as u64;
    let types: Vec<u64> = (0..n).map(|p| res.u8(params + p * 16).map(u64::from)).collect::<Result<_, _>>()?;
    let hashes = params + n * 16 + types.iter().sum::<u64>() * 16;
    for (p, &t) in types.iter().enumerate() {
        if let Some(param) = read_legacy_param(res, params, hashes, p as u64, t)? {
            shader.params.push(param);
        }
    }
    Ok(shader)
}

pub(super) fn read_shaders(res: &Resource, group: u64, enhanced: bool) -> Result<Vec<OfShader>, ResourceError> {
    let list = res.u64(group + 0x10)?;
    let count = res.u16(group + 0x18)? as u64;
    let mut out = Vec::new();
    for i in 0..count.min(512) {
        let s = res.u64(list + i * 8)?;
        out.push(if enhanced { read_enhanced_shader(res, s)? } else { read_legacy_shader(res, s)? });
    }
    Ok(out)
}

/// GTA V Enhanced names its texture parameters `…Tex`, Legacy (and OpenIV's
/// files) `…Sampler`: the Legacy name where it is known.
pub(crate) fn legacy_texture_param(name: &str) -> String {
    let legacy = match name {
        "SpecularTex" => "SpecSampler".to_owned(),
        "DamageTexture" => "DamageSampler".to_owned(),
        n => {
            if let Some(base) = n.strip_suffix("Tex2") {
                format!("{base}Sampler2")
            } else if let Some(base) = n.strip_suffix("Tex") {
                format!("{base}Sampler")
            } else {
                return n.to_owned();
            }
        }
    };
    if PARAMS.iter().any(|(p, _)| *p == legacy) { legacy } else { name.to_owned() }
}
