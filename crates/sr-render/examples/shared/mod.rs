//! What the examples that draw a track to a picture share: no game, no window.

// (each example uses its part of it)
#![allow(dead_code)]

use sr_render::Filter;
use sr_render::native::{NativeRenderer, Target};
use sr_scene::*;
use sr_track::texture;
use sr_track::world::{self, Kind};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;
/// One picture's size.
pub const PANEL: (u32, u32) = (640, 400);

/// A track's texture (one frame of it) for the renderer.
pub fn indexed(t: &texture::Indexed, frame: u32) -> TextureData {
    let rgb = |c: u16| texture::rgb888(c).iter().fold(0u32, |a, &v| a << 8 | v as u32);
    let mut palette = Box::new([0u32; 256]);
    palette.iter_mut().zip(&t.palette).for_each(|(p, &c)| *p = rgb(c));
    TextureData { width: t.width, height: t.height, format: TexFormat::Indexed8 { palette }, pixels: t.frame(frame).to_vec(), mipmaps: Mipmaps::Generate }
}

/// The converter's world as the renderer's scene, and each static's name.
pub fn scene_of(w: &world::World) -> (SceneData, Vec<String>) {
    let mut s = SceneData::default();
    // each texture's frames one after the other, and where they begin
    let mut first = Vec::new();
    for t in &w.textures {
        first.push(s.textures.len() as u32);
        s.textures.extend((0..t.frames).map(|k| indexed(t, k)));
    }
    s.texture_frames = (0..s.textures.len() as u32).collect();
    for m in &w.materials {
        let (i, t) = (first[m.texture], &w.textures[m.texture]);
        let key = t.palette[0];
        let key = sr_track::texture::rgb888(key).iter().fold(0u32, |a, &v| a << 8 | v as u32);
        // as the game's own scene has them (`native::extract`): the picture replaces
        let base = if m.kind == Kind::Cutout { Material::chroma_key(i, key) } else { Material::opaque(i) };
        let anim = (t.frames > 1).then_some(TexAnim { first: i, count: t.frames, source: AnimSource::Phase });
        s.materials.push(Material { anim, bilinear: true, cull: Cull::CounterClockwise, combine: Combine::Replace, ..base });
    }
    for m in &w.models {
        let mut mesh = Mesh {
            vertices: m.verts.iter().zip(&m.uvs).map(|(v, t)| Vertex { pos: v.map(|c| c as f32), uv: t.map(|c| c as f32 / 256.0), normal: [0.0; 3], color: [255; 4] }).collect(),
            ..Default::default()
        };
        let mut polys: Vec<_> = m.polys.iter().collect();
        polys.sort_by_key(|p| p.material);
        for p in polys {
            let from = mesh.indices.len() as u32;
            for k in 1..p.corners.len() - 1 {
                mesh.indices.extend([p.corners[0], p.corners[k], p.corners[k + 1]].map(|i| i as u32));
            }
            let to = mesh.indices.len() as u32;
            match mesh.ranges.last_mut().filter(|r| r.material == p.material as u32) {
                Some(r) => r.indices.end = to,
                None => mesh.ranges.push(MeshRange { material: p.material as u32, indices: from..to }),
            }
        }
        s.meshes.push(mesh);
    }
    for o in &w.objects {
        let (sn, c) = (o.heading as f64 * std::f64::consts::TAU / world::TURN).sin_cos();
        let basis = [c, 0.0, -sn, 0.0, 1.0, 0.0, sn, 0.0, c].map(|v| v as f32);
        // (phase -1: the clock, as the converter writes its objects)
        s.statics.push(Instance { phase: -1, ..Instance::new(o.model as u32, Transform { basis, origin: o.pos.map(|v| v as f64) }) });
    }
    let names = w.objects.iter().map(|o| w.models[o.model].name.clone()).collect();
    (s, names)
}

/// The frame's first view, by the native renderer on the software device, as 0xAARRGGBB.
pub fn render(scene: &SceneData, frame: &FrameData) -> Res<Vec<u32>> {
    Pictures::new(scene)?.take(frame)
}

/// A scene on the software device, for one picture after the other.
pub struct Pictures {
    ctx: ID3D11DeviceContext,
    renderer: NativeRenderer,
    color: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    dsv: ID3D11DepthStencilView,
}

impl Pictures {
    // twice the size, then halved: smooth edges
    const SIZE: (u32, u32) = (PANEL.0 * 2, PANEL.1 * 2);

    pub fn new(scene: &SceneData) -> Res<Pictures> {
        let (w, h) = Self::SIZE;
        unsafe {
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))?;
            let (device, ctx) = (device.unwrap(), ctx.unwrap());
            let td = |format, bind: D3D11_BIND_FLAG| D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind.0 as u32, ..Default::default() };
            let make = |d: D3D11_TEXTURE2D_DESC| -> Res<ID3D11Texture2D> {
                let mut t = None;
                device.CreateTexture2D(&d, None, Some(&mut t))?;
                Ok(t.unwrap())
            };
            let color = make(td(DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_RENDER_TARGET))?;
            let depth = make(td(DXGI_FORMAT_D32_FLOAT_S8X24_UINT, D3D11_BIND_DEPTH_STENCIL))?;
            let staging = make(D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..td(DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_RENDER_TARGET) })?;
            let (mut rtv, mut dsv) = (None, None);
            device.CreateRenderTargetView(&color, None, Some(&mut rtv))?;
            device.CreateDepthStencilView(&depth, None, Some(&mut dsv))?;
            let mut renderer = NativeRenderer::new(&device, &ctx)?;
            renderer.upload(scene)?;
            Ok(Pictures { ctx, renderer, color, staging, rtv: rtv.unwrap(), dsv: dsv.unwrap() })
        }
    }

    pub fn take(&mut self, frame: &FrameData) -> Res<Vec<u32>> {
        let n = &mut self.renderer;
        unsafe {
            n.begin_frame(frame)?;
            n.draw_view(frame, 0, &Target { rtv: &self.rtv, dsv: &self.dsv, size: Self::SIZE, game: (640, 400), ext: 0.0, cov: None }, Filter::Bilinear)?;
            n.unbind();
            self.ctx.CopyResource(&self.staging, &self.color);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let at = |x: u32, y: u32| *(m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize).cast::<[u8; 4]>();
            let mut out = Vec::with_capacity((PANEL.0 * PANEL.1) as usize);
            for y in 0..PANEL.1 {
                for x in 0..PANEL.0 {
                    let four = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
                    let c = |k: usize| four.iter().map(|p| p[k] as u32).sum::<u32>() / 4;
                    out.push(0xff00_0000 | c(2) << 16 | c(1) << 8 | c(0));
                }
            }
            self.ctx.Unmap(&self.staging, 0);
            Ok(out)
        }
    }
}
